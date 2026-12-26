// SPDX-License-Identifier: Apache-2.0
//! The operations both frontends call on bytes that are not installed
//! anywhere: the measuring commands through `measure_cli::serve`, conversion
//! and normalization through `MeasureProducer::transform_as` with the output and
//! its three format records returned, and the chain of conversions as one
//! trace. `regen mcp` calls them with the bytes of a request, or with files
//! under the root its operator fixed; `regen trace` calls them with files
//! under the command's root. The result is the record, byte for byte, and the
//! exit code the command gives; or the refusal.
//!
//! A refusal is the structured failure document `--json` prints, with one
//! member more: `next`, what to do about it, from a closed list. Both
//! frontends form it here, so both return the same bytes.
#![cfg_attr(not(feature = "mcp"), allow(dead_code))]
use super::*;
use crate::capabilities::{MAX_ARTIFACT, MAX_ARTIFACTS, MAX_INLINE};
use crate::format_cli::{self, MeasureProducer, chain as conversion_chain};
use crate::measure_cli::{self, Served};
use regen_core::Cancellation;
use regen_formats::{
    Profile,
    measure::{self, Bound, Subject, trace},
};
use serde_json::{Value, json};
use std::cell::{OnceCell, RefCell};

pub(super) const CONVERSION_FORMAT: &str = "regen.conversion/2";
pub(super) use format_cli::Kept as Attachment;
impl Attachment {
    /// Count the encoded bytes before admitting the result to the MCP channel.
    pub(super) fn encoded_len(&self) -> u64 {
        match &self.payload {
            kept_cli::Payload::Summary(_) => self.length,
            #[cfg(feature = "evidence-zip")]
            kept_cli::Payload::Archive { .. } => self.length.div_ceil(3) * 4,
        }
    }

    /// Encode only admitted replies. All but the last chunk end on a base64 group boundary.
    pub(super) fn item(&self) -> Result<Value> {
        let uri = format!("regen:evidence/{}", self.name);
        let resource = match &self.payload {
            kept_cli::Payload::Summary(bytes) => {
                json!({"uri":uri,"mimeType":self.media,"text":String::from_utf8_lossy(bytes)})
            }
            #[cfg(feature = "evidence-zip")]
            kept_cli::Payload::Archive { file, .. } => {
                use std::io::Read;
                let mut file = file;
                let mut blob = String::new();
                let mut remaining = self.length;
                let mut buffer = [0; 3 * 4096];
                while remaining > 0 {
                    let count = usize::try_from(remaining)
                        .unwrap_or(usize::MAX)
                        .min(buffer.len());
                    let (chunk, _) = buffer.split_at_mut(count);
                    file.read_exact(chunk).map_err(|error| {
                        Error::new(
                            Disposition::ProtocolError,
                            "run_record_io",
                            format!(
                                "reading the staged record: {error}; check the temporary directory"
                            ),
                        )
                    })?;
                    blob.push_str(&encode64(chunk));
                    remaining -= count as u64;
                }
                json!({"uri":uri,"mimeType":self.media,"blob":blob})
            }
        };
        Ok(json!({"type":"resource","resource":resource}))
    }
}
/// `REGEN_EVIDENCE` as the server found it when it started; read once.
static ENVIRONMENT: std::sync::OnceLock<Option<std::ffi::OsString>> = std::sync::OnceLock::new();
/// Read the environment's evidence level once, when the server starts.
pub(super) fn sample_environment() {
    ENVIRONMENT.get_or_init(|| std::env::var_os(regen_core::evidence::ENVIRONMENT));
}
/// The records a command writes that an operation returns; a served command's other files are dropped.
const RECORDS: [&str; 3] = [
    "regen-metrics.json",
    "regen-trace.json",
    "regen-metrics-set.json",
];
/// The directory a served command names as its output. Nothing is written; a supplied file may not sit under it.
const OUTPUT: &str = "regen-served-output";

/// An operation that did not complete: the failure document, and the exit code of its disposition.
#[derive(Debug)]
pub(super) struct Refused {
    pub(super) document: Value,
    pub(super) code: u8,
}
impl Refused {
    /// A frontend refusal with a stable code and no quoted argument values.
    pub(super) fn new(
        code: &'static str,
        disposition: Disposition,
        message: impl Into<String>,
    ) -> Self {
        Error::new(disposition, code, message).into()
    }
    /// Where in the arguments the refusal arose: a pointer of members the contract names, and the keyword that failed. A place, never a value.
    pub(super) fn at(mut self, pointer: &str, keyword: &str) -> Self {
        self.document["where"] = json!({"pointer":pointer,"keyword":keyword});
        self
    }
    /// What to do next, from the closed list.
    pub(super) fn next(mut self, next: Value) -> Self {
        if let Some(members) = self.document.as_object_mut() {
            members.insert("next".into(), next);
        }
        self
    }
    /// A conversion that stopped: the failure with the provider's own diagnostics and, for a measurement, the record of the stop.
    fn stopped(
        failure: &build::EvaluationFailure,
        metrics: Option<&[u8]>,
        limits: &Limits,
    ) -> Self {
        let mut document = error_value(&failure.error);
        document["provider_diagnostics"] = failure
            .provider_diagnostics
            .report_json(limits.report_bytes.min(limits.memory_bytes / 8))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .map_or(Value::Null, bounded_diagnostics);
        if let Some(record) = metrics {
            document["metrics"] = serde_json::from_slice(record).unwrap_or(Value::Null);
        }
        advise(&mut document, &[]);
        Self {
            document,
            code: error_code(&failure.error),
        }
    }
    pub(super) fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&self.document).unwrap_or_default()
    }
    /// The provider's own code for the cause where it reported one, else the failure's code.
    pub(super) fn code(&self) -> &str {
        cause(&self.document)
    }
}
impl From<Error> for Refused {
    fn from(error: Error) -> Self {
        let mut document = error_value(&error);
        if error.mapping_next_action().is_some() {
            return Self {
                document,
                code: error_code(&error),
            };
        }
        advise(&mut document, &[]);
        Self {
            document,
            code: error_code(&error),
        }
    }
}
fn provider_error(document: &Value) -> Option<&Value> {
    document["provider_diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|record| record["diagnostics"].as_array().into_iter().flatten())
        .find(|diagnostic| diagnostic["severity"] == "error")
}
/// The provider's first error code, or the failure's own.
pub(super) fn cause(document: &Value) -> &str {
    provider_error(document)
        .and_then(|diagnostic| diagnostic["code"].as_str())
        .or_else(|| {
            document
                .pointer("/diagnostics/0/code")
                .and_then(Value::as_str)
        })
        .unwrap_or_default()
}
/// Add `next` to a failure document: what the caller does about it. `formats` are the format names the
/// request stated; one this build lacks names the feature that compiles it in.
pub(super) fn advise(document: &mut Value, formats: &[&str]) {
    let disposition = document["disposition"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let next = match (cause(document), disposition.as_str()) {
        ("busy" | "changed_source", _) | (_, "cancelled" | "timeout") => {
            json!({"action":"retry_later"})
        }
        ("format_feature", _) => {
            json!({"action":"needs_feature","feature":formats.iter().find_map(|name| capabilities::missing_feature(name))})
        }
        ("workload_unavailable", _) => json!({"action":"needs_feature","feature":"workload"}),
        ("executable_unavailable", _) => json!({"action":"needs_feature","feature":"executable"}),
        ("site_unavailable", _) => json!({"action":"needs_feature","feature":"site"}),
        ("sql_unavailable", _) => json!({"action":"needs_feature","feature":"sql"}),
        ("mcp_unavailable", _) => json!({"action":"needs_feature","feature":"mcp"}),
        ("output_disk_space", _) => json!({"action":"needs_operator"}),
        ("imports_unavailable", _) => json!({"action":"needs_feature","feature":"imports"}),
        ("xml_unavailable", _) => json!({"action":"needs_feature","feature":"xml"}),
        ("explore_unavailable" | "diagram_unavailable", _) => {
            json!({"action":"needs_feature","feature":"diagram"})
        }
        ("diagram_png_unavailable", _) => json!({"action":"needs_feature","feature":"diagram-png"}),
        ("format_unreadable", _) => {
            json!({"action":"supply_artifact","artifact":"element_list","format":"regen.element-list/1"})
        }
        ("chain_evidence", _) => {
            json!({"action":"fix_input","evidence":"none","command":"regen trace --steps STEPS.json"})
        }
        ("conversion_profile", _) => json!({"action":"supply_artifact","artifact":"candidate"}),
        ("inverse_undeclared", _) => {
            json!({"action":"supply_artifact","artifact":"inverse_candidate"})
        }
        ("result_limit", _) => json!({"action":"select_less"}),
        ("inline_limit" | "artifact_limit" | "artifact_count" | "reqifz_use_cli", _) => {
            json!({"action":"use_cli"})
        }
        ("json_rst_shape" | "json_reqif_shape", _)
            if let Some(command) = provider_error(document)
                .and_then(|diagnostic| diagnostic["message"].as_str())
                .and_then(|m| {
                    m.strip_prefix("not the requirements view: a table needs a column mapping: ")
                })
                .and_then(|m| m.strip_suffix(", then convert the resulting view")) =>
        {
            json!({"action":"use_cli","command":command})
        }
        (_, "dependency_incomplete") => json!({"action":"supply_artifact"}),
        (_, "invalid_input" | "unsupported" | "limit_exceeded") => json!({"action":"fix_input"}),
        _ => json!({"action":"report"}),
    };
    document["next"] = next;
}
/// Only the conversion's own recovery hint selects quick mode.
pub(super) fn quicker(document: &mut Value, command: &str) {
    if document["disposition"] != "limit_exceeded" && document["disposition"] != "protocol_error" {
        return;
    }
    let message = document["diagnostics"][0]["message"]
        .as_str()
        .unwrap_or_default();
    let message = message
        .strip_suffix(regen_core::diagnostic::SIZE_ADVICE)
        .unwrap_or(message);
    if message.ends_with(format_cli::EVIDENCE_HINT)
        || message.starts_with(format_cli::RECORD_MEMORY_HINT)
    {
        document["next"] = json!({"action":"select_less","evidence":"none","command":format!("regen {command} --evidence none")});
    }
}
/// Apply the same byte-only import as the CLI. Inline bindings take their key from the caller,
/// or the role when not specified; rooted bindings default to their captured logical path.
#[cfg(feature = "imports")]
pub(super) fn imported(name: &str, args: &Value, call: &mut Call<'_>) -> Outcome {
    fn input(
        call: &mut Call<'_>,
        args: &Value,
        role: &str,
    ) -> std::result::Result<Option<(String, Vec<u8>)>, Refused> {
        let Some(artifact) = args.get(role) else {
            return Ok(None);
        };
        let default = text(artifact, "file").unwrap_or(role);
        let key = text(artifact, "key").unwrap_or(default).to_owned();
        Ok(call.taken(role, Some(artifact))?.map(|b| (key, b)))
    }
    fn borrowed<'a>(v: &'a Option<(String, Vec<u8>)>) -> Option<(&'a str, &'a [u8])> {
        v.as_ref().map(|(k, b)| (k.as_str(), b.as_slice()))
    }
    let body = if name == "regen_map" {
        let limits: regen_formats::report_map::MapLimits = args
            .get("limits")
            .map(|v| serde_json::from_value(v.clone()).map_err(|_| invalid()))
            .transpose()?
            .unwrap_or_default();
        let mapping = match (text(args, "format"), args.get("mapping")) {
            (Some(format), None) => import_cli::Mapping::builtin(format, limits)?,
            (None, Some(artifact)) => {
                let bytes = call.taken("mapping", Some(artifact))?.ok_or_else(invalid)?;
                import_cli::Mapping::Selectors(Box::new(regen_formats::report_map::compile(
                    &bytes,
                    &limits,
                    call.cancel,
                )?))
            }
            _ => {
                return Err(Refused::new(
                    "invalid_arguments",
                    Disposition::InvalidInput,
                    "supply exactly one of format and mapping for regen_map",
                )
                .at("/mapping", "selection"));
            }
        };
        let mut files = BTreeMap::new();
        let mut remaining = limits.report_bytes;
        for (index, binding) in args
            .get("sources")
            .filter(|_| mapping.maps_positions())
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let position = || format!("/sources/{index}/uri");
            let uri = text(binding, "uri").ok_or_else(|| invalid().at(&position(), "type"))?;
            if files.contains_key(uri) {
                return Err(Refused::new(
                    "invalid_arguments",
                    Disposition::InvalidInput,
                    "bind each source URI only once",
                )
                .at(&position(), "duplicate"));
            }
            let bytes = call
                .taken("bound-source", binding.get("artifact"))
                .map_err(|e| e.at(&format!("/sources/{index}/artifact"), "artifact"))?
                .ok_or_else(|| invalid().at(&format!("/sources/{index}/artifact"), "required"))?;
            remaining = remaining.checked_sub(bytes.len()).ok_or_else(|| {
                Refused::from(Error::mapping_limit(regen_core::MapLimit::ReportBytes))
                    .at(&format!("/sources/{index}/artifact"), "bytes")
            })?;
            files.insert(uri.to_owned(), bytes);
        }
        import_cli::map(
            mapping,
            &call
                .taken("source", args.get("source"))?
                .ok_or_else(invalid)?,
            &files,
            call.cancel,
        )?
    } else {
        let mapping = input(call, args, "mapping")?;
        let (key, source) = input(call, args, "source")?.ok_or_else(invalid)?;
        let property = input(call, args, "property")?;
        let config = input(call, args, "needs_config")?;
        let property = borrowed(&property);
        let resources = regen_formats::requirement_set::Resources {
            mapping: borrowed(&mapping),
            needs_configuration: borrowed(&config),
            properties: property.as_slice(),
        };
        import_cli::import(
            text(args, "format").ok_or_else(invalid)?,
            (&key, &source),
            &resources,
            text(args, "emit").unwrap_or("report"),
            call.limits,
            call.cancel,
        )
        .map_err(|error| refused(error, args))?
    };
    Ok((body, 0))
}
#[cfg(not(feature = "imports"))]
pub(super) fn imported(_: &str, _: &Value, _: &mut Call<'_>) -> Outcome {
    Err(Refused::new(
        "imports_unavailable",
        Disposition::Unsupported,
        "enable the imports feature",
    ))
}
/// A record with the exit code of its command: 0, or 2 for an analysis that says `accepted: false`.
pub(super) type Outcome = std::result::Result<(Vec<u8>, u8), Refused>;
fn internal() -> Refused {
    Refused::new(
        "internal_result",
        Disposition::ProviderError,
        "the result could not be formed",
    )
}
fn invalid() -> Refused {
    Refused::new(
        "invalid_arguments",
        Disposition::InvalidInput,
        "the arguments do not fit the operation",
    )
}
fn encoded(document: &Value) -> std::result::Result<Vec<u8>, Refused> {
    serde_json::to_vec(document).map_err(|_| internal())
}

