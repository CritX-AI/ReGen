// SPDX-License-Identifier: Apache-2.0
//! Practical offline multi-service deployment projection (`critx.workload-spec/2`)
//! across 10 bidirectional formats: Docker/OCI Compose, Kubernetes multi-document YAML,
//! standalone Pod JSON, NixOS `virtualisation.oci-containers`, Podman Quadlet systemd units,
//! Ansible playbooks, Terraform/OpenTofu HCL2, Puppet manifests, Chef recipes, and SaltStack SLS.
//!
//! No artifact produced here is installed, evaluated, or activated.

mod ansible;
mod chef;
#[cfg(feature = "json")]
pub mod profile;
mod puppet;
mod salt;
mod terraform;
mod trace;

pub use trace::trace_spec_projection;

use crate::yaml;
use regen_core::contracts::{DiagnosticPhase, Disposition, Limits};
use regen_core::{Error, LimitRefusal, NeverCancel, Quantity, Result, sha256};
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::LazyLock;

/// Inclusive byte ceiling for extended deployment manifests (Compose, Kubernetes, NixOS, Quadlet, Pod).
pub const MAX_SPEC_INPUT_BYTES: usize = 256 * 1024;
const MAX_SERVICES: usize = 64;
const MAX_LIST_ITEMS: usize = 128;

/// Receipt format emitted by extended `critx.workload-spec/2` projections.
pub const REVIEW_FORMAT: &str = "critx.workload-review/2";
/// Profile identifier for extended deployment projections.
pub const SPEC_PROFILE: &str = "critx.workload-spec/2";

const SPEC_LIMITS: Limits = Limits {
    stream_bytes: MAX_SPEC_INPUT_BYTES as u64,
    input_resource_bytes: MAX_SPEC_INPUT_BYTES as u64,
    memory_bytes: 16 * 1024 * 1024,
    output_bytes: 4 * 1024 * 1024,
    units: 65_536,
    depth: 32,
    expansion_nodes: 32_768,
    ..Limits::bounded()
};

/// Options controlling a workload projection.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ProjectOptions {
    pub public_data: bool,
    pub projection_only: bool,
    /// When `true`, emit a `partial-review-with-loss` candidate even if blocked dispositions exist.
    pub allow_loss: bool,
}

/// Supported deployment manifest formats.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum SpecFormat {
    Compose,
    K8s,
    Pod,
    Nixos,
    Quadlet,
    Ansible,
    Terraform,
    Puppet,
    Chef,
    Salt,
}

impl SpecFormat {
    /// All 10 supported deployment formats in canonical order.
    pub const ALL: [Self; 10] = [
        Self::Compose,
        Self::K8s,
        Self::Pod,
        Self::Nixos,
        Self::Quadlet,
        Self::Ansible,
        Self::Terraform,
        Self::Puppet,
        Self::Chef,
        Self::Salt,
    ];

    /// Parse a lowercase deployment format name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "compose" => Some(Self::Compose),
            "k8s" => Some(Self::K8s),
            "pod" => Some(Self::Pod),
            "nixos" => Some(Self::Nixos),
            "quadlet" => Some(Self::Quadlet),
            "ansible" => Some(Self::Ansible),
            "terraform" => Some(Self::Terraform),
            "puppet" => Some(Self::Puppet),
            "chef" => Some(Self::Chef),
            "salt" => Some(Self::Salt),
            _ => None,
        }
    }

    /// Canonical CLI name of this format.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compose => "compose",
            Self::K8s => "k8s",
            Self::Pod => "pod",
            Self::Nixos => "nixos",
            Self::Quadlet => "quadlet",
            Self::Ansible => "ansible",
            Self::Terraform => "terraform",
            Self::Puppet => "puppet",
            Self::Chef => "chef",
            Self::Salt => "salt",
        }
    }

    /// Default candidate filename for exported review bundles.
    #[must_use]
    pub const fn candidate_name(self) -> &'static str {
        match self {
            Self::Compose => "candidate.compose.yaml",
            Self::K8s => "candidate.k8s.yaml",
            Self::Pod => "candidate.pod.json",
            Self::Nixos => "candidate.nixos.json",
            Self::Quadlet => "candidate.container.review",
            Self::Ansible => "candidate.ansible.yaml",
            Self::Terraform => "candidate.tf",
            Self::Puppet => "candidate.pp",
            Self::Chef => "candidate.rb",
            Self::Salt => "candidate.sls",
        }
    }

    /// Media type of the candidate artifact.
    #[must_use]
    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Compose | Self::K8s | Self::Ansible | Self::Salt => "application/yaml",
            Self::Pod | Self::Nixos => "application/json",
            Self::Quadlet | Self::Terraform | Self::Puppet | Self::Chef => "text/plain",
        }
    }

    /// Whether this target represents a single-host/per-node runtime rather than a replicated cluster.
    #[must_use]
    pub const fn is_single_host(self) -> bool {
        !matches!(self, Self::K8s | Self::Compose)
    }
}

/// Normalized user / group specification.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct UserSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default)]
    pub run_as_non_root: bool,
}

/// Environment entry value: either a screened non-secret literal or a handle-only reference.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EnvSource {
    Literal { value: String },
    ConfigHandle { name: String, key: String },
    SecretHandle { name: String, key: String },
}

/// The network on which a listener is reachable.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PortScope {
    Host,
    ClusterService,
    ContainerOnly,
}

impl PortScope {
    fn for_ports(published: Option<u16>, service_port: Option<u16>) -> Self {
        if published.is_some() {
            Self::Host
        } else if service_port.is_some() {
            Self::ClusterService
        } else {
            Self::ContainerOnly
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::ClusterService => "cluster_service",
            Self::ContainerOnly => "container_only",
        }
    }
}

/// Port mapping declaration.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct PortMapping {
    pub scope: PortScope,
    /// Kubernetes Service port, independent of any host or node port.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<u16>,
    pub target: u16,
    pub protocol: String,
}

/// Mount kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MountKind {
    Volume,
    Bind,
    Tmpfs,
    ConfigMap,
    Secret,
}

/// Filesystem mount specification (secret mounts store handle names only).
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct MountSpec {
    pub kind: MountKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub target: String,
    pub read_only: bool,
}

/// Health / readiness probe check mechanism.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProbeAction {
    Exec {
        command: Vec<String>,
    },
    HttpGet {
        path: String,
        port: u16,
        scheme: String,
    },
    TcpSocket {
        port: u16,
    },
}

/// Normalized healthcheck / probe definition.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Healthcheck {
    pub action: ProbeAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retries: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_period: Option<String>,
}

/// Normalized restart policy.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RestartPolicy {
    #[default]
    No,
    OnFailure,
    Always,
    UnlessStopped,
}

impl RestartPolicy {
    fn from_compose(s: &str) -> Result<Self> {
        match s {
            "no" => Ok(Self::No),
            "on-failure" => Ok(Self::OnFailure),
            "always" => Ok(Self::Always),
            "unless-stopped" => Ok(Self::UnlessStopped),
            _ => Err(invalid(
                "restart_policy",
                "Unsupported Compose restart policy",
            )),
        }
    }

    const fn as_compose(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::OnFailure => "on-failure",
            Self::Always => "always",
            Self::UnlessStopped => "unless-stopped",
        }
    }

    fn from_k8s(s: &str) -> Result<Self> {
        match s {
            "Never" => Ok(Self::No),
            "OnFailure" => Ok(Self::OnFailure),
            "Always" => Ok(Self::Always),
            _ => Err(invalid(
                "restart_policy",
                "Unsupported Kubernetes restartPolicy",
            )),
        }
    }

    const fn as_k8s_pod(self) -> &'static str {
        match self {
            Self::No => "Never",
            Self::OnFailure => "OnFailure",
            Self::Always | Self::UnlessStopped => "Always",
        }
    }

    const fn as_systemd(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::OnFailure => "on-failure",
            Self::Always | Self::UnlessStopped => "always",
        }
    }

    fn from_systemd(s: &str) -> Result<Self> {
        match s {
            "no" => Ok(Self::No),
            "on-failure" | "on-abnormal" | "on-abort" => Ok(Self::OnFailure),
            "always" => Ok(Self::Always),
            _ => Err(invalid(
                "restart_policy",
                "Unsupported systemd Restart value",
            )),
        }
    }

    const fn auto_starts(self) -> bool {
        matches!(self, Self::Always | Self::UnlessStopped)
    }
}

/// Resource limits for a container.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct ResourceLimits {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpus: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
}

/// Rolling-update / rollout policy for availability analysis.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct UpdatePolicy {
    pub max_surge: u32,
    pub max_unavailable: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_action: Option<String>,
}

/// Service startup condition or a single systemd unit relation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyCondition {
    ServiceStarted,
    ServiceHealthy,
    ServiceCompletedSuccessfully,
    UnitAfter,
    UnitRequires,
    UnitWants,
}

impl DependencyCondition {
    fn from_record(value: &str) -> Result<Self> {
        match value {
            "unit_after" => Ok(Self::UnitAfter),
            "unit_requires" => Ok(Self::UnitRequires),
            "unit_wants" => Ok(Self::UnitWants),
            _ => Self::from_str_strict(value),
        }
    }

    fn is_gate(self) -> bool {
        matches!(
            self,
            Self::ServiceHealthy | Self::ServiceCompletedSuccessfully
        )
    }

    fn membership_only(self) -> bool {
        matches!(self, Self::UnitRequires | Self::UnitWants)
    }

    fn compose_condition(self) -> &'static str {
        match self {
            Self::UnitAfter | Self::UnitRequires | Self::UnitWants => Self::ServiceStarted.as_str(),
            _ => self.as_str(),
        }
    }

    fn from_str_strict(value: &str) -> Result<Self> {
        match value {
            "service_started" => Ok(Self::ServiceStarted),
            "service_healthy" => Ok(Self::ServiceHealthy),
            "service_completed_successfully" => Ok(Self::ServiceCompletedSuccessfully),
            _ => Err(invalid(
                "depends_on_condition",
                "Use service_started, service_healthy, or service_completed_successfully",
            )),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ServiceStarted => "service_started",
            Self::ServiceHealthy => "service_healthy",
            Self::ServiceCompletedSuccessfully => "service_completed_successfully",
            Self::UnitAfter => "unit_after",
            Self::UnitRequires => "unit_requires",
            Self::UnitWants => "unit_wants",
        }
    }
}

/// Directed service dependency (`consumer` depends on `provider`).
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct DependencySpec {
    pub service: String,
    pub condition: DependencyCondition,
}

/// One normalized container service within a deployment specification.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ServiceSpec {
    pub id: String,
    pub image: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entrypoint: Option<Vec<String>>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<UserSpec>,
    #[serde(default)]
    pub env: BTreeMap<String, EnvSource>,
    #[serde(default)]
    pub env_files: Vec<String>,
    #[serde(default)]
    pub ports: Vec<PortMapping>,
    #[serde(default)]
    pub mounts: Vec<MountSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub healthcheck: Option<Healthcheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub liveness: Option<Healthcheck>,
    pub restart: RestartPolicy,
    pub read_only_rootfs: bool,
    pub no_new_privileges: bool,
    #[serde(default)]
    pub cap_drop: Vec<String>,
    pub replicas: u32,
    pub limits: ResourceLimits,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update: Option<UpdatePolicy>,
    #[serde(default)]
    pub depends_on: Vec<DependencySpec>,
    #[serde(default)]
    pub secret_handles: Vec<String>,
}

/// Complete normalized multi-service deployment specification.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct WorkloadSpec {
    pub services: Vec<ServiceSpec>,
    pub named_volumes: BTreeSet<String>,
    pub networks: BTreeSet<String>,
    pub config_handles: BTreeMap<String, BTreeMap<String, String>>,
    pub secret_handles: BTreeSet<String>,
}

/// Outcome of an extended `critx.workload-spec/2` projection.
#[derive(Debug)]
pub struct SpecProjection {
    pub blocked: bool,
    pub candidate_name: &'static str,
    pub candidate: Option<Vec<u8>>,
    pub supplement: Option<Vec<u8>>,
    pub receipt: Value,
}

/// Per-service formal rollout availability evaluation matching `OrchestratorRollout.lean`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RolloutAvailability {
    pub service: String,
    pub desired: u32,
    pub surge: u32,
    pub floor: u32,
    pub feasible: bool,
    pub single_slot_gap: bool,
    pub deadlocked: bool,
    pub full_overlap_hosts: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub convergence_steps: Option<u32>,
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    Error::invalid(code, message).in_phase(DiagnosticPhase::Input)
}

fn defect(code: &'static str, message: &'static str) -> Error {
    Error::new(Disposition::ProviderError, code, message).in_phase(DiagnosticPhase::Comparison)
}

fn require(ok: bool, code: &'static str, message: &'static str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid(code, message))
    }
}

struct Screens {
    service_id: Regex,
    env_key: Regex,
    dns_label: Regex,
    repository: Regex,
    tag: Regex,
    sensitive_key: Regex,
    secret_jwt: Regex,
    secret_aws: Regex,
    secret_gh: Regex,
    secret_sk: Regex,
    secret_uri: Regex,
}

impl Screens {
    fn compile() -> std::result::Result<Self, regex::Error> {
        Ok(Self {
            service_id: Regex::new(r"\A[a-z][a-z0-9-]{0,62}\z")?,
            env_key: Regex::new(r"\A[A-Za-z_][A-Za-z0-9_]{0,127}\z")?,
            dns_label: Regex::new(r"\A[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\z")?,
            repository: Regex::new(r"\A[a-z0-9]+(?:[._-][a-z0-9]+)*\z")?,
            tag: Regex::new(r"\A[A-Za-z0-9_][A-Za-z0-9._-]{0,127}\z")?,
            sensitive_key: Regex::new(concat!(
                r"(?i-u:secret|password|passwd|passphrase|token|credential|private[_-]?key",
                r"|api[_-]?key|access[_-]?key|bearer|cookie|client[_-]?secret|auth[_-]?token",
                r"|(?:\A|[_=.-])(?:pass|pem|private)(?:[_=.-]|\z)|(?:[_=.-]pwd(?:[_=.-]|\z)|\Apwd[_=.-]))",
            ))?,
            secret_jwt: Regex::new(r"eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{5,}")?,
            secret_aws: Regex::new(r"AKIA[0-9A-Z]{16}")?,
            secret_gh: Regex::new(r"gh[pousr]_[A-Za-z0-9]{20,}")?,
            secret_sk: Regex::new(r"\bsk-[A-Za-z0-9]{20,}\b")?,
            secret_uri: Regex::new(r"[a-zA-Z][a-zA-Z0-9+.-]*://[^/\s:@]+:[^/\s@]+@")?,
        })
    }

    fn validate_service_id(&self, id: &str) -> Result<()> {
        require(
            self.service_id.is_match(id) && !id.ends_with('-'),
            "logical_id",
            "Use a lowercase DNS-label service ID (1–63 characters)",
        )?;
        self.screen_literal_value(id)
    }

    fn validate_image(&self, image: &str) -> Result<()> {
        require(
            (1..=320).contains(&image.len())
                && image.is_ascii()
                && !image
                    .bytes()
                    .any(|b| b.is_ascii_control() || b.is_ascii_whitespace()),
            "image_type_or_length",
            "Supply an ASCII image reference of 1–320 bytes without whitespace",
        )?;
        let (location_and_tag, _) = image
            .split_once("@sha256:")
            .filter(|&(_, digest)| {
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .ok_or_else(|| {
                invalid(
                    "sha256_pin_required",
                    "Supply a lowercase SHA-256 digest pin (@sha256:<64 hex>); unpinned image tags are refused",
                )
            })?;
        let (host_port, rest) = location_and_tag.split_once('/').ok_or_else(|| {
            invalid(
                "explicit_registry_required",
                "Supply an explicit registry host and repository path",
            )
        })?;
        // Strip optional :tag on the repository path (after the last '/').
        let repository_path = if let Some((prefix, last)) = rest.rsplit_once('/') {
            if let Some((repo_tail, tag)) = last.split_once(':') {
                require(
                    self.tag.is_match(tag),
                    "repository_syntax",
                    "Image tag syntax is invalid",
                )?;
                format!("{prefix}/{repo_tail}")
            } else {
                rest.to_owned()
            }
        } else if let Some((repo_tail, tag)) = rest.split_once(':') {
            require(
                self.tag.is_match(tag),
                "repository_syntax",
                "Image tag syntax is invalid",
            )?;
            repo_tail.to_owned()
        } else {
            rest.to_owned()
        };
        let (host, port) = match host_port.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (host_port, None),
        };
        if let Some(p) = port {
            let parsed = p.parse::<u16>().ok().filter(|&n| n > 0);
            require(
                parsed.is_some() && !p.starts_with('0'),
                "explicit_registry_required",
                "Registry port must be a valid decimal port (1–65535)",
            )?;
        }
        let valid_host = if host == "localhost" {
            true
        } else {
            let labels: Vec<&str> = host.split('.').collect();
            host.len() <= 253
                && (2..=8).contains(&labels.len())
                && labels.iter().all(|l| self.dns_label.is_match(l))
                && labels.last().is_some_and(|last| {
                    (2..=24).contains(&last.len()) && last.bytes().all(|b| b.is_ascii_lowercase())
                })
        };
        require(
            valid_host,
            "explicit_registry_required",
            "Supply an explicit dotted lowercase DNS registry (or localhost with optional :port)",
        )?;
        let parts: Vec<&str> = repository_path.split('/').collect();
        require(
            repository_path.len() <= 240
                && (1..=8).contains(&parts.len())
                && parts
                    .iter()
                    .all(|part| part.len() <= 63 && self.repository.is_match(part)),
            "repository_syntax",
            "Supply 1–8 lowercase OCI repository path components",
        )?;
        self.screen_payload(image)
    }

    fn screen_payload(&self, text: &str) -> Result<()> {
        if text.contains("-----BEGIN")
            || self.secret_jwt.is_match(text)
            || self.secret_aws.is_match(text)
            || self.secret_gh.is_match(text)
            || self.secret_sk.is_match(text)
            || self.secret_uri.is_match(text)
        {
            return Err(invalid(
                "inline_secret_forbidden",
                "Inline credential payload detected; remove secret values and use handle-only references",
            ));
        }
        Ok(())
    }

    fn screen_literal_env(&self, key: &str, value: &str) -> Result<()> {
        require(
            self.env_key.is_match(key),
            "invalid_env_name",
            "Use ASCII identifier syntax for environment variable names",
        )?;
        if self.sensitive_key.is_match(key) {
            return Err(invalid(
                "sensitive_name",
                "Sensitive environment variable name paired with a literal value; use a secret handle instead",
            ));
        }
        self.screen_literal_value(value)
    }

    fn screen_literal_value(&self, text: &str) -> Result<()> {
        require(
            !text.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n'),
            "invalid_literal",
            "Control characters and newlines are disallowed in workload literals",
        )?;
        self.screen_payload(text)?;
        if let Some((flag, val)) = text.split_once('=')
            && !val.is_empty()
            && self.sensitive_key.is_match(flag)
        {
            return Err(invalid(
                "sensitive_name",
                "Sensitive flag paired with a literal value; remove credentials from arguments",
            ));
        }
        if self.sensitive_key.is_match(text) {
            return Err(invalid(
                "sensitive_name",
                "Sensitive literal refused by the public-data screen",
            ));
        }
        Ok(())
    }

    fn screen_handle_name(&self, name: &str) -> Result<()> {
        require(
            (1..=128).contains(&name.len())
                && name.is_ascii()
                && !name.bytes().any(|b| b.is_ascii_control()),
            "invalid_handle",
            "Use a bounded ASCII handle name",
        )?;
        self.screen_payload(name)
    }
}

static SCREENS: LazyLock<std::result::Result<Screens, regex::Error>> =
    LazyLock::new(Screens::compile);

fn screens() -> Result<&'static Screens> {
    SCREENS.as_ref().map_err(|_err| {
        defect(
            "workload_grammar",
            "Cannot initialize the workload validation grammar",
        )
    })
}

