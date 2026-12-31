// SPDX-License-Identifier: Apache-2.0
//! Exact, offline projection of the `critx.public-workload/1` review profiles.

use crate::json::{Document, Kind, Member, Node};
use regen_core::contracts::{DiagnosticPhase, Disposition, Limits};
use regen_core::{BoundedBytes, Error, LimitRefusal, Quantity, Result, sha256};
use regex::Regex;
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::LazyLock;

/// Inclusive byte ceiling for a source in any of the three launch profiles.
pub const MAX_INPUT_BYTES: usize = 16_384;
const MAX_ENTRIES: usize = 16;
const PROFILE: &str = "critx.public-workload/1";
const QUADLET_LABEL: &str = "Label=io.critx.workload=";
const JSON_LIMITS: Limits = Limits {
    stream_bytes: MAX_INPUT_BYTES as u64,
    memory_bytes: 8 * 1024 * 1024,
    units: MAX_INPUT_BYTES as u64,
    depth: 8,
    ..Limits::bounded()
};

/// The four declared values, without platform-specific context.
#[derive(Debug, Eq, PartialEq)]
pub struct Workload {
    pub workload_id: String,
    pub image: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

/// An inert, source-bound candidate for review. No artifact was installed or evaluated.
#[derive(Debug)]
pub struct Projection {
    pub candidate_name: &'static str,
    pub candidate: Vec<u8>,
    /// `candidate.nix` when the selected target is NixOS.
    pub supplement: Option<Vec<u8>>,
    /// Serialize with [`canonical`] for the byte spelling of `receipt.json`.
    pub receipt: Value,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Pod,
    Nixos,
    Quadlet,
}

impl Format {
    fn named(name: &str) -> Option<Self> {
        match name {
            "pod" => Some(Self::Pod),
            "nixos" => Some(Self::Nixos),
            "quadlet" => Some(Self::Quadlet),
            _ => None,
        }
    }

    const fn candidate(self) -> &'static str {
        match self {
            Self::Pod => "candidate.pod.json",
            Self::Nixos => "candidate.nixos.json",
            Self::Quadlet => "candidate.container.review",
        }
    }
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    Error::invalid(code, message).in_phase(DiagnosticPhase::Input)
}

fn require(condition: bool, code: &'static str, message: &'static str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(invalid(code, message))
    }
}

fn defect(code: &'static str, message: &'static str) -> Error {
    Error::new(Disposition::ProviderError, code, message).in_phase(DiagnosticPhase::Comparison)
}

struct Literals {
    id: Regex,
    argument: Regex,
    env_name: Regex,
    env_value: Regex,
    dns_label: Regex,
    repository: Regex,
    sensitive: Regex,
}

impl Literals {
    fn compile() -> std::result::Result<Self, regex::Error> {
        Ok(Self {
            id: Regex::new(r"\A[a-z](?:[a-z0-9-]{0,30}[a-z0-9])?\z")?,
            argument: Regex::new(
                r"\A(?:[a-zA-Z0-9][a-zA-Z0-9._-]{0,63}|--[a-z][a-z0-9-]{0,30}(?:=[a-zA-Z0-9][a-zA-Z0-9._-]{0,62})?)\z",
            )?,
            env_name: Regex::new(r"\APUBLIC_[A-Z][A-Z0-9_]{0,31}\z")?,
            env_value: Regex::new(r"\A[a-zA-Z0-9][a-zA-Z0-9._-]{0,63}\z")?,
            dns_label: Regex::new(r"\A[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\z")?,
            repository: Regex::new(r"\A[a-z0-9]+(?:[._-][a-z0-9]+)*\z")?,
            sensitive: Regex::new(concat!(
                r"(?i-u:secret|password|passwd|passphrase|token|credential|private",
                r"|api[_-]?key|access[_-]?key|bearer|auth|cookie|(?:\A|[_=.-])(?:pass|key|pem|cert)(?:[_=.-]|\z)|(?:[_=.-]pwd(?:[_=.-]|\z)|\Apwd[_=.-]))",
            ))?,
        })
    }