/// RFC 4648 base64 with padding, canonical: no whitespace and no stray bits.
pub(super) fn base64(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let padding = bytes
        .iter()
        .rev()
        .take(2)
        .take_while(|byte| **byte == b'=')
        .count();
    let mut decoded = Vec::with_capacity(bytes.len() / 4 * 3);
    for (index, group) in bytes.chunks(4).enumerate() {
        let last = index + 1 == bytes.len() / 4;
        let mut word = 0u32;
        for (at, byte) in group.iter().enumerate() {
            let six = match byte {
                b'A'..=b'Z' => byte - b'A',
                b'a'..=b'z' => byte - b'a' + 26,
                b'0'..=b'9' => byte - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' if last && at >= 4 - padding => 0,
                _ => return None,
            };
            word = word << 6 | u32::from(six);
        }
        let carried = if last { 3 - padding } else { 3 };
        if word & ((1u32 << (8 * (3 - carried))) - 1) != 0 {
            return None;
        }
        decoded.extend_from_slice(&word.to_be_bytes()[1..1 + carried]);
    }
    Some(decoded)
}
fn encode64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    bytes
        .chunks(3)
        .flat_map(|group| {
            let word = group.iter().enumerate().fold(0u32, |word, (at, byte)| {
                word | u32::from(*byte) << (16 - 8 * at)
            });
            (0..4).map(move |at| {
                if at <= group.len() {
                    ALPHABET[(word >> (18 - 6 * at) & 63) as usize] as char
                } else {
                    '='
                }
            })
        })
        .collect()
}

/// One call: its artifacts under the names the commands read them by, and what the served command gave back.
/// An artifact is bytes of the request under this module's fixed name for its role, or, where the operator
/// fixed a root, a file under it, read once with the capture of the commands and named by its root-relative path.
pub(super) struct Call<'a> {
    supplied: BTreeMap<String, Vec<u8>>,
    artifacts: usize,
    root: Option<&'a HostRoot>,
    producer: &'a OnceCell<MeasureProducer>,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    kept: RefCell<Vec<(String, Vec<u8>)>>,
    stopped: RefCell<Option<(Vec<u8>, build::ProviderDiagnostics)>>,
    /// The companion a measuring command built beside its products.
    companion: RefCell<Option<format_cli::Kept>>,
    /// Whether the call is a trace, whose product and record are the trace's.
    tracing: std::cell::Cell<bool>,
    /// The companion a conversion returns beside its result.
    pub(super) attachment: Option<Attachment>,
}
fn supplied_limit(limits: &Limits, observed: u64, maximum: u64, exact: bool) -> Error {
    let budget = if maximum == limits.control_bytes {
        "control_bytes"
    } else if maximum == limits.input_resource_bytes {
        "input_resource_bytes"
    } else if maximum == limits.stream_bytes {
        "stream_bytes"
    } else {
        "memory_bytes"
    };
    let mut error = regen_formats::source::Refusal {
        limit: budget,
        what: "supplied artifact",
        observed,
        allowed: maximum,
        quantity: regen_core::Quantity::Bytes,
        exact,
    }
    .record();
    format_cli::capacity_hint(&mut error, limits, false);
    error
}