fn check_size(input: &[u8]) -> Result<()> {
    if input.len() > MAX_SPEC_INPUT_BYTES {
        return Err(Error::limit("Supply at most 262,144 workload bytes")
            .with_code("input_size")
            .with_refusal(LimitRefusal {
                budget: "input_bytes",
                what: "workload source",
                observed: input.len() as u64,
                ceiling: MAX_SPEC_INPUT_BYTES as u64,
                unit: Quantity::Bytes,
                exact: true,
                for_record: false,
            })
            .in_phase(DiagnosticPhase::Input));
    }
    require(
        !input.is_empty(),
        "input_size",
        "Supply a nonempty workload source",
    )
}

/// Detect whether a `pod`, `nixos`, or `quadlet` source uses extended `critx.workload-spec/2`
/// fields beyond the 4-field canonical `critx.public-workload/1` profile.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: checks extended field presence across all five deployment profile shapes"
)]
pub fn is_extended_input(format: &str, input: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(input) else {
        return false;
    };
    match format {
        "compose" | "k8s" | "ansible" | "terraform" | "puppet" | "chef" | "salt" => true,
        "pod" => {
            let Ok(val) = serde_json::from_slice::<Value>(input) else {
                return false;
            };
            let Some(spec) = val.get("spec").and_then(Value::as_object) else {
                return false;
            };
            if spec.contains_key("volumes")
                || spec.contains_key("initContainers")
                || spec.contains_key("ephemeralContainers")
            {
                return true;
            }
            let Some(containers) = spec.get("containers").and_then(Value::as_array) else {
                return false;
            };
            if containers.len() > 1 {
                return true;
            }
            let Some(first) = containers.first().and_then(Value::as_object) else {
                return false;
            };
            let extended_keys = [
                "command",
                "workingDir",
                "ports",
                "volumeMounts",
                "readinessProbe",
                "livenessProbe",
                "resources",
                "securityContext",
                "envFrom",
            ];
            if extended_keys.iter().any(|k| first.contains_key(*k)) {
                return true;
            }
            if let Some(env) = first.get("env").and_then(Value::as_array)
                && env.iter().any(|row| {
                    row.get("valueFrom").is_some()
                        || row
                            .get("name")
                            .and_then(Value::as_str)
                            .is_some_and(|n| !n.starts_with("PUBLIC_"))
                })
            {
                return true;
            }
            false
        }
        "nixos" => {
            let Ok(val) = serde_json::from_slice::<Value>(input) else {
                return false;
            };
            let Some(obj) = val.as_object() else {
                return false;
            };
            if obj.contains_key("systemd") {
                return true;
            }
            let Some(containers) = obj.get("containers").and_then(Value::as_object) else {
                return false;
            };
            if containers.len() > 1 {
                return true;
            }
            let extended_keys = [
                "ports",
                "volumes",
                "extraOptions",
                "dependsOn",
                "workdir",
                "user",
                "environmentFiles",
            ];
            containers.values().any(|c| {
                c.as_object().is_some_and(|map| {
                    extended_keys.iter().any(|k| map.contains_key(*k))
                        || map.get("entrypoint").is_some_and(|v| !v.is_null())
                        || map
                            .get("environment")
                            .and_then(Value::as_object)
                            .is_some_and(|env| env.keys().any(|k| !k.starts_with("PUBLIC_")))
                })
            })
        }
        "quadlet" => {
            let extended_markers = [
                "# --- unit:",
                "[Unit]",
                "[Service]",
                "ContainerName=",
                "Entrypoint=",
                "WorkingDir=",
                "User=",
                "Group=",
                "EnvironmentFile=",
                "Secret=",
                "PublishPort=",
                "Volume=",
                "Tmpfs=",
                "ReadOnly=",
                "NoNewPrivileges=",
                "DropCapability=",
                "HealthCmd=",
                "HealthInterval=",
                "HealthTimeout=",
                "HealthRetries=",
                "HealthStartPeriod=",
                "Notify=",
                "PodmanArgs=",
            ];
            extended_markers
                .iter()
                .any(|marker| text.lines().any(|line| line.starts_with(marker)))
                || text.lines().any(|line| {
                    line.strip_prefix("Environment=")
                        .and_then(|rest| rest.split_once('='))
                        .is_some_and(|(k, _)| !k.starts_with("PUBLIC_"))
                })
        }
        _ => false,
    }
}

fn parse_yaml_single_json(input: &[u8]) -> Result<Value> {
    let doc =
        yaml::Document::parse_with_cancel(input, &SPEC_LIMITS, &NeverCancel).map_err(|e| {
            if e.disposition == Disposition::LimitExceeded {
                Error::limit("Workload YAML exceeds parsing bounds")
                    .with_code("invalid_encoding_or_structure")
                    .in_phase(DiagnosticPhase::Input)
            } else if e.code == "duplicate_key" {
                invalid("duplicate_key", "Use unique YAML mapping keys")
            } else {
                invalid("invalid_encoding_or_structure", "Supply well-formed YAML")
            }
        })?;
    let json_bytes = doc
        .to_json_checked(&SPEC_LIMITS, &NeverCancel)
        .map_err(|_err| {
            invalid(
                "invalid_encoding_or_structure",
                "YAML contains values unsupported in deployment profiles",
            )
        })?;
    serde_json::from_slice(&json_bytes).map_err(|_err| {
        invalid(
            "invalid_encoding_or_structure",
            "Cannot decode YAML structure",
        )
    })
}

fn parse_json_strict(input: &[u8]) -> Result<Value> {
    crate::json::Document::parse(input, &SPEC_LIMITS).map_err(|e| {
        if e.code == "duplicate_key" {
            invalid("duplicate_key", "Use unique JSON member names")
        } else if e.disposition == Disposition::LimitExceeded {
            Error::limit("Workload JSON exceeds parsing bounds")
                .with_code("invalid_encoding_or_structure")
                .in_phase(DiagnosticPhase::Input)
        } else {
            invalid("invalid_encoding_or_structure", "Supply well-formed JSON")
        }
    })?;
    serde_json::from_slice(input)
        .map_err(|_err| invalid("invalid_encoding_or_structure", "Cannot decode JSON"))
}

fn split_shell_words(input: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut chars = input.chars().peekable();
    let mut in_single = false;
    let mut in_double = false;
    let mut had_token = false;
    while let Some(ch) = chars.next() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                had_token = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                had_token = true;
            }
            '\\' if in_double => {
                let next = chars
                    .next()
                    .ok_or_else(|| invalid("invalid_command", "Unterminated escape in command"))?;
                current.push(next);
                had_token = true;
            }
            c if c.is_ascii_whitespace() && !in_single && !in_double => {
                if had_token {
                    words.push(std::mem::take(&mut current));
                    had_token = false;
                }
            }
            other => {
                current.push(other);
                had_token = true;
            }
        }
    }
    require(
        !in_single && !in_double,
        "invalid_command",
        "Unterminated quote in command string",
    )?;
    if had_token {
        words.push(current);
    }
    require(
        words.len() <= MAX_LIST_ITEMS,
        "arguments_shape",
        "Command exceeds maximum argument count",
    )?;
    Ok(words)
}

fn quote_shell_word(word: &str) -> String {
    if !word.is_empty()
        && word.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-' | b':' | b'=')
        })
    {
        word.to_owned()
    } else {
        let escaped = word.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }
}

fn join_shell_words(words: &[String]) -> String {
    let mut out = String::new();
    for (i, word) in words.iter().enumerate() {
        if i != 0 {
            out.push(' ');
        }
        out.push_str(&quote_shell_word(word));
    }
    out
}

fn parse_string_or_list(value: &Value, code: &'static str) -> Result<Vec<String>> {
    match value {
        Value::String(s) => split_shell_words(s),
        Value::Array(arr) => {
            require(
                arr.len() <= MAX_LIST_ITEMS,
                code,
                "List exceeds maximum entry count",
            )?;
            arr.iter()
                .map(|item| {
                    item.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| invalid(code, "Supply strings in command or argument list"))
                })
                .collect()
        }
        _ => Err(invalid(code, "Supply a string or list of strings")),
    }
}

fn parse_port_u16(value: &str) -> Result<u16> {
    value.parse::<u16>().ok().filter(|&p| p > 0).ok_or_else(|| {
        invalid(
            "invalid_port",
            "Port must be an integer between 1 and 65535",
        )
    })
}

fn parse_port_short(spec: &str) -> Result<PortMapping> {
    let (addr_part, protocol) = match spec.split_once('/') {
        Some((left, proto)) => {
            let p = proto.to_ascii_lowercase();
            require(
                matches!(p.as_str(), "tcp" | "udp"),
                "invalid_port",
                "Port protocol must be tcp or udp",
            )?;
            (left, p)
        }
        None => (spec, "tcp".to_owned()),
    };
    let parts: Vec<&str> = addr_part.split(':').collect();
    match parts.as_slice() {
        [target] => Ok(PortMapping {
            scope: PortScope::ContainerOnly,
            service_port: None,
            host_ip: None,
            published: None,
            target: parse_port_u16(target)?,
            protocol,
        }),
        [published, target] => Ok(PortMapping {
            scope: PortScope::Host,
            service_port: None,
            host_ip: None,
            published: Some(parse_port_u16(published)?),
            target: parse_port_u16(target)?,
            protocol,
        }),
        [host_ip, published, target] => {
            require(
                !host_ip.is_empty() && host_ip.len() <= 64,
                "invalid_port",
                "Host IP in port mapping is invalid",
            )?;
            Ok(PortMapping {
                scope: PortScope::Host,
                service_port: None,
                host_ip: Some((*host_ip).to_owned()),
                published: Some(parse_port_u16(published)?),
                target: parse_port_u16(target)?,
                protocol,
            })
        }
        _ => Err(invalid("invalid_port", "Invalid short port mapping syntax")),
    }
}

fn internal_port(text: &str) -> Result<PortMapping> {
    let port = parse_port_short(text)?;
    require(
        port.published.is_none(),
        "invalid_port",
        "An internal port cannot specify a host binding",
    )?;
    Ok(port)
}

fn read_exposed(value: Option<&Value>, ports: &mut Vec<PortMapping>) -> Result<()> {
    if let Some(value) = value {
        let list = value
            .as_array()
            .ok_or_else(|| invalid("invalid_port", "expose requires a list of internal ports"))?;
        require(
            list.len() + ports.len() <= MAX_LIST_ITEMS,
            "invalid_port",
            "Too many exposed ports",
        )?;
        for entry in list {
            let port = match entry {
                Value::Number(n) => internal_port(&n.to_string())?,
                Value::String(s) => internal_port(s)?,
                _ => {
                    return Err(invalid(
                        "invalid_port",
                        "Use a port number or port/protocol in expose",
                    ));
                }
            };
            ports.push(port);
        }
    }
    Ok(())
}

fn write_yaml_ports(out: &mut String, ports: &[PortMapping], pad: &str) {
    for (published, key) in [(true, "ports"), (false, "expose")] {
        let mut selected = ports
            .iter()
            .filter(|p| (p.scope == PortScope::Host) == published)
            .peekable();
        if selected.peek().is_some() {
            let _ = writeln!(out, "{pad}{key}:");
            for p in selected {
                let _ = writeln!(out, "{pad}  - {}", yaml_scalar(&format_port_short(p)));
            }
        }
    }
}

fn format_port_short(port: &PortMapping) -> String {
    let mut s = String::new();
    if port.scope == PortScope::Host
        && let Some(pub_port) = port.published
    {
        if let Some(ip) = &port.host_ip {
            s.push_str(ip);
            s.push(':');
        }
        let _ = write!(s, "{pub_port}:");
    }
    let _ = write!(s, "{}/{}", port.target, port.protocol);
    s
}

fn format_port_record(port: &PortMapping) -> String {
    let short = format_port_short(port);
    match port.service_port {
        Some(service) => format!("service={service},{short}"),
        None => short,
    }
}

fn parse_volume_short(spec: &str, named_volumes: &BTreeSet<String>) -> Result<MountSpec> {
    let parts: Vec<&str> = spec.split(':').collect();
    match parts.as_slice() {
        [source, target] | [source, target, _] => {
            let read_only = parts
                .get(2)
                .is_some_and(|opts| opts.split(',').any(|o| o == "ro"));
            require(
                !target.is_empty() && target.starts_with('/'),
                "invalid_mount",
                "Mount target must be an absolute container path",
            )?;
            let kind = if source.starts_with('/') || source.starts_with('.') {
                MountKind::Bind
            } else if named_volumes.contains(*source) || !source.contains('/') {
                MountKind::Volume
            } else {
                MountKind::Bind
            };
            Ok(MountSpec {
                kind,
                source: Some((*source).to_owned()),
                target: (*target).to_owned(),
                read_only,
            })
        }
        _ => Err(invalid(
            "invalid_mount",
            "Use source:target[:ro|rw] syntax for short volume mounts",
        )),
    }
}

fn parse_duration_seconds(text: &str) -> Option<u32> {
    let trimmed = text.trim();
    if let Some(s) = trimmed.strip_suffix('s') {
        s.parse::<u32>().ok()
    } else if let Some(m) = trimmed.strip_suffix('m') {
        m.parse::<u32>().ok().and_then(|v| v.checked_mul(60))
    } else {
        trimmed.parse::<u32>().ok()
    }
}