    fn image(&self, image: &str) -> Result<()> {
        require(
            (1..=320).contains(&image.len()),
            "image_type_or_length",
            "Supply an image reference of 1–320 ASCII bytes",
        )?;
        let (location, _) = image
            .split_once("@sha256:")
            .filter(|&(_, digest)| {
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .ok_or_else(|| invalid("sha256_pin_required", "Supply a lowercase SHA-256 pin"))?;
        let (host, repositories) = location.split_once('/').unwrap_or((location, ""));
        let labels = host.split('.');
        require(
            host.len() <= 253
                && (2..=8).contains(&labels.clone().count())
                && labels.clone().all(|label| self.dns_label.is_match(label))
                && labels.last().is_some_and(|last| {
                    (2..=24).contains(&last.len()) && last.bytes().all(|b| b.is_ascii_lowercase())
                }),
            "explicit_dns_registry_required",
            "Supply an explicit dotted lowercase DNS registry without a port",
        )?;
        let mut components = repositories.split('/');
        require(
            location.len() <= 240
                && (1..=6).contains(&components.clone().count())
                && components.all(|part| part.len() <= 63 && self.repository.is_match(part)),
            "repository_syntax",
            "Supply 1–6 restricted lowercase repository components",
        )
    }
}

static LITERALS: LazyLock<std::result::Result<Literals, regex::Error>> =
    LazyLock::new(Literals::compile);

fn public_literal<'a>(
    value: Option<&'a str>,
    grammar: &Regex,
    code: &'static str,
    help: &'static str,
) -> Result<&'a str> {
    value
        .filter(|value| grammar.is_match(value))
        .ok_or_else(|| invalid(code, help))
}

fn launch<'a>(
    name: Option<&str>,
    image: Option<&str>,
    args: impl Iterator<Item = Option<&'a str>>,
    env: impl Iterator<Item = Result<(Option<&'a str>, Option<&'a str>)>>,
) -> Result<Workload> {
    let grammar = LITERALS.as_ref().map_err(|_| {
        defect(
            "workload_grammar",
            "Cannot initialize the workload literal grammar",
        )
    })?;
    let name = public_literal(
        name,
        &grammar.id,
        "logical_id",
        "Supply a restricted logical workload ID",
    )?;
    let image =
        image.ok_or_else(|| invalid("image_type_or_length", "Supply a pinned image string"))?;
    grammar.image(image)?;
    let not_sensitive = |value: &str| {
        require(
            !grammar.sensitive.is_match(value),
            "sensitive_name",
            "Use only public literals that pass the sensitive-data screen",
        )
    };
    let args = args
        .map(|arg| {
            let arg = public_literal(
                arg,
                &grammar.argument,
                "argument_literal",
                "Supply a restricted literal word or flag",
            )?;
            not_sensitive(arg)?;
            Ok(arg.to_owned())
        })
        .collect::<Result<Vec<_>>>()?;
    let mut environment = BTreeMap::new();
    let mut previous = None;
    let mut ordered = true;
    for pair in env {
        let (key, value) = pair?;
        let key = public_literal(
            key,
            &grammar.env_name,
            "public_name",
            "Use a restricted PUBLIC_ environment name",
        )?;
        let value = public_literal(
            value,
            &grammar.env_value,
            "public_value",
            "Use a restricted environment word",
        )?;
        not_sensitive(key)?;
        not_sensitive(value)?;
        require(
            !environment.contains_key(key),
            "duplicate_environment",
            "Use each public environment name once",
        )?;
        ordered &= previous.is_none_or(|last| last < key);
        previous = Some(key);
        environment.insert(key.to_owned(), value.to_owned());
    }
    require(
        ordered,
        "environment_order",
        "Sort public environment names in ascending order",
    )?;
    Ok(Workload {
        workload_id: name.to_owned(),
        image: image.to_owned(),
        args,
        env: environment,
    })
}

