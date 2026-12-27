// SPDX-License-Identifier: Apache-2.0
//! Verify operational verification-cell requirements (`REQ-REL-1..6`) against hardened Compose
//! and independent readback of Kubernetes, Podman Quadlet, and the Compose reconstruction.
use super::*;
use regen_core::requirement_set::Requirement;
use regen_formats::{
    requirement_set,
    workload_spec::{self, ServiceSpec, SpecFormat, WorkloadSpec},
};

pub(super) const INPUT: &str = "examples/documentation/showcase/requirements.md";
const IDS: [&str; 6] = [
    "REQ-REL-1",
    "REQ-REL-2",
    "REQ-REL-3",
    "REQ-REL-4",
    "REQ-REL-5",
    "REQ-REL-6",
];
pub(super) const NAMES: [&str; 3] = ["bundle-store", "regen-mcp", "cert-gate"];
const TARGETS: [&str; 3] = ["k8s", "quadlet", "rebuilt-compose"];
#[derive(Debug)]
pub(super) struct Requirements {
    rows: [Requirement; 6],
}

fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("docs_showcase_requirements", message)
}

pub(super) fn import(source: &[u8], limits: &Limits) -> Result<Requirements> {
    let mut rows = requirement_set::import(
        Profile::CommonMark,
        (INPUT, source),
        &requirement_set::Resources::default(),
        limits,
        &NeverCancel,
    )?
    .set
    .requirements;
    let ids = || invalid("expected exactly REQ-REL-1 through REQ-REL-6");
    rows.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    let rows: [Requirement; 6] = rows.try_into().map_err(|_rows| ids())?;
    for (row, id) in rows.iter().zip(IDS) {
        if row.id != id {
            return Err(ids());
        }
        if row.domain.as_deref() != Some("deployment")
            || !row.targets.as_ref().is_some_and(|targets| {
                targets.len() == TARGETS.len()
                    && TARGETS
                        .iter()
                        .all(|&target| targets.iter().any(|t| t == target))
            })
        {
            return Err(invalid(format!(
                "{id} must declare deployment and targets k8s, quadlet, rebuilt-compose"
            )));
        }
    }
    Ok(Requirements { rows })
}

pub(super) fn service<'a>(spec: &'a WorkloadSpec, name: &str) -> Result<&'a ServiceSpec> {
    spec.services
        .iter()
        .find(|s| s.id == name)
        .ok_or_else(|| invalid(format!("missing service {name}")))
}

/// Validate the two observed dependency edges and their earliest slots. A
/// proposal has no live readiness observations and has two open obligations.
pub(super) fn schedule(report: &Value) -> Result<Vec<Value>> {
    let fail = || invalid("expected three startup waves and two health gates without conflicts");
    let slots = report["slots"].as_array().ok_or_else(fail)?;
    let edges = report["strict_dependencies"].as_array().ok_or_else(fail)?;
    if report["status"] != "proposal"
        || report["applied"] != false
        || slots.len() != 3
        || edges.len() != 2
        || report["condition_dictionary"]["2"] != "service_healthy"
        || ["port_conflicts", "mount_conflicts", "diagnostics"]
            .iter()
            .any(|key| report[key] != json!([]))
    {
        return Err(fail());
    }
    let mut keys = Vec::new();
    let mut schedule = Vec::new();
    for (wave, name) in NAMES.into_iter().enumerate() {
        let slot = slots
            .iter()
            .find(|slot| slot["wave"] == wave)
            .ok_or_else(fail)?;
        let key = &slot["key"];
        if report["key_dictionary"][format!("compose/0/1/{}", key[3])] != name
            || key != &json!(["compose", 0, 1, key[3]])
        {
            return Err(fail());
        }
        if let Some(prev) = keys.last()
            && !edges.iter().any(|edge| {
                &edge["provider"] == *prev
                    && &edge["consumer"] == key
                    && edge["mode"] == "ready"
                    && edge["condition"] == 2
            })
        {
            return Err(fail());
        }
        keys.push(key);
        let gate = wave.checked_sub(1).and_then(|i| NAMES.get(i)).map_or_else(
            || "Initial service".to_owned(),
            |prev| format!("{prev} healthy"),
        );
        schedule.push(json!({"wave":wave+1,"service":name,"gate":gate}));
    }
    Ok(schedule)
}

#[derive(Debug)]
pub(super) enum Readback {
    Satisfied(String),
    Conditional(String),
}

impl Readback {
    pub(super) fn satisfied(&self) -> bool {
        matches!(self, Self::Satisfied(_))
    }