fn compose_image_offset(input: &[u8], service: &str) -> Option<usize> {
    let doc = yaml::Document::parse(input, &SPEC_LIMITS).ok()?;
    let mut node = doc.root();
    for field in ["services", service, "image"] {
        let yaml::Kind::Mapping(entries) = &node.kind else {
            return None;
        };
        let (_, index) = entries.iter().find(|(k, _)| {
            doc.node(*k)
                .is_some_and(|key| matches!(&key.kind,yaml::Kind::String(name) if name==field))
        })?;
        node = doc.node(*index)?;
    }
    Some(node.span.start)
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: Compose specification reader maps all top-level and service keys into WorkloadSpec"
)]
fn parse_compose(input: &[u8]) -> Result<WorkloadSpec> {
    let screen = screens()?;
    let root = parse_yaml_single_json(input)?;
    let obj = root
        .as_object()
        .ok_or_else(|| invalid("compose_root", "Compose file root must be a YAML mapping"))?;

    let mut named_volumes = BTreeSet::new();
    if let Some(vols) = obj.get("volumes").and_then(Value::as_object) {
        for name in vols.keys() {
            screen.screen_handle_name(name)?;
            named_volumes.insert(name.clone());
        }
    }
    let mut networks = BTreeSet::new();
    if let Some(nets) = obj.get("networks").and_then(Value::as_object) {
        for name in nets.keys() {
            screen.screen_handle_name(name)?;
            networks.insert(name.clone());
        }
    }
    let mut config_handles = BTreeMap::new();
    if let Some(cfgs) = obj.get("configs").and_then(Value::as_object) {
        for (name, def) in cfgs {
            screen.screen_handle_name(name)?;
            let mut entries = BTreeMap::new();
            if let Some(file) = def.get("file").and_then(Value::as_str) {
                screen.screen_literal_value(file)?;
                entries.insert("file".to_owned(), file.to_owned());
            }
            config_handles.insert(name.clone(), entries);
        }
    }
    let mut secret_handles = BTreeSet::new();
    if let Some(secs) = obj.get("secrets").and_then(Value::as_object) {
        for (name, def) in secs {
            screen.screen_handle_name(name)?;
            if let Some(map) = def.as_object()
                && (map.contains_key("content") || map.contains_key("value"))
            {
                return Err(invalid(
                    "inline_secret_forbidden",
                    "Compose secrets must be handle-only declarations without inline values",
                ));
            }
            secret_handles.insert(name.clone());
        }
    }

    let services_obj = obj
        .get("services")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            invalid(
                "compose_services",
                "Compose file must declare a services mapping",
            )
        })?;
    require(
        !services_obj.is_empty() && services_obj.len() <= MAX_SERVICES,
        "services_count",
        "Supply between 1 and 64 services",
    )?;

    let mut services_map: BTreeMap<String, ServiceSpec> = BTreeMap::new();
    for (svc_id, svc_val) in services_obj {
        screen.validate_service_id(svc_id)?;
        let svc = svc_val
            .as_object()
            .ok_or_else(|| invalid("compose_service", "Each Compose service must be a mapping"))?;
        let image = svc
            .get("image")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("image_type_or_length", "Each service must declare an image"))?;
        screen.validate_image(image).map_err(|error| {
            // Recover the original scalar interval only on refusal. Repeated
            // image values and references to other services are unambiguous.
            if let Some(offset) = compose_image_offset(input, svc_id) {
                error.at(offset)
            } else {
                error
            }
        })?;

        let entrypoint = match svc.get("entrypoint") {
            Some(v) if !v.is_null() => {
                let list = parse_string_or_list(v, "invalid_entrypoint")?;
                for item in &list {
                    screen.screen_literal_value(item)?;
                }
                Some(list)
            }
            _ => None,
        };
        let args = match svc.get("command") {
            Some(v) if !v.is_null() => {
                let list = parse_string_or_list(v, "arguments_shape")?;
                for item in &list {
                    screen.screen_literal_value(item)?;
                }
                list
            }
            _ => Vec::new(),
        };
        let working_dir = match svc.get("working_dir") {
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
        let user = match svc.get("user") {
            Some(Value::String(s)) => {
                screen.screen_literal_value(s)?;
                let (u, g) = match s.split_once(':') {
                    Some((u, g)) => (Some(u.to_owned()), Some(g.to_owned())),
                    None => (Some(s.clone()), None),
                };
                let non_root = u.as_deref().is_some_and(|v| v != "0" && v != "root");
                Some(UserSpec {
                    user: u,
                    group: g,
                    run_as_non_root: non_root,
                })
            }
            Some(Value::Number(n)) => {
                let uid = n.to_string();
                let non_root = uid != "0";
                Some(UserSpec {
                    user: Some(uid),
                    group: None,
                    run_as_non_root: non_root,
                })
            }
            Some(_) => return Err(invalid("invalid_user", "user must be a string or uid")),
            None => None,
        };

        let mut env = BTreeMap::new();
        if let Some(env_val) = svc.get("environment") {
            match env_val {
                Value::Object(map) => {
                    require(
                        map.len() <= MAX_LIST_ITEMS,
                        "environment_count",
                        "Environment exceeds maximum entry count",
                    )?;
                    for (k, v) in map {
                        let value_str = match v {
                            Value::String(s) => s.clone(),
                            Value::Number(n) => n.to_string(),
                            Value::Bool(b) => b.to_string(),
                            _ => {
                                return Err(invalid(
                                    "invalid_env_value",
                                    "Environment values must be scalar literals",
                                ));
                            }
                        };
                        screen.screen_literal_env(k, &value_str)?;
                        env.insert(k.clone(), EnvSource::Literal { value: value_str });
                    }
                }
                Value::Array(items) => {
                    require(
                        items.len() <= MAX_LIST_ITEMS,
                        "environment_count",
                        "Environment exceeds maximum entry count",
                    )?;
                    for item in items {
                        let entry = item.as_str().ok_or_else(|| {
                            invalid(
                                "invalid_env_value",
                                "Environment list entries must be strings",
                            )
                        })?;
                        let (k, v) = entry.split_once('=').ok_or_else(|| {
                            invalid(
                                "environment_pair",
                                "Supply KEY=VALUE entries in environment list",
                            )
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
                        "Compose environment must be a mapping or KEY=VALUE list",
                    ));
                }
            }
        }

        let mut env_files = Vec::new();
        if let Some(ef) = svc.get("env_file") {
            match ef {
                Value::String(s) => {
                    screen.screen_handle_name(s)?;
                    env_files.push(s.clone());
                }
                Value::Array(arr) => {
                    for item in arr {
                        let path = item
                            .as_str()
                            .or_else(|| item.get("path").and_then(Value::as_str))
                            .ok_or_else(|| {
                                invalid("invalid_env_file", "env_file entries must name paths")
                            })?;
                        screen.screen_handle_name(path)?;
                        env_files.push(path.to_owned());
                    }
                }
                _ => return Err(invalid("invalid_env_file", "Invalid env_file shape")),
            }
        }

        let mut ports = Vec::new();
        if let Some(port_arr) = svc.get("ports").and_then(Value::as_array) {
            require(
                port_arr.len() <= MAX_LIST_ITEMS,
                "invalid_port",
                "Too many port declarations",
            )?;
            for item in port_arr {
                let pm = match item {
                    Value::String(s) => parse_port_short(s)?,
                    Value::Number(n) => {
                        let p = u16::try_from(n.as_u64().unwrap_or(0))
                            .ok()
                            .filter(|&v| v > 0)
                            .ok_or_else(|| invalid("invalid_port", "Invalid numeric port"))?;
                        PortMapping {
                            scope: PortScope::ContainerOnly,
                            service_port: None,
                            host_ip: None,
                            published: None,
                            target: p,
                            protocol: "tcp".to_owned(),
                        }
                    }
                    Value::Object(map) => {
                        let target = map
                            .get("target")
                            .and_then(Value::as_u64)
                            .and_then(|n| u16::try_from(n).ok())
                            .filter(|&v| v > 0)
                            .ok_or_else(|| {
                                invalid("invalid_port", "Long port mapping requires target")
                            })?;
                        let published = match map.get("published") {
                            Some(Value::Number(n)) => Some(
                                u16::try_from(n.as_u64().unwrap_or(0))
                                    .ok()
                                    .filter(|&v| v > 0)
                                    .ok_or_else(|| {
                                        invalid("invalid_port", "Invalid published port")
                                    })?,
                            ),
                            Some(Value::String(s)) => Some(parse_port_u16(s)?),
                            None | Some(Value::Null) => None,
                            _ => return Err(invalid("invalid_port", "Invalid published port")),
                        };
                        let host_ip = map
                            .get("host_ip")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        let protocol = map
                            .get("protocol")
                            .and_then(Value::as_str)
                            .unwrap_or("tcp")
                            .to_ascii_lowercase();
                        require(
                            matches!(protocol.as_str(), "tcp" | "udp"),
                            "invalid_port",
                            "Port protocol must be tcp or udp",
                        )?;
                        PortMapping {
                            scope: PortScope::for_ports(published, None),
                            service_port: None,
                            host_ip,
                            published,
                            target,
                            protocol,
                        }
                    }
                    _ => return Err(invalid("invalid_port", "Invalid port entry")),
                };
                require(
                    pm.published.is_some(),
                    "workload_dynamic_port",
                    "Supply an explicit host port or use expose for an internal listener. Dynamic host publication cannot be preserved.",
                )?;
                ports.push(pm);
            }
        }
        read_exposed(svc.get("expose"), &mut ports)?;

        let mut mounts = Vec::new();
        if let Some(vol_arr) = svc.get("volumes").and_then(Value::as_array) {
            require(
                vol_arr.len() <= MAX_LIST_ITEMS,
                "invalid_mount",
                "Too many volume mounts",
            )?;
            for item in vol_arr {
                let mount = match item {
                    Value::String(s) => {
                        screen.screen_literal_value(s)?;
                        parse_volume_short(s, &named_volumes)?
                    }
                    Value::Object(map) => {
                        let kind = match map.get("type").and_then(Value::as_str).unwrap_or("volume")
                        {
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
                        let source = map.get("source").and_then(Value::as_str).map(str::to_owned);
                        if let Some(src) = &source {
                            screen.screen_literal_value(src)?;
                        }
                        let target =
                            map.get("target").and_then(Value::as_str).ok_or_else(|| {
                                invalid("invalid_mount", "Long volume mount requires target")
                            })?;
                        require(
                            target.starts_with('/'),
                            "invalid_mount",
                            "Mount target must be an absolute path",
                        )?;
                        screen.screen_literal_value(target)?;
                        let read_only = map
                            .get("read_only")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        MountSpec {
                            kind,
                            source,
                            target: target.to_owned(),
                            read_only,
                        }
                    }
                    _ => return Err(invalid("invalid_mount", "Invalid volume mount entry")),
                };
                mounts.push(mount);
            }
        }
        if let Some(tmpfs) = svc.get("tmpfs") {
            let paths = parse_string_or_list(tmpfs, "invalid_mount")?;
            for path in paths {
                require(
                    path.starts_with('/'),
                    "invalid_mount",
                    "tmpfs target must be an absolute path",
                )?;
                screen.screen_literal_value(&path)?;
                mounts.push(MountSpec {
                    kind: MountKind::Tmpfs,
                    source: None,
                    target: path,
                    read_only: false,
                });
            }
        }

        let healthcheck = if let Some(hc) = svc.get("healthcheck").and_then(Value::as_object) {
            if hc.get("disable").and_then(Value::as_bool) == Some(true) {
                None
            } else {
                let test_val = hc.get("test").ok_or_else(|| {
                    invalid("invalid_healthcheck", "healthcheck requires a test command")
                })?;
                let raw_cmd = parse_string_or_list(test_val, "invalid_healthcheck")?;
                let cmd = match raw_cmd.as_slice() {
                    [tag, rest @ ..] if tag == "CMD" => rest.to_vec(),
                    [tag, shell_cmd] if tag == "CMD-SHELL" => {
                        vec!["sh".to_owned(), "-c".to_owned(), shell_cmd.clone()]
                    }
                    [tag] if tag == "NONE" => Vec::new(),
                    _ => raw_cmd,
                };
                for token in &cmd {
                    screen.screen_literal_value(token)?;
                }
                if cmd.is_empty() {
                    None
                } else {
                    Some(Healthcheck {
                        action: ProbeAction::Exec { command: cmd },
                        interval: hc
                            .get("interval")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                        timeout: hc.get("timeout").and_then(Value::as_str).map(str::to_owned),
                        retries: hc
                            .get("retries")
                            .and_then(Value::as_u64)
                            .and_then(|v| u32::try_from(v).ok()),
                        start_period: hc
                            .get("start_period")
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                    })
                }
            }
        } else {
            None
        };

        let restart = match svc.get("restart") {
            Some(Value::String(s)) => RestartPolicy::from_compose(s)?,
            None | Some(Value::Null) => RestartPolicy::No,
            _ => return Err(invalid("restart_policy", "restart must be a string")),
        };

        let read_only_rootfs = svc
            .get("read_only")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let mut cap_drop = Vec::new();
        if let Some(caps) = svc.get("cap_drop").and_then(Value::as_array) {
            for c in caps {
                let cap = c.as_str().ok_or_else(|| {
                    invalid("invalid_capability", "cap_drop entries must be strings")
                })?;
                screen.screen_literal_value(cap)?;
                cap_drop.push(cap.to_owned());
            }
        }

        let mut no_new_privileges = false;
        if let Some(sec_opts) = svc.get("security_opt").and_then(Value::as_array) {
            for opt in sec_opts {
                if let Some(s) = opt.as_str()
                    && (s == "no-new-privileges:true" || s == "no-new-privileges")
                {
                    no_new_privileges = true;
                }
            }
        }

        let mut replicas = 1u32;
        let mut limits = ResourceLimits::default();
        let mut update = None;
        if let Some(deploy) = svc.get("deploy").and_then(Value::as_object) {
            if let Some(r) = deploy.get("replicas").and_then(Value::as_u64) {
                replicas = u32::try_from(r)
                    .ok()
                    .filter(|&v| (1..=100).contains(&v))
                    .ok_or_else(|| {
                        invalid(
                            "invalid_replicas",
                            "deploy.replicas must be between 1 and 100",
                        )
                    })?;
            }
            if let Some(lim) = deploy
                .get("resources")
                .and_then(|r| r.get("limits"))
                .and_then(Value::as_object)
            {
                if let Some(cpus) = lim.get("cpus") {
                    let s = match cpus {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        _ => {
                            return Err(invalid("invalid_resources", "cpus limit must be scalar"));
                        }
                    };
                    limits.cpus = Some(s);
                }
                if let Some(mem) = lim.get("memory").and_then(Value::as_str) {
                    limits.memory = Some(mem.to_owned());
                }
            }
            if let Some(uc) = deploy.get("update_config").and_then(Value::as_object) {
                let order = uc.get("order").and_then(Value::as_str).map(str::to_owned);
                let parallelism = uc
                    .get("parallelism")
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(1);
                let explicit_surge = uc
                    .get("max_surge")
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok());
                let (max_surge, max_unavailable) = if order.as_deref() == Some("start-first") {
                    (explicit_surge.unwrap_or(parallelism), 0)
                } else {
                    (explicit_surge.unwrap_or(0), parallelism.min(replicas))
                };
                update = Some(UpdatePolicy {
                    max_surge,
                    max_unavailable,
                    order,
                    failure_action: uc
                        .get("failure_action")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                });
            }
        }

        let mut depends_on = Vec::new();
        if let Some(deps) = svc.get("depends_on") {
            match deps {
                Value::Array(arr) => {
                    for item in arr {
                        let target = item.as_str().ok_or_else(|| {
                            invalid(
                                "invalid_depends_on",
                                "depends_on entries must be service names",
                            )
                        })?;
                        screen.validate_service_id(target)?;
                        depends_on.push(DependencySpec {
                            service: target.to_owned(),
                            condition: DependencyCondition::ServiceStarted,
                        });
                    }
                }
                Value::Object(map) => {
                    for (target, cfg) in map {
                        screen.validate_service_id(target)?;
                        let cond = cfg.get("condition").and_then(Value::as_str).map_or(
                            Ok(DependencyCondition::ServiceStarted),
                            DependencyCondition::from_str_strict,
                        )?;
                        depends_on.push(DependencySpec {
                            service: target.clone(),
                            condition: cond,
                        });
                    }
                }
                _ => {
                    return Err(invalid(
                        "invalid_depends_on",
                        "depends_on must be a list or mapping",
                    ));
                }
            }
            depends_on.sort();
        }

        let mut svc_secrets = Vec::new();
        if let Some(sec_arr) = svc.get("secrets").and_then(Value::as_array) {
            for item in sec_arr {
                let handle = item
                    .as_str()
                    .or_else(|| item.get("source").and_then(Value::as_str))
                    .ok_or_else(|| {
                        invalid("invalid_secret_handle", "Service secrets must name handles")
                    })?;
                screen.screen_handle_name(handle)?;
                svc_secrets.push(handle.to_owned());
                secret_handles.insert(handle.to_owned());
            }
        }

        services_map.insert(
            svc_id.clone(),
            ServiceSpec {
                id: svc_id.clone(),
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
                replicas,
                limits,
                update,
                depends_on,
                secret_handles: svc_secrets,
            },
        );
    }

    Ok(WorkloadSpec {
        services: services_map.into_values().collect(),
        named_volumes,
        networks,
        config_handles,
        secret_handles,
    })
}

fn parse_k8s_probe(probe: &Value, screen: &Screens) -> Result<Healthcheck> {
    let map = probe
        .as_object()
        .ok_or_else(|| invalid("invalid_healthcheck", "Kubernetes probe must be an object"))?;
    let action = if let Some(exec) = map.get("exec").and_then(Value::as_object) {
        let cmd_arr = exec
            .get("command")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("invalid_healthcheck", "exec probe requires command array"))?;
        let mut command = Vec::with_capacity(cmd_arr.len());
        for item in cmd_arr {
            let s = item.as_str().ok_or_else(|| {
                invalid(
                    "invalid_healthcheck",
                    "exec probe command entries must be strings",
                )
            })?;
            screen.screen_literal_value(s)?;
            command.push(s.to_owned());
        }
        ProbeAction::Exec { command }
    } else if let Some(http) = map.get("httpGet").and_then(Value::as_object) {
        let path = http
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("/")
            .to_owned();
        screen.screen_literal_value(&path)?;
        let port = http
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|v| u16::try_from(v).ok())
            .filter(|&p| p > 0)
            .ok_or_else(|| invalid("invalid_healthcheck", "httpGet probe requires numeric port"))?;
        let scheme = http
            .get("scheme")
            .and_then(Value::as_str)
            .unwrap_or("HTTP")
            .to_owned();
        ProbeAction::HttpGet { path, port, scheme }
    } else if let Some(tcp) = map.get("tcpSocket").and_then(Value::as_object) {
        let port = tcp
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|v| u16::try_from(v).ok())
            .filter(|&p| p > 0)
            .ok_or_else(|| {
                invalid(
                    "invalid_healthcheck",
                    "tcpSocket probe requires numeric port",
                )
            })?;
        ProbeAction::TcpSocket { port }
    } else {
        return Err(invalid(
            "invalid_healthcheck",
            "Kubernetes probe must specify exec, httpGet, or tcpSocket",
        ));
    };
    let interval = map
        .get("periodSeconds")
        .and_then(Value::as_u64)
        .map(|s| format!("{s}s"));
    let timeout = map
        .get("timeoutSeconds")
        .and_then(Value::as_u64)
        .map(|s| format!("{s}s"));
    let retries = map
        .get("failureThreshold")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let start_period = map
        .get("initialDelaySeconds")
        .and_then(Value::as_u64)
        .map(|s| format!("{s}s"));
    Ok(Healthcheck {
        action,
        interval,
        timeout,
        retries,
        start_period,
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: Pod template reader receives Deployment metadata, rollout policy, and shared handle registries"
)]
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: Kubernetes Pod spec reader extracts all container, security, probe, and volume fields in one pass"
)]
fn parse_k8s_pod_spec(
    name: &str,
    annotations: Option<&Map<String, Value>>,
    pod_spec: &Map<String, Value>,
    replicas: u32,
    update: Option<UpdatePolicy>,
    screen: &Screens,
    named_volumes: &mut BTreeSet<String>,
    secret_handles: &mut BTreeSet<String>,
) -> Result<ServiceSpec> {
    screen.validate_service_id(name)?;
    let containers = pod_spec
        .get("containers")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("k8s_containers", "Pod spec must declare containers"))?;
    let [Value::Object(container)] = containers.as_slice() else {
        return Err(invalid(
            "k8s_containers",
            "Supply exactly one container per Pod or Deployment template",
        ));
    };
    for key in ["initContainers", "ephemeralContainers"] {
        require(
            pod_spec
                .get(key)
                .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty)),
            "k8s_containers",
            "Pod init and ephemeral containers cannot be represented in a service",
        )?;
    }
    let image = container
        .get("image")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("image_type_or_length", "Container must declare image"))?;
    screen.validate_image(image)?;

    let parse_words = |key: &str, code: &'static str| -> Result<Option<Vec<String>>> {
        container
            .get(key)
            .filter(|v| !v.is_null())
            .map(|v| {
                require(v.is_array(), code, "Supply a Kubernetes string array")?;
                let list = parse_string_or_list(v, code)?;
                for item in &list {
                    screen.screen_literal_value(item)?;
                }
                Ok(list)
            })
            .transpose()
    };
    let entrypoint = parse_words("command", "invalid_entrypoint")?;
    let args = parse_words("args", "arguments_shape")?.unwrap_or_default();
    let working_dir = match container.get("workingDir") {
        Some(Value::String(s)) => {
            require(
                s.starts_with('/'),
                "invalid_working_dir",
                "workingDir must be an absolute path",
            )?;
            screen.screen_literal_value(s)?;
            Some(s.clone())
        }
        Some(_) => {
            return Err(invalid(
                "invalid_working_dir",
                "workingDir must be a string",
            ));
        }
        None => None,
    };

    let mut env = BTreeMap::new();
    let mut svc_secrets = Vec::new();
    if let Some(env_arr) = container.get("env").and_then(Value::as_array) {
        require(
            env_arr.len() <= MAX_LIST_ITEMS,
            "environment_count",
            "Environment exceeds maximum entry count",
        )?;
        for entry in env_arr {
            let k = entry
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("invalid_env_name", "Kubernetes env entry requires name"))?;
            require(
                !env.contains_key(k),
                "duplicate_environment",
                "Use each environment variable name once",
            )?;
            if let Some(val) = entry.get("value").and_then(Value::as_str) {
                screen.screen_literal_env(k, val)?;
                env.insert(
                    k.to_owned(),
                    EnvSource::Literal {
                        value: val.to_owned(),
                    },
                );
            } else if let Some(vf) = entry.get("valueFrom").and_then(Value::as_object) {
                if let Some(cm) = vf.get("configMapKeyRef").and_then(Value::as_object) {
                    let ref_name = cm.get("name").and_then(Value::as_str).ok_or_else(|| {
                        invalid("invalid_env_value", "configMapKeyRef requires name")
                    })?;
                    let ref_key = cm.get("key").and_then(Value::as_str).ok_or_else(|| {
                        invalid("invalid_env_value", "configMapKeyRef requires key")
                    })?;
                    screen.screen_handle_name(ref_name)?;
                    screen.screen_handle_name(ref_key)?;
                    env.insert(
                        k.to_owned(),
                        EnvSource::ConfigHandle {
                            name: ref_name.to_owned(),
                            key: ref_key.to_owned(),
                        },
                    );
                } else if let Some(sec) = vf.get("secretKeyRef").and_then(Value::as_object) {
                    let ref_name = sec.get("name").and_then(Value::as_str).ok_or_else(|| {
                        invalid("invalid_env_value", "secretKeyRef requires name")
                    })?;
                    let ref_key = sec
                        .get("key")
                        .and_then(Value::as_str)
                        .ok_or_else(|| invalid("invalid_env_value", "secretKeyRef requires key"))?;
                    screen.screen_handle_name(ref_name)?;
                    screen.screen_handle_name(ref_key)?;
                    secret_handles.insert(ref_name.to_owned());
                    if !svc_secrets.iter().any(|s| s == ref_name) {
                        svc_secrets.push(ref_name.to_owned());
                    }
                    env.insert(
                        k.to_owned(),
                        EnvSource::SecretHandle {
                            name: ref_name.to_owned(),
                            key: ref_key.to_owned(),
                        },
                    );
                } else {
                    return Err(invalid(
                        "invalid_env_value",
                        "Unsupported valueFrom source; use configMapKeyRef or secretKeyRef",
                    ));
                }
            }
        }
    }

    let mut env_files = Vec::new();
    if let Some(ef_arr) = container.get("envFrom").and_then(Value::as_array) {
        for item in ef_arr {
            if let Some(cm) = item
                .get("configMapRef")
                .and_then(|v| v.get("name"))
                .and_then(Value::as_str)
            {
                screen.screen_handle_name(cm)?;
                env_files.push(format!("configmap:{cm}"));
            } else if let Some(sec) = item
                .get("secretRef")
                .and_then(|v| v.get("name"))
                .and_then(Value::as_str)
            {
                screen.screen_handle_name(sec)?;
                secret_handles.insert(sec.to_owned());
                if !svc_secrets.iter().any(|s| s == sec) {
                    svc_secrets.push(sec.to_owned());
                }
                env_files.push(format!("secret:{sec}"));
            }
        }
    }

    let mut ports = Vec::new();
    if let Some(port_arr) = container.get("ports").and_then(Value::as_array) {
        require(
            port_arr.len() <= MAX_LIST_ITEMS,
            "invalid_port",
            "Too many container ports",
        )?;
        for p in port_arr {
            let target = p
                .get("containerPort")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok())
                .filter(|&v| v > 0)
                .ok_or_else(|| invalid("invalid_port", "containerPort must be 1–65535"))?;
            let published = p.get("hostPort").map(k8s_port).transpose()?;
            let protocol = p
                .get("protocol")
                .and_then(Value::as_str)
                .unwrap_or("TCP")
                .to_ascii_lowercase();
            ports.push(PortMapping {
                scope: PortScope::for_ports(published, None),
                service_port: None,
                host_ip: p.get("hostIP").and_then(Value::as_str).map(str::to_owned),
                published,
                target,
                protocol,
            });
        }
    }

    // Build Pod volume map (name -> (MountKind, Option<source>)).
    let mut vol_defs: BTreeMap<String, (MountKind, Option<String>)> = BTreeMap::new();
    if let Some(vols) = pod_spec.get("volumes").and_then(Value::as_array) {
        for v in vols {
            let Some(vname) = v.get("name").and_then(Value::as_str) else {
                continue;
            };
            screen.screen_handle_name(vname)?;
            if v.get("emptyDir").is_some() {
                vol_defs.insert(vname.to_owned(), (MountKind::Tmpfs, None));
            } else if let Some(cm) = v
                .get("configMap")
                .and_then(|c| c.get("name"))
                .and_then(Value::as_str)
            {
                screen.screen_handle_name(cm)?;
                vol_defs.insert(
                    vname.to_owned(),
                    (MountKind::ConfigMap, Some(cm.to_owned())),
                );
            } else if let Some(sec) = v
                .get("secret")
                .and_then(|s| s.get("secretName"))
                .and_then(Value::as_str)
            {
                screen.screen_handle_name(sec)?;
                secret_handles.insert(sec.to_owned());
                if !svc_secrets.iter().any(|s| s == sec) {
                    svc_secrets.push(sec.to_owned());
                }
                vol_defs.insert(vname.to_owned(), (MountKind::Secret, Some(sec.to_owned())));
            } else if let Some(pvc) = v
                .get("persistentVolumeClaim")
                .and_then(|p| p.get("claimName"))
                .and_then(Value::as_str)
            {
                screen.screen_handle_name(pvc)?;
                named_volumes.insert(pvc.to_owned());
                vol_defs.insert(vname.to_owned(), (MountKind::Volume, Some(pvc.to_owned())));
            } else if let Some(hp) = v
                .get("hostPath")
                .and_then(|h| h.get("path"))
                .and_then(Value::as_str)
            {
                screen.screen_literal_value(hp)?;
                vol_defs.insert(vname.to_owned(), (MountKind::Bind, Some(hp.to_owned())));
            }
        }
    }

    let mut mounts = Vec::new();
    if let Some(vms) = container.get("volumeMounts").and_then(Value::as_array) {
        for vm in vms {
            let vname = vm
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("invalid_mount", "volumeMount requires name"))?;
            let target = vm
                .get("mountPath")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("invalid_mount", "volumeMount requires mountPath"))?;
            require(
                target.starts_with('/'),
                "invalid_mount",
                "mountPath must be an absolute path",
            )?;
            screen.screen_literal_value(target)?;
            let read_only = vm.get("readOnly").and_then(Value::as_bool).unwrap_or(false);
            let (kind, source) = vol_defs
                .get(vname)
                .cloned()
                .unwrap_or_else(|| (MountKind::Volume, Some(vname.to_owned())));
            mounts.push(MountSpec {
                kind,
                source,
                target: target.to_owned(),
                read_only,
            });
        }
    }

    let healthcheck = container
        .get("readinessProbe")
        .map(|p| parse_k8s_probe(p, screen))
        .transpose()?;
    let liveness = container
        .get("livenessProbe")
        .map(|p| parse_k8s_probe(p, screen))
        .transpose()?;

    let mut limits = ResourceLimits::default();
    if let Some(lim) = container
        .get("resources")
        .and_then(|r| r.get("limits"))
        .and_then(Value::as_object)
    {
        if let Some(cpu) = lim.get("cpu") {
            let s = match cpu {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => return Err(invalid("invalid_resources", "cpu limit must be scalar")),
            };
            limits.cpus = Some(s);
        }
        if let Some(mem) = lim.get("memory").and_then(Value::as_str) {
            limits.memory = Some(mem.to_owned());
        }
    }

    let mut user = None;
    let mut read_only_rootfs = false;
    let mut no_new_privileges = false;
    let mut cap_drop = Vec::new();
    let pod_sc = pod_spec.get("securityContext").and_then(Value::as_object);
    let ctr_sc = container.get("securityContext").and_then(Value::as_object);
    for sc in [pod_sc, ctr_sc].into_iter().flatten() {
        let uid = sc
            .get("runAsUser")
            .and_then(Value::as_u64)
            .map(|u| u.to_string());
        let gid = sc
            .get("runAsGroup")
            .and_then(Value::as_u64)
            .map(|g| g.to_string());
        let non_root = sc.get("runAsNonRoot").and_then(Value::as_bool);
        if uid.is_some() || gid.is_some() || non_root.is_some() {
            let entry = user.get_or_insert_with(UserSpec::default);
            if let Some(u) = uid {
                entry.user = Some(u);
            }
            if let Some(g) = gid {
                entry.group = Some(g);
            }
            if let Some(nr) = non_root {
                entry.run_as_non_root = nr;
            }
        }
        if let Some(ro) = sc.get("readOnlyRootFilesystem").and_then(Value::as_bool) {
            read_only_rootfs = ro;
        }
        if let Some(ape) = sc.get("allowPrivilegeEscalation").and_then(Value::as_bool)
            && !ape
        {
            no_new_privileges = true;
        }
        if let Some(drops) = sc
            .get("capabilities")
            .and_then(|c| c.get("drop"))
            .and_then(Value::as_array)
        {
            for d in drops {
                if let Some(s) = d.as_str() {
                    screen.screen_literal_value(s)?;
                    if !cap_drop.iter().any(|x| x == s) {
                        cap_drop.push(s.to_owned());
                    }
                }
            }
        }
    }

    let restart = match pod_spec.get("restartPolicy").and_then(Value::as_str) {
        Some(s) => RestartPolicy::from_k8s(s)?,
        None => RestartPolicy::Always,
    };

    let mut depends_on = Vec::new();
    if let Some(ann) = annotations
        && let Some(dep_str) = ann.get("io.critx.depends-on").and_then(Value::as_str)
    {
        for raw in dep_str.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (svc, cond) = match raw.split_once(':') {
                Some((s, c)) => (s.trim(), DependencyCondition::from_record(c.trim())?),
                None => (raw, DependencyCondition::ServiceHealthy),
            };
            screen.validate_service_id(svc)?;
            depends_on.push(DependencySpec {
                service: svc.to_owned(),
                condition: cond,
            });
        }
    }
    if let Some(inits) = pod_spec.get("initContainers").and_then(Value::as_array) {
        for init in inits {
            if let Some(iname) = init.get("name").and_then(Value::as_str)
                && let Some(target) = iname.strip_prefix("wait-for-")
                && screen.validate_service_id(target).is_ok()
                && !depends_on.iter().any(|d| d.service == target)
            {
                depends_on.push(DependencySpec {
                    service: target.to_owned(),
                    condition: DependencyCondition::ServiceHealthy,
                });
            }
        }
    }
    depends_on.sort();

    Ok(ServiceSpec {
        id: name.to_owned(),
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
    })
}