fn object<'n, 'a>(node: &'n Node<'a>) -> Option<&'n [Member<'a>]> {
    match &node.kind {
        Kind::Object(members) => Some(members),
        _ => None,
    }
}

fn array<'n, 'a>(node: &'n Node<'a>) -> Option<&'n [Node<'a>]> {
    match &node.kind {
        Kind::Array(values) => Some(values),
        _ => None,
    }
}

fn text<'n>(node: &'n Node<'_>) -> Option<&'n str> {
    match &node.kind {
        Kind::String(value) => Some(value.as_ref()),
        _ => None,
    }
}

fn fields<'n, 'a, const N: usize>(
    node: &'n Node<'a>,
    names: [&str; N],
) -> Result<[&'n Node<'a>; N]> {
    let members = object(node).ok_or_else(|| {
        invalid(
            "expected_object",
            "Supply a JSON object at the required field",
        )
    })?;
    let incorrect_fields = || {
        invalid(
            "unknown_or_missing_field",
            "Use exactly the fields of the selected workload profile",
        )
    };
    if members.len() != N {
        return Err(incorrect_fields());
    }
    let mut fields = [node; N];
    for (field, name) in fields.iter_mut().zip(names) {
        *field = &members
            .iter()
            .find(|member| member.key == name)
            .ok_or_else(incorrect_fields)?
            .value;
    }
    Ok(fields)
}

fn json_args<'n>(node: &'n Node<'_>) -> Result<impl Iterator<Item = Option<&'n str>> + 'n> {
    array(node)
        .filter(|args| (1..=MAX_ENTRIES).contains(&args.len()))
        .map(|args| args.iter().map(text))
        .ok_or_else(|| invalid("arguments_shape", "Supply an array of 1–16 arguments"))
}

fn pod(root: &Node<'_>) -> Result<Workload> {
    let [version, kind, metadata, spec] = fields(root, ["apiVersion", "kind", "metadata", "spec"])?;
    require(
        text(version) == Some("v1") && text(kind) == Some("Pod"),
        "pod_identity",
        "Select a v1 Pod",
    )?;
    let [name] = fields(metadata, ["name"])?;
    let [containers, restart] = fields(spec, ["containers", "restartPolicy"])?;
    require(
        text(restart) == Some("Never"),
        "pod_restart",
        "Set the Pod restart policy to Never",
    )?;
    let Some([container]) = array(containers) else {
        return Err(invalid("single_container", "Supply exactly one container"));
    };
    let [args, env, image, container_name] = fields(container, ["args", "env", "image", "name"])?;
    require(
        text(container_name) == Some("main"),
        "pod_container_name",
        "Name the sole Pod container main",
    )?;
    let env = array(env)
        .filter(|env| env.len() <= MAX_ENTRIES)
        .ok_or_else(|| {
            invalid(
                "environment_count",
                "Supply a list of 0–16 public environment entries",
            )
        })?;
    let pairs = env.iter().map(|row| {
        let [key, value] = fields(row, ["name", "value"])?;
        Ok((text(key), text(value)))
    });
    launch(text(name), text(image), json_args(args)?, pairs)
}

fn nixos(root: &Node<'_>) -> Result<Workload> {
    let [backend, containers] = fields(root, ["backend", "containers"])?;
    require(
        text(backend) == Some("podman"),
        "podman_backend_only",
        "Select the podman backend",
    )?;
    let Some([container]) = object(containers) else {
        return Err(invalid("single_container", "Supply exactly one container"));
    };
    let [auto, cmd, entrypoint, env, image] = fields(
        &container.value,
        ["autoStart", "cmd", "entrypoint", "environment", "image"],
    )?;
    require(
        matches!(auto.kind, Kind::Bool(false)),
        "autostart_forbidden",
        "Set autoStart to false",
    )?;
    require(
        matches!(entrypoint.kind, Kind::Null),
        "entrypoint_override",
        "Set entrypoint to null",
    )?;
    let env = object(env)
        .ok_or_else(|| invalid("environment_map", "Supply a public environment object"))?;
    require(
        env.len() <= MAX_ENTRIES,
        "environment_count",
        "Supply at most 16 public environment entries",
    )?;
    let pairs = env
        .iter()
        .map(|row| Ok((Some(row.key.as_ref()), text(&row.value))));
    launch(
        Some(container.key.as_ref()),
        text(image),
        json_args(cmd)?,
        pairs,
    )
}