    pub(super) fn cell(&self) -> String {
        match self {
            Self::Satisfied(value) => format!("satisfied — {value}"),
            Self::Conditional(value) => format!("conditional — {value}"),
        }
    }
}

impl Requirements {
    pub(super) fn rows(&self) -> &[Requirement; 6] {
        &self.rows
    }

    pub(super) fn verify(&self, spec: &WorkloadSpec) -> Result<()> {
        use workload_spec::{DependencyCondition, MountKind, ProbeAction, RestartPolicy};
        let mut users = Vec::new();
        let mut mounts = Vec::new();
        let mut memory = 0u32;
        let mut tenths = 0u32;
        let mut published = Vec::new();
        if spec.services.len() != 3 {
            return Err(invalid("expected three services"));
        }
        for (i, name) in NAMES.into_iter().enumerate() {
            let svc = service(spec, name)?;
            let fail = || {
                invalid(format!(
                    "check the image, listeners, mounts, hardening, limits and health dependencies of {name}"
                ))
            };
            let db = i == 0;
            let uid = if db { "70" } else { "65532" };
            let user = svc.user.as_ref().ok_or_else(fail)?;
            if !user.run_as_non_root
                || user.user.as_deref() != Some(uid)
                || user.group.as_deref() != Some(uid)
                || !svc.read_only_rootfs
                || !svc.no_new_privileges
                || svc.cap_drop != ["ALL"]
                || svc.replicas != 1
                || !svc
                    .image
                    .split_once("@sha256:")
                    .is_some_and(|(_, pin)| regen_core::valid_digest(pin))
            {
                return Err(fail());
            }
            users.push(format!("{uid}:{uid}"));
            let [p] = svc.ports.as_slice() else {
                return Err(fail());
            };
            if p.protocol != "tcp"
                || p.host_ip.is_some()
                || p.target != [5432, 8787, 8443][i]
                || p.published.is_some() != (name == "cert-gate")
            {
                return Err(fail());
            }
            if let Some(host) = p.published {
                published.push(format!("{host}:{}/{}", p.target, p.protocol));
            }
            let mut volumes = svc.mounts.iter().filter(|m| m.kind == MountKind::Volume);
            let m = volumes.next().ok_or_else(fail)?;
            if volumes.next().is_some()
                || m.read_only == db
                || !svc
                    .mounts
                    .iter()
                    .any(|v| v.kind == MountKind::Tmpfs && v.target == "/tmp")
                || (db
                    && !svc
                        .mounts
                        .iter()
                        .any(|v| v.kind == MountKind::Tmpfs && v.target == "/var/run/postgresql"))
            {
                return Err(fail());
            }
            mounts.push(format!(
                "{}:{}:{}",
                m.source.as_deref().ok_or_else(fail)?,
                m.target,
                if m.read_only { "ro" } else { "rw" }
            ));
            let (mem, cpu) = if db { (512, 10) } else { (256, 5) };
            if svc.limits.memory != Some(format!("{mem}M"))
                || svc.limits.cpus != Some(format!("{}.{}", cpu / 10, cpu % 10))
            {
                return Err(fail());
            }
            memory += mem;
            tenths += cpu;
            let ProbeAction::Exec { command } = &svc.healthcheck.as_ref().ok_or_else(fail)?.action
            else {
                return Err(fail());
            };
            if svc.restart != RestartPolicy::OnFailure
                || !command
                    .iter()
                    .any(|w| w.contains(["pg_isready", "--health-http", "--health"][i]))
                || svc.depends_on.len() != usize::from(!db)
                || svc.depends_on.first().is_some_and(|d| {
                    d.service != NAMES[i - 1] || d.condition != DependencyCondition::ServiceHealthy
                })
            {
                return Err(fail());
            }
        }
        let acceptance = [
            format!("{} SHA-256 pins", spec.services.len()),
            published.join(", "),
            mounts.join(", "),
            users.join(", "),
            format!("{memory}M / {}.{} CPU", tenths / 10, tenths % 10),
            format!("{}, on-failure", NAMES.join(" -> ")),
        ];
        for (row, actual) in self.rows.iter().zip(acceptance) {
            if row.acceptance != actual {
                return Err(invalid(format!(
                    "{} expected {}, read {actual}",
                    row.id, row.acceptance
                )));
            }
        }
        Ok(())
    }