fn k8s_port(value: &Value) -> Result<u16> {
    value
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| {
            invalid(
                "invalid_port",
                "Expected a numeric Kubernetes port in 1..=65535",
            )
        })
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: multi-document Kubernetes stream reader dispatches Secret, ConfigMap, Deployment, Pod, and Service"
)]
fn parse_k8s(input: &[u8], standalone_pod: bool) -> Result<WorkloadSpec> {
    let screen = screens()?;
    let trimmed = std::str::from_utf8(input)
        .map_err(|_err| {
            invalid(
                "invalid_encoding_or_structure",
                "Kubernetes manifest must be UTF-8",
            )
        })?
        .trim_start();
    let docs: Vec<Value> = if standalone_pod || trimmed.starts_with('{') || trimmed.starts_with('[')
    {
        let mut val = parse_json_strict(input)?;
        if standalone_pod {
            let obj = val
                .as_object()
                .ok_or_else(|| invalid("expected_object", "Pod source must be a JSON object"))?;
            require(
                obj.get("apiVersion").and_then(Value::as_str) == Some("v1")
                    && obj.get("kind").and_then(Value::as_str) == Some("Pod"),
                "pod_identity",
                "Select a v1 Pod",
            )?;
            vec![val]
        } else if val.get("kind").and_then(Value::as_str) == Some("List") {
            let Some(Value::Array(items)) = val.get_mut("items").map(Value::take) else {
                return Err(invalid("k8s_list", "Kubernetes List requires items array"));
            };
            items
        } else if let Value::Array(arr) = val {
            arr
        } else {
            vec![val]
        }
    } else {
        let stream = yaml::parse_documents(input, &SPEC_LIMITS, &NeverCancel).map_err(|e| {
            if e.code == "duplicate_key" {
                invalid("duplicate_key", "Use unique YAML mapping keys")
            } else if e.disposition == Disposition::LimitExceeded {
                Error::limit("Kubernetes YAML stream exceeds parsing bounds")
                    .with_code("invalid_encoding_or_structure")
                    .in_phase(DiagnosticPhase::Input)
            } else {
                invalid(
                    "invalid_encoding_or_structure",
                    "Supply well-formed Kubernetes YAML",
                )
            }
        })?;
        stream.to_json_values(&SPEC_LIMITS, &NeverCancel)?
    };

    let mut services: BTreeMap<String, ServiceSpec> = BTreeMap::new();
    let mut service_ports: Vec<(String, Vec<PortMapping>)> = Vec::new();
    let mut named_volumes = BTreeSet::new();
    let mut config_handles = BTreeMap::new();
    let mut secret_handles = BTreeSet::new();

    for doc in docs {
        if doc.is_null() {
            continue;
        }
        let obj = doc
            .as_object()
            .ok_or_else(|| invalid("k8s_document", "Each Kubernetes document must be an object"))?;
        let kind = obj
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("k8s_kind", "Kubernetes object requires kind"))?;
        let metadata = obj
            .get("metadata")
            .and_then(Value::as_object)
            .ok_or_else(|| invalid("k8s_metadata", "Kubernetes object requires metadata"))?;
        let name = metadata
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("k8s_metadata", "Kubernetes object requires metadata.name"))?;

        match kind {
            "Secret" => {
                screen.screen_handle_name(name)?;
                let has_data = obj
                    .get("data")
                    .and_then(Value::as_object)
                    .is_some_and(|m| !m.is_empty());
                let has_string_data = obj
                    .get("stringData")
                    .and_then(Value::as_object)
                    .is_some_and(|m| !m.is_empty());
                if has_data || has_string_data {
                    return Err(invalid(
                        "inline_secret_forbidden",
                        "Kubernetes Secret objects must be handle-only metadata; omit data and stringData",
                    ));
                }
                secret_handles.insert(name.to_owned());
            }
            "ConfigMap" => {
                screen.screen_handle_name(name)?;
                let mut entries = BTreeMap::new();
                if let Some(data) = obj.get("data").and_then(Value::as_object) {
                    for (k, v) in data {
                        let s = v.as_str().ok_or_else(|| {
                            invalid("k8s_configmap", "ConfigMap data values must be strings")
                        })?;
                        screen.screen_literal_env(k, s)?;
                        entries.insert(k.clone(), s.to_owned());
                    }
                }
                config_handles.insert(name.to_owned(), entries);
            }
            "Deployment" => {
                let spec = obj
                    .get("spec")
                    .and_then(Value::as_object)
                    .ok_or_else(|| invalid("k8s_deployment", "Deployment requires spec"))?;
                let replicas =
                    spec.get("replicas")
                        .and_then(Value::as_u64)
                        .map_or(Ok(1u32), |r| {
                            u32::try_from(r)
                                .ok()
                                .filter(|&v| (1..=100).contains(&v))
                                .ok_or_else(|| {
                                    invalid(
                                        "invalid_replicas",
                                        "replicas must be between 1 and 100",
                                    )
                                })
                        })?;
                let update = spec
                    .get("strategy")
                    .and_then(|s| s.get("rollingUpdate"))
                    .and_then(Value::as_object)
                    .map(|ru| {
                        let max_surge = ru
                            .get("maxSurge")
                            .and_then(Value::as_u64)
                            .and_then(|v| u32::try_from(v).ok())
                            .unwrap_or(1);
                        let max_unavailable = ru
                            .get("maxUnavailable")
                            .and_then(Value::as_u64)
                            .and_then(|v| u32::try_from(v).ok())
                            .unwrap_or(0);
                        UpdatePolicy {
                            max_surge,
                            max_unavailable,
                            order: Some(if max_surge > 0 {
                                "start-first".to_owned()
                            } else {
                                "stop-first".to_owned()
                            }),
                            failure_action: None,
                        }
                    });
                let pod_spec = spec
                    .get("template")
                    .and_then(|t| t.get("spec"))
                    .and_then(Value::as_object)
                    .ok_or_else(|| {
                        invalid("k8s_deployment", "Deployment requires spec.template.spec")
                    })?;
                let annotations = metadata
                    .get("annotations")
                    .and_then(Value::as_object)
                    .or_else(|| {
                        spec.get("template")
                            .and_then(|t| t.get("metadata"))
                            .and_then(|m| m.get("annotations"))
                            .and_then(Value::as_object)
                    });
                let service = parse_k8s_pod_spec(
                    name,
                    annotations,
                    pod_spec,
                    replicas,
                    update,
                    screen,
                    &mut named_volumes,
                    &mut secret_handles,
                )?;
                require(
                    !services.contains_key(&service.id),
                    "duplicate_service",
                    "Duplicate Kubernetes workload name",
                )?;
                services.insert(service.id.clone(), service);
            }
            "Pod" => {
                let pod_spec = obj
                    .get("spec")
                    .and_then(Value::as_object)
                    .ok_or_else(|| invalid("k8s_pod", "Pod requires spec"))?;
                let annotations = metadata.get("annotations").and_then(Value::as_object);
                let service = parse_k8s_pod_spec(
                    name,
                    annotations,
                    pod_spec,
                    1,
                    None,
                    screen,
                    &mut named_volumes,
                    &mut secret_handles,
                )?;
                require(
                    !services.contains_key(&service.id),
                    "duplicate_service",
                    "Duplicate Kubernetes workload name",
                )?;
                services.insert(service.id.clone(), service);
            }
            "Service" => {
                let spec = obj
                    .get("spec")
                    .and_then(Value::as_object)
                    .ok_or_else(|| invalid("k8s_service", "Service requires spec"))?;
                let target_app = spec
                    .get("selector")
                    .and_then(|s| s.get("app"))
                    .and_then(Value::as_str)
                    .unwrap_or(name)
                    .to_owned();
                let node = match spec.get("type").map_or(Some("ClusterIP"), Value::as_str) {
                    Some("ClusterIP") => false,
                    Some("NodePort") => true,
                    _ => {
                        return Err(invalid(
                            "k8s_service",
                            "Use a ClusterIP or NodePort Service",
                        ));
                    }
                };
                let mut mapped = Vec::new();
                if let Some(ports) = spec.get("ports") {
                    let port_arr = ports
                        .as_array()
                        .ok_or_else(|| invalid("invalid_port", "Service ports must be an array"))?;
                    require(
                        port_arr.len() <= MAX_LIST_ITEMS,
                        "invalid_port",
                        "Too many Service ports",
                    )?;
                    for p in port_arr {
                        let service_port =
                            k8s_port(p.get("port").ok_or_else(|| {
                                invalid("invalid_port", "Service requires port")
                            })?)?;
                        let target = p
                            .get("targetPort")
                            .map(k8s_port)
                            .transpose()?
                            .unwrap_or(service_port);
                        let published = p.get("nodePort").map(k8s_port).transpose()?;
                        require(
                            node == published.is_some(),
                            "invalid_port",
                            "Only NodePort Services require an explicit nodePort",
                        )?;
                        let protocol = p
                            .get("protocol")
                            .and_then(Value::as_str)
                            .unwrap_or("TCP")
                            .to_ascii_lowercase();
                        require(
                            matches!(protocol.as_str(), "tcp" | "udp"),
                            "invalid_port",
                            "Use TCP or UDP",
                        )?;
                        mapped.push(PortMapping {
                            scope: PortScope::for_ports(published, Some(service_port)),
                            service_port: Some(service_port),
                            host_ip: None,
                            published,
                            target,
                            protocol,
                        });
                    }
                }
                service_ports.push((target_app, mapped));
            }
            _ => {
                return Err(invalid(
                    "k8s_unsupported_kind",
                    "Supported Kubernetes kinds are Deployment, Pod, Service, ConfigMap, and handle-only Secret",
                ));
            }
        }
    }

    // A Service can refine a plain container listener. A Pod hostPort is
    // independent and must survive even when a Service targets that port.
    for (target_app, ports) in service_ports {
        if let Some(svc) = services.get_mut(&target_app) {
            for sp in ports {
                let matches_target =
                    |p: &PortMapping| p.target == sp.target && p.protocol == sp.protocol;
                if let Some(existing) = svc
                    .ports
                    .iter_mut()
                    .find(|p| matches_target(p) && p.scope == PortScope::ContainerOnly)
                {
                    *existing = sp;
                } else if !svc.ports.iter().any(|p| {
                    matches_target(p)
                        && p.scope == PortScope::Host
                        && p.host_ip.is_none()
                        && p.service_port.is_none()
                        && sp.scope == PortScope::ClusterService
                        && p.published == sp.service_port
                }) {
                    require(
                        svc.ports.len() < MAX_LIST_ITEMS,
                        "invalid_port",
                        "Too many workload ports",
                    )?;
                    svc.ports.push(sp);
                }
            }
        }
    }

    require(
        !services.is_empty() && services.len() <= MAX_SERVICES,
        "services_count",
        "Kubernetes manifest must declare between 1 and 64 Deployment or Pod workloads",
    )?;

    Ok(WorkloadSpec {
        services: services.into_values().collect(),
        named_volumes,
        networks: BTreeSet::new(),
        config_handles,
        secret_handles,
    })
}

const NIXOS_RELATIONS: [(&str, DependencyCondition); 3] = [
    ("after", DependencyCondition::UnitAfter),
    ("requires", DependencyCondition::UnitRequires),
    ("wants", DependencyCondition::UnitWants),
];

