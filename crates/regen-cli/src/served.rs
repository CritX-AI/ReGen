// SPDX-License-Identifier: Apache-2.0
//! The operations both frontends call on bytes that are not installed
//! anywhere: the measuring commands through `measure_cli::serve`, conversion
//! and normalization through `MeasureProducer::transform_in` with the output and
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
use crate::format_cli::{self, MeasureProducer, Stage};
use crate::measure_cli::{self, Served};
use regen_core::Cancellation;
use regen_formats::{
    Profile,
    measure::{self, Bound, Retained, Run, Subject, trace},
};
use serde_json::{Value, json};
use std::cell::{OnceCell, RefCell};

pub(super) const CONVERSION_FORMAT: &str = "regen.conversion/1";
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
    /// A refusal of this frontend's own: a code from a closed vocabulary with fixed text.
    pub(super) fn new(code: &'static str, disposition: Disposition, message: &'static str) -> Self {
        Error::new(disposition, code, message).into()
    }
    /// Where in the arguments the refusal arose: a pointer of members the contract names, and the keyword that failed. A place, never a value.
    pub(super) fn at(mut self, pointer: &str, keyword: &str) -> Self {
        self.document["where"] = json!({"pointer":pointer,"keyword":keyword});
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
            .map_or(Value::Null, crate::bounded_diagnostics);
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
    #[cfg_attr(not(test), allow(dead_code))]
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
/// The code that names the cause in a failure document: the provider's first error, else the failure's own.
pub(super) fn cause(document: &Value) -> &str {
    document["provider_diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|record| record["diagnostics"].as_array().into_iter().flatten())
        .find(|diagnostic| diagnostic["severity"] == "error")
        .and_then(|diagnostic| diagnostic["code"].as_str())
        .or(document["diagnostics"][0]["code"].as_str())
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
            json!({"action":"needs_feature","feature":formats.iter().find_map(|name| crate::capabilities::missing_feature(name))})
        }
        ("mcp_unavailable", _) => json!({"action":"needs_feature","feature":"mcp"}),
        ("imports_unavailable", _) => json!({"action":"needs_feature","feature":"imports"}),
        ("xml_unavailable", _) => json!({"action":"needs_feature","feature":"xml"}),
        ("explore_unavailable", _) => json!({"action":"needs_feature","feature":"diagram"}),
        ("format_unreadable", _) => {
            json!({"action":"supply_artifact","artifact":"element_list","format":"regen.element-list/1"})
        }
        ("conversion_profile", _) => json!({"action":"supply_artifact","artifact":"candidate"}),
        ("inverse_undeclared", _) => {
            json!({"action":"supply_artifact","artifact":"inverse_candidate"})
        }
        ("result_limit", _) => json!({"action":"select_less"}),
        ("inline_limit" | "artifact_limit" | "artifact_count" | "mode_served", _) => {
            json!({"action":"use_cli"})
        }
        (_, "dependency_incomplete") => json!({"action":"supply_artifact"}),
        (_, "invalid_input" | "unsupported" | "limit_exceeded") => json!({"action":"fix_input"}),
        _ => json!({"action":"report"}),
    };
    document["next"] = next;
}
/// A run refused because its records exceed the capacity says so in its message and names what carries it:
/// the compact form, which keeps every record, before the quick mode, which writes none. `next` names the
/// first the message names, with its command.
pub(super) fn quicker(document: &mut Value, command: &str) {
    if document["disposition"] != "limit_exceeded" {
        return;
    }
    let message = document["diagnostics"][0]["message"]
        .as_str()
        .unwrap_or_default();
    let next = if message.contains("--records compact") {
        json!({"action":"select_less","records":"compact","command":format!("regen {command} --records compact")})
    } else if message.contains("--mode quick") {
        json!({"action":"select_less","mode":"quick","command":format!("regen {command} --mode quick")})
    } else {
        return;
    };
    document["next"] = next;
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
    let mapping = input(call, args, "mapping")?;
    let body = if name == "regen_map" {
        let limits: regen_formats::report_map::MapLimits = args
            .get("limits")
            .map(|v| serde_json::from_value(v.clone()).map_err(|_| invalid()))
            .transpose()?
            .unwrap_or_default();
        let compiled = regen_formats::report_map::compile(
            borrowed(&mapping).ok_or_else(invalid)?.1,
            &limits,
            call.cancel,
        )?;
        let mut files = BTreeMap::new();
        let mut remaining = limits.report_bytes;
        for (index, binding) in args
            .get("sources")
            .filter(|_| compiled.maps_positions())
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
        crate::import_cli::map(
            compiled,
            &call
                .taken("source", args.get("source"))?
                .ok_or_else(invalid)?,
            &files,
            call.cancel,
        )?
    } else {
        let (key, source) = input(call, args, "source")?.ok_or_else(invalid)?;
        let property = input(call, args, "property")?;
        let config = input(call, args, "needs_config")?;
        let property = borrowed(&property);
        let resources = regen_formats::requirement_set::Resources {
            mapping: borrowed(&mapping),
            needs_configuration: borrowed(&config),
            properties: property.as_slice(),
        };
        crate::import_cli::import(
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
    stopped: RefCell<Option<Vec<u8>>>,
}
impl Served for Call<'_> {
    fn capture(&self, name: &str, maximum: u64) -> Result<Vec<u8>> {
        let bytes = self
            .supplied
            .get(name)
            .ok_or_else(|| Error::missing("the call supplied no such artifact"))?;
        if bytes.len() as u64 > maximum {
            return Err(Error::limit("supplied artifact"));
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
                .filter(|(name, ..)| RECORDS.contains(&name.as_str()))
                .map(|(name, _, bytes)| (name.clone(), bytes.clone())),
        );
    }
    fn stopped(&self, record: Vec<u8>, _: Option<String>) {
        *self.stopped.borrow_mut() = Some(record);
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
        }
    }
    /// Admit one artifact for the role `name`. The name its bytes are served under, where the caller stated it.
    fn take(
        &mut self,
        name: &str,
        artifact: Option<&Value>,
    ) -> std::result::Result<Option<String>, Refused> {
        let Some(artifact) = artifact else {
            return Ok(None);
        };
        self.artifacts += 1;
        if self.artifacts > MAX_ARTIFACTS {
            return Err(Refused::new(
                "artifact_count",
                Disposition::LimitExceeded,
                "a call supplies at most 256 artifacts",
            ));
        }
        let encoding = || {
            Refused::new(
                "artifact_encoding",
                Disposition::InvalidInput,
                "an artifact is exactly one of content and content_base64, canonical RFC 4648 with padding",
            )
        };
        let limit = || {
            Refused::new(
                "artifact_limit",
                Disposition::LimitExceeded,
                "a supplied artifact holds at most 4 MiB",
            )
        };
        let (served, bytes) = match (
            text(artifact, "content"),
            text(artifact, "content_base64"),
            text(artifact, "file"),
        ) {
            (Some(content), None, None) => (name.to_owned(), content.as_bytes().to_vec()),
            (None, Some(encoded), None) if encoded.len() > MAX_ARTIFACT.div_ceil(3) * 4 => {
                return Err(limit());
            }
            (None, Some(encoded), None) => (name.to_owned(), base64(encoded).ok_or_else(encoding)?),
            // A file is read under the root with the limits of the commands, and named as the commands name it.
            (None, None, Some(path)) => (
                path.to_owned(),
                self.root.ok_or_else(encoding)?.capture(
                    path,
                    self.limits
                        .stream_bytes
                        .min(self.limits.input_resource_bytes),
                )?,
            ),
            _ => return Err(encoding()),
        };
        if bytes.len() > MAX_ARTIFACT && artifact.get("file").is_none() {
            return Err(limit());
        }
        if text(artifact, "sha256").is_some_and(|stated| stated != sha256(&bytes)) {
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
        Ok(self
            .take(name, artifact)?
            .and_then(|served| self.supplied.remove(&served)))
    }
    /// Run the command these words spell, on the artifacts of the call.
    fn command(&self, words: Vec<String>) -> Result<(Value, u8)> {
        measure_cli::serve(&Args::parse(words)?, self.limits, Some(self))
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
fn stated(arguments: &Value) -> Vec<&str> {
    ["from", "to", "format"]
        .iter()
        .filter_map(|name| text(arguments, name))
        .chain(
            arguments
                .get("steps")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .flat_map(|step| [text(step, "from"), text(step, "to")])
                .flatten(),
        )
        .collect()
}
fn refused(error: Error, arguments: &Value) -> Refused {
    let mut refused = Refused::from(error);
    advise(&mut refused.document, &stated(arguments));
    refused
}

/// `regen capabilities`: the record of this build.
pub(super) fn capabilities(call: &Call<'_>) -> Outcome {
    Ok((encoded(&crate::capabilities::record(call.limits)?)?, 0))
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
    let mut words = vec!["measure".to_owned()];
    if let Some(named) = stated(arguments)
        .into_iter()
        .find(|name| format_cli::large_format(name))
    {
        words.extend(["--from".to_owned(), named.to_owned()]);
    }
    if let Some(name) = text(arguments, "capacity") {
        words.extend(["--capacity".to_owned(), name.to_owned()]);
    }
    format_cli::capacity_limits(&Args::parse(words)?)
}
/// The bound resources the words of a command name, read from the artifacts of the call as the command reads them.
fn bound(args: &Args, call: &Call<'_>) -> Result<format_cli::BoundResources> {
    format_cli::BoundResources::capture(args, call.limits, |name, maximum| {
        Served::capture(call, name, maximum)
    })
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
            ("--records", "records"),
            ("--conversion", "conversion"),
        ],
    );
    words.extend(["--output", OUTPUT].map(str::to_owned));
    let mut input = None;
    for (flag, name, member) in [
        ("--input", "input", "source"),
        ("--candidate", "candidate", "candidate"),
        ("--reference", "reference", "reference"),
    ]
    .into_iter()
    .chain(PAIR)
    .chain(RESOURCES)
    {
        if let Some(served) = call.take(name, arguments.get(member))? {
            if member == "source" {
                input = Some(served.clone());
            }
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
    match call.command(words.clone()) {
        Ok(_) => Ok((
            call.kept("regen-metrics.json")?,
            if trace {
                Some(call.kept("regen-trace.json")?)
            } else {
                None
            },
        )),
        Err(error) => {
            let Some(record) = call.stopped.take() else {
                return Err(refused(error, arguments));
            };
            // The command's failure document carries the provider's diagnostics. The served command hands back the
            // record alone, so the conversion that stopped is run once more for them; a supplied pair ran nothing.
            let ran = if arguments.get("candidate").is_some() {
                None
            } else {
                let (source, target) = (
                    format_cli::profile(text(arguments, "from").unwrap_or_default())?,
                    format_cli::profile(text(arguments, "to").unwrap_or_default())?,
                );
                let (bytes, args) = (
                    input
                        .and_then(|name| call.supplied.get(&name))
                        .ok_or_else(internal)?,
                    Args::parse(words)?,
                );
                let named = text(arguments, "conversion")
                    .map(|named| format_cli::named_conversion(named, source, target))
                    .transpose()?;
                Some(
                    Served::producer(&*call)?
                        .transform_as(
                            &args,
                            bytes,
                            source,
                            target,
                            named,
                            &bound(&args, call)?.context([Some(source), Some(target)]),
                            call.limits,
                        )
                        .err()
                        .ok_or_else(internal)?,
                )
            };
            Err(Refused::stopped(
                &ran.unwrap_or_else(|| build::EvaluationFailure {
                    error,
                    provider_diagnostics: build::ProviderDiagnostics::default(),
                }),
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
            .take(&format!("cases/{id}/input"), case.get("source"))?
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
            if let Some(served) = call.take(&format!("cases/{id}/{name}"), case.get(member))? {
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
            ("--records", "records"),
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
    call.command(words)
        .map_err(|error| refused(error, arguments))?;
    Ok((call.kept("regen-metrics-set.json")?, 0))
}
/// `regen trace`: the element trace of one transformation, as `regen measure --trace` installs it, or of a chain of steps.
pub(super) fn traced(arguments: &Value, call: &mut Call<'_>) -> Outcome {
    let Some(steps) = arguments.get("steps").and_then(Value::as_array) else {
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
            advise(&mut refused.document, &stated(arguments));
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
    let mut words = words(
        "measure",
        arguments,
        &[("--capacity", "capacity"), ("--records", "records")],
    );
    for (flag, name, member) in RESOURCES {
        if let Some(served) = call.take(name, arguments.get(member))? {
            words.extend([flag.to_owned(), served]);
        }
    }
    let (limits, cancel, plain) = (call.limits, call.cancel, Args::parse(words)?);
    let resources = bound(&plain, call)?;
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
        Vec::<(Profile, Profile, &'static str, Option<Stage>)>::new(),
    );
    for step in steps {
        let (source, target) = (
            format_cli::profile(text(step, "from").unwrap_or_default())?,
            format_cli::profile(text(step, "to").unwrap_or_default())?,
        );
        let mode = format_cli::conversion_mode(source, target)?;
        let stated = call.taken("source", step.get("source"))?;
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
        let entering = bytes.last().ok_or_else(internal)?;
        let (output, stage) = match call.taken("candidate", step.get("candidate"))? {
            Some(candidate) => (candidate, None),
            None => {
                let stage = Served::producer(&*call)?
                    .transform_in(
                        &plain,
                        entering,
                        source,
                        target,
                        &resources.context([Some(source), Some(target)]),
                        limits,
                    )
                    .map_err(|failure| Refused::stopped(&failure, None, limits))?;
                (stage.result.clone(), Some(stage))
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
        let (id, records) = (
            format!("step-{}", index + 1),
            [
                "dispositions",
                "provenance",
                "inventory",
                "source-units",
                "output-units",
            ]
            .map(|record| format!("steps/{}/format-{record}.json", index + 1)),
        );
        // A step whose records are compact is read with the unit tables its rows refer to.
        let units =
            stage
                .as_ref()
                .and_then(|stage| stage.units.as_ref())
                .map(|(source, output)| {
                    [
                        Retained {
                            id: &records[3],
                            bytes: source,
                        },
                        Retained {
                            id: &records[4],
                            bytes: output,
                        },
                    ]
                });
        let run = stage.as_ref().map(|stage| Run {
            dispositions: Retained {
                id: &records[0],
                bytes: &stage.dispositions,
            },
            provenance: Retained {
                id: &records[1],
                bytes: &stage.provenance,
            },
            inventory: Some(Retained {
                id: &records[2],
                bytes: &stage.inventory,
            }),
        });
        let step = measure::conversion_with(
            &Subject {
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
            },
            run.as_ref(),
            units.as_ref(),
            &resources.context([Some(*source), Some(*target)]),
            limits,
            cancel,
        )?;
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
    let record = trace::reduce(&complete, maximum, trace::DEFAULT_PER_STRATUM)?.to_bytes()?;
    if record.len() > 4 << 20 {
        return Err(Error::limit("the element trace exceeds 4 MiB; lower max_elements").into());
    }
    Ok(record)
}
/// `regen convert` and, with `to` equal to `from`, `regen normalize`, without installation: the output the
/// command writes, inline, and the format records it installs beside it, each by digest and in full: the
/// inventory, the dispositions and the provenance, and for a run whose records are compact the two unit tables.
/// The record is `regen.conversion/1`; its summary leaves the records out and keeps their digests.
pub(super) fn convert(arguments: &Value, call: &mut Call<'_>) -> Outcome {
    let run = |call: &mut Call<'_>| -> std::result::Result<Vec<u8>, Refused> {
        let (from, to) = (
            text(arguments, "from").ok_or_else(invalid)?,
            text(arguments, "to").ok_or_else(invalid)?,
        );
        let (source, target) = (format_cli::profile(from)?, format_cli::profile(to)?);
        // A conversion its two formats do not select alone is named, as `convert --conversion` names it.
        let named = text(arguments, "conversion")
            .map(|named| format_cli::named_conversion(named, source, target))
            .transpose()?;
        // The quick mode writes no per-unit records. This operation returns them, and the producer writes them always.
        if text(arguments, "mode") == Some("quick") {
            return Err(Refused::new(
                "mode_served",
                Disposition::Unsupported,
                "this operation runs the full mode and returns its per-unit records; the quick mode runs through the command",
            ));
        }
        let mode = match named {
            Some(mode) => mode,
            None => format_cli::conversion_mode(source, target)?,
        };
        let name = call
            .take("input", arguments.get("source"))?
            .ok_or_else(invalid)?;
        let mut words = words(
            if source == target {
                "normalize"
            } else {
                "convert"
            },
            arguments,
            &[
                ("--capacity", "capacity"),
                ("--records", "records"),
                ("--conversion", "conversion"),
            ],
        );
        for (flag, name, member) in RESOURCES {
            if let Some(served) = call.take(name, arguments.get(member))? {
                words.extend([flag.to_owned(), served]);
            }
        }
        let (limits, args) = (call.limits, Args::parse(words)?);
        let resources = bound(&args, call)?;
        let input = call.supplied.get(&name).ok_or_else(internal)?;
        let stage = Served::producer(&*call)?
            .transform_as(
                &args,
                input,
                source,
                target,
                named,
                &resources.context([Some(source), Some(target)]),
                limits,
            )
            .map_err(|failure| Refused::stopped(&failure, None, limits))?;
        if stage.result.len() > MAX_INLINE {
            return Err(Refused::new(
                "inline_limit",
                Disposition::LimitExceeded,
                "the output exceeds 64 KiB and is not returned inline; the command installs it",
            ));
        }
        let mut output = json!({"id":format_cli::destination(target),"profile":target.id(),"media_type":format_cli::media(target),"bytes":stage.result.len(),"sha256":sha256(&stage.result)});
        match std::str::from_utf8(&stage.result) {
            Ok(content) => output["content"] = json!(content),
            Err(_) => output["content_base64"] = json!(encode64(&stage.result)),
        }
        let head = json!({"format":CONVERSION_FORMAT,"conversion":mode,"from":from,"to":to,
            "input":{"id":name,"profile":source.id(),"media_type":format_cli::media(source),"bytes":input.len(),"sha256":sha256(input)},"output":output});
        // Each format record enters as its own bytes, so what is returned is what the command installs.
        let mut record = encoded(&head)?;
        record.pop();
        record.extend_from_slice(br#","records":{"#);
        let mut installed = vec![
            ("inventory", "format-inventory.json", &stage.inventory),
            (
                "dispositions",
                "format-dispositions.json",
                &stage.dispositions,
            ),
            ("provenance", "format-provenance.json", &stage.provenance),
        ];
        // A run whose records are compact also writes the unit tables its dispositions and provenance refer to.
        if let Some((source, output)) = &stage.units {
            installed.extend([
                ("source_units", "format-source-units.json", source),
                ("output_units", "format-output-units.json", output),
            ]);
        }
        for (index, (member, id, bytes)) in installed.into_iter().enumerate() {
            if index > 0 {
                record.push(b',');
            }
            let whole = !bytes.contains(&b'\n')
                && serde_json::from_slice::<serde::de::IgnoredAny>(bytes).is_ok();
            let mut entry = encoded(&json!({"id":id,"bytes":bytes.len(),"sha256":sha256(bytes)}))?;
            entry.pop();
            record.extend(encoded(&json!(member))?);
            record.push(b':');
            record.extend(entry);
            if whole {
                record.extend_from_slice(br#","record":"#);
                record.extend_from_slice(bytes);
            } else {
                record.extend_from_slice(br#","content":"#);
                record.extend(encoded(&json!(String::from_utf8_lossy(bytes)))?);
            }
            record.push(b'}');
        }
        record.extend_from_slice(b"}}");
        Ok(record)
    };
    run(call).map(|record| (record, 0)).map_err(|mut refused| {
        advise(&mut refused.document, &stated(arguments));
        let command = if text(arguments, "from") == text(arguments, "to") {
            "normalize"
        } else {
            "convert"
        };
        quicker(&mut refused.document, command);
        // The full mode stopped at a limit of its capacity: its per-unit records cost several hundred bytes a typed value.
        // The command runs the same conversion without them, and installs an output of any size.
        if refused.document["disposition"] == "limit_exceeded"
            && refused.document["next"]["action"] == "fix_input"
        {
            refused.document["next"] =
                json!({"action":"use_cli","command":format!("regen {command} --mode quick")});
        }
        // What only the command does is named with the option that does it.
        if cause(&refused.document) == "mode_served" {
            refused.document["next"]["command"] = json!(format!("regen {command} --mode quick"));
        }
        refused
    })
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
    let formats: Vec<&str> = ["--from", "--to", "--format"]
        .iter()
        .filter_map(|flag| args.values.get(*flag).map(String::as_str))
        .collect();
    let limits = Limits::bounded();
    // With --json a refusal is its document on standard output; without, the error as every command prints it.
    let advised = |mut document: Value, code: u8| {
        if args.command != "map" || document.get("next").is_none() {
            advise(&mut document, &formats);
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
                let (record, code) = crate::capabilities::run(&plain, &limits)?;
                printed(&whole(&record)?, "regen.capabilities", code)
            }
            "trace" => match crate::trace_cli::run(&plain)? {
                Ok((record, code)) => printed(&record, "regen.trace", code),
                Err(refused) => {
                    eprintln!(
                        "regen: {}: {}",
                        refused.code(),
                        refused.document["diagnostics"][0]["message"]
                            .as_str()
                            .unwrap_or_default()
                    );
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
                let (CliOutput::Json(report), code) = run(&plain)? else {
                    return Err(Error::invalid(
                        "internal_result",
                        "the command reported nothing",
                    ));
                };
                if report["transformation"] == "not_accepted" {
                    return Ok(advised(report, code));
                }
                if code != 0 {
                    return Ok((CliOutput::Json(report), code));
                }
                let set = plain.values.contains_key("--cases");
                let (mut record, stated) = if set {
                    (
                        whole(&report["metrics_set"])?,
                        &report["metrics_set_sha256"],
                    )
                } else {
                    (whole(&report["metrics"])?, &report["metrics_sha256"])
                };
                let differs = || {
                    Error::invalid(
                        "internal_result",
                        "the installed record is not the reported one",
                    )
                };
                if stated.as_str() != Some(sha256(&record).as_str()) {
                    return Err(differs());
                }
                if plain.values.contains_key("--trace") {
                    let root = HostRoot::authorize(Path::new(
                        plain.values.get("--root").map_or(".", String::as_str),
                    ))?;
                    let trace = root.capture(
                        &format!("{}/regen-trace.json", plain.get("--output")?),
                        4 << 20,
                    )?;
                    if report["trace"]["sha256"].as_str() != Some(sha256(&trace).as_str()) {
                        return Err(differs());
                    }
                    record = [
                        &br#"{"format":"regen.mcp-measure/1","metrics":"#[..],
                        &record[..],
                        &br#","trace":"#[..],
                        &trace[..],
                        &b"}"[..],
                    ]
                    .concat();
                }
                printed(
                    &record,
                    if set {
                        "regen.measure-set"
                    } else {
                        "regen.measure"
                    },
                    0,
                )
            }
            _ => Ok(match run(&plain)? {
                (CliOutput::Json(document), code)
                    if document["transformation"] == "not_accepted" =>
                {
                    advised(document, code)
                }
                other => other,
            }),
        }
    };
    attempt().or_else(|error| {
        if !args.json {
            return Err(error);
        }
        eprintln!("regen: {error}");
        Ok(advised(error_value(&error), error_code(&error)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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
            crate::bounded_diagnostics(json!([{"diagnostics":[{"message":long}]}]))[0]["diagnostics"]
                [0]["message"],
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
            refused("stopped: --records compact keeps every record, and --mode quick writes none"),
            json!({"action":"select_less","records":"compact","command":"regen convert --records compact"})
        );
        assert_eq!(
            refused("stopped: --mode quick writes the output without records"),
            json!({"action":"select_less","mode":"quick","command":"regen convert --mode quick"})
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