    /// Compare all service values against independent readback of each target.
    /// The Kubernetes projection sets the restart policy to `Always` and exposes
    /// container-only ports through `ClusterIP` Services.
    /// Podman Quadlet and reconstructed Compose restore the full specification.
    pub(super) fn readback(
        &self,
        spec: &WorkloadSpec,
        format: SpecFormat,
        bytes: &[u8],
    ) -> Result<[Readback; 6]> {
        use Readback::{Conditional, Satisfied};
        let got = workload_spec::parse_spec(format, bytes)?;
        let mut expected = spec.clone();
        if format == SpecFormat::K8s {
            for svc in &mut expected.services {
                svc.restart = workload_spec::RestartPolicy::Always;
                for port in &mut svc.ports {
                    if port.scope == workload_spec::PortScope::ContainerOnly {
                        port.scope = workload_spec::PortScope::ClusterService;
                        port.service_port = Some(port.target);
                    }
                }
            }
        }
        if got.services != expected.services
            || (matches!(format, SpecFormat::Quadlet | SpecFormat::Compose) && got != expected)
        {
            return Err(invalid(format!(
                "{} readback differs from the expected verification cell specification",
                format.as_str()
            )));
        }
        let [pin, port, mount, user, budget, start] = self.rows.each_ref().map(|r| &r.acceptance);
        let (images, ports, volumes, hardening, quota, order) = match format {
            SpecFormat::K8s => (
                "Deployment images",
                Conditional(format!("ClusterIP is internal. Publishing {port} requires an external Ingress, Gateway or LoadBalancer.")),
                "PVCs and volumeMounts",
                "securityContext",
                "resources.limits",
                Conditional("io.critx.depends-on annotations do not enforce three startup waves. readinessProbe gates traffic only. Deployments use Always instead of on-failure.".to_owned()),
            ),
            SpecFormat::Quadlet => (
                "Image",
                Satisfied(format!("PublishPort = {port}")),
                "Volume",
                "ReadOnly and DropCapability",
                "PodmanArgs",
                Satisfied("After and Requires with Notify=healthy and restart on failure.".to_owned()),
            ),
            SpecFormat::Compose => (
                "services.*.image",
                Satisfied(format!("services.cert-gate.ports[0] = {port}")),
                "volumes",
                "user and security_opt",
                "deploy.resources.limits",
                Satisfied(start.clone()),
            ),
            _ => return Err(invalid("unexpected deployment target")),
        };
        Ok([
            Satisfied(format!("{images} ({pin})")),
            ports,
            Satisfied(format!("{volumes} = {mount}")),
            Satisfied(format!("{hardening} ({user})")),
            Satisfied(format!("{quota} = {budget}")),
            order,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requirements_verify_compose_and_projected_targets()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let req = import(&fs::read(root.join(INPUT))?, &Limits::bounded())?;
        let source = fs::read(root.join("examples/documentation/showcase/compose.yaml"))?;
        let spec = workload_spec::parse_spec(SpecFormat::Compose, &source)?;
        req.verify(&spec)?;
        let opts = workload_spec::ProjectOptions {
            public_data: true,
            projection_only: true,
            allow_loss: false,
        };
        for format in [SpecFormat::K8s, SpecFormat::Quadlet] {
            let projected =
                workload_spec::project_spec(SpecFormat::Compose, format, &source, opts)?;
            let candidate = projected.candidate.ok_or("missing candidate")?;
            let cells = req.readback(&spec, format, &candidate)?;
            assert!(
                cells
                    .get(1)
                    .is_some_and(|v| v.cell().contains("8443:8443/tcp"))
            );
            let conditional = IDS
                .into_iter()
                .zip(&cells)
                .filter_map(|(id, cell)| (!cell.satisfied()).then_some(id))
                .collect::<Vec<_>>();
            if format == SpecFormat::K8s {
                assert_eq!(conditional, ["REQ-REL-2", "REQ-REL-6"]);
            } else {
                assert!(conditional.is_empty());
            }
            let changed = std::str::from_utf8(&candidate)?.replace("pg_isready", "wrong_probe");
            assert!(req.readback(&spec, format, changed.as_bytes()).is_err());
            if format == SpecFormat::Quadlet {
                let rebuilt = workload_spec::project_spec(
                    SpecFormat::Quadlet,
                    SpecFormat::Compose,
                    &candidate,
                    opts,
                )?
                .candidate
                .ok_or("missing rebuilt Compose")?;
                assert!(
                    req.readback(&spec, SpecFormat::Compose, &rebuilt)?
                        .iter()
                        .all(Readback::satisfied)
                );
            }
        }
        Ok(())
    }
}