fn parse_nixos_dependencies(
    containers: Option<&Value>,
    unit: Option<&Value>,
    screen: &Screens,
) -> Result<Vec<DependencySpec>> {
    let mut dependencies = BTreeSet::new();
    let started = DependencyCondition::ServiceStarted;
    let relations =
        NIXOS_RELATIONS.map(|(key, condition)| (unit.and_then(|u| u.get(key)), condition));
    for (value, condition) in std::iter::once((containers, started)).chain(relations) {
        let Some(value) = value else { continue };
        let names = value
            .as_array()
            .ok_or_else(|| invalid("invalid_depends_on", "Supply a list of dependencies"))?;
        require(
            names.len() <= MAX_LIST_ITEMS,
            "list_limit",
            "Too many unit dependencies",
        )?;
        for name in names {
            let name = name
                .as_str()
                .ok_or_else(|| invalid("invalid_depends_on", "Dependency names must be strings"))?;
            let target = if condition == started {
                name
            } else {
                name.strip_prefix("podman-")
                    .and_then(|s| s.strip_suffix(".service"))
                    .ok_or_else(|| invalid("invalid_depends_on", "Expected podman-<id>.service"))?
            };
            screen.validate_service_id(target)?;
            // dependsOn already supplies both ordering and required membership.
            if condition != DependencyCondition::UnitWants
                && dependencies.contains(&(target, started))
            {
                continue;
            }
            dependencies.insert((target, condition));
        }
    }
    Ok(dependencies
        .into_iter()
        .map(|(service, condition)| DependencySpec {
            service: service.to_owned(),
            condition,
        })
        .collect())
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: NixOS oci-containers reader parses all container options and Podman extraOptions in one pass"
)]
fn parse_nixos_extended(input: &[u8]) -> Result<WorkloadSpec> {
    let screen = screens()?;
    let val = parse_json_strict(input)?;
    let obj = val
        .as_object()
        .ok_or_else(|| invalid("expected_object", "NixOS selection must be a JSON object"))?;
    require(
        obj.get("backend").and_then(Value::as_str) == Some("podman"),
        "podman_backend_only",
        "Select the podman backend",
    )?;
    let containers = obj
        .get("containers")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            invalid(
                "nixos_containers",
                "NixOS selection requires containers object",
            )
        })?;
    require(
        !containers.is_empty() && containers.len() <= MAX_SERVICES,
        "services_count",
        "Supply between 1 and 64 containers",
    )?;

    let systemd_services = obj
        .get("systemd")
        .and_then(|s| s.get("services"))
        .and_then(Value::as_object);

    let mut named_volumes = BTreeSet::new();
    let mut services = BTreeMap::new();
    for (svc_id, cval) in containers {
        screen.validate_service_id(svc_id)?;
        let c = cval
            .as_object()
            .ok_or_else(|| invalid("expected_object", "Each NixOS container must be an object"))?;
        let image = c
            .get("image")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("image_type_or_length", "Container requires image"))?;
        screen.validate_image(image)?;
        let entrypoint = match c.get("entrypoint") {
            Some(Value::String(s)) => {
                let words = split_shell_words(s)?;
                for w in &words {
                    screen.screen_literal_value(w)?;
                }
                Some(words)
            }
            Some(Value::Array(_)) => {
                let words = parse_string_or_list(&c["entrypoint"], "invalid_entrypoint")?;
                for w in &words {
                    screen.screen_literal_value(w)?;
                }
                Some(words)
            }
            None | Some(Value::Null) => None,
            _ => return Err(invalid("invalid_entrypoint", "Invalid NixOS entrypoint")),
        };
        let args = match c.get("cmd") {
            Some(v) if !v.is_null() => {
                let list = parse_string_or_list(v, "arguments_shape")?;
                for w in &list {
                    screen.screen_literal_value(w)?;
                }
                list
            }
            _ => Vec::new(),
        };
        let working_dir = c
            .get("workdir")
            .and_then(Value::as_str)
            .map(|s| {
                screen.screen_literal_value(s)?;
                Ok(s.to_owned())
            })
            .transpose()?;
        let user = c
            .get("user")
            .and_then(Value::as_str)
            .map(|s| {
                screen.screen_literal_value(s)?;
                let (u, g) = match s.split_once(':') {
                    Some((u, g)) => (Some(u.to_owned()), Some(g.to_owned())),
                    None => (Some(s.to_owned()), None),
                };
                let non_root = u.as_deref().is_some_and(|v| v != "0" && v != "root");
                Ok(UserSpec {
                    user: u,
                    group: g,
                    run_as_non_root: non_root,
                })
            })
            .transpose()?;

        let mut env = BTreeMap::new();
        if let Some(env_map) = c.get("environment").and_then(Value::as_object) {
            for (k, v) in env_map {
                let s = v.as_str().ok_or_else(|| {
                    invalid("invalid_env_value", "Environment values must be strings")
                })?;
                screen.screen_literal_env(k, s)?;
                env.insert(
                    k.clone(),
                    EnvSource::Literal {
                        value: s.to_owned(),
                    },
                );
            }
        }
        let mut env_files = Vec::new();
        if let Some(files) = c.get("environmentFiles").and_then(Value::as_array) {
            for f in files {
                let path = f.as_str().ok_or_else(|| {
                    invalid(
                        "invalid_env_file",
                        "environmentFiles entries must be strings",
                    )
                })?;
                screen.screen_handle_name(path)?;
                env_files.push(path.to_owned());
            }
        }
        let mut ports = Vec::new();
        if let Some(p_arr) = c.get("ports").and_then(Value::as_array) {
            for p in p_arr {
                let s = p.as_str().ok_or_else(|| {
                    invalid("invalid_port", "NixOS ports entries must be strings")
                })?;
                ports.push(parse_port_short(s)?);
            }
        }
        let mut mounts = Vec::new();
        if let Some(v_arr) = c.get("volumes").and_then(Value::as_array) {
            for v in v_arr {
                let s = v.as_str().ok_or_else(|| {
                    invalid("invalid_mount", "NixOS volumes entries must be strings")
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
        let unit = systemd_services.and_then(|services| services.get(&format!("podman-{svc_id}")));
        let mut depends_on = parse_nixos_dependencies(c.get("dependsOn"), unit, screen)?;

        let mut read_only_rootfs = false;
        let mut no_new_privileges = false;
        let mut cap_drop = Vec::new();
        let mut limits = ResourceLimits::default();
        let mut hc_cmd = None;
        let mut hc_interval = None;
        let mut hc_timeout = None;
        let mut hc_retries = None;
        let mut hc_start = None;
        if let Some(opts) = c.get("extraOptions").and_then(Value::as_array) {
            for opt in opts {
                let s = opt.as_str().ok_or_else(|| {
                    invalid(
                        "invalid_extra_option",
                        "extraOptions entries must be strings",
                    )
                })?;
                screen.screen_literal_value(s)?;
                if s == "--read-only" {
                    read_only_rootfs = true;
                } else if s == "--security-opt=no-new-privileges"
                    || s == "--security-opt=no-new-privileges:true"
                {
                    no_new_privileges = true;
                } else if let Some(label) = s.strip_prefix("--label=io.critx.depends-on=") {
                    for gate in parse_depends_on_label(label, screen)? {
                        let dep = depends_on.iter_mut().find(|d| d.service == gate.service);
                        let Some(dep) = dep.filter(|d| {
                            d.condition == DependencyCondition::ServiceStarted
                                && gate.condition.is_gate()
                        }) else {
                            return Err(invalid(
                                "invalid_depends_on",
                                "Each labeled startup gate must refine one dependsOn entry",
                            ));
                        };
                        dep.condition = gate.condition;
                    }
                } else if let Some(cap) = s.strip_prefix("--cap-drop=") {
                    cap_drop.push(cap.to_owned());
                } else if let Some(mem) = s.strip_prefix("--memory=") {
                    limits.memory = Some(mem.to_owned());
                } else if let Some(cpus) = s.strip_prefix("--cpus=") {
                    limits.cpus = Some(cpus.to_owned());
                } else if let Some(port) = s.strip_prefix("--expose=") {
                    ports.push(internal_port(port)?);
                } else if let Some(tmp) = s.strip_prefix("--tmpfs=") {
                    mounts.push(MountSpec {
                        kind: MountKind::Tmpfs,
                        source: None,
                        target: tmp.to_owned(),
                        read_only: false,
                    });
                } else if let Some(cmd) = s.strip_prefix("--health-cmd=") {
                    hc_cmd = Some(split_shell_words(cmd)?);
                } else if let Some(iv) = s.strip_prefix("--health-interval=") {
                    hc_interval = Some(iv.to_owned());
                } else if let Some(to) = s.strip_prefix("--health-timeout=") {
                    hc_timeout = Some(to.to_owned());
                } else if let Some(rt) = s.strip_prefix("--health-retries=") {
                    hc_retries = rt.parse::<u32>().ok();
                } else if let Some(sp) = s.strip_prefix("--health-start-period=") {
                    hc_start = Some(sp.to_owned());
                }
            }
        }
        let healthcheck = hc_cmd.map(|command| Healthcheck {
            action: ProbeAction::Exec { command },
            interval: hc_interval,
            timeout: hc_timeout,
            retries: hc_retries,
            start_period: hc_start,
        });
        let auto_start = c.get("autoStart").and_then(Value::as_bool).unwrap_or(false);
        let restart = unit
            .and_then(|u| u.get("serviceConfig"))
            .and_then(|cfg| cfg.get("Restart"))
            .and_then(Value::as_str)
            .and_then(|r| RestartPolicy::from_systemd(r).ok())
            .unwrap_or(if auto_start {
                RestartPolicy::Always
            } else {
                RestartPolicy::No
            });

        services.insert(
            svc_id.clone(),
            ServiceSpec {
                id: svc_id.clone(),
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
                limits,
                update: None,
                depends_on,
                secret_handles: Vec::new(),
            },
        );
    }

    Ok(WorkloadSpec {
        services: services.into_values().collect(),
        named_volumes,
        networks: BTreeSet::new(),
        config_handles: BTreeMap::new(),
        secret_handles: BTreeSet::new(),
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: Quadlet systemd unit reader parses [Unit], [Container], [Service], and [Install] sections"
)]
fn parse_quadlet_extended(input: &[u8]) -> Result<WorkloadSpec> {
    let screen = screens()?;
    let text = std::str::from_utf8(input).map_err(|_err| {
        invalid(
            "invalid_encoding_or_structure",
            "Quadlet must be valid UTF-8",
        )
    })?;
    require(
        !text.contains('\r'),
        "lf_required",
        "Use LF line endings in Quadlet files",
    )?;

    // Split multi-service bundles by `# --- unit: <name>.container ---` header if present.
    let mut chunks: Vec<(Option<String>, Vec<&str>)> = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_lines: Vec<&str> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# --- unit:") {
            if !current_lines.is_empty() {
                chunks.push((current_name.take(), std::mem::take(&mut current_lines)));
            }
            let unit_label = rest
                .trim()
                .trim_end_matches("---")
                .trim()
                .trim_end_matches(".container");
            current_name = (!unit_label.is_empty()).then(|| unit_label.to_owned());
        } else {
            current_lines.push(line);
        }
    }
    if !current_lines.is_empty() {
        chunks.push((current_name, current_lines));
    }
    require(
        !chunks.is_empty() && chunks.len() <= MAX_SERVICES,
        "services_count",
        "Supply between 1 and 64 Quadlet units",
    )?;

    let mut services: BTreeMap<String, ServiceSpec> = BTreeMap::new();
    let mut healthy_providers = BTreeSet::new();
    let mut named_volumes = BTreeSet::new();
    let mut secret_handles = BTreeSet::new();

    for (header_name, lines) in chunks {
        let mut section = "";
        let mut id: Option<String> = header_name;
        let mut image: Option<String> = None;
        let mut entrypoint: Option<Vec<String>> = None;
        let mut args: Vec<String> = Vec::new();
        let mut working_dir: Option<String> = None;
        let mut user_val: Option<String> = None;
        let mut group_val: Option<String> = None;
        let mut env = BTreeMap::new();
        let mut env_files = Vec::new();
        let mut ports = Vec::new();
        let mut mounts = Vec::new();
        let mut svc_secrets = Vec::new();
        let mut read_only_rootfs = false;
        let mut no_new_privileges = false;
        let mut cap_drop = Vec::new();
        let mut hc_cmd = None;
        let mut hc_interval = None;
        let mut hc_timeout = None;
        let mut hc_retries = None;
        let mut hc_start = None;
        let mut limits = ResourceLimits::default();
        let mut restart = RestartPolicy::No;
        let mut has_install_wanted = false;
        let mut notify_healthy = false;
        let mut relations = BTreeSet::new();

        for raw in lines {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line;
                continue;
            }
            let (key, val) = line
                .split_once('=')
                .ok_or_else(|| invalid("quadlet_directive", "Expected Key=Value directive"))?;
            match (section, key) {
                ("[Unit]", "Description") => {
                    screen.screen_literal_value(val)?;
                }
                ("[Unit]", "After" | "Requires" | "Wants") => {
                    let condition = match key {
                        "After" => DependencyCondition::UnitAfter,
                        "Requires" => DependencyCondition::UnitRequires,
                        _ => DependencyCondition::UnitWants,
                    };
                    for unit in val.split_whitespace() {
                        if let Some(base) = unit.strip_suffix(".service") {
                            screen.validate_service_id(base)?;
                            relations.insert(DependencySpec {
                                service: base.to_owned(),
                                condition,
                            });
                            require(
                                relations.len() <= MAX_LIST_ITEMS,
                                "list_limit",
                                "Too many unit dependencies",
                            )?;
                        }
                    }
                }
                ("[Container]", "Image") => {
                    screen.validate_image(val)?;
                    image = Some(val.to_owned());
                }
                ("[Container]", "ContainerName") => {
                    screen.validate_service_id(val)?;
                    id = Some(val.to_owned());
                }
                ("[Container]", "Label") => {
                    if let Some(wid) = val.strip_prefix("io.critx.workload=") {
                        screen.validate_service_id(wid)?;
                        id = Some(wid.to_owned());
                    } else {
                        screen.screen_literal_value(val)?;
                    }
                }
                ("[Container]", "Entrypoint") => {
                    let words = split_shell_words(val)?;
                    for w in &words {
                        screen.screen_literal_value(w)?;
                    }
                    entrypoint = Some(words);
                }
                ("[Container]", "Exec") => {
                    let words = split_shell_words(val)?;
                    for w in &words {
                        screen.screen_literal_value(w)?;
                    }
                    args = words;
                }
                ("[Container]", "WorkingDir") => {
                    require(
                        val.starts_with('/'),
                        "invalid_working_dir",
                        "WorkingDir must be an absolute path",
                    )?;
                    screen.screen_literal_value(val)?;
                    working_dir = Some(val.to_owned());
                }
                ("[Container]", "User") => {
                    screen.screen_literal_value(val)?;
                    user_val = Some(val.to_owned());
                }
                ("[Container]", "Group") => {
                    screen.screen_literal_value(val)?;
                    group_val = Some(val.to_owned());
                }
                ("[Container]", "Environment") => {
                    let (ek, ev) = val.split_once('=').ok_or_else(|| {
                        invalid("environment_pair", "Environment must be NAME=VALUE")
                    })?;
                    screen.screen_literal_env(ek, ev)?;
                    require(
                        !env.contains_key(ek),
                        "duplicate_environment",
                        "Use each environment name once",
                    )?;
                    env.insert(
                        ek.to_owned(),
                        EnvSource::Literal {
                            value: ev.to_owned(),
                        },
                    );
                }
                ("[Container]", "EnvironmentFile") => {
                    screen.screen_handle_name(val)?;
                    env_files.push(val.to_owned());
                }
                ("[Container]", "Secret") => {
                    let handle = val.split(',').next().unwrap_or(val).trim();
                    screen.screen_handle_name(handle)?;
                    secret_handles.insert(handle.to_owned());
                    if !svc_secrets.iter().any(|s| s == handle) {
                        svc_secrets.push(handle.to_owned());
                    }
                }
                ("[Container]", "ExposeHostPort") => ports.push(internal_port(val)?),
                ("[Container]", "PublishPort") => {
                    ports.push(parse_port_short(val)?);
                }
                ("[Container]", "Volume") => {
                    screen.screen_literal_value(val)?;
                    let m = parse_volume_short(val, &named_volumes)?;
                    if m.kind == MountKind::Volume
                        && let Some(src) = &m.source
                    {
                        named_volumes.insert(src.clone());
                    }
                    mounts.push(m);
                }
                ("[Container]", "Tmpfs") => {
                    require(
                        val.starts_with('/'),
                        "invalid_mount",
                        "Tmpfs must be an absolute path",
                    )?;
                    screen.screen_literal_value(val)?;
                    mounts.push(MountSpec {
                        kind: MountKind::Tmpfs,
                        source: None,
                        target: val.to_owned(),
                        read_only: false,
                    });
                }
                ("[Container]", "ReadOnly") => {
                    read_only_rootfs = val == "true";
                }
                ("[Container]", "NoNewPrivileges") => {
                    no_new_privileges = val == "true";
                }
                ("[Container]", "DropCapability") => {
                    for cap in val.split_whitespace() {
                        screen.screen_literal_value(cap)?;
                        cap_drop.push(cap.to_owned());
                    }
                }
                ("[Container]", "HealthCmd") => {
                    let words = split_shell_words(val)?;
                    for w in &words {
                        screen.screen_literal_value(w)?;
                    }
                    hc_cmd = Some(words);
                }
                ("[Container]", "HealthInterval") => hc_interval = Some(val.to_owned()),
                ("[Container]", "HealthTimeout") => hc_timeout = Some(val.to_owned()),
                ("[Container]", "HealthRetries") => hc_retries = val.parse::<u32>().ok(),
                ("[Container]", "HealthStartPeriod") => hc_start = Some(val.to_owned()),
                ("[Container]", "Notify") => {
                    screen.screen_literal_value(val)?;
                    notify_healthy |= val.trim() == "healthy";
                }
                ("[Container]", "PodmanArgs") => {
                    for token in split_shell_words(val)? {
                        screen.screen_literal_value(&token)?;
                        if let Some(cpus) = token.strip_prefix("--cpus=") {
                            limits.cpus = Some(cpus.to_owned());
                        } else if let Some(mem) = token.strip_prefix("--memory=") {
                            limits.memory = Some(mem.to_owned());
                        }
                    }
                }
                ("[Service]", "Restart") => {
                    restart = RestartPolicy::from_systemd(val)?;
                }
                ("[Service]", "TimeoutStartSec") => {}
                ("[Install]", "WantedBy") => {
                    if !val.trim().is_empty() {
                        has_install_wanted = true;
                    }
                }
                _ => {
                    return Err(invalid(
                        "quadlet_directive",
                        "Unsupported Quadlet section or directive",
                    ));
                }
            }
        }

        let svc_id = id.ok_or_else(|| {
            invalid(
                "logical_id",
                "Quadlet unit requires ContainerName= or Label=io.critx.workload=",
            )
        })?;
        screen.validate_service_id(&svc_id)?;
        let image =
            image.ok_or_else(|| invalid("image_type_or_length", "Quadlet unit requires Image="))?;
        if has_install_wanted && restart == RestartPolicy::No {
            restart = RestartPolicy::Always;
        }
        let user = if user_val.is_some() || group_val.is_some() {
            let non_root = user_val.as_deref().is_some_and(|v| v != "0" && v != "root");
            Some(UserSpec {
                user: user_val,
                group: group_val,
                run_as_non_root: non_root,
            })
        } else {
            None
        };
        let healthcheck = hc_cmd.map(|command| Healthcheck {
            action: ProbeAction::Exec { command },
            interval: hc_interval,
            timeout: hc_timeout,
            retries: hc_retries,
            start_period: hc_start,
        });
        let depends_on = relations.into_iter().collect();
        require(
            !services.contains_key(&svc_id),
            "duplicate_service",
            "Duplicate Quadlet service name",
        )?;
        if notify_healthy {
            healthy_providers.insert(svc_id.clone());
        }
        services.insert(
            svc_id.clone(),
            ServiceSpec {
                id: svc_id,
                image,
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
                limits,
                update: None,
                depends_on,
                secret_handles: svc_secrets,
            },
        );
    }

    // Providers can follow consumers. The relation set sorts each provider's
    // After and Requires entries next to each other, before any Wants entry.
    for service in services.values_mut() {
        service.depends_on.dedup_by(|next, previous| {
            if previous.condition == DependencyCondition::UnitAfter
                && next.condition == DependencyCondition::UnitRequires
                && previous.service == next.service
                && healthy_providers.contains(&previous.service)
            {
                previous.condition = DependencyCondition::ServiceHealthy;
                return true;
            }
            false
        });
    }

    Ok(WorkloadSpec {
        services: services.into_values().collect(),
        named_volumes,
        networks: BTreeSet::new(),
        config_handles: BTreeMap::new(),
        secret_handles,
    })
}

/// Parse an extended deployment manifest in any of the 10 supported formats.
///
/// # Errors
/// Refuses oversized, malformed, unpinned, or secret-bearing inputs without echoing submitted values.
pub fn parse_spec(format: SpecFormat, input: &[u8]) -> Result<WorkloadSpec> {
    parse_with_locations(format, input, None)
}

fn parse_with_locations(
    format: SpecFormat,
    input: &[u8],
    locations: Option<&mut trace::Locations>,
) -> Result<WorkloadSpec> {
    check_size(input)?;
    match format {
        SpecFormat::Compose => parse_compose(input),
        SpecFormat::K8s => parse_k8s(input, false),
        SpecFormat::Pod => parse_k8s(input, true),
        SpecFormat::Nixos => parse_nixos_extended(input),
        SpecFormat::Quadlet => parse_quadlet_extended(input),
        SpecFormat::Ansible => ansible::parse_ansible(input),
        SpecFormat::Terraform => terraform::parse_terraform(input, locations),
        SpecFormat::Puppet => puppet::parse_puppet(input, locations),
        SpecFormat::Chef => chef::parse_chef(input, locations),
        SpecFormat::Salt => salt::parse_salt(input),
    }
}

fn parse_user_str(s: &str, screen: &Screens) -> Result<UserSpec> {
    screen.screen_literal_value(s)?;
    let (u, g) = match s.split_once(':') {
        Some((u, g)) => (Some(u.to_owned()), Some(g.to_owned())),
        None => (Some(s.to_owned()), None),
    };
    let non_root = u.as_deref().is_some_and(|v| v != "0" && v != "root");
    Ok(UserSpec {
        user: u,
        group: g,
        run_as_non_root: non_root,
    })
}

fn format_user_spec(u: &UserSpec) -> Option<String> {
    u.user.as_ref().map(|usr| match &u.group {
        Some(g) => format!("{usr}:{g}"),
        None => usr.clone(),
    })
}

fn format_depends_on_label(deps: &[DependencySpec]) -> String {
    deps.iter()
        .map(|d| format!("{}:{}", d.service, d.condition.as_str()))
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_depends_on_label(text: &str, screen: &Screens) -> Result<Vec<DependencySpec>> {
    let mut deps = Vec::new();
    for entry in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (service, cond) = match entry.split_once(':') {
            Some((s, c)) => (s.trim(), DependencyCondition::from_record(c.trim())?),
            None => (entry, DependencyCondition::ServiceStarted),
        };
        screen.validate_service_id(service)?;
        deps.push(DependencySpec {
            service: service.to_owned(),
            condition: cond,
        });
    }
    Ok(deps)
}

fn healthcheck_cmd_words(hc: &Healthcheck) -> Vec<String> {
    match &hc.action {
        ProbeAction::Exec { command } => command.clone(),
        ProbeAction::HttpGet { path, port, scheme } => vec![
            "curl".to_owned(),
            "-fsS".to_owned(),
            format!("{}://127.0.0.1:{port}{path}", scheme.to_ascii_lowercase()),
        ],
        ProbeAction::TcpSocket { port } => vec![
            "nc".to_owned(),
            "-z".to_owned(),
            "127.0.0.1".to_owned(),
            port.to_string(),
        ],
    }
}