fn directive<'a>(line: &'a str, prefix: &str) -> Result<&'a str> {
    line.strip_prefix(prefix).ok_or_else(|| {
        invalid(
            "quadlet_directive",
            "Use only the ordered directives of the Quadlet review profile",
        )
    })
}

fn quadlet(input: &str) -> Result<Workload> {
    let input = input
        .strip_suffix('\n')
        .filter(|text| !text.contains('\r'))
        .ok_or_else(|| invalid("lf_required", "Use LF line endings and a single final LF"))?;
    let mut lines = input.split('\n');
    let shape = || {
        invalid(
            "quadlet_shape",
            "Supply one Container section and 4–20 lines",
        )
    };
    if !(4..=4 + MAX_ENTRIES).contains(&lines.clone().count()) {
        return Err(shape());
    }
    let (Some("[Container]"), Some(image), Some(id), Some(exec)) =
        (lines.next(), lines.next(), lines.next(), lines.next())
    else {
        return Err(shape());
    };
    let image = directive(image, "Image=")?;
    let id = directive(id, QUADLET_LABEL)?;
    let args = directive(exec, "Exec=")?.split(' ');
    require(
        args.clone().count() <= MAX_ENTRIES,
        "arguments_shape",
        "Supply 1–16 single-space-separated arguments",
    )?;
    let pairs = lines.map(|line| {
        let (key, value) = directive(line, "Environment=")?
            .split_once('=')
            .ok_or_else(|| {
                invalid(
                    "environment_pair",
                    "Supply each environment entry as Environment=NAME=value",
                )
            })?;
        Ok((Some(key), Some(value)))
    });
    launch(Some(id), Some(image), args.map(Some), pairs)
}

fn contains_number(node: &Node<'_>) -> bool {
    match &node.kind {
        Kind::Number(_) => true,
        Kind::Array(values) => values.iter().any(contains_number),
        Kind::Object(members) => members.iter().any(|member| contains_number(&member.value)),
        _ => false,
    }
}

fn malformed() -> Error {
    invalid(
        "invalid_encoding_or_structure",
        "Supply well-formed ASCII in the selected workload profile",
    )
}

fn checked_json_error(error: Error) -> Error {
    // The shared reader can name duplicate members. Do not retain its message or input text.
    let mut redacted = if error.code == "duplicate_key" {
        invalid(
            "duplicate_key",
            "Use unique JSON member names, including after escape decoding",
        )
    } else if error.disposition == Disposition::LimitExceeded {
        let mut bounded = Error::limit("Use workload JSON within the fixed profile reading bounds")
            .with_code("invalid_encoding_or_structure")
            .in_phase(DiagnosticPhase::Input);
        bounded.refusal = error.refusal;
        bounded
    } else {
        malformed()
    };
    redacted.offset = error.offset;
    redacted
}

/// Read an exact canonical Pod JSON, NixOS selection JSON or Quadlet review definition.
///
/// # Errors
/// Refuses unknown profiles, out-of-bounds inputs, unsupported fields, noncanonical
/// spellings and disallowed literals without echoing any submitted value.
pub fn parse(format: &str, input: &[u8]) -> Result<Workload> {
    let format =
        Format::named(format).ok_or_else(|| invalid("format", "Select pod, nixos or quadlet"))?;
    parse_profile(format, input)
}