impl Served for Call<'_> {
    fn capture(&self, name: &str, maximum: u64) -> Result<Vec<u8>> {
        let bytes = self
            .supplied
            .get(name)
            .ok_or_else(|| Error::missing("the call supplied no such artifact"))?;
        if bytes.len() as u64 > maximum {
            return Err(supplied_limit(
                self.limits,
                bytes.len() as u64,
                maximum,
                true,
            ));
        }
        Ok(bytes.clone())
    }
    fn producer(&self) -> Result<&MeasureProducer> {
        // The one file read beside the artifacts: the executable itself, once, for the package identity every record binds.
        if self.producer.get().is_none() {
            let _ = self.producer.set(MeasureProducer::new(self.limits)?);
        }
        self.producer.get().ok_or_else(|| {
            Error::new(
                Disposition::ProviderError,
                "application_identity",
                "the package identity is not bound",
            )
        })
    }
    fn cancel(&self) -> &dyn Cancellation {
        self.cancel
    }
    fn keep(&self, files: &[(String, &'static str, Vec<u8>)]) {
        self.kept.borrow_mut().extend(
            files
                .iter()
                .filter(|(name, ..)| {
                    RECORDS.contains(&name.as_str())
                        || name.starts_with("members/") && name.ends_with(".metrics.json")
                })
                .map(|(name, _, bytes)| (name.clone(), bytes.clone())),
        );
    }
    fn stopped(&self, record: Vec<u8>, diagnostics: build::ProviderDiagnostics) {
        *self.stopped.borrow_mut() = Some((record, diagnostics));
    }
    fn level(&self, explicit: Option<&str>) -> Result<regen_core::evidence::Level> {
        level(explicit)
    }
    fn companion(&self, kept: format_cli::Kept) {
        *self.companion.borrow_mut() = Some(kept);
    }
    fn traced(&self) -> bool {
        self.tracing.get()
    }
}
/// The effective level of a call: the explicit argument, else the environment the server read when it started
/// (the command's own environment where no server started), else none.
pub(super) fn level(explicit: Option<&str>) -> Result<regen_core::evidence::Level> {
    regen_core::evidence::Level::resolve(
        explicit,
        ENVIRONMENT
            .get_or_init(|| std::env::var_os(regen_core::evidence::ENVIRONMENT))
            .as_deref(),
        None,
    )
}
/// Refuse a removed selection of a measuring tool with the level that replaces it.
fn removed(arguments: &Value) -> std::result::Result<(), Refused> {
    match kept_cli::removed("", |name| text(arguments, name).map(str::to_owned), true) {
        Some((error, next)) => Err(Refused::from(error).next(next)),
        None => Ok(()),
    }
}
impl<'a> Call<'a> {
    pub(super) fn new(
        root: Option<&'a HostRoot>,
        producer: &'a OnceCell<MeasureProducer>,
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
    ) -> Self {
        Self {
            supplied: BTreeMap::new(),
            artifacts: 0,
            root,
            producer,
            limits,
            cancel,
            kept: RefCell::default(),
            stopped: RefCell::default(),
            companion: RefCell::default(),
            tracing: std::cell::Cell::new(false),
            attachment: None,
        }
    }
    /// Admit one artifact for the role `name`. The name its bytes are served under, where the caller stated it.
    fn take(
        &mut self,
        name: &str,
        artifact: Option<&Value>,
    ) -> std::result::Result<Option<String>, Refused> {
        self.take_as(name, artifact, None)
    }

    fn take_as(
        &mut self,
        name: &str,
        artifact: Option<&Value>,
        format: Option<&str>,
    ) -> std::result::Result<Option<String>, Refused> {
        self.take_limited(name, artifact, format, u64::MAX)
    }

    fn take_limited(
        &mut self,
        name: &str,
        artifact: Option<&Value>,
        format: Option<&str>,
        maximum: u64,
    ) -> std::result::Result<Option<String>, Refused> {
        let Some(artifact) = artifact else {
            return Ok(None);
        };
        self.artifacts += 1;
        if self.artifacts > MAX_ARTIFACTS {
            return Err(Refused::new(
                "artifact_count",
                Disposition::LimitExceeded,
                format!(
                    "Limit artifacts: {} supplied, {MAX_ARTIFACTS} allowed. Split the call or use the CLI.",
                    self.artifacts
                ),
            ));
        }
        let encoding = || {
            Refused::new(
                "artifact_encoding",
                Disposition::InvalidInput,
                "an artifact is exactly one of content and content_base64, canonical RFC 4648 with padding",
            )
        };
        let limit = |observed: usize| {
            Refused::new(
                "artifact_limit",
                Disposition::LimitExceeded,
                format!(
                    "Limit artifact_bytes: at least {observed} bytes supplied, {MAX_ARTIFACT} bytes allowed (4 MiB). Use the CLI."
                ),
            )
        };
        #[cfg(feature = "reqif")]
        let packed =
            format == Some("reqif") && text(artifact, "file").is_some_and(format_cli::packed_path);
        #[cfg(not(feature = "reqif"))]
        let packed = {
            let _ = format;
            false
        };
        let (served, bytes) = match (
            text(artifact, "content"),
            text(artifact, "content_base64"),
            text(artifact, "file"),
        ) {
            (Some(content), None, None) if content.len() as u64 > maximum => {
                return Err(
                    supplied_limit(self.limits, content.len() as u64, maximum, true).into(),
                );
            }
            (Some(content), None, None) => (name.to_owned(), content.as_bytes().to_vec()),
            (None, Some(encoded), None) if encoded.len() > MAX_ARTIFACT.div_ceil(3) * 4 => {
                return Err(limit(encoded.len() / 4 * 3 - 2));
            }
            (None, Some(encoded), None)
                if encoded.len() as u64 / 4 * 3 > maximum.saturating_add(2) =>
            {
                return Err(supplied_limit(
                    self.limits,
                    encoded.len() as u64 / 4 * 3 - 2,
                    maximum,
                    false,
                )
                .into());
            }
            (None, Some(encoded), None) => (name.to_owned(), base64(encoded).ok_or_else(encoding)?),
            // A file is read under the root with the limits of the commands, and named as the commands name it.
            #[cfg(feature = "reqif")]
            (None, None, Some(path)) if packed => (
                path.to_owned(),
                format_cli::packed::capture(
                    self.root.ok_or_else(encoding)?,
                    path,
                    text(artifact, "sha256"),
                    self.limits,
                    self.cancel,
                )?,
            ),
            (None, None, Some(path)) => (
                path.to_owned(),
                self.root.ok_or_else(encoding)?.capture(
                    path,
                    maximum
                        .min(self.limits.stream_bytes)
                        .min(self.limits.input_resource_bytes),
                )?,
            ),
            _ => return Err(encoding()),
        };
        if bytes.len() > MAX_ARTIFACT && artifact.get("file").is_none() {
            return Err(limit(bytes.len()));
        }
        if bytes.len() as u64 > maximum {
            return Err(supplied_limit(self.limits, bytes.len() as u64, maximum, true).into());
        }
        if !packed && text(artifact, "sha256").is_some_and(|stated| stated != sha256(&bytes)) {
            return Err(Refused::new(
                "artifact_digest",
                Disposition::InvalidInput,
                "the stated sha256 is not the digest of the artifact's bytes",
            ));
        }
        if served.starts_with(OUTPUT)
            || self
                .supplied
                .get(&served)
                .is_some_and(|known| *known != bytes)
        {
            return Err(Refused::new(
                "artifact_name",
                Disposition::InvalidInput,
                "a file is named like another artifact of the call",
            ));
        }
        self.supplied.insert(served.clone(), bytes);
        Ok(Some(served))
    }
    /// An artifact an operation reads itself and no command names.
    fn taken(
        &mut self,
        name: &str,
        artifact: Option<&Value>,
    ) -> std::result::Result<Option<Vec<u8>>, Refused> {
        self.taken_as(name, artifact, None)
    }

    fn taken_as(
        &mut self,
        name: &str,
        artifact: Option<&Value>,
        format: Option<&str>,
    ) -> std::result::Result<Option<Vec<u8>>, Refused> {
        Ok(self
            .take_as(name, artifact, format)?
            .and_then(|served| self.supplied.remove(&served)))
    }
    /// Run the command these words spell, on the artifacts of the call.
    fn command(&self, words: Vec<String>) -> Result<(Value, u8)> {
        measure_cli::serve(&Args::parse(words)?, self.limits, Some(self)).map_err(|mut error| {
            if error
                .refusal
                .as_ref()
                .is_some_and(|r| r.what == error.message)
            {
                format_cli::capacity_hint(&mut error, self.limits, false);
            }
            error
        })
    }
    /// Move the companion the command built to the call's attachment.
    fn attach(&mut self) {
        self.attachment = self.companion.take();
    }
    fn kept(&self, name: &str) -> std::result::Result<Vec<u8>, Refused> {
        let mut kept = self.kept.borrow_mut();
        let at = kept
            .iter()
            .position(|(known, _)| known == name)
            .ok_or_else(internal)?;
        Ok(kept.swap_remove(at).1)
    }
}
fn text<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments.get(name).and_then(Value::as_str)
}
fn set(arguments: &Value, name: &str) -> bool {
    arguments.get(name).and_then(Value::as_bool) == Some(true)
}
/// A command line: the command, then each flag whose member the arguments state.
fn words(command: &str, arguments: &Value, stated: &[(&str, &str)]) -> Vec<String> {
    let mut words = vec![command.to_owned()];
    for (flag, name) in stated {
        if let Some(value) = text(arguments, name) {
            words.extend([(*flag).to_owned(), value.to_owned()]);
        }
    }
    words
}
/// The format names a request states, for a refusal that names the feature one of them needs.
fn stated(arguments: &Value) -> impl Iterator<Item = &str> {
    format_cli::stated_formats(["from", "to", "format", "via"].map(|name| text(arguments, name)))
        .chain(
            arguments
                .get("steps")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .flat_map(|step| [text(step, "from"), text(step, "to")])
                .flatten(),
        )
}
fn refused(error: Error, arguments: &Value) -> Refused {
    let mut refused = Refused::from(error);
    advise(
        &mut refused.document,
        &stated(arguments).collect::<Vec<_>>(),
    );
    refused
}

/// `regen capabilities`: the record of this build.
pub(super) fn capabilities(call: &Call<'_>) -> Outcome {
    Ok((encoded(&capabilities::record(call.limits)?)?, 0))
}
#[cfg(all(feature = "workload", feature = "mcp"))]
pub(super) fn workload(arguments: &Value, root: Option<&HostRoot>) -> Outcome {
    let (report, code) = workload_cli::mcp(arguments, root)?;
    Ok((encoded(&report)?, code))
}

#[cfg(feature = "mcp")]
/// In-memory edits return the trace and artifact in one bounded response.
pub(super) fn edit(arguments: &Value) -> Outcome {
    let record = edit_cli::inline(arguments)?;
    Ok((encoded(&record)?, 0))
}
/// `regen source-index --format FORMAT < source`, without the stdout line ending.
pub(super) fn source_index(arguments: &Value, call: &mut Call<'_>) -> Outcome {
    let format = text(arguments, "format").ok_or_else(invalid)?;
    let source = call
        .taken("source", arguments.get("source"))?
        .ok_or_else(invalid)?;
    let mut record = source_index::run(format, source.as_slice(), call.limits)
        .map_err(|error| refused(error, arguments))?;
    record.pop();
    Ok((record, 0))
}
/// `regen rules`: the tables of this build, or the analysis of a supplied one. A table whose rules conflict
/// is analysed all the same: its document says `accepted: false` and the code is the command's 2.
pub(super) fn rules(arguments: &Value, call: &mut Call<'_>) -> Outcome {
    let mut words = words("rules", arguments, &[("--from", "from"), ("--to", "to")]);
    for (flag, name) in [
        ("--check", "candidate"),
        ("--source-model", "source_model"),
        ("--target-model", "target_model"),
    ] {
        if let Some(served) = call.take(name, arguments.get(name))? {
            words.extend([flag.to_owned(), served]);
        }
    }
    let (document, code) = call
        .command(words)
        .map_err(|error| refused(error, arguments))?;
    Ok((encoded(&document)?, code))
}
/// `regen model`: the model this build declares for a format, or a supplied model read as data, with a
/// supplied element list held to it. A list that does not fit is analysed all the same, as a conflicting table is.
pub(super) fn model(arguments: &Value, call: &mut Call<'_>) -> Outcome {
    let mut words = words("model", arguments, &[("--format", "format")]);
    for (flag, name, member) in [
        ("--check", "model", "candidate"),
        ("--elements", "elements", "elements"),
        ("--input", "input", "source"),
    ] {
        if let Some(served) = call.take(name, arguments.get(member))? {
            words.extend([flag.to_owned(), served]);
        }
    }
    let (document, code) = call
        .command(words)
        .map_err(|error| refused(error, arguments))?;
    Ok((encoded(&document)?, code))
}
/// What a supplied pair takes beside its two artifacts: each flag of `regen measure`, the name its bytes are served under, and the member that supplies them.
const PAIR: [(&str, &str, &str); 7] = [
    ("--input-elements", "input-elements", "source_elements"),
    (
        "--candidate-elements",
        "candidate-elements",
        "candidate_elements",
    ),
    ("--rules", "rules", "rules"),
    ("--rule-trace", "rule-trace", "rule_trace"),
    ("--source-model", "source-model", "source_model"),
    ("--target-model", "target-model", "target_model"),
    (
        "--inverse-candidate",
        "inverse-candidate",
        "inverse_candidate",
    ),
];
/// The resources a requirements format reads beside its artifact, as the commands bind them: each option, the
/// name its bytes are served under, and the member that supplies them.
const RESOURCES: [(&str, &str, &str); 3] = [
    ("--needs-config", "needs-config", "needs_config"),
    ("--mapping", "mapping", "mapping"),
    ("--loss", "loss", "loss"),
];
/// The limits a call runs under, selected as the commands select them: the stated capacity, else large where a
/// requirements format is named and bounded otherwise. The records state the limits, so both frontends select alike.
pub(super) fn capacity(arguments: &Value) -> Result<Limits> {
    format_cli::capacity(text(arguments, "capacity"), stated(arguments))
}
/// The bound resources the words of a command name, read from the artifacts of the call as the command reads them.
fn bound(args: &Args, call: &Call<'_>) -> Result<format_cli::BoundResources> {
    format_cli::BoundResources::capture(args, call.limits, |name, maximum| {
        Served::capture(call, name, maximum)
    })
}