fn healthcheck_test_array(hc: &Healthcheck) -> Vec<String> {
    let mut out = vec!["CMD".to_owned()];
    out.extend(healthcheck_cmd_words(hc));
    out
}

fn parse_healthcheck_test(list: &[String], screen: &Screens) -> Result<ProbeAction> {
    let command: Vec<String> = match list.first().map(String::as_str) {
        Some("CMD") => list.get(1..).unwrap_or_default().to_vec(),
        Some("CMD-SHELL") => {
            let shell_str = list.get(1).map_or("", String::as_str);
            split_shell_words(shell_str)?
        }
        _ => list.to_vec(),
    };
    require(
        !command.is_empty(),
        "invalid_healthcheck",
        "Healthcheck test command must be nonempty",
    )?;
    for word in &command {
        screen.screen_literal_value(word)?;
    }
    Ok(ProbeAction::Exec { command })
}

fn parse_memory_to_mib(mem: &str) -> Option<u64> {
    let trimmed = mem.trim();
    if let Some(num) = trimmed
        .strip_suffix("Gi")
        .or_else(|| trimmed.strip_suffix('G'))
        .or_else(|| trimmed.strip_suffix('g'))
    {
        num.parse::<u64>().ok().and_then(|v| v.checked_mul(1024))
    } else if let Some(num) = trimmed
        .strip_suffix("Mi")
        .or_else(|| trimmed.strip_suffix('M'))
        .or_else(|| trimmed.strip_suffix('m'))
    {
        num.parse::<u64>().ok().filter(|&v| v > 0)
    } else if let Some(num) = trimmed
        .strip_suffix("Ki")
        .or_else(|| trimmed.strip_suffix('K'))
        .or_else(|| trimmed.strip_suffix('k'))
    {
        num.parse::<u64>().ok().map(|v| (v / 1024).max(1))
    } else {
        trimmed.parse::<u64>().ok().filter(|&v| v > 0).map(|v| {
            if v > 65_536 {
                (v / (1024 * 1024)).max(1)
            } else {
                v
            }
        })
    }
}

fn order_services_topologically(services: &[ServiceSpec]) -> Vec<&ServiceSpec> {
    if services.len() <= 1 {
        return services.iter().collect();
    }
    let idx_by_id: BTreeMap<&str, usize> = services
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();
    let mut indegree = vec![0usize; services.len()];
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); services.len()];
    for (ci, svc) in services.iter().enumerate() {
        for dep in &svc.depends_on {
            if !dep.condition.membership_only()
                && let Some(&pi) = idx_by_id.get(dep.service.as_str())
                && pi != ci
                && let Some(slot) = dependents.get_mut(pi)
            {
                slot.push(ci);
                if let Some(deg) = indegree.get_mut(ci) {
                    *deg += 1;
                }
            }
        }
    }
    let mut ready: BTreeSet<usize> = indegree
        .iter()
        .enumerate()
        .filter_map(|(i, &d)| (d == 0).then_some(i))
        .collect();
    let mut ordered = Vec::with_capacity(services.len());
    while let Some(next) = ready.pop_first() {
        if let Some(svc) = services.get(next) {
            ordered.push(svc);
        }
        if let Some(children) = dependents.get(next) {
            for &ch in children {
                if let Some(deg) = indegree.get_mut(ch) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        ready.insert(ch);
                    }
                }
            }
        }
    }
    if ordered.len() < services.len() {
        // Cyclic graph: preserve deterministic service-ID order so rollout analysis still sees the cycle.
        return services.iter().collect();
    }
    ordered
}

fn yaml_scalar(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned())
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: Compose YAML serializer emits deterministic canonical service and volume blocks"
)]
fn emit_compose(spec: &WorkloadSpec) -> Vec<u8> {
    let mut out = String::from("services:\n");
    for svc in &spec.services {
        let _ = writeln!(out, "  {}:", svc.id);
        let _ = writeln!(out, "    image: {}", yaml_scalar(&svc.image));
        if let Some(ep) = &svc.entrypoint {
            out.push_str(if ep.is_empty() {
                "    entrypoint: []\n"
            } else {
                "    entrypoint:\n"
            });
            for item in ep {
                let _ = writeln!(out, "      - {}", yaml_scalar(item));
            }
        }
        if !svc.args.is_empty() {
            out.push_str("    command:\n");
            for item in &svc.args {
                let _ = writeln!(out, "      - {}", yaml_scalar(item));
            }
        }
        if let Some(wd) = &svc.working_dir {
            let _ = writeln!(out, "    working_dir: {}", yaml_scalar(wd));
        }
        if let Some(u) = &svc.user
            && let Some(usr) = &u.user
        {
            let combined = match &u.group {
                Some(g) => format!("{usr}:{g}"),
                None => usr.clone(),
            };
            let _ = writeln!(out, "    user: {}", yaml_scalar(&combined));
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
            out.push_str("    environment:\n");
            for (k, v) in lit_env {
                let _ = writeln!(out, "      {k}: {}", yaml_scalar(v));
            }
        }
        if !svc.env_files.is_empty() {
            out.push_str("    env_file:\n");
            for f in &svc.env_files {
                let _ = writeln!(out, "      - {}", yaml_scalar(f));
            }
        }
        write_yaml_ports(&mut out, &svc.ports, "    ");
        let non_tmpfs: Vec<&MountSpec> = svc
            .mounts
            .iter()
            .filter(|m| m.kind != MountKind::Tmpfs)
            .collect();
        if !non_tmpfs.is_empty() {
            out.push_str("    volumes:\n");
            for m in non_tmpfs {
                let src = m.source.as_deref().unwrap_or("data");
                let ro = if m.read_only { ":ro" } else { "" };
                let _ = writeln!(
                    out,
                    "      - {}",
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
            out.push_str("    tmpfs:\n");
            for m in tmpfs {
                let _ = writeln!(out, "      - {}", yaml_scalar(&m.target));
            }
        }
        if let Some(hc) = &svc.healthcheck {
            out.push_str("    healthcheck:\n");
            match &hc.action {
                ProbeAction::Exec { command } => {
                    out.push_str("      test:\n        - \"CMD\"\n");
                    for c in command {
                        let _ = writeln!(out, "        - {}", yaml_scalar(c));
                    }
                }
                ProbeAction::HttpGet { path, port, scheme } => {
                    let proto = scheme.to_ascii_lowercase();
                    let url = format!("{proto}://127.0.0.1:{port}{path}");
                    let _ = writeln!(
                        out,
                        "      test: [\"CMD\", \"curl\", \"-fsS\", {}]",
                        yaml_scalar(&url)
                    );
                }
                ProbeAction::TcpSocket { port } => {
                    let _ = writeln!(
                        out,
                        "      test: [\"CMD\", \"nc\", \"-z\", \"127.0.0.1\", \"{port}\"]"
                    );
                }
            }
            if let Some(iv) = &hc.interval {
                let _ = writeln!(out, "      interval: {}", yaml_scalar(iv));
            }
            if let Some(to) = &hc.timeout {
                let _ = writeln!(out, "      timeout: {}", yaml_scalar(to));
            }
            if let Some(rt) = hc.retries {
                let _ = writeln!(out, "      retries: {rt}");
            }
            if let Some(sp) = &hc.start_period {
                let _ = writeln!(out, "      start_period: {}", yaml_scalar(sp));
            }
        }
        if svc.restart != RestartPolicy::No {
            let _ = writeln!(
                out,
                "    restart: {}",
                yaml_scalar(svc.restart.as_compose())
            );
        }
        if svc.read_only_rootfs {
            out.push_str("    read_only: true\n");
        }
        if !svc.cap_drop.is_empty() {
            out.push_str("    cap_drop:\n");
            for cap in &svc.cap_drop {
                let _ = writeln!(out, "      - {}", yaml_scalar(cap));
            }
        }
        if svc.no_new_privileges {
            out.push_str("    security_opt:\n      - \"no-new-privileges:true\"\n");
        }
        if svc.replicas > 1
            || svc.limits.cpus.is_some()
            || svc.limits.memory.is_some()
            || svc.update.is_some()
        {
            out.push_str("    deploy:\n");
            if svc.replicas > 1 {
                let _ = writeln!(out, "      replicas: {}", svc.replicas);
            }
            if svc.limits.cpus.is_some() || svc.limits.memory.is_some() {
                out.push_str("      resources:\n        limits:\n");
                if let Some(c) = &svc.limits.cpus {
                    let _ = writeln!(out, "          cpus: {}", yaml_scalar(c));
                }
                if let Some(m) = &svc.limits.memory {
                    let _ = writeln!(out, "          memory: {}", yaml_scalar(m));
                }
            }
            if let Some(up) = &svc.update {
                out.push_str("      update_config:\n");
                let _ = writeln!(out, "        max_surge: {}", up.max_surge);
                if let Some(order) = &up.order {
                    let _ = writeln!(out, "        order: {}", yaml_scalar(order));
                }
                if let Some(fa) = &up.failure_action {
                    let _ = writeln!(out, "        failure_action: {}", yaml_scalar(fa));
                }
            }
        }
        if !svc.depends_on.is_empty() {
            out.push_str("    depends_on:\n");
            // After and Requires can name the same provider.
            let mut emitted = BTreeSet::new();
            for dep in &svc.depends_on {
                if !emitted.insert(&dep.service) {
                    continue;
                }
                let _ = writeln!(out, "      {}:", dep.service);
                let _ = writeln!(
                    out,
                    "        condition: {}",
                    yaml_scalar(dep.condition.compose_condition())
                );
            }
        }
        if !svc.secret_handles.is_empty() {
            out.push_str("    secrets:\n");
            for s in &svc.secret_handles {
                let _ = writeln!(out, "      - {}", yaml_scalar(s));
            }
        }
    }
    if !spec.named_volumes.is_empty() {
        out.push_str("volumes:\n");
        for v in &spec.named_volumes {
            let _ = writeln!(out, "  {v}: {{}}");
        }
    }
    if !spec.secret_handles.is_empty() {
        out.push_str("secrets:\n");
        for s in &spec.secret_handles {
            let _ = writeln!(out, "  {s}:\n    external: true");
        }
    }
    out.into_bytes()
}

fn emit_k8s_probe(hc: &Healthcheck) -> Value {
    let mut obj = Map::new();
    match &hc.action {
        ProbeAction::Exec { command } => {
            obj.insert("exec".to_owned(), json!({"command": command}));
        }
        ProbeAction::HttpGet { path, port, scheme } => {
            obj.insert(
                "httpGet".to_owned(),
                json!({"path": path, "port": port, "scheme": scheme}),
            );
        }
        ProbeAction::TcpSocket { port } => {
            obj.insert("tcpSocket".to_owned(), json!({"port": port}));
        }
    }
    if let Some(s) = hc.interval.as_deref().and_then(parse_duration_seconds) {
        obj.insert("periodSeconds".to_owned(), json!(s));
    }
    if let Some(s) = hc.timeout.as_deref().and_then(parse_duration_seconds) {
        obj.insert("timeoutSeconds".to_owned(), json!(s));
    }
    if let Some(r) = hc.retries {
        obj.insert("failureThreshold".to_owned(), json!(r));
    }
    if let Some(s) = hc.start_period.as_deref().and_then(parse_duration_seconds) {
        obj.insert("initialDelaySeconds".to_owned(), json!(s));
    }
    Value::Object(obj)
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: builds full Kubernetes Pod spec across container, probes, securityContext, and volumes"
)]
fn build_k8s_pod_spec(svc: &ServiceSpec, for_deployment: bool) -> Value {
    let mut container = Map::new();
    container.insert("name".to_owned(), json!(svc.id));
    container.insert("image".to_owned(), json!(svc.image));
    if let Some(ep) = &svc.entrypoint {
        container.insert("command".to_owned(), json!(ep));
    }
    if !svc.args.is_empty() {
        container.insert("args".to_owned(), json!(svc.args));
    }
    if let Some(wd) = &svc.working_dir {
        container.insert("workingDir".to_owned(), json!(wd));
    }
    if !svc.env.is_empty() {
        let env_list: Vec<Value> = svc
            .env
            .iter()
            .map(|(k, v)| match v {
                EnvSource::Literal { value } => json!({"name": k, "value": value}),
                EnvSource::ConfigHandle { name, key } => {
                    json!({"name": k, "valueFrom": {"configMapKeyRef": {"name": name, "key": key}}})
                }
                EnvSource::SecretHandle { name, key } => {
                    json!({"name": k, "valueFrom": {"secretKeyRef": {"name": name, "key": key}}})
                }
            })
            .collect();
        container.insert("env".to_owned(), Value::Array(env_list));
    }
    if !svc.ports.is_empty() {
        let port_list: Vec<Value> = svc
            .ports
            .iter()
            .map(|p| {
                let mut m = Map::new();
                m.insert("containerPort".to_owned(), json!(p.target));
                m.insert(
                    "protocol".to_owned(),
                    json!(p.protocol.to_ascii_uppercase()),
                );
                if p.scope == PortScope::Host
                    && (!for_deployment || p.service_port.is_none())
                    && let Some(pub_port) = p.published
                {
                    if let Some(ip) = &p.host_ip {
                        m.insert("hostIP".to_owned(), json!(ip));
                    }
                    m.insert("hostPort".to_owned(), json!(pub_port));
                }
                Value::Object(m)
            })
            .collect();
        container.insert("ports".to_owned(), Value::Array(port_list));
    }
    let mut volumes = Vec::new();
    let mut volume_mounts = Vec::new();
    for (idx, m) in svc.mounts.iter().enumerate() {
        let vname = match m.kind {
            MountKind::Tmpfs => format!("tmpfs-{idx}"),
            MountKind::Bind => format!("bind-{idx}"),
            MountKind::Volume | MountKind::ConfigMap | MountKind::Secret => m
                .source
                .as_deref()
                .map(|s| {
                    s.chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() {
                                c.to_ascii_lowercase()
                            } else {
                                '-'
                            }
                        })
                        .collect::<String>()
                        .trim_matches('-')
                        .to_owned()
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("vol-{idx}")),
        };
        let vol_def = match m.kind {
            MountKind::Tmpfs => json!({"name": vname, "emptyDir": {"medium": "Memory"}}),
            MountKind::ConfigMap => {
                json!({"name": vname, "configMap": {"name": m.source.as_deref().unwrap_or(&vname)}})
            }
            MountKind::Secret => {
                json!({"name": vname, "secret": {"secretName": m.source.as_deref().unwrap_or(&vname)}})
            }
            MountKind::Volume => {
                json!({"name": vname, "persistentVolumeClaim": {"claimName": m.source.as_deref().unwrap_or(&vname)}})
            }
            MountKind::Bind => {
                json!({"name": vname, "hostPath": {"path": m.source.as_deref().unwrap_or("/")}})
            }
        };
        volumes.push(vol_def);
        volume_mounts.push(json!({
            "name": vname,
            "mountPath": m.target,
            "readOnly": m.read_only
        }));
    }
    if !volume_mounts.is_empty() {
        container.insert("volumeMounts".to_owned(), Value::Array(volume_mounts));
    }
    if let Some(hc) = &svc.healthcheck {
        container.insert("readinessProbe".to_owned(), emit_k8s_probe(hc));
    }
    if let Some(lv) = &svc.liveness {
        container.insert("livenessProbe".to_owned(), emit_k8s_probe(lv));
    }
    if svc.limits.cpus.is_some() || svc.limits.memory.is_some() {
        let mut lim = Map::new();
        if let Some(c) = &svc.limits.cpus {
            lim.insert("cpu".to_owned(), json!(c));
        }
        if let Some(m) = &svc.limits.memory {
            lim.insert("memory".to_owned(), json!(m));
        }
        container.insert("resources".to_owned(), json!({"limits": lim}));
    }
    let mut sc = Map::new();
    if let Some(u) = &svc.user {
        if let Some(uid) = u.user.as_deref().and_then(|s| s.parse::<u64>().ok()) {
            sc.insert("runAsUser".to_owned(), json!(uid));
        }
        if let Some(gid) = u.group.as_deref().and_then(|s| s.parse::<u64>().ok()) {
            sc.insert("runAsGroup".to_owned(), json!(gid));
        }
        if u.run_as_non_root {
            sc.insert("runAsNonRoot".to_owned(), json!(true));
        }
    }
    if svc.read_only_rootfs {
        sc.insert("readOnlyRootFilesystem".to_owned(), json!(true));
    }
    if svc.no_new_privileges {
        sc.insert("allowPrivilegeEscalation".to_owned(), json!(false));
    }
    if !svc.cap_drop.is_empty() {
        sc.insert("capabilities".to_owned(), json!({"drop": svc.cap_drop}));
    }
    if !sc.is_empty() {
        container.insert("securityContext".to_owned(), Value::Object(sc));
    }

    let mut pod_spec = Map::new();
    pod_spec.insert(
        "containers".to_owned(),
        Value::Array(vec![Value::Object(container)]),
    );
    pod_spec.insert(
        "restartPolicy".to_owned(),
        json!(if for_deployment {
            "Always"
        } else {
            svc.restart.as_k8s_pod()
        }),
    );
    if !volumes.is_empty() {
        pod_spec.insert("volumes".to_owned(), Value::Array(volumes));
    }
    Value::Object(pod_spec)
}

fn write_yaml_value(out: &mut String, val: &Value, indent: usize) {
    let pad = " ".repeat(indent);
    match val {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => out.push_str(&yaml_scalar(s)),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
            } else {
                for (idx, item) in items.iter().enumerate() {
                    if idx > 0 {
                        out.push('\n');
                    }
                    out.push_str(&pad);
                    out.push_str("- ");
                    match item {
                        Value::Object(map) if !map.is_empty() => {
                            for (mi, (k, v)) in map.iter().enumerate() {
                                if mi > 0 {
                                    out.push('\n');
                                    out.push_str(&pad);
                                    out.push_str("  ");
                                }
                                let _ = write!(out, "{k}:");
                                write_yaml_field_value(out, v, indent + 4);
                            }
                        }
                        Value::Array(sub) if !sub.is_empty() => {
                            out.push('\n');
                            write_yaml_value(out, item, indent + 2);
                        }
                        _ => write_yaml_value(out, item, indent + 2),
                    }
                }
            }
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
            } else {
                for (idx, (k, v)) in map.iter().enumerate() {
                    if idx > 0 {
                        out.push('\n');
                    }
                    out.push_str(&pad);
                    let _ = write!(out, "{k}:");
                    write_yaml_field_value(out, v, indent + 2);
                }
            }
        }
    }
}

fn write_yaml_field_value(out: &mut String, val: &Value, indent: usize) {
    match val {
        Value::Object(m) if !m.is_empty() => {
            out.push('\n');
            write_yaml_value(out, val, indent);
        }
        Value::Array(a) if !a.is_empty() => {
            out.push('\n');
            write_yaml_value(out, val, indent);
        }
        _ => {
            out.push(' ');
            write_yaml_value(out, val, indent);
        }
    }
}

// A NodePort Service allocates a host port for every entry, including
// entries without an explicit nodePort. Keep internal listeners separate.
fn k8s_services(
    svc: &ServiceSpec,
    extra_names: &mut impl Iterator<Item = String>,
    docs: &mut Vec<Value>,
) {
    let mut cluster = Vec::new();
    let mut nodes = Vec::new();
    for p in &svc.ports {
        // A host-IP restriction lives on the Pod. A synthesized Service
        // would create a second listener not subject to that restriction.
        if p.host_ip.is_some() {
            continue;
        }
        let mut mapping = json!({
            "port": p.service_port.or(p.published).unwrap_or(p.target),
            "targetPort": p.target,
            "protocol": p.protocol.to_ascii_uppercase()
        });
        if p.service_port.is_some()
            && let Some(port) = p.published
        {
            if let Some(fields) = mapping.as_object_mut() {
                fields.insert("nodePort".to_owned(), json!(port));
            }
            nodes.push(mapping);
        } else {
            cluster.push(mapping);
        }
    }
    let split = !cluster.is_empty() && !nodes.is_empty();
    for (kind, ports) in [("ClusterIP", cluster), ("NodePort", nodes)] {
        if ports.is_empty() {
            continue;
        }
        let name = if split && kind == "NodePort" {
            extra_names.next().unwrap_or_else(|| svc.id.clone())
        } else {
            svc.id.clone()
        };
        docs.push(json!({
            "apiVersion":"v1","kind":"Service","metadata":{"name":name},
            "spec":{"type":kind,"selector":{"app":svc.id},"ports":ports}
        }));
    }
}