fn parse_profile(format: Format, input: &[u8]) -> Result<Workload> {
    let workload = decode(format, input)?;
    require(
        encode(format, &workload) == input,
        "noncanonical_bytes",
        "Supply the exact canonical spelling with a single trailing LF",
    )?;
    Ok(workload)
}

/// Decode a candidate for comparison, preserving structural and literal checks.
/// Callers must also compare its bytes to the canonical target before accepting it.
///
/// # Errors
/// Returns the same profile refusals as [`parse`] except for byte spelling.
pub fn parse_candidate(format: &str, input: &[u8]) -> Result<Workload> {
    let format =
        Format::named(format).ok_or_else(|| invalid("format", "Select pod, nixos or quadlet"))?;
    decode(format, input)
}

fn decode(format: Format, input: &[u8]) -> Result<Workload> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(Error::limit("Supply at most 16,384 workload bytes")
            .with_code("input_size")
            .with_refusal(LimitRefusal {
                budget: "input_bytes",
                what: "workload source",
                observed: input.len() as u64,
                ceiling: MAX_INPUT_BYTES as u64,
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
    )?;
    let text = std::str::from_utf8(input)
        .ok()
        .filter(|text| text.is_ascii())
        .ok_or_else(malformed)?;
    let workload = match format {
        Format::Quadlet => quadlet(text)?,
        Format::Pod | Format::Nixos => {
            let document = Document::parse(input, &JSON_LIMITS).map_err(checked_json_error)?;
            require(
                !contains_number(document.root()),
                "number_unsupported",
                "Omit numbers from the selected workload profile",
            )?;
            if format == Format::Pod {
                pod(document.root())?
            } else {
                nixos(document.root())?
            }
        }
    };
    Ok(workload)
}

// Only the checked literal alphabet reaches these writers; it needs no escaping in JSON or Nix.
fn quote(out: &mut String, word: &str) {
    out.push('"');
    out.push_str(word);
    out.push('"');
}

fn quoted_args(out: &mut String, args: &[String], separator: char) {
    for (index, word) in args.iter().enumerate() {
        if index != 0 {
            out.push(separator);
        }
        quote(out, word);
    }
}

fn encode(format: Format, workload: &Workload) -> Vec<u8> {
    let mut out = String::new();
    match format {
        Format::Pod => {
            out.push_str(r#"{"apiVersion":"v1","kind":"Pod","metadata":{"name":"#);
            quote(&mut out, &workload.workload_id);
            out.push_str(r#"},"spec":{"containers":[{"args":["#);
            quoted_args(&mut out, &workload.args, ',');
            out.push_str(r#"],"env":["#);
            for (index, (key, value)) in workload.env.iter().enumerate() {
                if index != 0 {
                    out.push(',');
                }
                out.push_str(r#"{"name":"#);
                quote(&mut out, key);
                out.push_str(r#","value":"#);
                quote(&mut out, value);
                out.push('}');
            }
            out.push_str(r#"],"image":"#);
            quote(&mut out, &workload.image);
            out.push_str(r#","name":"main"}],"restartPolicy":"Never"}}"#);
        }
        Format::Nixos => {
            out.push_str(r#"{"backend":"podman","containers":{"#);
            quote(&mut out, &workload.workload_id);
            out.push_str(r#":{"autoStart":false,"cmd":["#);
            quoted_args(&mut out, &workload.args, ',');
            out.push_str(r#"],"entrypoint":null,"environment":{"#);
            for (index, (key, value)) in workload.env.iter().enumerate() {
                if index != 0 {
                    out.push(',');
                }
                quote(&mut out, key);
                out.push(':');
                quote(&mut out, value);
            }
            out.push_str(r#"},"image":"#);
            quote(&mut out, &workload.image);
            out.push_str("}}}");
        }
        Format::Quadlet => {
            out.push_str("[Container]\nImage=");
            out.push_str(&workload.image);
            out.push('\n');
            out.push_str(QUADLET_LABEL);
            out.push_str(&workload.workload_id);
            out.push_str("\nExec=");
            for (index, word) in workload.args.iter().enumerate() {
                if index != 0 {
                    out.push(' ');
                }
                out.push_str(word);
            }
            for (key, value) in &workload.env {
                out.push_str("\nEnvironment=");
                out.push_str(key);
                out.push('=');
                out.push_str(value);
            }
        }
    }
    out.push('\n');
    out.into_bytes()
}

fn nix_fragment(workload: &Workload) -> Vec<u8> {
    let mut out = String::from(concat!(
        "# Review candidate only. No Nix evaluation performed.\n",
        "{\n  virtualisation.oci-containers = {\n    backend = \"podman\";\n    containers."
    ));
    quote(&mut out, &workload.workload_id);
    out.push_str(" = {\n      autoStart = false;\n      entrypoint = null;\n      image = ");
    quote(&mut out, &workload.image);
    out.push_str(";\n      cmd = [ ");
    quoted_args(&mut out, &workload.args, ' ');
    out.push_str(" ];\n      environment = {\n");
    for (key, value) in &workload.env {
        out.push_str("        ");
        quote(&mut out, key);
        out.push_str(" = ");
        quote(&mut out, value);
        out.push_str(";\n");
    }
    out.push_str("      };\n    };\n  };\n}\n");
    out.into_bytes()
}

fn residual(format: Format, name: &str) -> Value {
    match format {
        Format::Pod => json!({
            "binding": {"metadata.name": name},
            "fixed": {"apiVersion": "v1", "kind": "Pod", "spec.restartPolicy": "Never", "spec.containers[0].name": "main"},
            "outside": ["namespace and runtime identity", "admission and defaults", "pod lifecycle and placement"],
        }),
        Format::Nixos => json!({
            "binding": {"containers attribute key": name},
            "fixed": {"backend": "podman", "containers[ID].autoStart": false, "containers[ID].entrypoint": null},
            "outside": ["module evaluation and omitted options", "unit and runtime naming", "service dependencies and restart"],
        }),
        Format::Quadlet => json!({
            "binding": {"Container.Label.io.critx.workload": name},
            "fixed": {"section": "Container", "label key": "io.critx.workload"},
            "outside": ["file name, service and runtime identity", "drop-ins and activation", "generator defaults"],
        }),
    }
}

/// Compare declared public launch values across two distinct explicit profiles.
///
/// The result binds the source, candidate and optional unevaluated fragment. It is not
/// deployment authorization and says nothing about runtime equivalence.
///
/// # Errors
/// Refuses missing acknowledgements, unsupported routes, invalid input and readback drift.
pub fn project(
    source: &str,
    target: &str,
    input: &[u8],
    public_data: bool,
    projection_only: bool,
) -> Result<Projection> {
    if !projection_only {
        return Err(Error::invalid(
            "ack_projection_only_required",
            "Acknowledge the projection-only review boundary",
        ));
    }
    if !public_data {
        return Err(Error::invalid(
            "public_data_attestation_required",
            "Attest that every supplied value is public",
        ));
    }
    let (from, to) = Format::named(source)
        .zip(Format::named(target))
        .filter(|(from, to)| from != to)
        .ok_or_else(|| {
            Error::invalid(
                "directed_route",
                "Select two distinct profiles from pod, nixos and quadlet",
            )
        })?;
    let original = parse_profile(from, input)?;
    let candidate = encode(to, &original);
    let observed = parse_profile(to, &candidate).map_err(|_| {
        defect(
            "projection_drift",
            "Candidate did not pass the selected target reader",
        )
    })?;
    if observed != original {
        return Err(defect(
            "projection_drift",
            "Candidate did not preserve the declared launch values",
        ));
    }
    let reverse_bytes = {
        let back = encode(from, &observed);
        if back != input {
            return Err(defect(
                "reverse_drift",
                "Reverse reconstruction did not match the source bytes",
            ));
        }
        back.len()
    };
    let source_digest = sha256(input);
    let candidate_name = to.candidate();
    let supplement = (to == Format::Nixos).then(|| nix_fragment(&observed));
    let projection = json!({
        "workload_id": observed.workload_id,
        "image": observed.image,
        "args": observed.args,
        "env": observed.env,
    });
    let projection_digest = sha256(&canonical(&projection)?);
    let receipt = json!({
        "profile": PROFILE,
        "decision": "projection-only-review",
        "attestations": {"projection_only": true, "public_literals": true},
        "source": {
            "format": source, "bytes": input.len(), "sha256": source_digest,
            "residual": residual(from, &observed.workload_id),
        },
        "candidate": {
            "format": target, "name": candidate_name, "bytes": candidate.len(), "sha256": sha256(&candidate),
            "residual": residual(to, &observed.workload_id),
        },
        "projection": projection,
        "projection_digest": projection_digest,
        "supplement": supplement.as_ref().map(|extra| json!({
            "name": "candidate.nix", "evaluated": false, "bytes": extra.len(), "sha256": sha256(extra),
        })),
        "checks": {
            "canonical_source": true, "canonical_target": true, "equal_projection": true,
            "exact_reverse_bytes": true, "reverse": {"bytes": reverse_bytes, "sha256": source_digest},
        },
        "excluded": ["runtime equivalence", "deployment authorization", "image availability or integrity",
                     "secret classification", "networking and storage", "operating-system and cluster defaults"],
        "applied": false,
    });
    Ok(Projection {
        candidate_name,
        candidate,
        supplement,
        receipt,
    })
}

/// Outcome of a directed deployment projection across either the exact 4-field
/// `critx.public-workload/1` profile or the extended multi-service `critx.workload-spec/2` profile.
#[derive(Debug)]
pub enum ProjectOutcome {
    Legacy(Projection),
    Extended(crate::workload_spec::SpecProjection),
}

impl ProjectOutcome {
    /// Receipt JSON value (`critx.public-workload/1` or `critx.workload-review/2`).
    #[must_use]
    pub fn receipt(&self) -> &Value {
        match self {
            Self::Legacy(p) => &p.receipt,
            Self::Extended(p) => &p.receipt,
        }
    }

    /// Whether the projection was blocked by unresolved target obligations.
    #[must_use]
    pub const fn is_blocked(&self) -> bool {
        match self {
            Self::Legacy(_) => false,
            Self::Extended(p) => p.blocked,
        }
    }
}

/// Project a deployment manifest across any two distinct formats from
/// `compose`, `k8s`, `pod`, `nixos`, `quadlet`, `ansible`, `terraform`,
/// `puppet`, `chef`, and `salt`.
///
/// Exact 4-field canonical `pod`, `nixos`, and `quadlet` pairs preserve byte-for-byte
/// `critx.public-workload/1` receipts and candidates; all other routes and rich/multi-service
/// inputs use `critx.workload-spec/2` (`critx.workload-review/2`).
///
/// # Errors
/// Refuses missing acknowledgements, unsupported routes, invalid/unpinned/secret-bearing input,
/// and readback drift.
pub fn project_any(
    source: &str,
    target: &str,
    input: &[u8],
    options: crate::workload_spec::ProjectOptions,
) -> Result<ProjectOutcome> {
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
    let (from_spec, to_spec) = crate::workload_spec::SpecFormat::named(source)
        .zip(crate::workload_spec::SpecFormat::named(target))
        .filter(|(from, to)| from != to)
        .ok_or_else(|| {
            Error::invalid(
                "directed_route",
                "Select two distinct profiles from compose, k8s, pod, nixos, quadlet, ansible, terraform, puppet, chef and salt",
            )
        })?;
    if Format::named(source).is_some()
        && Format::named(target).is_some()
        && !crate::workload_spec::is_extended_input(source, input)
    {
        return project(
            source,
            target,
            input,
            options.public_data,
            options.projection_only,
        )
        .map(ProjectOutcome::Legacy);
    }
    crate::workload_spec::project_spec(from_spec, to_spec, input, options)
        .map(ProjectOutcome::Extended)
}

/// Serialize compact, recursively key-sorted JSON using ASCII escapes and one final LF,
/// up to `max_bytes` bytes (for extended `critx.workload-review/2` receipts).
///
/// # Errors
/// Refuses JSON beyond 16 levels or `max_bytes` serialized bytes.
pub fn canonical_bounded(value: &Value, max_bytes: usize) -> Result<Vec<u8>> {
    let mut out = BoundedBytes::new(max_bytes as u64);
    Canonical { value, depth: 0 }
        .serialize(&mut serde_json::Serializer::with_formatter(&mut out, Ascii))
        .map_err(|_| {
            out.write_error(
                "output_bytes",
                "Canonical workload JSON exceeds its size or depth bound",
            )
        })?;
    out.write_all(b"\n").map_err(|_| {
        out.write_error(
            "output_bytes",
            "Canonical workload JSON exceeds its size bound",
        )
    })?;
    Ok(out.into_bytes())
}

/// Serialize compact, recursively key-sorted JSON using ASCII escapes and one final LF.
///
/// # Errors
/// Refuses JSON beyond 16 levels or 16,384 serialized bytes, including the final LF.
pub fn canonical(value: &Value) -> Result<Vec<u8>> {
    canonical_bounded(value, MAX_INPUT_BYTES)
}

struct Canonical<'a> {
    value: &'a Value,
    depth: usize,
}

impl Serialize for Canonical<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        if self.depth > 16 {
            return Err(serde::ser::Error::custom("canonical JSON depth"));
        }
        let child = |value| Canonical {
            value,
            depth: self.depth + 1,
        };
        match self.value {
            Value::Object(object) => {
                // Even an empty member name and a one-digit value need four bytes.
                if object.len() > MAX_INPUT_BYTES / 4 {
                    return Err(serde::ser::Error::custom("canonical JSON object size"));
                }
                let mut map = serializer.serialize_map(Some(object.len()))?;
                if object.keys().is_sorted() {
                    for (key, value) in object {
                        map.serialize_entry(key, &child(value))?;
                    }
                } else {
                    let mut ordered: Vec<_> = object.iter().collect();
                    ordered.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
                    for (key, value) in ordered {
                        map.serialize_entry(key, &child(value))?;
                    }
                }
                map.end()
            }
            Value::Array(values) => {
                let mut sequence = serializer.serialize_seq(Some(values.len()))?;
                for value in values {
                    sequence.serialize_element(&child(value))?;
                }
                sequence.end()
            }
            scalar => scalar.serialize(serializer),
        }
    }
}

struct Ascii;

impl serde_json::ser::Formatter for Ascii {
    fn write_string_fragment<W: Write + ?Sized>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        if fragment.bytes().all(|byte| byte <= b'~') {
            return writer.write_all(fragment.as_bytes());
        }
        for ch in fragment.chars() {
            if ch <= '~' {
                writer.write_all(ch.encode_utf8(&mut [0; 4]).as_bytes())?;
            } else {
                for unit in ch.encode_utf16(&mut [0; 2]) {
                    write!(writer, "\\u{unit:04x}")?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Literals;

    #[test]
    fn delimited_pwd_keys_are_screened_as_sensitive() {
        let Ok(literals) = Literals::compile() else {
            panic!("workload regexes must compile");
        };
        assert!(literals.sensitive.is_match("PUBLIC_PWD"));
        assert!(literals.sensitive.is_match("PUBLIC_DB_PWD"));
        assert!(literals.sensitive.is_match("pwd_token"));
        assert!(!literals.sensitive.is_match("PUBLIC_PORT"));
    }
}