fn measured_format<'a>(arguments: &'a Value, member: &str) -> Option<&'a str> {
    match member {
        "source" | "inverse_candidate" => text(arguments, "from"),
        "candidate" | "reference" => text(arguments, "to"),
        _ => None,
    }
}

/// One transformation through `regen measure`: its metrics record and, where asked, its trace. One that stops
/// is refused with the failure document the command prints, which carries the record of the stop under `metrics`.
fn single(
    arguments: &Value,
    call: &mut Call<'_>,
    trace: bool,
) -> std::result::Result<(Vec<u8>, Option<Vec<u8>>), Refused> {
    let mut words = words(
        "measure",
        arguments,
        &[
            ("--from", "from"),
            ("--to", "to"),
            ("--reference-origin", "reference_origin"),
            ("--capacity", "capacity"),
            ("--evidence", "evidence"),
            ("--conversion", "conversion"),
        ],
    );
    removed(arguments)?;
    words.extend(["--output", OUTPUT].map(str::to_owned));
    for (flag, name, member) in [
        ("--input", "input", "source"),
        ("--candidate", "candidate", "candidate"),
        ("--reference", "reference", "reference"),
    ]
    .into_iter()
    .chain(PAIR)
    .chain(RESOURCES)
    {
        if let Some(served) = call.take_as(
            name,
            arguments.get(member),
            measured_format(arguments, member),
        )? {
            words.extend([flag.to_owned(), served]);
        }
    }
    if set(arguments, "inverse") {
        words.push("--inverse".to_owned());
    }
    if trace {
        words.push("--trace".to_owned());
    }
    if let Some(maximum) = arguments.get("max_elements").and_then(Value::as_u64) {
        words.extend(["--max-elements".to_owned(), maximum.to_string()]);
    }
    match call.command(words) {
        Ok(_) => Ok((
            {
                call.attach();
                call.kept("regen-metrics.json")?
            },
            if trace {
                Some(call.kept("regen-trace.json")?)
            } else {
                None
            },
        )),
        Err(error) => {
            let Some((record, provider_diagnostics)) = call.stopped.take() else {
                return Err(refused(error, arguments));
            };
            Err(Refused::stopped(
                &build::EvaluationFailure {
                    error,
                    provider_diagnostics,
                },
                Some(&record),
                call.limits,
            ))
        }
    }
}
/// `regen measure`: the metrics record; with `trace`, both records in one envelope.
pub(super) fn measured(arguments: &Value, call: &mut Call<'_>) -> Outcome {
    let (metrics, traced) = single(arguments, call, set(arguments, "trace"))?;
    let Some(traced) = traced else {
        return Ok((metrics, 0));
    };
    let mut both = br#"{"format":"regen.mcp-measure/1","metrics":"#.to_vec();
    both.extend(metrics);
    both.extend_from_slice(br#","trace":"#);
    both.extend(traced);
    both.push(b'}');
    Ok((both, 0))
}
/// `regen measure --cases`: the manifest is written here from the stated cases, and the command freezes,
/// checks and measures the population as it does for a manifest on disk.
pub(super) fn cases(arguments: &Value, call: &mut Call<'_>) -> Outcome {
    removed(arguments)?;
    let mut listed = Vec::new();
    for case in arguments
        .get("cases")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = text(case, "id").ok_or_else(invalid)?;
        // A case without a source is not supplied: the command counts it as missing, and it stays in the population.
        let input = call
            .take_as(
                &format!("cases/{id}/input"),
                case.get("source"),
                text(arguments, "from"),
            )?
            .unwrap_or_else(|| format!("cases/{id}/input"));
        let mut entry = json!({"id":id,"input":input});
        // What a case supplies, under the member the manifest names it by.
        for (member, name) in [
            ("candidate", "candidate"),
            ("reference", "reference"),
            ("source_elements", "input_elements"),
            ("candidate_elements", "candidate_elements"),
            ("rule_trace", "rule_trace"),
            ("inverse_candidate", "inverse_candidate"),
        ] {
            if let Some(served) = call.take_as(
                &format!("cases/{id}/{name}"),
                case.get(member),
                measured_format(arguments, member),
            )? {
                entry[name] = json!(served);
            }
        }
        for name in ["label", "expect", "hold"] {
            if let Some(stated) = case.get(name) {
                entry[name] = stated.clone();
            }
        }
        listed.push(entry);
    }
    let title = text(arguments, "title").map_or_else(
        || {
            format!(
                "{} to {}",
                text(arguments, "from").unwrap_or_default(),
                text(arguments, "to").unwrap_or_default()
            )
        },
        str::to_owned,
    );
    call.supplied.insert(
        "cases.json".to_owned(),
        encoded(&json!({"format":measure::CASES_FORMAT,"title":title,"cases":listed}))?,
    );
    let mut words = words(
        "measure",
        arguments,
        &[
            ("--from", "from"),
            ("--to", "to"),
            ("--reference-origin", "reference_origin"),
            ("--expect-population", "expect_population"),
            ("--capacity", "capacity"),
            ("--evidence", "evidence"),
            ("--conversion", "conversion"),
        ],
    );
    words.extend(["--cases", "cases.json", "--output", OUTPUT].map(str::to_owned));
    for (flag, name, member) in [
        ("--rules", "rules", "rules"),
        ("--source-model", "source_model", "source_model"),
        ("--target-model", "target_model", "target_model"),
    ]
    .into_iter()
    .chain(RESOURCES)
    {
        if let Some(served) = call.take(name, arguments.get(member))? {
            words.extend([flag.to_owned(), served]);
        }
    }
    if set(arguments, "inverse") {
        words.push("--inverse".to_owned());
    }
    let (_, code) = call
        .command(words)
        .map_err(|error| refused(error, arguments))?;
    call.attach();
    let set = call.kept("regen-metrics-set.json")?;
    let reply = set_reply(&set, |id| {
        call.kept(&format!("members/{id}.metrics.json"))
            .map_err(|refused| Error::invalid("internal_result", refused.document.to_string()))
    })
    .ok()
    .ok_or_else(internal)?;
    Ok((reply, code))
}
/// The set and every measured member's result, as `regen measure --cases` delivers them: `regen.mcp-measure-set/1`
/// with the set and, in the set's order, each member with a record and that record byte for byte. What the tool
/// returns and what the command prints for a view of its products.
pub(super) fn set_reply(
    set: &[u8],
    mut member: impl FnMut(&str) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    let listed: Value = serde_json::from_slice(set).map_err(|error| {
        Error::invalid("internal_result", format!("the set is not JSON: {error}"))
    })?;
    let mut reply = br#"{"format":"regen.mcp-measure-set/1","metrics_set":"#.to_vec();
    reply.extend_from_slice(set);
    reply.extend_from_slice(br#","members":["#);
    let mut first = true;
    for member_of_set in listed
        .get("members")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|listed| listed.get("record_sha256").is_some_and(Value::is_string))
    {
        let id = member_of_set
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::missing("set member id"))?;
        let record = member(id)?;
        if !first {
            reply.push(b',');
        }
        first = false;
        reply.extend_from_slice(br#"{"id":"#);
        reply.extend_from_slice(&serde_json::to_vec(id).map_err(|error| {
            Error::invalid(
                "internal_result",
                format!("the id cannot be encoded: {error}"),
            )
        })?);
        reply.extend_from_slice(br#","metrics":"#);
        reply.extend_from_slice(&record);
        reply.push(b'}');
    }
    reply.extend_from_slice(b"]}");
    Ok(reply)
}
/// `regen trace`: the element trace of one transformation, as `regen measure --trace` installs it, or of a chain of steps.
pub(super) fn traced(arguments: &Value, call: &mut Call<'_>) -> Outcome {
    removed(arguments)?;
    let Some(steps) = arguments.get("steps").and_then(Value::as_array) else {
        call.tracing.set(true);
        return Ok((single(arguments, call, true)?.1.ok_or_else(internal)?, 0));
    };
    if ["from", "to", "source", "candidate", "inverse", "conversion"]
        .into_iter()
        .chain(PAIR.iter().map(|(.., member)| *member))
        .any(|name| arguments.get(name).is_some())
    {
        return Err(invalid());
    }
    chain(steps, arguments, call)
        .map(|record| (record, 0))
        .map_err(|mut refused| {
            advise(
                &mut refused.document,
                &stated(arguments).collect::<Vec<_>>(),
            );
            refused
        })
}
/// A chain as one trace: each step measured as `regen measure` measures one conversion, every layer listed once.
fn chain(
    steps: &[Value],
    arguments: &Value,
    call: &mut Call<'_>,
) -> std::result::Result<Vec<u8>, Refused> {
    let maximum = arguments
        .get("max_elements")
        .and_then(Value::as_u64)
        .map_or(trace::DEFAULT_MAX_ELEMENTS, |maximum| maximum as usize);
    let level = level(text(arguments, "evidence"))?;
    format_cli::preflight::temporary(&level, stated(arguments))?;
    let mut words = words("measure", arguments, &[("--capacity", "capacity")]);
    for (flag, name, member) in RESOURCES {
        if let Some(served) = call.take(name, arguments.get(member))? {
            words.extend([flag.to_owned(), served]);
        }
    }
    let (limits, cancel, plain) = (call.limits, call.cancel, Args::parse(words)?);
    let resources = bound(&plain, call)?;
    if level.name == "complete" {
        Served::producer(&*call)?;
    }
    let producer = measure_cli::Producer {
        complete: (level.name == "complete")
            .then(|| call.producer.get())
            .flatten(),
        summary: level.name == "summary",
        trace: true,
        cancel,
    };
    // Which step supplied its own source or candidate: the bindings and options of the chain's record.
    let mut supplied: Vec<[bool; 2]> = Vec::new();
    let broken = || {
        Refused::new(
            "chain_broken",
            Disposition::InvalidInput,
            "a step reads what the step before it wrote: the same format and, where its source is stated again, the same bytes",
        )
    };
    // The input, then what each step wrote; and each step's formats, mode and, where it ran, its native records.
    let (mut bytes, mut ran) = (
        Vec::<Vec<u8>>::new(),
        Vec::<(
            Profile,
            Profile,
            &'static str,
            Option<measure_cli::Conversion>,
        )>::new(),
    );
    for step in steps {
        let (source, target) = (
            format_cli::profile(text(step, "from").unwrap_or_default())?,
            format_cli::profile(text(step, "to").unwrap_or_default())?,
        );
        let mode = format_cli::conversion_mode(source, target)?;
        let stated = call.taken_as("source", step.get("source"), text(step, "from"))?;
        match (ran.last(), stated) {
            (None, Some(first)) => bytes.push(first),
            (None, None) => return Err(invalid()),
            (Some((_, written, ..)), stated) => {
                if *written != source
                    || stated.is_some_and(|stated| {
                        bytes
                            .last()
                            .is_none_or(|output| sha256(&stated) != sha256(output))
                    })
                {
                    return Err(broken());
                }
            }
        }
        supplied.push([ran.is_empty(), step.get("candidate").is_some()]);
        let entering = bytes.last().ok_or_else(internal)?;
        let (output, stage) =
            match call.taken_as("candidate", step.get("candidate"), text(step, "to"))? {
                Some(candidate) => (candidate, None),
                None => {
                    regen_formats::source::check_cancel(cancel)?;
                    let stage = producer
                        .transform(
                            &plain,
                            entering,
                            source,
                            target,
                            None,
                            &resources.context([Some(source), Some(target)]),
                            limits,
                            None,
                        )
                        .map_err(|failure| Refused::stopped(&failure, None, limits))?;
                    (stage.result().to_vec(), Some(stage))
                }
            };
        ran.push((source, target, mode, stage));
        bytes.push(output);
    }
    let names: Vec<[String; 3]> = (0..bytes.len())
        .map(|at| {
            if at == 0 {
                ["input".to_owned(), "input".to_owned(), "Input".to_owned()]
            } else {
                [
                    format!("output-{at}"),
                    format!("steps/{at}/{}", format_cli::destination(ran[at - 1].1)),
                    format!("Output {at}"),
                ]
            }
        })
        .collect();
    let layer = |at: usize| {
        let profile = if at == 0 { ran[0].0 } else { ran[at - 1].1 };
        Bound {
            layer: &names[at][0],
            artifact: &names[at][1],
            label: &names[at][2],
            role: if at == 0 {
                "source"
            } else if at + 1 == bytes.len() {
                "target"
            } else {
                "intermediate"
            },
            rank: at as u64,
            lane: 0,
            profile,
            media_type: format_cli::media(profile),
            bytes: &bytes[at],
        }
    };
    let (mut layers, mut measured) = (Vec::new(), Vec::new());
    for (index, (source, target, mode, stage)) in ran.iter().enumerate() {
        let id = format!("step-{}", index + 1);
        let subject = &Subject {
            id: &id,
            label: if source == target {
                "Normalize"
            } else {
                "Convert"
            },
            conversion: mode,
            operation: "serialize",
            source: layer(index),
            target: Some(layer(index + 1)),
            target_profile: None,
        };
        let context = resources.context([Some(*source), Some(*target)]);
        let step = match stage {
            Some(stage) => stage.measure(subject, &context, limits, cancel),
            None => measure::conversion_in(subject, None, &context, limits, cancel),
        }
        .map_err(|mut error| {
            format_cli::capacity_hint(&mut error, limits, false);
            error
        })?;
        if index == 0 {
            layers.push(step.source);
        }
        layers.extend(step.target);
        measured.push(step.step);
    }
    let (first, last) = (
        ran.first().ok_or_else(internal)?,
        ran.last().ok_or_else(internal)?,
    );
    let complete = trace::Trace::assemble(
        &format!("{} to {} in {} steps", first.0.id(), last.1.id(), ran.len()),
        "Every typed value of the input followed through each step of the chain.",
        None,
        layers,
        measured,
    )?;
    let record = measure_cli::product::trace(
        &trace::reduce(&complete, maximum, trace::DEFAULT_PER_STRATUM).map_err(|mut error| {
            format_cli::capacity_hint(&mut error, limits, false);
            error
        })?,
    )?;
    if record.len() > 4 << 20 {
        return Err(format_cli::trace_size_error(record.len(), limits).into());
    }
    // The chain's record: the trace in bare `main`, each step that ran in its own layer.
    let mut recorded = kept_cli::Recorded {
        operation: "regen.trace",
        ..Default::default()
    };
    let mut steps_option = Vec::new();
    for (index, ((source, target, _, stage), [first, candidate])) in
        ran.iter().zip(&supplied).enumerate()
    {
        let mut entry = json!({"from":format_cli::format_name(*source).unwrap_or(source.id()),
            "to":format_cli::format_name(*target).unwrap_or(target.id())});
        if *first {
            let key = format!("steps/{index}/source");
            if let Some(data) = bytes.get(index) {
                recorded.inputs.push(("source".into(), key.clone(), data));
            }
            kept_cli::put(&mut entry, "source", json!(["source", key]));
        }
        if *candidate {
            let key = format!("steps/{index}/candidate");
            if let Some(data) = bytes.get(index + 1) {
                recorded.inputs.push(("source".into(), key.clone(), data));
            }
            kept_cli::put(&mut entry, "candidate", json!(["source", key]));
        }
        if index == 0 {
            recorded.tally = stage.as_ref().and_then(measure_cli::Conversion::tally);
        }
        if let Some(stage) = stage.as_ref().and_then(measure_cli::Conversion::record) {
            if recorded.counted.is_none() && index == 0 {
                recorded.counted = Some(recorded.stages.len());
            }
            recorded.stages.push(kept_cli::Converted {
                stage: format!("layer/{index}/forward"),
                run: stage,
                output: Some(format_cli::destination(*target).to_owned()),
            });
        }
        steps_option.push(entry);
    }
    recorded.options.push(("steps", Value::Array(steps_option)));
    recorded.options.push(("max_elements", json!(maximum)));
    for ((name, role), bytes) in [
        ("needs_config", "configuration"),
        ("mapping", "configuration"),
        ("loss", "policy"),
    ]
    .into_iter()
    .zip(resources.supplied())
    {
        if let Some(bytes) = bytes {
            recorded.input(role, name, bytes);
            recorded.file(name, role, name);
        }
    }
    recorded.output("trace", "regen-trace.json", &record);
    recorded.retained.push(kept_cli::Retained {
        stage: "main".into(),
        path: "regen-trace.json".into(),
        role: "trace",
        key: "regen-trace.json".into(),
        bytes: &record,
    });
    let companion = producer.companion(&level, &recorded, limits)?;
    drop(recorded);
    call.attachment = companion;
    Ok(record)
}
fn inline_conversion_limit(observed: usize) -> Refused {
    Refused::new(
        "inline_limit",
        Disposition::LimitExceeded,
        format!(
            "Limit inline_bytes: at least {observed} bytes needed, {MAX_INLINE} bytes allowed (64 KiB). Use the CLI to install the output."
        ),
    )
}

#[cfg(feature = "jsonl")]
#[derive(Default)]
struct InlineConversion {
    bytes: Vec<u8>,
    overflowed: Option<usize>,
}

#[cfg(feature = "jsonl")]
impl Write for InlineConversion {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_INLINE - self.bytes.len() {
            self.overflowed = Some(self.bytes.len().saturating_add(bytes.len()));
            return Err(io::Error::other(
                "conversion exceeds the inline output limit",
            ));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn inline_output(target: Profile, bytes: &[u8], digest: &str) -> Value {
    let content = match std::str::from_utf8(bytes) {
        Ok(content) => ("content", json!(content)),
        Err(_) => ("content_base64", json!(encode64(bytes))),
    };
    json!({"id":format_cli::destination(target),"profile":target.id(),"media_type":format_cli::media(target),
        "bytes":bytes.len(),"sha256":digest,content.0:content.1})
}

fn convert_chain(
    chain: &regen_formats::route::chain::Chain,
    arguments: &Value,
    call: &mut Call<'_>,
    level: &regen_core::evidence::Level,
) -> std::result::Result<Vec<u8>, Refused> {
    let source = arguments.get("source").ok_or_else(invalid)?;
    let strict = set(arguments, "strict");
    conversion_chain::options(
        chain,
        RESOURCES.map(|(_, _, member)| arguments.get(member).is_some()),
        strict,
        text(source, "file"),
        None,
    )?;
    let budget = conversion_chain::budget(chain, call.limits);
    let limits = &budget.working;
    let mut files = [None, None, None];
    for (slot, (_, name, member)) in files.iter_mut().zip(RESOURCES) {
        if let Some(key) = call.take_limited(
            name,
            arguments.get(member),
            None,
            limits.control_bytes.min(limits.memory_bytes / 8),
        )? {
            *slot = Some(call.supplied.remove(&key).ok_or_else(internal)?);
        }
    }
    let bound = format_cli::BoundResources::supplied_chain(files, strict);
    let maximum = conversion_chain::input_limit(chain, &bound, limits)?;
    regen_formats::source::check_cancel(call.cancel)?;
    let name = call
        .take_limited("input", Some(source), None, maximum)?
        .ok_or_else(invalid)?;
    let input = call.supplied.remove(&name).ok_or_else(internal)?;
    let mut product = conversion_chain::execute(chain, input, &bound, budget, call.cancel)
        .map_err(|failure| Refused {
            code: error_code(&failure.cause),
            document: failure.document,
        })?;
    if product.bytes.len() > MAX_INLINE {
        return Err(inline_conversion_limit(product.bytes.len()));
    }
    let (from, to) = chain.endpoints();
    let digest = sha256(&product.bytes);
    conversion_chain::complete(&mut product.record, to, product.bytes.len(), &digest);
    let original = product.record.pointer("/layers/0").ok_or_else(internal)?;
    let mut head = json!({"format":CONVERSION_FORMAT,"conversion":"chain","from":arguments["from"],"to":arguments["to"],
        "input":{"id":name,"profile":from.id(),"media_type":format_cli::media(from),"bytes":original["bytes"],"sha256":original["sha256"]},
        "output":inline_output(to,&product.bytes,&digest),"evidence":{"level":level.name,"origin":level.origin.as_str()}});
    kept_cli::put(&mut head, "chain", product.record);
    #[cfg(feature = "sql")]
    if let Some(summary) = product.sql {
        kept_cli::put(&mut head, "sql", summary);
    }
    encoded(&head)
}

/// Return the converted bytes inline and attach any requested evidence companion.
pub(super) fn convert(arguments: &Value, call: &mut Call<'_>) -> Outcome {
    let command = format_cli::conversion_command(
        text(arguments, "from").unwrap_or_default(),
        text(arguments, "to").unwrap_or_default(),
        arguments.get("conversion").is_some() || arguments.get("via").is_some(),
    );
    let run = |call: &mut Call<'_>| -> std::result::Result<Vec<u8>, Refused> {
        // The removed selections name the level that replaces them.
        for (member, replacement) in [("mode", None), ("records", Some("complete"))] {
            if let Some(value) = text(arguments, member) {
                let replacement =
                    replacement.unwrap_or(if value == "quick" { "none" } else { "complete" });
                let refused: Refused = Error::invalid(
                    "removed_option",
                    format!("{member} was removed in 2.1: evidence {replacement} replaces it"),
                )
                .into();
                return Err(
                    refused.next(json!({"action":"replace_option","option":member,
                    "replacement":format!("evidence {replacement}")})),
                );
            }
        }
        let (from, to) = (
            text(arguments, "from").ok_or_else(invalid)?,
            text(arguments, "to").ok_or_else(invalid)?,
        );
        let (source, target) = (format_cli::profile(from)?, format_cli::profile(to)?);
        let via = text(arguments, "via");
        #[cfg(feature = "reqif")]
        if via.is_none()
            && source == Profile::Reqif
            && arguments
                .get("source")
                .and_then(|artifact| text(artifact, "file"))
                .is_some_and(format_cli::packed_path)
        {
            return Err(Refused::new(
                "reqifz_use_cli",
                Disposition::Unsupported,
                "use regen convert or regen normalize for a .reqifz archive; MCP cannot install its attachments",
            ));
        }
        let plan = conversion_chain::select(source, target, text(arguments, "conversion"), via)?;
        let level = conversion_chain::level(via, level(text(arguments, "evidence")))?;
        format_cli::preflight::temporary(&level, stated(arguments))?;
        let route = match plan {
            conversion_chain::Plan::Direct(route) => route,
            conversion_chain::Plan::Via(chain) => {
                return convert_chain(&chain, arguments, call, &level);
            }
        };
        let (mode, ..) = route.key();
        let name = call
            .take("input", arguments.get("source"))?
            .ok_or_else(invalid)?;
        let mut words = words(
            command,
            arguments,
            &[("--capacity", "capacity"), ("--conversion", "conversion")],
        );
        for (flag, name, member) in RESOURCES {
            if let Some(served) = call.take(name, arguments.get(member))? {
                words.extend([flag.to_owned(), served]);
            }
        }
        #[cfg(feature = "sql")]
        if set(arguments, "strict") {
            words.push("--strict".into());
        }
        let (limits, args) = (call.limits, Args::parse(words)?);
        #[cfg(feature = "sql")]
        sql::options(&args, source, target, mode)?;
        let resources = bound(&args, call)?;
        let input = call.supplied.get(&name).ok_or_else(internal)?;
        let destination = format_cli::destination(target);
        let context = resources.context([Some(source), Some(target)]);
        #[cfg(feature = "sql")]
        let sql_summary;
        let (result, companion) = if level.recording.is_none() {
            #[cfg(feature = "sql")]
            sql::admit_input(source, target, input.len(), limits)?;
            #[cfg(feature = "sql")]
            let codec = sql::Codec::default();
            #[cfg(feature = "sql")]
            let context = regen_formats::Context {
                sql: regen_formats::sql::Context {
                    codec: Some(&codec),
                    ..context.sql
                },
                ..context
            };
            let refuse = |error| {
                let (cause, document) = format_cli::plain::refusal(error, limits, None);
                Refused {
                    document,
                    code: error_code(&cause),
                }
            };
            let tree = || {
                regen_formats::convert_plain(
                    mode,
                    source,
                    target,
                    input,
                    &context,
                    limits,
                    call.cancel,
                    true,
                )
                .map_err(refuse)
            };
            #[cfg(feature = "jsonl")]
            let result = if let Some(regen_formats::route::Plain::Records(route)) = route.plain() {
                let mut output = InlineConversion::default();
                let converted =
                    route.convert(input.as_slice(), &mut output, true, limits, call.cancel);
                if let Some(observed) = output.overflowed {
                    return Err(inline_conversion_limit(observed));
                }
                converted.map_err(refuse)?;
                output.bytes
            } else {
                tree()?
            };
            #[cfg(not(feature = "jsonl"))]
            let result = tree()?;
            #[cfg(feature = "sql")]
            {
                sql_summary = codec.summary.into_inner();
            }
            (result, None)
        } else {
            let at = format_cli::At {
                renderer: Served::producer(&*call)?.renderer(),
                args: &args,
                level: &level,
                source,
                target,
                mode,
                destination,
                bound: context,
            };
            let converted = at
                .convert(input, limits)
                .map_err(|failure| Refused::stopped(&failure, None, limits))?;
            let result = converted
                .evaluation
                .generation
                .get("result")
                .ok_or_else(internal)?
                .read_bytes(limits.output_bytes, &NeverCancel)?
                .into_owned();
            #[cfg(feature = "sql")]
            {
                let mut report = converted.report;
                sql_summary = report.pointer_mut("/convenience/sql").map(Value::take);
            }
            (result, converted.companion)
        };
        if result.len() > MAX_INLINE {
            return Err(inline_conversion_limit(result.len()));
        }
        let output = inline_output(target, &result, &sha256(&result));
        let evidence = match &companion {
            Some(kept) => json!({"level":level.name,"origin":level.origin.as_str(),
                "companion":{"id":kept.name,"media_type":kept.media,"bytes":kept.length,"sha256":kept.digest}}),
            None => json!({"level":level.name,"origin":level.origin.as_str()}),
        };
        let head = json!({"format":CONVERSION_FORMAT,"conversion":mode,"from":from,"to":to,
            "input":{"id":name,"profile":source.id(),"media_type":format_cli::media(source),"bytes":input.len(),"sha256":sha256(input)},
            "output":output,"evidence":evidence});
        // A dump conversion also returns what it omitted and the rules it used.
        #[cfg(feature = "sql")]
        let head = match (head, sql_summary) {
            (Value::Object(mut members), Some(summary)) => {
                members.insert("sql".into(), summary);
                Value::Object(members)
            }
            (head, _) => head,
        };
        call.attachment = companion;
        encoded(&head)
    };
    run(call).map(|record| (record, 0)).map_err(|mut refused| {
        if refused
            .document
            .pointer("/next/action")
            .and_then(Value::as_str)
            != Some("replace_option")
        {
            let formats: Vec<_> = stated(arguments).collect();
            advise(&mut refused.document, &formats);
            if arguments.get("conversion").is_none() {
                conversion_chain::advise(
                    &mut refused.document,
                    &formats,
                    arguments.get("via").is_some(),
                );
            }
            quicker(&mut refused.document, command);
        }
        refused
    })
}

/// Form the view of a measurement's products, as the command prints it, before they are installed: a view
/// the products cannot answer is refused while nothing has changed. No view was asked for: nothing to check.
pub(super) fn measure_view(
    files: &[(String, &'static str, Vec<u8>)],
    view: &views::View,
    limits: &Limits,
) -> Result<Vec<u8>> {
    let file = |name: &str| {
        files
            .iter()
            .find(|(path, ..)| path == name)
            .map(|(.., bytes)| &bytes[..])
    };
    let (record, operation) = match (
        file("regen-metrics-set.json"),
        file("regen-metrics.json"),
        file("regen-trace.json"),
    ) {
        (Some(set), ..) => (
            set_reply(set, |id| {
                file(&format!("members/{id}.metrics.json"))
                    .map(<[u8]>::to_vec)
                    .ok_or_else(|| Error::missing("set member record"))
            })?,
            "regen.measure-set",
        ),
        (None, Some(metrics), Some(trace)) => (
            [
                &br#"{"format":"regen.mcp-measure/1","metrics":"#[..],
                metrics,
                &br#","trace":"#[..],
                trace,
                &b"}"[..],
            ]
            .concat(),
            "regen.measure",
        ),
        (None, Some(metrics), None) => (metrics.to_vec(), "regen.measure"),
        _ => return Err(Error::missing("measurement product for view")),
    };
    let mut bytes = views::of(&record, view, operation, limits)?;
    bytes.push(b'\n');
    Ok(bytes)
}
/// The commands of the operations a server also reaches. On the command line their `--json` failure document carries `next`.
pub(super) const COMMANDS: [&str; 10] = [
    "requirement-set",
    "map",
    "capabilities",
    "trace",
    "rules",
    "model",
    "measure",
    "convert",
    "normalize",
    "source-index",
];
/// The commands that take `--detail summary|full` and `--select PART`, and then print the view on standard output.
pub(super) const VIEWED: [&str; 5] = ["capabilities", "trace", "rules", "model", "measure"];
/// The command-line frontend of those operations, around `run`, which runs a command as it always ran:
/// the view of the record where one is asked for, and the refusal with what to do next. `regen measure`
/// installs as before and prints the view of the record it installed, so the digest a summary cites is the
/// digest of the installed file.
pub(super) fn command(
    args: &Args,
    run: fn(&Args) -> Result<(CliOutput, u8)>,
) -> Option<Result<(CliOutput, u8)>> {
    COMMANDS
        .contains(&args.command.as_str())
        .then(|| frontend(args, run))
}
fn frontend(args: &Args, run: fn(&Args) -> Result<(CliOutput, u8)>) -> Result<(CliOutput, u8)> {
    use crate::views::{self, Detail, View};
    let viewed = VIEWED.contains(&args.command.as_str());
    let asked = viewed && (args.values.contains_key("--detail") || !args.selected.is_empty());
    let formats: Vec<_> = format_cli::command_formats(args).collect();
    let limits = Limits::bounded();
    // With --json a refusal is its document on standard output; without, the error as every command prints it.
    let advised = |mut document: Value, code: u8| {
        // A removed option's refusal names its replacement; nothing replaces that.
        let replaced =
            document.pointer("/next/action").and_then(Value::as_str) == Some("replace_option");
        if !replaced && (args.command != "map" || document.get("next").is_none()) {
            advise(&mut document, &formats);
        }
        if args.command == "convert" && !args.values.contains_key("--conversion") {
            conversion_chain::advise(&mut document, &formats, args.values.contains_key("--via"));
        }
        if matches!(args.command.as_str(), "convert" | "normalize") {
            quicker(&mut document, &args.command);
        }
        (CliOutput::Json(document), code)
    };
    let attempt = || -> Result<(CliOutput, u8)> {
        let view = View::parse(
            args.values
                .get("--detail")
                .filter(|_| viewed)
                .map(String::as_str),
            if viewed {
                args.selected.as_slice()
            } else {
                &[]
            },
            Detail::Full,
        )?;
        let mut plain = Args {
            rendering: args.rendering.clone(),
            command: args.command.clone(),
            values: args.values.clone(),
            selected: if viewed {
                Vec::new()
            } else {
                args.selected.clone()
            },
            sources: args.sources.clone(),
            registrations: args.registrations.clone(),
            adapter_descriptors: args.adapter_descriptors.clone(),
            json: args.json,
        };
        if viewed {
            plain.values.remove("--detail");
        }
        let printed = |record: &[u8], operation: &str, code: u8| -> Result<(CliOutput, u8)> {
            let mut bytes = views::of(record, &view, operation, &limits)?;
            bytes.push(b'\n');
            Ok((CliOutput::Raw(bytes), code))
        };
        let whole = |document: &Value| {
            serde_json::to_vec(document)
                .map_err(|_| Error::invalid("internal_result", "the record cannot be encoded"))
        };
        match args.command.as_str() {
            "capabilities" => {
                let (record, code) = capabilities::run(&plain, &limits)?;
                printed(&whole(&record)?, "regen.capabilities", code)
            }
            "trace" => match trace_cli::run(&plain)? {
                (Ok((record, code)), pending, diagram_req) => {
                    // The view is formed first; the companion is installed only for a product that is printed.
                    let product = printed(&record, "regen.trace", code)?;
                    pending.finish()?;
                    #[cfg(feature = "diagram")]
                    if code == 0
                        && let Some((dir, depth)) = diagram_req
                    {
                        trace_cli::install_diagram(
                            plain.root_path(),
                            &dir,
                            depth,
                            &record,
                            &limits,
                        )?;
                    }
                    #[cfg(not(feature = "diagram"))]
                    let _ = diagram_req;
                    Ok(product)
                }
                (Err(refused), _, _) => {
                    if !args.json {
                        let top = refused
                            .document
                            .pointer("/diagnostics/0/message")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        if let Some(inner) = provider_error(&refused.document) {
                            notice!(
                                "regen: trace: {}: {}",
                                refused.code(),
                                inner["message"].as_str().unwrap_or_default()
                            );
                        }
                        notice!(
                            "regen: {}: {top}",
                            refused
                                .document
                                .pointer("/diagnostics/0/code")
                                .and_then(Value::as_str)
                                .unwrap_or("trace")
                        );
                    }
                    Ok((
                        if args.json {
                            CliOutput::Json(refused.document)
                        } else {
                            CliOutput::Raw(Vec::new())
                        },
                        refused.code,
                    ))
                }
            },
            "rules" | "model" if asked => match run(&plain)? {
                (CliOutput::Json(record), code) => printed(
                    &whole(&record)?,
                    if args.command == "rules" {
                        "regen.rules"
                    } else {
                        "regen.model"
                    },
                    code,
                ),
                other => Ok(other),
            },
            "measure" if asked => {
                plain.json = true;
                // The products are viewed before anything is installed: a selector they do not answer refuses
                // the command and leaves the output as it was.
                let mut prepared = Vec::new();
                let (report, code) = measure_cli::measure_command(
                    &plain,
                    &format_cli::capacity_limits(&plain)?,
                    None,
                    Some((&view, &mut prepared)),
                )?;
                if report["transformation"] == "not_accepted" {
                    return Ok(advised(report, code));
                }
                // A failed case-set expectation still installs the products behind the requested view.
                if code == 0 || (code == 4 && plain.values.contains_key("--cases")) {
                    Ok((CliOutput::Raw(prepared), code))
                } else {
                    Ok((CliOutput::Json(report), code))
                }
            }
            _ => Ok(match run(&plain)? {
                installation @ (CliOutput::Json(_), 8) => installation,
                (CliOutput::Json(document), code)
                    if document["transformation"] == "not_accepted" =>
                {
                    advised(document, code)
                }
                other => other,
            }),
        }
    };
    attempt().or_else(|mut error| {
        if error
            .refusal
            .as_ref()
            .is_some_and(|r| r.what == error.message)
        {
            format_cli::capacity_hint(&mut error, &format_cli::capacity_limits(args)?, false);
        }
        if !args.json {
            return Err(error);
        }
        Ok(advised(error_value(&error), error_code(&error)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(feature = "evidence-zip")]
    fn measured_stop_keeps_the_last_diagnostics_without_replaying() -> Result<()> {
        let limits = Limits {
            report_bytes: 256 * 1024,
            ..Limits::bounded()
        };
        let producer = OnceCell::new();
        let mut call = Call::new(None, &producer, &limits, &NeverCancel);
        let arguments = json!({"from":"json","to":"json","evidence":"complete","source":{"content":format!("\"{}\"", "x".repeat(16_000))}});
        format_cli::EVALUATIONS.set(0);
        let refused = measured(&arguments, &mut call)
            .err()
            .ok_or_else(|| Error::missing("expected a refusal"))?;
        // A measurement reads compact rows from its one evaluation: nothing is evaluated again.
        assert_eq!(format_cli::EVALUATIONS.get(), 1);
        assert_eq!(refused.code(), "limit_exceeded");
        assert_eq!(
            refused.document.pointer("/metrics/disposition"),
            Some(&json!("limit_exceeded"))
        );
        assert_eq!(
            refused.document.pointer("/metrics/format"),
            Some(&json!("regen.transformation-metrics/2"))
        );
        assert!(
            refused
                .document
                .pointer("/provider_diagnostics/0/diagnostics/0/message")
                .is_some()
        );
        // The removed selection is refused with the level that replaces it, before anything runs.
        let mut removed = arguments.clone();
        removed
            .as_object_mut()
            .ok_or_else(|| Error::missing("measurement arguments"))?
            .insert("records".into(), json!("compact"));
        format_cli::EVALUATIONS.set(0);
        let explicit = measured(
            &removed,
            &mut Call::new(None, &producer, &limits, &NeverCancel),
        )
        .err()
        .ok_or_else(|| Error::missing("expected a refusal of the removed selection"))?;
        assert_eq!(format_cli::EVALUATIONS.get(), 0);
        assert_eq!(
            explicit.document.get("next"),
            Some(
                &json!({"action":"replace_option","option":"records","replacement":"evidence complete"})
            )
        );
        Ok(())
    }
    #[cfg(debug_assertions)]
    #[test]
    fn measurement_and_trace_visit_provider_decisions_once_without_a_native_plan() -> Result<()> {
        let limits = Limits::bounded();
        for level in ["none", "summary"] {
            for (index, op) in [measured, traced, cases].into_iter().enumerate() {
                let producer = OnceCell::new();
                let mut call = Call::new(None, &producer, &limits, &NeverCancel);
                let mut arguments = json!({"from":"json","to":"json","evidence":level,"source":{"content":"{\"n\":123}"}});
                if index == 2 {
                    arguments = json!({"from":"json","to":"json","evidence":level,"cases":[{"id":"one","source":arguments.get("source")}]});
                }
                let before = measure::passes();
                let outcome = op(&arguments, &mut call)
                    .map_err(|error| Error::invalid("measurement", error.document.to_string()))?;
                assert_eq!(outcome.1, 0);
                assert_eq!(measure::passes() - before, 1);
                assert!(producer.get().is_none());
                assert_eq!(call.attachment.is_some(), level == "summary");
                match call.attachment.map(|summary| summary.payload) {
                    Some(kept_cli::Payload::Summary(bytes)) => {
                        assert!(bytes.len() <= 4096);
                        regen_core::evidence::Summary::operation(&bytes)?;
                    }
                    #[cfg(feature = "evidence-zip")]
                    Some(kept_cli::Payload::Archive { .. }) => {
                        return Err(Error::missing("expected a summary"));
                    }
                    None => (),
                }
            }
        }
        Ok(())
    }
    /// The population of source units is counted only where a record or summary lists them: the tool converts
    /// such a document at `none` and, refused at `summary`, names `--evidence none`. A depth refusal is the
    /// input's.
    #[test]
    fn a_population_refusal_names_evidence_none_and_a_depth_refusal_the_input() -> Result<()> {
        let limits = Limits {
            units: 5000,
            ..Limits::bounded()
        };
        let producer = OnceCell::new();
        let mut call = Call::new(None, &producer, &limits, &NeverCancel);
        let content = format!("[{}0]", "0,".repeat(5000));
        let args = json!({"from":"json","to":"json","source":{"content":content}});
        assert!(convert(&args, &mut call).is_ok());
        let args =
            json!({"from":"json","to":"json","evidence":"summary","source":{"content":content}});
        let refused = convert(
            &args,
            &mut Call::new(None, &producer, &limits, &NeverCancel),
        )
        .err()
        .ok_or_else(|| Error::missing("expected a population refusal"))?;
        assert_eq!(
            refused.document.get("next"),
            Some(
                &json!({"action":"select_less","evidence":"none","command":"regen normalize --evidence none"})
            )
        );
        assert!(
            refused
                .document
                .pointer("/diagnostics/0/message")
                .and_then(Value::as_str)
                .is_some_and(|m| m.starts_with(format_cli::POPULATION_RECORD_HINT))
        );
        assert!(
            refused
                .document
                .pointer("/diagnostics/0/message")
                .and_then(Value::as_str)
                .is_some_and(|m| m.contains("convert the document in parts"))
        );
        let args = json!({"from":"json","to":"json","source":{"content":format!("{}0{}", "[".repeat(70), "]".repeat(70))}});
        let refused = convert(
            &args,
            &mut Call::new(None, &producer, &limits, &NeverCancel),
        )
        .err()
        .ok_or_else(|| Error::missing("expected an input depth refusal"))?;
        assert_eq!(
            refused.document.get("next"),
            Some(&json!({"action":"fix_input"}))
        );
        assert_eq!(
            refused
                .document
                .pointer("/provider_diagnostics/0/diagnostics/0/message"),
            Some(&json!("JSON depth"))
        );
        assert_eq!(refused.code, 5);
        for level in ["none", "summary", "complete"] {
            if level == "complete" && !cfg!(feature = "evidence-zip") {
                continue;
            }
            let mut args = args.clone();
            args.as_object_mut()
                .ok_or_else(|| Error::missing("conversion arguments"))?
                .insert("evidence".into(), json!(level));
            let failure = convert(
                &args,
                &mut Call::new(None, &producer, &limits, &NeverCancel),
            )
            .err()
            .ok_or_else(|| Error::missing("expected a depth refusal"))?;
            let message = failure
                .document
                .pointer("/diagnostics/0/message")
                .ok_or_else(|| Error::missing("depth diagnostic"))?;
            assert!(
                message.as_str().is_some_and(|m| m.contains("Limit depth")
                    && m.contains("64 levels allowed")
                    && m.contains("reduce the nesting")),
                "{level}: {message}"
            );
        }
        assert_eq!(refused.document.get("host_validation"), Some(&Value::Null));
        Ok(())
    }

    #[cfg(all(feature = "yaml", feature = "jsonl"))]
    #[test]
    fn chain_byte_limits_name_the_total_and_never_offer_more_memory() -> Result<()> {
        let producer = OnceCell::new();
        for (input, to, name, allowed, step) in [
            ("[1]", "jsonl", "output_bytes", 5, 2),
            ("[1]", "jsonl", "stream_bytes", 8, 2),
            ("[1]", "jsonl", "spool_bytes", 1, 2),
            ("[1]", "jsonl", "input_resource_bytes", 3, 1),
            ("[1]", "jsonl", "output_bytes", 4, 2),
            ("'x'", "jsonl", "output_bytes", 2, 1),
            #[cfg(feature = "rst")]
            (
                "documents: [{outline: [{heading: Clock}]}]",
                "rst",
                "spool_bytes",
                1,
                2,
            ),
        ] {
            let mut limits = Limits::bounded();
            match name {
                "stream_bytes" => limits.stream_bytes = allowed,
                "spool_bytes" => limits.spool_bytes = allowed,
                "input_resource_bytes" => limits.input_resource_bytes = allowed,
                _ => limits.output_bytes = allowed,
            }
            let args = json!({"from":"yaml","to":to,"via":"auto","evidence":"none","source":{"content":input}});
            let stop = convert(
                &args,
                &mut Call::new(None, &producer, &limits, &NeverCancel),
            )
            .err()
            .ok_or_else(|| Error::missing("expected a chain refusal"))?;
            assert_eq!(stop.code, 5);
            assert_eq!(stop.document.pointer("/where/step"), Some(&json!(step)));
            let message = stop
                .document
                .pointer("/diagnostics/0/message")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::missing("chain diagnostic"))?;
            assert!(message.starts_with(&format!("step {step} (")), "{message}");
            assert!(message.contains(&format!("Limit {name} (")), "{message}");
            assert!(
                message.contains(&format!("bytes needed, {allowed} bytes allowed")),
                "{message}"
            );
            assert!(!message.contains("--capacity large"), "{message}");
        }
        Ok(())
    }

    #[cfg(feature = "jsonl")]
    #[test]
    fn streamed_conversion_admits_exactly_the_inline_output_limit() -> Result<()> {
        let limits = Limits::bounded();
        let producer = OnceCell::new();
        let run = |lines: usize| {
            convert(
                &json!({"from":"jsonl","to":"jsonl","evidence":"none","source":{"content":"0\n".repeat(lines)}}),
                &mut Call::new(None, &producer, &limits, &NeverCancel),
            )
        };
        let (bytes, _) = run(MAX_INLINE / 2)
            .map_err(|refused| Error::invalid("test", refused.document.to_string()))?;
        let output = parse_json(&bytes)?;
        let expected = "0\n".repeat(MAX_INLINE / 2);
        assert_eq!(
            output.pointer("/output/content").and_then(Value::as_str),
            Some(expected.as_str())
        );
        let refused = run(MAX_INLINE / 2 + 1)
            .err()
            .ok_or_else(|| Error::missing("expected an inline limit refusal"))?;
        assert_eq!(refused.code(), "inline_limit");
        assert_eq!(
            refused
                .document
                .pointer("/next/action")
                .and_then(Value::as_str),
            Some("use_cli")
        );
        Ok(())
    }

    #[test]
    fn long_size_refusals_preserve_the_location_quantities_and_next_action() -> Result<()> {
        const GUIDE: &str = "https://regen.critx.ai/guide/workload-size/";
        let error = Error::limit(format!(
            "input {}: observed 8193, allowed 8192{}",
            "é\n\u{1b}\u{202e}".repeat(6000),
            format_cli::EVIDENCE_HINT
        ))
        .at(8192);
        let mut document = error_value(&error);
        quicker(&mut document, "normalize");
        let text = document
            .pointer("/diagnostics/0/message")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::missing("size diagnostic"))?;
        assert!(
            text.chars().count() <= MESSAGE_CHARACTERS
                && !text.contains(['\n', '\u{1b}', '\u{202e}'])
        );
        assert!(text.contains("more characters)") && text.contains("observed 8193, allowed 8192"));
        assert_eq!(document.to_string().matches(GUIDE).count(), 1);
        assert_eq!(document.get("byte_offset"), Some(&json!(8192)));
        assert_eq!(
            document.pointer("/next/action"),
            Some(&json!("select_less"))
        );
        assert!(!error.message.contains(GUIDE));
        assert!(
            !Error::invalid("usage", "invalid limit_exceeded")
                .diagnostic_message()
                .contains(GUIDE)
        );
        Ok(())
    }

    #[test]
    fn a_diagnostic_message_is_bounded_and_its_control_characters_escaped() {
        use crate::{MESSAGE_CHARACTERS, bounded_message};
        // Within the bound a message keeps its bytes; a control character is written as its escape.
        let fits = "a".repeat(MESSAGE_CHARACTERS);
        assert_eq!(bounded_message(&fits), fits);
        assert_eq!(
            bounded_message("duplicate object member a\nb\u{7}"),
            "duplicate object member a\\nb\\u{7}"
        );
        // Above it, cut at a character with the number of characters left out, the note inside the bound.
        let long = format!("duplicate object member {}", "é".repeat(6018));
        let cut = bounded_message(&long);
        let kept = cut.split('…').next().unwrap();
        assert!(
            cut.chars().count() <= MESSAGE_CHARACTERS && long.starts_with(kept),
            "{cut}"
        );
        assert!(
            cut.ends_with(&format!(
                "… ({} more characters)",
                long.chars().count() - kept.chars().count()
            )),
            "{cut}"
        );
        // Every message of a failure document, its own and its providers', is bounded where the document is formed.
        let refused: Refused = Error::invalid("json_member", long.clone()).into();
        assert_eq!(refused.document["diagnostics"][0]["message"], json!(cut));
        assert_eq!(
            bounded_diagnostics(json!([{"diagnostics":[{"message":long}]}]))[0]["diagnostics"][0]["message"],
            json!(cut)
        );
    }
    #[test]
    fn base64_is_canonical_rfc_4648() {
        for (encoded, bytes) in [
            ("", &b""[..]),
            ("Zg==", b"f"),
            ("Zm8=", b"fo"),
            ("Zm9v", b"foo"),
            ("Zm9vYmFy", b"foobar"),
            ("+/8=", &[0xfb, 0xff]),
        ] {
            assert_eq!(base64(encoded).as_deref(), Some(bytes), "{encoded}");
            assert_eq!(encode64(bytes), encoded);
        }
        // No missing or misplaced padding, no whitespace, no other alphabet, no stray bits.
        for refused in [
            "Zg", "Zg=", "Z===", "=Zg=", "Zm9v\n", "Zm 9", "Zm9-", "Zh==", "Zm9=", "Zg==Zg==",
        ] {
            assert_eq!(base64(refused), None, "{refused}");
        }
    }
    #[test]
    fn a_run_refused_for_its_records_is_told_the_form_that_carries_it() {
        let refused = |message: &str| {
            let mut refused = Refused::from(Error::new(
                Disposition::LimitExceeded,
                "provider_operation",
                message,
            ));
            quicker(&mut refused.document, "convert");
            refused.document["next"].clone()
        };
        assert_eq!(
            refused("stopped: --records compact failed"),
            json!({"action":"fix_input"})
        );
        assert_eq!(
            refused(format_cli::EVIDENCE_HINT),
            json!({"action":"select_less","evidence":"none","command":"regen convert --evidence none"})
        );
        // A measurement's hint names the command that writes the output alone, and selects nothing.
        assert_eq!(
            refused(format_cli::QUICK_HINT),
            json!({"action":"fix_input"})
        );
        assert_eq!(refused("stopped"), json!({"action":"fix_input"}));
    }
    #[test]
    fn every_refusal_says_what_to_do_next_from_the_closed_list() {
        for (code, disposition, action) in [
            ("usage", Disposition::InvalidInput, "fix_input"),
            ("json_toml_null", Disposition::Unsupported, "fix_input"),
            ("busy", Disposition::LimitExceeded, "retry_later"),
            ("changed_source", Disposition::InvalidInput, "retry_later"),
            (
                "format_unreadable",
                Disposition::Unsupported,
                "supply_artifact",
            ),
            (
                "conversion_profile",
                Disposition::Unsupported,
                "supply_artifact",
            ),
            (
                "inverse_undeclared",
                Disposition::Unsupported,
                "supply_artifact",
            ),
            ("result_limit", Disposition::LimitExceeded, "select_less"),
            ("inline_limit", Disposition::LimitExceeded, "use_cli"),
            ("artifact_limit", Disposition::LimitExceeded, "use_cli"),
            ("format_feature", Disposition::Unsupported, "needs_feature"),
            ("internal_result", Disposition::ProviderError, "report"),
            ("stopped", Disposition::Cancelled, "retry_later"),
        ] {
            let refused = Refused::new(code, disposition, "fixed text");
            assert_eq!(
                (
                    refused.code(),
                    refused.document["next"]["action"].as_str(),
                    refused.document["disposition"].as_str()
                ),
                (code, Some(action), Some(disposition_name(disposition)))
            );
            assert!(
                refused.code >= 2,
                "a refusal is an error result in both frontends"
            );
        }
        // The provider's own code names the cause where it reported one.
        let mut document = json!({"disposition":"unsupported","diagnostics":[{"code":"provider_operation"}],"provider_diagnostics":[{"diagnostics":[{"severity":"warning","code":"w"},{"severity":"error","code":"json_toml_null"}]}]});
        advise(&mut document, &[]);
        assert_eq!(
            (cause(&document), &document["next"]),
            ("json_toml_null", &json!({"action":"fix_input"}))
        );
    }
}