fn emit_k8s(spec: &WorkloadSpec) -> Vec<u8> {
    let mut docs: Vec<Value> = Vec::new();
    for (name, entries) in &spec.config_handles {
        docs.push(json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": {"name": name},
            "data": entries,
        }));
    }
    for sec in &spec.secret_handles {
        // Handle-only metadata stub; never emit data/stringData.
        docs.push(json!({
            "apiVersion": "v1",
            "kind": "Secret",
            "metadata": {
                "name": sec,
                "annotations": {"io.critx.material": "handles-only"}
            }
        }));
    }
    let mut extra_names = (1..=MAX_SERVICES * 2)
        .map(|id| format!("node-ports-{id}"))
        .filter(|name| !spec.services.iter().any(|svc| svc.id == *name));
    for svc in &spec.services {
        let mut meta = Map::new();
        meta.insert("name".to_owned(), json!(svc.id));
        if !svc.depends_on.is_empty() {
            let dep_csv = svc
                .depends_on
                .iter()
                .map(|d| format!("{}:{}", d.service, d.condition.as_str()))
                .collect::<Vec<_>>()
                .join(",");
            meta.insert(
                "annotations".to_owned(),
                json!({"io.critx.depends-on": dep_csv}),
            );
        }
        let mut deploy_spec = Map::new();
        deploy_spec.insert("replicas".to_owned(), json!(svc.replicas));
        deploy_spec.insert(
            "selector".to_owned(),
            json!({"matchLabels": {"app": svc.id}}),
        );
        if let Some(up) = &svc.update {
            deploy_spec.insert(
                "strategy".to_owned(),
                json!({
                    "type": "RollingUpdate",
                    "rollingUpdate": {
                        "maxSurge": up.max_surge,
                        "maxUnavailable": up.max_unavailable
                    }
                }),
            );
        }
        deploy_spec.insert(
            "template".to_owned(),
            json!({
                "metadata": {"labels": {"app": svc.id}},
                "spec": build_k8s_pod_spec(svc, true)
            }),
        );
        docs.push(json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": Value::Object(meta),
            "spec": Value::Object(deploy_spec)
        }));
        k8s_services(svc, &mut extra_names, &mut docs);
    }
    let mut out = String::new();
    for (idx, doc) in docs.iter().enumerate() {
        if idx > 0 {
            out.push_str("---\n");
        }
        write_yaml_value(&mut out, doc, 0);
        out.push('\n');
    }
    out.into_bytes()
}

fn emit_pod_extended(spec: &WorkloadSpec) -> Result<Vec<u8>> {
    let svc = spec.services.first().ok_or_else(|| {
        invalid(
            "services_count",
            "Pod projection requires at least one service",
        )
    })?;
    let pod = json!({
        "apiVersion": "v1",
        "kind": "Pod",
        "metadata": {"name": svc.id},
        "spec": build_k8s_pod_spec(svc, false)
    });
    let mut bytes = serde_json::to_vec_pretty(&pod)
        .map_err(|_err| defect("serialize", "Cannot serialize Pod JSON"))?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn nixos_extra_options(svc: &ServiceSpec) -> Vec<String> {
    let mut opts = Vec::new();
    // dependsOn expresses startup order, not health or completion. Retain the
    // stronger source obligation for review without inventing a systemd gate.
    let mut label = String::new();
    for dep in svc.depends_on.iter().filter(|d| d.condition.is_gate()) {
        if label.is_empty() {
            label.push_str("--label=io.critx.depends-on=");
        } else {
            label.push(',');
        }
        let _ = write!(label, "{}:{}", dep.service, dep.condition.as_str());
    }
    if !label.is_empty() {
        opts.push(label);
    }
    for p in svc.ports.iter().filter(|p| p.published.is_none()) {
        opts.push(format!("--expose={}", format_port_short(p)));
    }
    if svc.read_only_rootfs {
        opts.push("--read-only".to_owned());
    }
    if svc.no_new_privileges {
        opts.push("--security-opt=no-new-privileges".to_owned());
    }
    for cap in &svc.cap_drop {
        opts.push(format!("--cap-drop={cap}"));
    }
    if let Some(cpus) = &svc.limits.cpus {
        opts.push(format!("--cpus={cpus}"));
    }
    if let Some(mem) = &svc.limits.memory {
        opts.push(format!("--memory={mem}"));
    }
    for m in &svc.mounts {
        if m.kind == MountKind::Tmpfs {
            opts.push(format!("--tmpfs={}", m.target));
        }
    }
    if let Some(hc) = &svc.healthcheck {
        let cmd_str = match &hc.action {
            ProbeAction::Exec { command } => command
                .iter()
                .map(|w| quote_shell_word(w))
                .collect::<Vec<_>>()
                .join(" "),
            ProbeAction::HttpGet { path, port, scheme } => {
                format!(
                    "curl -fsS {}://127.0.0.1:{port}{path}",
                    scheme.to_ascii_lowercase()
                )
            }
            ProbeAction::TcpSocket { port } => format!("nc -z 127.0.0.1 {port}"),
        };
        opts.push(format!("--health-cmd={cmd_str}"));
        if let Some(iv) = &hc.interval {
            opts.push(format!("--health-interval={iv}"));
        }
        if let Some(to) = &hc.timeout {
            opts.push(format!("--health-timeout={to}"));
        }
        if let Some(rt) = hc.retries {
            opts.push(format!("--health-retries={rt}"));
        }
        if let Some(sp) = &hc.start_period {
            opts.push(format!("--health-start-period={sp}"));
        }
    }
    opts
}

// None selects the container dependsOn shorthand, which implies both
// after and requires. Native unit relations must stay out of that shorthand.
fn nixos_providers(svc: &ServiceSpec, relation: Option<DependencyCondition>) -> BTreeSet<&str> {
    svc.depends_on
        .iter()
        .filter(|d| match d.condition {
            DependencyCondition::ServiceStarted
            | DependencyCondition::ServiceHealthy
            | DependencyCondition::ServiceCompletedSuccessfully => {
                relation != Some(DependencyCondition::UnitWants)
            }
            native => Some(native) == relation,
        })
        .map(|d| d.service.as_str())
        .collect()
}

fn nixos_unit_relations(svc: &ServiceSpec) -> impl Iterator<Item = (&'static str, Vec<String>)> {
    NIXOS_RELATIONS
        .into_iter()
        .filter_map(move |(key, condition)| {
            let units: Vec<_> = nixos_providers(svc, Some(condition))
                .into_iter()
                .map(|id| format!("podman-{id}.service"))
                .collect();
            (!units.is_empty()).then_some((key, units))
        })
}

// Only generated options reach this writer. Attribute names in environment
// maps are data; quote them and keep literal interpolation markers inert.
fn write_nix_option(out: &mut String, value: &Value) {
    match value {
        Value::Array(values) => {
            out.push_str("[ ");
            for item in values {
                write_nix_option(out, item);
                out.push(' ');
            }
            out.push(']');
        }
        Value::Object(entries) => {
            out.push_str("{\n");
            for (key, item) in entries {
                let _ = write!(out, "          {} = ", yaml_scalar(key));
                write_nix_option(out, item);
                out.push_str(";\n");
            }
            out.push_str("        }");
        }
        Value::String(s) => {
            let quoted = yaml_scalar(s);
            if quoted.contains("${") {
                out.push_str(&quoted.replace("${", "\\${"));
            } else {
                out.push_str(&quoted);
            }
        }
        _ => {
            let _ = write!(out, "{value}");
        }
    }
}

fn finish_nix_module(nix: &mut String, services: &Map<String, Value>) {
    nix.push_str("    };\n  };\n");
    if !services.is_empty() {
        nix.push_str("  systemd.services = {\n");
        for (unit, service) in services {
            if let Some(options) = service.as_object() {
                for (key, value) in options {
                    let _ = write!(nix, "    {}.{key} = ", yaml_scalar(unit));
                    write_nix_option(nix, value);
                    nix.push_str(";\n");
                }
            }
        }
        nix.push_str("  };\n");
    }
    nix.push_str("}\n");
}

fn emit_nixos_extended(spec: &WorkloadSpec, mut module: Option<&mut String>) -> Result<Vec<u8>> {
    if let Some(nix) = &mut module {
        nix.push_str(concat!(
            "# Review candidate only. No Nix evaluation performed.\n",
            "{\n  virtualisation.oci-containers = {\n    backend = \"podman\";\n    containers = {\n"
        ));
    }
    let mut containers = Map::new();
    let mut systemd_services = Map::new();
    for svc in &spec.services {
        let mut obj = Map::new();
        obj.insert("autoStart".to_owned(), json!(svc.restart.auto_starts()));
        obj.insert("image".to_owned(), json!(svc.image));
        if let Some(ep) = &svc.entrypoint {
            obj.insert("entrypoint".to_owned(), Value::String(join_shell_words(ep)));
        }
        if !svc.args.is_empty() {
            obj.insert("cmd".to_owned(), json!(svc.args));
        }
        if let Some(wd) = &svc.working_dir {
            obj.insert("workdir".to_owned(), json!(wd));
        }
        if let Some(user) = svc.user.as_ref().and_then(format_user_spec) {
            obj.insert("user".to_owned(), Value::String(user));
        }
        let mut env_map = Map::new();
        for (k, v) in &svc.env {
            if let EnvSource::Literal { value } = v {
                env_map.insert(k.clone(), json!(value));
            }
        }
        if !env_map.is_empty() {
            obj.insert("environment".to_owned(), Value::Object(env_map));
        }
        if !svc.env_files.is_empty() {
            obj.insert("environmentFiles".to_owned(), json!(svc.env_files));
        }
        if svc.ports.iter().any(|p| p.published.is_some()) {
            let plist: Vec<String> = svc
                .ports
                .iter()
                .filter(|p| p.published.is_some())
                .map(format_port_short)
                .collect();
            obj.insert("ports".to_owned(), json!(plist));
        }
        let vlist: Vec<String> = svc
            .mounts
            .iter()
            .filter(|m| m.kind != MountKind::Tmpfs)
            .map(|m| {
                let src = m.source.as_deref().unwrap_or("data");
                let ro = if m.read_only { ":ro" } else { "" };
                format!("{src}:{}{ro}", m.target)
            })
            .collect();
        if !vlist.is_empty() {
            obj.insert("volumes".to_owned(), json!(vlist));
        }
        let deps = nixos_providers(svc, None);
        if !deps.is_empty() {
            obj.insert("dependsOn".to_owned(), json!(deps));
        }
        let extra = nixos_extra_options(svc);
        if !extra.is_empty() {
            obj.insert("extraOptions".to_owned(), json!(extra));
        }
        if let Some(nix) = &mut module {
            let _ = writeln!(nix, "      {} = {{", yaml_scalar(&svc.id));
            for (key, value) in &obj {
                let _ = write!(nix, "        {key} = ");
                write_nix_option(nix, value);
                nix.push_str(";\n");
            }
            nix.push_str("      };\n");
        }
        containers.insert(svc.id.clone(), Value::Object(obj));
        if svc.restart != RestartPolicy::No || !svc.depends_on.is_empty() {
            let mut service = Map::new();
            if svc.restart != RestartPolicy::No {
                service.insert(
                    "serviceConfig".to_owned(),
                    json!({"Restart":svc.restart.as_systemd()}),
                );
            }
            for (key, units) in nixos_unit_relations(svc) {
                service.insert(key.to_owned(), json!(units));
            }
            systemd_services.insert(format!("podman-{}", svc.id), Value::Object(service));
        }
    }
    if let Some(nix) = module {
        finish_nix_module(nix, &systemd_services);
    }
    let mut root = Map::new();
    root.insert("backend".to_owned(), json!("podman"));
    root.insert("containers".to_owned(), Value::Object(containers));
    if !systemd_services.is_empty() {
        let mut systemd = Map::new();
        systemd.insert("services".to_owned(), Value::Object(systemd_services));
        root.insert("systemd".to_owned(), Value::Object(systemd));
    }
    let mut json_bytes = serde_json::to_vec_pretty(&Value::Object(root))
        .map_err(|_err| defect("serialize", "Cannot serialize NixOS JSON"))?;
    json_bytes.push(b'\n');
    Ok(json_bytes)
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: emits complete multi-section Podman Quadlet systemd unit files"
)]
fn emit_quadlet_extended(spec: &WorkloadSpec) -> Vec<u8> {
    let mut out = String::new();
    let multi = spec.services.len() > 1;
    for (idx, svc) in spec.services.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if multi {
            let _ = writeln!(out, "# --- unit: {}.container ---", svc.id);
        }
        out.push_str("[Unit]\n");
        let _ = writeln!(out, "Description=Offline review unit for {}", svc.id);
        // A Compose dependency selects and orders its provider. Native
        // systemd directives contribute only their own relation.
        for directive in ["After", "Requires", "Wants"] {
            let units = svc
                .depends_on
                .iter()
                .filter(|d| match d.condition {
                    DependencyCondition::UnitAfter => directive == "After",
                    DependencyCondition::UnitRequires => directive == "Requires",
                    DependencyCondition::UnitWants => directive == "Wants",
                    _ => directive != "Wants",
                })
                .map(|d| format!("{}.service", d.service))
                .collect::<Vec<_>>();
            if !units.is_empty() {
                let _ = writeln!(out, "{directive}={}", units.join(" "));
            }
        }
        out.push_str("\n[Container]\n");
        let _ = writeln!(out, "ContainerName={}", svc.id);
        let _ = writeln!(out, "Image={}", svc.image);
        let _ = writeln!(out, "Label=io.critx.workload={}", svc.id);
        if let Some(ep) = &svc.entrypoint {
            let _ = writeln!(out, "Entrypoint={}", join_shell_words(ep));
        }
        if !svc.args.is_empty() {
            let _ = writeln!(out, "Exec={}", join_shell_words(&svc.args));
        }
        if let Some(wd) = &svc.working_dir {
            let _ = writeln!(out, "WorkingDir={wd}");
        }
        if let Some(u) = &svc.user {
            if let Some(usr) = &u.user {
                let _ = writeln!(out, "User={usr}");
            }
            if let Some(grp) = &u.group {
                let _ = writeln!(out, "Group={grp}");
            }
        }
        for (k, v) in &svc.env {
            if let EnvSource::Literal { value } = v {
                let _ = writeln!(out, "Environment={k}={value}");
            }
        }
        for ef in &svc.env_files {
            let _ = writeln!(out, "EnvironmentFile={ef}");
        }
        for sec in &svc.secret_handles {
            let _ = writeln!(out, "Secret={sec}");
        }
        for p in &svc.ports {
            let key = if p.scope == PortScope::Host {
                "PublishPort"
            } else {
                "ExposeHostPort"
            };
            let _ = writeln!(out, "{key}={}", format_port_short(p));
        }
        for m in &svc.mounts {
            if m.kind == MountKind::Tmpfs {
                let _ = writeln!(out, "Tmpfs={}", m.target);
            } else {
                let src = m.source.as_deref().unwrap_or("data");
                let ro = if m.read_only { ":ro" } else { "" };
                let _ = writeln!(out, "Volume={src}:{}{ro}", m.target);
            }
        }
        if svc.read_only_rootfs {
            out.push_str("ReadOnly=true\n");
        }
        if svc.no_new_privileges {
            out.push_str("NoNewPrivileges=true\n");
        }
        for cap in &svc.cap_drop {
            let _ = writeln!(out, "DropCapability={cap}");
        }
        if let Some(hc) = &svc.healthcheck {
            let cmd = match &hc.action {
                ProbeAction::Exec { command } => command
                    .iter()
                    .map(|w| quote_shell_word(w))
                    .collect::<Vec<_>>()
                    .join(" "),
                ProbeAction::HttpGet { path, port, scheme } => {
                    format!(
                        "curl -fsS {}://127.0.0.1:{port}{path}",
                        scheme.to_ascii_lowercase()
                    )
                }
                ProbeAction::TcpSocket { port } => format!("nc -z 127.0.0.1 {port}"),
            };
            let _ = writeln!(out, "HealthCmd={cmd}");
            if let Some(iv) = &hc.interval {
                let _ = writeln!(out, "HealthInterval={iv}");
            }
            if let Some(to) = &hc.timeout {
                let _ = writeln!(out, "HealthTimeout={to}");
            }
            if let Some(rt) = hc.retries {
                let _ = writeln!(out, "HealthRetries={rt}");
            }
            if let Some(sp) = &hc.start_period {
                let _ = writeln!(out, "HealthStartPeriod={sp}");
            }
            out.push_str("Notify=healthy\n");
        }
        let mut podman_args = Vec::new();
        if let Some(cpus) = &svc.limits.cpus {
            podman_args.push(format!("--cpus={cpus}"));
        }
        if let Some(mem) = &svc.limits.memory {
            podman_args.push(format!("--memory={mem}"));
        }
        if !podman_args.is_empty() {
            let _ = writeln!(out, "PodmanArgs={}", podman_args.join(" "));
        }
        out.push_str("\n[Service]\n");
        let _ = writeln!(out, "Restart={}", svc.restart.as_systemd());
        if svc.restart.auto_starts() {
            out.push_str("\n[Install]\nWantedBy=multi-user.target\n");
        }
    }
    out.into_bytes()
}

/// Detect host port collisions across all services in a specification.
#[must_use]
pub fn detect_port_conflicts(spec: &WorkloadSpec) -> Vec<Value> {
    let mut seen: Vec<(String, Option<String>, u16, String)> = Vec::new();
    let mut conflicts = Vec::new();
    for svc in &spec.services {
        for p in &svc.ports {
            let Some(pub_port) = p.published.filter(|_| p.scope == PortScope::Host) else {
                continue;
            };
            let norm_ip = p.host_ip.as_deref().filter(|ip| *ip != "0.0.0.0");
            for (other_svc, other_ip, other_port, other_proto) in &seen {
                if *other_port == pub_port && *other_proto == p.protocol {
                    let ip_overlaps = match (norm_ip, other_ip.as_deref()) {
                        (None, _) | (_, None) => true,
                        (Some(a), Some(b)) => a == b,
                    };
                    if ip_overlaps {
                        conflicts.push(json!({
                            "services": [other_svc, svc.id],
                            "published_port": pub_port,
                            "protocol": p.protocol,
                            "reason": "duplicate published host port"
                        }));
                    }
                }
            }
            seen.push((
                svc.id.clone(),
                norm_ip.map(str::to_owned),
                pub_port,
                p.protocol.clone(),
            ));
        }
    }
    conflicts
}

/// Detect duplicate mount targets within a service and concurrent writable host/volume conflicts across services.
#[must_use]
pub fn detect_mount_conflicts(spec: &WorkloadSpec) -> Vec<Value> {
    let mut conflicts = Vec::new();
    let mut writable_sources: BTreeMap<String, String> = BTreeMap::new();
    for svc in &spec.services {
        let mut targets = BTreeSet::new();
        for m in &svc.mounts {
            if !targets.insert(m.target.clone()) {
                conflicts.push(json!({
                    "service": svc.id,
                    "target": m.target,
                    "reason": "duplicate mount target path in service"
                }));
            }
            if !m.read_only
                && matches!(m.kind, MountKind::Bind | MountKind::Volume)
                && let Some(src) = &m.source
            {
                if let Some(other) = writable_sources.get(src)
                    && other != &svc.id
                {
                    conflicts.push(json!({
                        "services": [other, svc.id],
                        "source": src,
                        "reason": "multiple services mount the same source read-write"
                    }));
                } else {
                    writable_sources.insert(src.clone(), svc.id.clone());
                }
            }
        }
    }
    conflicts
}

/// Compute formal rollout availability properties per service (`OrchestratorRollout.lean`).
#[must_use]
pub fn rollout_availability(spec: &WorkloadSpec) -> Vec<RolloutAvailability> {
    spec.services
        .iter()
        .map(|svc| {
            let desired = svc.replicas;
            let (surge, floor) = if let Some(up) = &svc.update {
                (up.max_surge, desired.saturating_sub(up.max_unavailable))
            } else if desired > 1 {
                (1, desired)
            } else {
                // Single-slot host update without surge: slot = <1, 0, 0> (mandatory_gap).
                (0, 0)
            };
            let deadlocked = desired > 0 && surge == 0 && floor >= desired;
            let feasible = floor <= desired && (surge > 0 || floor < desired);
            let single_slot_gap = desired > 0 && surge == 0 && floor == 0;
            let full_overlap_hosts = desired.saturating_add(surge);
            let convergence_steps = feasible.then(|| desired.saturating_mul(3));
            RolloutAvailability {
                service: svc.id.clone(),
                desired,
                surge,
                floor,
                feasible,
                single_slot_gap,
                deadlocked,
                full_overlap_hosts,
                convergence_steps,
            }
        })
        .collect()
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: computes complete 4-tier per-field disposition ledger across all target capabilities"
)]
fn build_dispositions(
    spec: &WorkloadSpec,
    from: SpecFormat,
    to: SpecFormat,
    port_conflicts: &[Value],
    mount_conflicts: &[Value],
) -> Value {
    let mut preserved = Vec::new();
    let mut reconstructed = Vec::new();
    let mut context_only = Vec::new();
    let mut blocked = Vec::new();

    let single_host = to.is_single_host();

    for conflict in port_conflicts {
        blocked.push(json!({
            "service": conflict.pointer("/services/0").and_then(Value::as_str).unwrap_or("stack"),
            "field": "ports",
            "reason": conflict.get("reason").and_then(Value::as_str).unwrap_or("port conflict")
        }));
    }
    for conflict in mount_conflicts {
        let svc = conflict
            .get("service")
            .and_then(Value::as_str)
            .or_else(|| conflict.pointer("/services/0").and_then(Value::as_str))
            .unwrap_or("stack");
        blocked.push(json!({
            "service": svc,
            "field": "mounts",
            "reason": conflict.get("reason").and_then(Value::as_str).unwrap_or("mount conflict")
        }));
    }

    if to == SpecFormat::Pod && spec.services.len() > 1 {
        blocked.push(json!({
            "service": "stack",
            "field": "services",
            "reason": format!(
                "single-Pod profile cannot represent {} independent services; target k8s, compose, nixos, quadlet, ansible, terraform, puppet, chef, or salt",
                spec.services.len()
            )
        }));
    }

    for svc in &spec.services {
        preserved.push(json!({
            "service": svc.id,
            "field": "image",
            "detail": "SHA-256 pinned image reference"
        }));
        if svc.entrypoint.is_some() {
            if matches!(to, SpecFormat::Nixos | SpecFormat::Ansible) {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "entrypoint",
                    "condition": "joined into string entrypoint option for target schema"
                }));
            } else {
                preserved.push(json!({
                    "service": svc.id,
                    "field": "entrypoint",
                    "detail": "explicit container entrypoint"
                }));
            }
        }
        if !svc.args.is_empty() {
            preserved.push(json!({
                "service": svc.id,
                "field": "args",
                "detail": format!("{} command arguments", svc.args.len())
            }));
        }
        if svc.working_dir.is_some() {
            preserved.push(json!({
                "service": svc.id,
                "field": "working_dir",
                "detail": "working directory path"
            }));
        }
        if svc.user.is_some() {
            preserved.push(json!({
                "service": svc.id,
                "field": "user",
                "detail": "container execution user/group"
            }));
        }
        if !svc.env.is_empty() {
            let has_handles = svc
                .env
                .values()
                .any(|v| !matches!(v, EnvSource::Literal { .. }));
            preserved.push(json!({
                "service": svc.id,
                "field": "environment",
                "detail": format!("{} public environment entries", svc.env.len())
            }));
            if has_handles && !matches!(to, SpecFormat::K8s | SpecFormat::Pod) {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "environment.handles",
                    "condition": "Kubernetes valueFrom handles require host Secret=/EnvironmentFile= binding on non-Kubernetes targets"
                }));
            }
        }
        if !svc.ports.is_empty() {
            if to == SpecFormat::K8s {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "ports",
                    "condition": "split into Deployment containerPort and Service port/targetPort"
                }));
            } else if svc
                .ports
                .iter()
                .any(|p| p.scope == PortScope::ClusterService)
            {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "ports",
                    "condition": "ClusterIP routing is lost. Only the internal container listener is exposed. No host port is published for the Service."
                }));
            } else {
                preserved.push(json!({
                    "service": svc.id,
                    "field": "ports",
                    "detail": format!("{} port mappings", svc.ports.len())
                }));
            }
        }
        if !svc.mounts.is_empty() {
            if matches!(to, SpecFormat::K8s | SpecFormat::Pod) {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "mounts",
                    "condition": "mapped to volumeMounts and Pod volumes (PVC/hostPath/emptyDir/configMap/secret)"
                }));
            } else {
                preserved.push(json!({
                    "service": svc.id,
                    "field": "mounts",
                    "detail": format!("{} filesystem mounts", svc.mounts.len())
                }));
            }
        }
        if svc.healthcheck.is_some() {
            if matches!(to, SpecFormat::K8s | SpecFormat::Pod) {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "healthcheck",
                    "condition": "projected to readinessProbe with equivalent command and timings"
                }));
            } else if to == SpecFormat::Nixos {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "healthcheck",
                    "condition": "encoded as Podman --health-* flags in extraOptions"
                }));
            } else {
                preserved.push(json!({
                    "service": svc.id,
                    "field": "healthcheck",
                    "detail": "native container healthcheck directives"
                }));
            }
        }
        if svc.read_only_rootfs || svc.no_new_privileges || !svc.cap_drop.is_empty() {
            if to == SpecFormat::Nixos {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "hardening",
                    "condition": "projected into extraOptions (--read-only, --cap-drop, --security-opt=no-new-privileges)"
                }));
            } else {
                preserved.push(json!({
                    "service": svc.id,
                    "field": "hardening",
                    "detail": "read-only rootfs, no-new-privileges, and capability drops"
                }));
            }
        }
        if svc.limits.cpus.is_some() || svc.limits.memory.is_some() {
            if matches!(to, SpecFormat::Quadlet | SpecFormat::Nixos) {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "resources.limits",
                    "condition": "projected into Podman --cpus/--memory flags"
                }));
            } else {
                preserved.push(json!({
                    "service": svc.id,
                    "field": "resources.limits",
                    "detail": "CPU and memory limits"
                }));
            }
        }
        if to == SpecFormat::K8s && svc.restart != RestartPolicy::Always {
            reconstructed.push(json!({
                "service": svc.id,
                "field": "restart",
                "condition": format!(
                    "Kubernetes Deployments enforce restartPolicy: Always. The source policy is {}.",
                    svc.restart.as_compose()
                )
            }));
        } else if svc.restart != RestartPolicy::No {
            if to == SpecFormat::Nixos {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "restart",
                    "condition": "projected to autoStart and systemd.services.podman-<id>.serviceConfig.Restart"
                }));
            } else {
                preserved.push(json!({
                    "service": svc.id,
                    "field": "restart",
                    "detail": format!("restart policy {}", svc.restart.as_compose())
                }));
            }
        }
        if !svc.depends_on.is_empty() {
            if to == SpecFormat::Pod {
                blocked.push(json!({
                    "service": svc.id,
                    "field": "depends_on",
                    "reason": "standalone Pod cannot express inter-service startup dependencies"
                }));
            } else if to == SpecFormat::Compose
                && svc.depends_on.iter().any(|d| {
                    d.condition.membership_only() || d.condition == DependencyCondition::UnitAfter
                })
            {
                let adds_order = svc.depends_on.iter().any(|dep| {
                    dep.condition.membership_only()
                        && !svc.depends_on.iter().any(|other| {
                            other.service == dep.service && !other.condition.membership_only()
                        })
                });
                reconstructed.push(json!({
                    "service": svc.id, "field": "depends_on",
                    "condition": if adds_order {
                        "Compose service_started adds startup precedence to membership-only unit dependencies"
                    } else {
                        "Compose service_started selects and orders the provider, combining systemd unit relations"
                    }
                }));
            } else if to == SpecFormat::Nixos
                && svc.depends_on.iter().any(|d| d.condition.is_gate())
            {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "depends_on",
                    "condition": "dependsOn orders startup; the io.critx.depends-on label records health or completion gates but systemd does not enforce them"
                }));
            } else if to == SpecFormat::Quadlet {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "depends_on",
                    "condition": "mapped to [Unit] After=/Requires= with Notify=healthy when healthchecked"
                }));
            } else if to == SpecFormat::K8s {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "depends_on",
                    "condition": "recorded in io.critx.depends-on annotation; Kubernetes controllers do not enforce start order without initContainers"
                }));
            } else if matches!(
                to,
                SpecFormat::Ansible
                    | SpecFormat::Terraform
                    | SpecFormat::Puppet
                    | SpecFormat::Chef
                    | SpecFormat::Salt
            ) {
                reconstructed.push(json!({
                    "service": svc.id,
                    "field": "depends_on",
                    "condition": "projected to target CM/IaC ordering (depends_on/require/subscribes/notify) plus io.critx.depends-on condition label"
                }));
            } else {
                preserved.push(json!({
                    "service": svc.id,
                    "field": "depends_on",
                    "detail": format!("{} service dependencies", svc.depends_on.len())
                }));
            }
        }
        if svc.replicas > 1 {
            if single_host {
                blocked.push(json!({
                    "service": svc.id,
                    "field": "replicas",
                    "reason": format!(
                        "replicas={} cannot be satisfied by single-host target {}",
                        svc.replicas,
                        to.as_str()
                    )
                }));
            } else {
                preserved.push(json!({
                    "service": svc.id,
                    "field": "replicas",
                    "detail": format!("{} replicas", svc.replicas)
                }));
            }
        }
        if let Some(up) = &svc.update {
            let needs_surge = up.max_surge > 0 && (svc.replicas > 1 || up.max_unavailable == 0);
            if single_host && needs_surge {
                blocked.push(json!({
                    "service": svc.id,
                    "field": "update",
                    "reason": format!(
                        "zero-downtime rolling update (max_surge={}) cannot be satisfied by single-host target {}",
                        up.max_surge,
                        to.as_str()
                    )
                }));
            } else if !single_host {
                preserved.push(json!({
                    "service": svc.id,
                    "field": "update",
                    "detail": format!(
                        "max_surge={}, max_unavailable={}",
                        up.max_surge, up.max_unavailable
                    )
                }));
            }
        }
    }

    if !spec.networks.is_empty() && to != SpecFormat::Compose {
        context_only.push(json!({
            "service": "stack",
            "field": "networks",
            "detail": format!("{} Compose networks retained as context only on {}", spec.networks.len(), to.as_str())
        }));
    }
    if to == SpecFormat::Nixos {
        context_only.push(json!({
            "service": "stack",
            "field": "candidate.nix",
            "detail": "unevaluated Nix module supplement emitted beside candidate.nixos.json"
        }));
    }
    if from != to && to == SpecFormat::Quadlet {
        context_only.push(json!({
            "service": "stack",
            "field": "unit.description",
            "detail": "generated [Unit] Description= header for offline review"
        }));
    }

    json!({
        "preserved": preserved,
        "reconstructed": reconstructed,
        "context_only": context_only,
        "blocked": blocked
    })
}

/// Project an extended deployment manifest from `source` to `target` under `options`,
/// producing `critx.workload-review/2` with 4-tier dispositions and readback verification.
///
/// # Errors
/// Refuses missing attestations, invalid routes, malformed inputs, unpinned images, inline secrets,
/// or internal readback drift.
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: orchestrates parse, conflict check, dispositions, emit, readback verification, and receipt assembly"
)]
pub fn project_spec(
    source: SpecFormat,
    target: SpecFormat,
    input: &[u8],
    options: ProjectOptions,
) -> Result<SpecProjection> {
    if !options.projection_only {
        return Err(Error::invalid(
            "ack_projection_only_required",
            "Acknowledge the projection-only review boundary",
        ));
    }
    if !options.public_data {
        return Err(Error::invalid(
            "public_data_attestation_required",
            "Attest that every supplied value is public",
        ));
    }
    if source == target {
        return Err(Error::invalid(
            "directed_route",
            "Select two distinct profiles from compose, k8s, pod, nixos, quadlet, ansible, terraform, puppet, chef and salt",
        ));
    }

    let spec = parse_spec(source, input)?;
    let port_conflicts = detect_port_conflicts(&spec);
    let mount_conflicts = detect_mount_conflicts(&spec);
    let dispositions = build_dispositions(&spec, source, target, &port_conflicts, &mount_conflicts);
    let has_blocked = dispositions
        .get("blocked")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());

    let source_meta = json!({
        "format": source.as_str(),
        "bytes": input.len(),
        "sha256": sha256(input),
    });
    let services_summary: Vec<Value> = spec
        .services
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "image": s.image,
                "replicas": s.replicas,
                "ports": s.ports.len(),
                "mounts": s.mounts.len(),
                "has_healthcheck": s.healthcheck.is_some(),
                "read_only_rootfs": s.read_only_rootfs,
                "depends_on": s.depends_on.iter().map(|d| json!({"service": d.service, "condition": d.condition})).collect::<Vec<_>>(),
            })
        })
        .collect();
    let excluded = json!([
        "runtime equivalence",
        "deployment authorization",
        "image availability or integrity",
        "secret classification"
    ]);

    if has_blocked && !options.allow_loss {
        let receipt = json!({
            "format": REVIEW_FORMAT,
            "profile": SPEC_PROFILE,
            "decision": "blocked",
            "applied": false,
            "attestations": {"projection_only": true, "public_literals": true},
            "source": source_meta,
            "candidate": null,
            "supplement": null,
            "services": services_summary,
            "dispositions": dispositions,
            "checks": {
                "secret_screen_passed": true,
                "readback_equal": false,
                "port_conflicts": port_conflicts,
                "mount_conflicts": mount_conflicts
            },
            "excluded": excluded
        });
        return Ok(SpecProjection {
            blocked: true,
            candidate_name: target.candidate_name(),
            candidate: None,
            supplement: None,
            receipt,
        });
    }

    let (candidate, supplement) = match target {
        SpecFormat::Compose => (emit_compose(&spec), None),
        SpecFormat::K8s => (emit_k8s(&spec), None),
        SpecFormat::Pod => (emit_pod_extended(&spec)?, None),
        SpecFormat::Nixos => {
            let mut module = String::new();
            let json_bytes = emit_nixos_extended(&spec, Some(&mut module))?;
            (json_bytes, Some(module.into_bytes()))
        }
        SpecFormat::Quadlet => (emit_quadlet_extended(&spec), None),
        SpecFormat::Ansible => (ansible::emit_ansible(&spec), None),
        SpecFormat::Terraform => (terraform::emit_terraform(&spec), None),
        SpecFormat::Puppet => (puppet::emit_puppet(&spec), None),
        SpecFormat::Chef => (chef::emit_chef(&spec), None),
        SpecFormat::Salt => (salt::emit_salt(&spec), None),
    };

    // Readback verification: re-parse the emitted candidate through the target's own reader.
    let readback = parse_spec(target, &candidate).map_err(|_err| {
        defect(
            "projection_drift",
            "Generated candidate failed target readback validation",
        )
    })?;
    let expected_count = if target == SpecFormat::Pod {
        1
    } else {
        spec.services.len()
    };
    let matches_projection = readback.services.len() == expected_count
        && readback
            .services
            .iter()
            .zip(spec.services.iter())
            .all(|(got, want)| {
                got.id == want.id
                    && (target != SpecFormat::K8s || got.restart == RestartPolicy::Always)
                    && got.image == want.image
                    && got.entrypoint == want.entrypoint
                    && got.args == want.args
                    && want.env.iter().all(|(key, value)| {
                        !matches!(value, EnvSource::Literal { .. })
                            || got.env.get(key) == Some(value)
                    })
                    && got.read_only_rootfs == want.read_only_rootfs
            });
    if !matches_projection {
        return Err(defect(
            "projection_drift",
            "Target readback disagreed with source service declarations",
        ));
    }

    // A Deployment can match the projection while changing the source restart policy.
    let readback_equal = target != SpecFormat::K8s
        || spec
            .services
            .iter()
            .all(|svc| svc.restart == RestartPolicy::Always);
    let decision = if has_blocked {
        "partial-review-with-loss"
    } else {
        "projection-only-review"
    };
    let candidate_meta = json!({
        "format": target.as_str(),
        "name": target.candidate_name(),
        "bytes": candidate.len(),
        "sha256": sha256(&candidate),
    });
    let supplement_meta = supplement.as_ref().map(|extra| {
        json!({
            "name": "candidate.nix",
            "evaluated": false,
            "bytes": extra.len(),
            "sha256": sha256(extra),
        })
    });

    let receipt = json!({
        "format": REVIEW_FORMAT,
        "profile": SPEC_PROFILE,
        "decision": decision,
        "applied": false,
        "attestations": {"projection_only": true, "public_literals": true},
        "source": source_meta,
        "candidate": candidate_meta,
        "supplement": supplement_meta,
        "services": services_summary,
        "dispositions": dispositions,
        "checks": {
            "secret_screen_passed": true,
            "readback_equal": readback_equal,
            "port_conflicts": port_conflicts,
            "mount_conflicts": mount_conflicts
        },
        "excluded": excluded
    });

    Ok(SpecProjection {
        blocked: false,
        candidate_name: target.candidate_name(),
        candidate: Some(candidate),
        supplement,
        receipt,
    })
}

#[cfg(test)]
mod tests {
    use super::{ProjectOptions, Result, Screens, SpecFormat, project_spec};
    use serde_json::json;

    const COMPOSE: &str = "services:\n  app:\n    image: \"example.org/app@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\"\n";
    const OPTIONS: ProjectOptions = ProjectOptions {
        public_data: true,
        projection_only: true,
        allow_loss: false,
    };

    #[test]
    fn deployment_restart_changes_include_the_compose_default() -> Result<()> {
        for policy in [
            None,
            Some("no"),
            Some("on-failure"),
            Some("unless-stopped"),
            Some("always"),
        ] {
            let input = policy.map_or_else(
                || COMPOSE.to_owned(),
                |p| format!("{COMPOSE}    restart: \"{p}\"\n"),
            );
            let projection = project_spec(
                SpecFormat::Compose,
                SpecFormat::K8s,
                input.as_bytes(),
                OPTIONS,
            )?;
            assert!(projection.candidate.is_some());
            let receipt = &projection.receipt;
            let effective = policy.unwrap_or("no");
            assert_eq!(
                receipt.pointer("/checks/readback_equal"),
                Some(&json!(effective == "always"))
            );
            let changes = receipt.pointer("/dispositions/reconstructed");
            if effective == "always" {
                assert_eq!(changes, Some(&json!([])));
            } else {
                assert_eq!(
                    changes,
                    Some(&json!([{
                        "service": "app",
                        "field": "restart",
                        "condition": format!("Kubernetes Deployments enforce restartPolicy: Always. The source policy is {effective}.")
                    }]))
                );
            }
        }
        Ok(())
    }

    #[test]
    fn compose_and_quadlet_preserve_no_restart() -> Result<()> {
        let quadlet = project_spec(
            SpecFormat::Compose,
            SpecFormat::Quadlet,
            COMPOSE.as_bytes(),
            OPTIONS,
        )?;
        let bytes = quadlet.candidate.as_deref().unwrap_or_default();
        assert!(String::from_utf8_lossy(bytes).contains("Restart=no"));
        let compose = project_spec(SpecFormat::Quadlet, SpecFormat::Compose, bytes, OPTIONS)?;
        for projection in [&quadlet, &compose] {
            let receipt = &projection.receipt;
            assert_eq!(
                receipt.pointer("/checks/readback_equal"),
                Some(&json!(true))
            );
            assert_eq!(
                receipt.pointer("/dispositions/reconstructed"),
                Some(&json!([]))
            );
        }
        Ok(())
    }

    #[test]
    fn delimited_pwd_keys_are_screened_without_blocking_posix_pwd() {
        let Ok(screens) = Screens::compile() else {
            panic!("workload_spec regexes must compile");
        };
        for secret_key in [
            "DB_PWD",
            "MYSQL_PWD",
            "PUBLIC_PWD",
            "APP_PWD_HASH",
            "pwd_secret",
            "db.pwd",
        ] {
            assert!(
                screens.sensitive_key.is_match(secret_key),
                "{secret_key} must be screened"
            );
        }
        assert!(!screens.sensitive_key.is_match("PWD"));
        assert!(!screens.sensitive_key.is_match("WORKDIR"));
    }
}
