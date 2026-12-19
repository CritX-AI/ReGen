// SPDX-License-Identifier: Apache-2.0
//! Optional run records. Parse the effective level before computing evidence.
//! The collection callback is not entered for `none` or an unavailable encoder.
//! ```
//! use regen_core::evidence::{Recording, record_if_requested};
//! let level = Recording::parse("none")?;
//! let companion = record_if_requested(level, |level, _| match level {
//!     Recording::Summary(_) => "regen-summary.json",
//!     Recording::Complete(_) => "regen-evidence.zip",
//! });
//! assert_eq!(companion, None);
//! # Ok::<(), regen_core::Error>(())
//! ```
//!
//! Build the bindings and counts inside the callback, from the actual run:
//! ```
//! use regen_core::evidence::{Binding, Counts, Outcomes, Producer, Record, Recording, record_if_requested};
//! let summary = record_if_requested(Recording::parse("summary")?, |level, inputs| {
//!     let Recording::Summary(summary) = level else { unreachable!() };
//!     let outputs = [Binding::new(inputs, "primary".into(), "result".into(), Some(6), regen_core::sha256(b"result"))];
//!     # let observed_executable_digest = regen_core::sha256(b"example executable");
//!     let producer = Producer { sha256: observed_executable_digest, version: env!("CARGO_PKG_VERSION").into() };
//!     let record = Record::new(inputs, &producer, "regen.capabilities", &[], &outputs);
//!     let mut counts = Counts::unmeasured(inputs);
//!     counts.syntax = Some(Outcomes { mapped: 1, ..Outcomes::default() });
//!     summary.encode(record, &counts)
//! }).transpose()?;
//! # Ok::<(), regen_core::Error>(())
//! ```
//!
//! The complete writer takes the expected logical population, not a directory:
//! ```no_run
//! use regen_core::evidence::{Member, Parameters, Producer, Record, Recording, Run, Selection, record_if_requested};
//! use std::{io, path::Path};
//! record_if_requested(Recording::parse("complete")?, |level, inputs| {
//!     let Recording::Complete(writer) = level else { unreachable!() };
//!     let selection = Selection { capacity: "bounded".into(), checks: vec![], evidence: "complete".into(),
//!         origin: "explicit".into(), parameters: Parameters::default(), site_capacity: None };
//!     let run = Run::new(inputs, "regen.capabilities".into(), selection, vec![], vec![]);
//!     # let observed_executable_digest = regen_core::sha256(b"example executable");
//!     let producer = Producer { version: env!("CARGO_PKG_VERSION").into(), sha256: observed_executable_digest };
//!     let record = Record::new(inputs, &producer, &run.operation, &[], &[]);
//!     let members = [Member { path: "run.json", role: "run", stage: "main", bytes: None }];
//!     writer.write(Path::new("regen-evidence.zip"), record, &run, &members, |_| Ok(io::empty()))
//! }).transpose()?;
//! # Ok::<(), regen_core::Error>(())
//! ```
use crate::{BoundedBytes, Error, Result, StreamHasher, capacity::SUMMARY_BYTES};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

#[cfg(feature = "evidence-zip")]
mod payload;
#[cfg(feature = "evidence-zip")]
pub mod read;
#[cfg(feature = "evidence-zip")]
mod write;

/// The two positive choices. Use `Option<Recording>` for an optional companion.
#[derive(Clone, Copy, Debug)]
pub enum Recording {
    Summary(Summary),
    Complete(Complete),
}

impl Recording {
    /// Resolve a level without starting a collector or opening a file.
    /// # Errors
    /// Refuses unknown levels and complete retention without `evidence-zip`.
    pub fn parse(name: &str) -> Result<Option<Self>> {
        match name {
            "none" => Ok(None),
            "summary" => Ok(Some(Self::Summary(Summary(())))),
            "complete" if cfg!(feature = "evidence-zip") => Ok(Some(Self::Complete(Complete(())))),
            "complete" => Err(zip_unavailable()),
            _ => Err(invalid("choose evidence none, summary or complete")),
        }
    }
}

/// The environment variable that selects a level where no option does.
pub const ENVIRONMENT: &str = "REGEN_EVIDENCE";

/// Which selection decided the effective level, highest priority first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The command's `--evidence` option or the tool's `evidence` argument.
    Explicit,
    /// [`ENVIRONMENT`].
    Environment,
    /// The selected project's `evidence`.
    Project,
    /// Nothing selected a level: `none`.
    Default,
}

impl Origin {
    /// The spelling of `selection.origin` and of a command's result.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Environment => "environment",
            Self::Project => "project",
            Self::Default => "default",
        }
    }
}

/// The effective level of one run: its name, the selection it came from and, for `summary`
/// and `complete`, the companion it permits.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub name: &'static str,
    pub origin: Origin,
    pub recording: Option<Recording>,
}

impl Level {
    /// Resolve the effective level, highest priority first: the explicit selection, the
    /// environment's value, the selected project's, then `none`. A lower selection is read only
    /// when no higher one is present: with an explicit selection the environment's value is not
    /// decoded. A selection that is present holds one of the three levels; an empty value is
    /// refused like any other, so that an environment variable set to an unset shell variable
    /// cannot lower a default silently. Starts no collector.
    /// # Errors
    /// Names the selection that holds an unknown value and the three valid ones; refuses
    /// `complete` in a build without `evidence-zip`.
    pub fn resolve(
        explicit: Option<&str>,
        environment: Option<&std::ffi::OsStr>,
        project: Option<&str>,
    ) -> Result<Self> {
        let (value, origin, place) = match (explicit, environment, project) {
            (Some(value), _, _) => (value, Origin::Explicit, "--evidence"),
            (None, Some(value), _) => (
                value.to_str().ok_or_else(|| {
                    Error::invalid(
                        "evidence_level",
                        format!(
                            "{ENVIRONMENT} is not UTF-8; unset it, or choose none, summary or complete"
                        ),
                    )
                })?,
                Origin::Environment,
                ENVIRONMENT,
            ),
            (None, None, Some(value)) => (value, Origin::Project, "the project's evidence"),
            (None, None, None) => ("none", Origin::Default, ""),
        };
        let name = match value {
            "none" => "none",
            "summary" => "summary",
            "complete" => "complete",
            _ => {
                return Err(Error::invalid(
                    "evidence_level",
                    format!("{place} {value:?} is not a level; choose none, summary or complete"),
                ));
            }
        };
        Ok(Self {
            name,
            origin,
            recording: Recording::parse(name)?,
        })
    }
}

fn zip_unavailable() -> Error {
    Error::new(
        crate::contracts::Disposition::Unsupported,
        "evidence_zip_unavailable",
        "complete evidence needs the evidence-zip feature; rebuild regen-cli with --features evidence-zip (the default build has it), or regen-core with --features evidence-zip as a library",
    )
}

/// Permission to construct writer inputs. Borrowed only inside the collection callback.
#[derive(Debug)]
pub struct Inputs(());

/// Enter the collector only for an explicitly selected companion. Put evidence
/// allocation, source opening and audit-row visits inside `collect`.
pub fn record_if_requested<T>(
    level: Option<Recording>,
    collect: impl FnOnce(Recording, &Inputs) -> T,
) -> Option<T> {
    level.map(|level| collect(level, &Inputs(())))
}

/// Explicit request for `regen-summary.json`. Does not initialize ZIP support.
#[derive(Clone, Copy, Debug)]
pub struct Summary(());

mod summary;

/// Explicit request for `regen-evidence.zip`.
#[derive(Debug, Clone, Copy)]
pub struct Complete(());

/// One declared payload (including `main/run.json`). Bytes are supplied lazily by the caller.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Member<'a> {
    pub path: &'a str,
    pub role: &'a str,
    pub stage: &'a str,
    /// A known logical length is charged before opening the stream and verified at EOF.
    pub bytes: Option<u64>,
}
/// Native observation reference in this check's stage.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub path: String,
    pub pointer: String,
}
/// One actual check, including the identity of its checker.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub checker: [String; 2],
    pub id: String,
    #[serde(deserialize_with = "crate::required_nullable")]
    pub observation: Option<Observation>,
    pub outcome: String,
    pub stage: String,
}
/// Actual result of a selected inverse or reconstruction conversion.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversionOutcome {
    /// An earlier refusal or a supplied candidate made this phase unnecessary.
    #[default]
    NotAttempted,
    /// The record must contain this phase's conversion.
    Completed,
    /// No converted output; the value is the native diagnostic code.
    Refused(String),
}
/// Resolved operation slots. Option values contain canonical JSON text, not display strings.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameters {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<[String; 2]>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_format: Option<String>,
}
/// Effective capacity, retention origin, parameters and selected checks of the invocation.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub capacity: String,
    pub checks: Vec<[String; 2]>,
    pub evidence: String,
    pub origin: String,
    pub parameters: Parameters,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_capacity: Option<String>,
}
/// Typed `regen.run/1` control. Field order in the serializer is RFC 8785 order.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Run {
    pub bindings: Vec<Binding>,
    pub checks: Vec<Check>,
    pub format: String,
    pub operation: String,
    pub selection: Selection,
}

impl Run {
    /// Record the resolved selection, actual bindings and checks.
    #[must_use]
    pub fn new(
        _: &Inputs,
        operation: String,
        selection: Selection,
        bindings: Vec<Binding>,
        checks: Vec<Check>,
    ) -> Self {
        Self {
            bindings,
            checks,
            format: "regen.run/1".into(),
            operation,
            selection,
        }
    }
}

impl Complete {
    /// Install a complete companion. `members` is the plan-derived population,
    /// including `run.json`. `open` supplies each native member once, in order;
    /// it is not called for `run.json`. No stream has to seek.
    /// # Errors
    /// Refuses inconsistent controls, paths, roles, sizes and admission limits.
    /// Errors before rename leave the destination unchanged. A directory flush
    /// error occurs after installation. Success acknowledges file and parent
    /// flushes, not independent verification of persistence after power loss.
    pub fn write<R: io::Read>(
        self,
        dest: &Path,
        record: Record<'_>,
        run: &Run,
        members: &[Member<'_>],
        open: impl FnMut(Member<'_>) -> Result<R>,
    ) -> Result<()> {
        #[cfg(feature = "evidence-zip")]
        {
            write::write(write::Target::Path(dest), record, run, members, open).map(|_| ())
        }
        #[cfg(not(feature = "evidence-zip"))]
        {
            let _ = (dest, record, run, members, open);
            Err(zip_unavailable())
        }
    }
    /// Write a complete record as [`Complete::write`] does, into an unnamed temporary file in `dir` (Linux's
    /// `O_TMPFILE`), and return that file read from its start. The record has no name while it is written or
    /// afterwards, and the system removes it when the file is closed, also when the process ends abruptly.
    /// `None`, with nothing written, where the platform has no unnamed temporary file.
    /// # Errors
    /// As [`Complete::write`], and the filesystem of `dir` refusing an unnamed file.
    pub fn write_unnamed<R: io::Read>(
        self,
        dir: &Path,
        record: Record<'_>,
        run: &Run,
        members: &[Member<'_>],
        open: impl FnMut(Member<'_>) -> Result<R>,
    ) -> Result<Option<File>> {
        #[cfg(feature = "evidence-zip")]
        {
            if read::anonymous_file(dir).is_none() {
                return Ok(None);
            }
            write::write(write::Target::Unnamed(dir), record, run, members, open)
        }
        #[cfg(not(feature = "evidence-zip"))]
        {
            let _ = (dir, record, run, members, open);
            Err(zip_unavailable())
        }
    }
}

/// Running executable's digest and version, from its observed package identity.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Producer {
    pub sha256: String,
    pub version: String,
}

/// A native role/key identity. Only digest-only run bindings may lack a length.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Binding {
    #[serde(deserialize_with = "crate::required_nullable")]
    pub bytes: Option<u64>,
    pub key: String,
    pub role: String,
    pub sha256: String,
}

impl Binding {
    /// Bind one observed native role and key to its digest and optional length.
    #[must_use]
    pub fn new(_: &Inputs, role: String, key: String, bytes: Option<u64>, sha256: String) -> Self {
        Self {
            bytes,
            key,
            role,
            sha256,
        }
    }

    fn identity(&self) -> (&str, &str) {
        (&self.role, &self.key)
    }
}

/// Metadata common to both companions. Borrow the strictly ordered binding lists.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Record<'a> {
    pub producer: &'a Producer,
    pub operation: &'a str,
    pub inputs: &'a [Binding],
    pub outputs: &'a [Binding],
}

impl<'a> Record<'a> {
    /// Borrow the observed producer and the ordered input and output inventories.
    #[must_use]
    pub fn new(
        _: &Inputs,
        producer: &'a Producer,
        operation: &'a str,
        inputs: &'a [Binding],
        outputs: &'a [Binding],
    ) -> Self {
        Self {
            producer,
            operation,
            inputs,
            outputs,
        }
    }
}

const MAX_COUNT: u64 = (1 << 53) - 1;
fn options(op: &str) -> Option<&'static str> {
    Some(match op.strip_prefix("regen.")? {
        "capabilities" => "",
        "convert" | "normalize" => "source mapping loss needs_config",
        "rules" => "candidate source_model target_model",
        "model" => "format candidate elements source",
        "measure" | "measure-time" | "explore" => {
            "source candidate source_elements candidate_elements reference reference_origin inverse inverse_results inverse_candidate trace max_elements rule_trace rules source_model target_model needs_config mapping loss time explore"
        }
        "measure-set" => {
            "cases title expect_population inverse reference_origin rules source_model target_model needs_config mapping loss time explore"
        }
        "trace" => {
            "source candidate source_elements candidate_elements inverse_candidate steps inverse inverse_results rules rule_trace source_model target_model max_elements needs_config mapping loss"
        }
        "roundtrip" => "source relation preformat needs_config mapping loss",
        "requirement-set" => "format source mapping needs_config property emit",
        "map" => "source sources mapping limits",
        "source-index" => "source format",
        "select" => "command source pointer selection declaration schema profiles",
        "operate" => "command source config sources declaration",
        "render" => "source template sources",
        "site" => "command kind project config sources",
        "serve" => {
            "command kind project source sources template refresh export ticks interval_ms inventory layout session entry source_routing source_root inputs_root resource_root"
        }
        "documentation" => "source_root inputs_root resource_root source_routing",
        "documentation-assembly" => {
            "profile api_scope case_sensitive_output diagram_model_bundle sources"
        }
        "diagram" => "source config view",
        "graph" => "source config select from to max_hops",
        "verify-inventory" => "inventory sources",
        "recover" => "action",
        "identity" => "command package descriptor runtime_closure asset_media catalog",
        "build" => {
            "command plan source sources package descriptor runtime_closure config kind declaration schema profiles"
        }
        "executable" => {
            "command plan sources package descriptor runtime_closure registration adapter_descriptor adapter"
        }
        "editor-session" => "report sources",
        "evidence-list" | "evidence-unpack" => "source",
        "evidence-read" => "source path expand",
        _ => return None,
    })
}
fn invalid(why: &str) -> Error {
    Error::invalid("run_record", why)
}
fn bindings(rows: &[Binding], files: bool) -> Result<()> {
    if !rows
        .iter()
        .map(Binding::identity)
        .is_sorted_by(|a, b| a < b)
    {
        return Err(invalid("order each binding list by unique (role,key)"));
    }
    for b in rows {
        if b.key.is_empty()
            || b.role.is_empty()
            || !crate::valid_digest(&b.sha256)
            || b.bytes.is_some_and(|n| n > MAX_COUNT)
            || (b.bytes.is_none()
                && (files
                    || !matches!(
                        b.role.as_str(),
                        "identity"
                            | "implementation"
                            | "descriptor"
                            | "invocation"
                            | "resource-set"
                    )))
        {
            return Err(invalid(
                "supply the native identity, length and SHA-256 for each binding",
            ));
        }
    }
    Ok(())
}
impl Record<'_> {
    fn validate(self) -> Result<()> {
        if options(self.operation).is_none()
            || !crate::valid_version(&self.producer.version)
            || !crate::valid_digest(&self.producer.sha256)
        {
            return Err(invalid(
                "supply the capability operation and observed producer version and SHA-256",
            ));
        }
        validate_files(self.inputs, self.outputs)
    }
}
fn validate_files(inputs: &[Binding], outputs: &[Binding]) -> Result<()> {
    bindings(inputs, true)?;
    bindings(outputs, true)?;
    for b in inputs {
        if let Ok(i) = outputs.binary_search_by(|other| other.identity().cmp(&b.identity()))
            && outputs.get(i) != Some(b)
        {
            return Err(invalid("conflicting input/output binding"));
        }
    }
    Ok(())
}

/// One measured population. The denominator is computed, never supplied independently.
#[derive(Default, Debug, Clone, Copy)]
pub struct Outcomes {
    pub mapped: u64,
    pub consumed: u64,
    pub passthrough: u64,
    pub excluded: u64,
    pub failed: u64,
    pub unknown: u64,
}

/// `None` means not measured; `Some(Outcomes::default())` means measured empty.
#[derive(Debug)]
#[non_exhaustive]
pub struct Counts {
    pub source_bytes: Option<Outcomes>,
    pub lexical_trivia: Option<Outcomes>,
    pub syntax: Option<Outcomes>,
    pub typed_values: Option<Outcomes>,
    pub domain_obligations: Option<Outcomes>,
    pub program_branches: Option<Outcomes>,
}

impl Counts {
    /// No universe has been measured yet.
    #[must_use]
    pub fn unmeasured(_: &Inputs) -> Self {
        Self {
            source_bytes: None,
            lexical_trivia: None,
            syntax: None,
            typed_values: None,
            domain_obligations: None,
            program_branches: None,
        }
    }
}

fn total(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b)
        .filter(|n| *n <= MAX_COUNT)
        .ok_or_else(|| Error::limit("summary count exceeds 9007199254740991; split the run"))
}
fn universe(o: Option<Outcomes>) -> Result<serde_json::Value> {
    let Some(o) = o else {
        return Ok("not_measured".into());
    };
    let denominator = [
        o.consumed,
        o.excluded,
        o.failed,
        o.mapped,
        o.passthrough,
        o.unknown,
    ]
    .into_iter()
    .try_fold(0, total)?;
    Ok(
        serde_json::json!({"consumed":o.consumed,"denominator":denominator,"excluded":o.excluded,"failed":o.failed,"mapped":o.mapped,"passthrough":o.passthrough,"unknown":o.unknown}),
    )
}
struct Hash(StreamHasher);
impl Write for Hash {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.update(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
#[derive(Serialize)]
struct FileTotals<'a> {
    bytes: u64,
    count: usize,
    set_sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sha256: Option<&'a str>,
}
fn aggregate(rows: &[Binding]) -> Result<FileTotals<'_>> {
    let mut hash = Hash(StreamHasher::new());
    hash.0.update(b"[");
    let mut bytes = 0;
    for (i, b) in rows.iter().enumerate() {
        if i != 0 {
            hash.0.update(b",");
        }
        let n = b.bytes.ok_or_else(|| invalid("file length is required"))?;
        bytes = total(bytes, n)?;
        serde_json::to_writer(&mut hash, &(&b.role, &b.key, n, &b.sha256)).map_err(io_error)?;
    }
    hash.0.update(b"]");
    Ok(FileTotals {
        bytes,
        count: rows.len(),
        set_sha256: hash.0.finish(),
        sha256: match rows {
            [file] => Some(&file.sha256),
            _ => None,
        },
    })
}
fn measurement_operation(operation: &str) -> bool {
    matches!(
        operation,
        "regen.measure"
            | "regen.measure-time"
            | "regen.measure-set"
            | "regen.explore"
            | "regen.trace"
    )
}
impl Summary {
    /// Read the complete summary, accepting JSON whitespace and any member order.
    /// # Errors
    /// Checks the size, closed fields, producer version, digest syntax, file counts and
    /// empty-set identity, and each measured universe's sum. Does not read the named files.
    pub fn operation(bytes: &[u8]) -> Result<String> {
        summary::operation(bytes)
    }
    /// Return the canonical companion (for example for an inline transport).
    /// # Errors
    /// Refuses invalid bindings, inexact counts or a document exceeding 4096 bytes.
    pub fn encode(self, record: Record<'_>, counts: &Counts) -> Result<Vec<u8>> {
        record.validate()?;
        Self::document(
            record.operation,
            record.inputs,
            record.outputs,
            record.producer,
            counts,
        )
    }
    /// A measurement summary identifies the version without reading the executable.
    /// # Errors
    /// Refuses other operations, invalid bindings or counts, or more than 4096 bytes.
    pub fn measurement(
        self,
        operation: &str,
        version: &str,
        inputs: &[Binding],
        outputs: &[Binding],
        counts: &Counts,
    ) -> Result<Vec<u8>> {
        if !measurement_operation(operation) || !crate::valid_version(version) {
            return Err(invalid(
                "expected a measuring operation and producer version",
            ));
        }
        validate_files(inputs, outputs)?;
        Self::document(
            operation,
            inputs,
            outputs,
            &serde_json::json!({"version":version}),
            counts,
        )
    }
    fn document(
        operation: &str,
        inputs: &[Binding],
        outputs: &[Binding],
        producer: &impl Serialize,
        counts: &Counts,
    ) -> Result<Vec<u8>> {
        let counts = serde_json::json!({"domain_obligations":universe(counts.domain_obligations)?,"lexical_trivia":universe(counts.lexical_trivia)?,"program_branches":universe(counts.program_branches)?,"source_bytes":universe(counts.source_bytes)?,"syntax":universe(counts.syntax)?,"typed_values":universe(counts.typed_values)?});
        let doc = serde_json::json!({"basis":"producer","checks":"not_recorded","counts":counts,"evidence":"summary","format":"regen.run-summary/1","inputs":aggregate(inputs)?,"operation":operation,"outputs":aggregate(outputs)?,"per_element":"not_recorded","producer":producer});
        summary_bytes(&doc)
    }
    /// Install a summary by renaming a finished sibling file.
    /// # Errors
    /// Errors before rename leave the destination unchanged. A directory flush
    /// error occurs after installation. Success acknowledges file and parent
    /// flushes, not independent verification of persistence after power loss.
    pub fn write(self, dest: &Path, record: Record<'_>, counts: &Counts) -> Result<()> {
        let bytes = self.encode(record, counts)?;
        let (stage, mut f) = Stage::create(dest, false)?;
        f.write_all(&bytes).map_err(io_error)?;
        stage.install(f, dest)
    }
}
fn summary_bytes(doc: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = BoundedBytes::new(SUMMARY_BYTES);
    serde_json::to_writer(&mut bytes, doc)
        .map_err(|e| Error::limit(format!("summary exceeds 4096 bytes ({e}); split the run")))?;
    Ok(bytes.into_bytes())
}
fn io_error(e: impl std::fmt::Display) -> Error {
    Error::new(
        crate::contracts::Disposition::ProtocolError,
        "run_record_io",
        format!("run record: {e}; check the source, output directory and available space"),
    )
}
#[cfg(windows)]
const GENERIC_READ: u32 = 0x8000_0000;
#[cfg(windows)]
const GENERIC_WRITE: u32 = 0x4000_0000;
#[cfg(windows)]
const DELETE: u32 = 0x0001_0000;
#[cfg(windows)]
const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
#[cfg(windows)]
const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x100;
struct Stage(PathBuf, bool);
impl Stage {
    /// A fresh sibling of `dest`, renamed over it by `install`.
    fn create(dest: &Path, private: bool) -> Result<(Self, File)> {
        Self::named(|name| dest.with_file_name(name), dest, private)
    }
    /// A fresh file directly in `dir`.
    #[cfg(feature = "evidence-zip")]
    fn create_in(dir: &Path, private: bool) -> Result<(Self, File)> {
        Self::named(|name| dir.join(name), dir, private)
    }
    fn named(at: impl Fn(String) -> PathBuf, avoid: &Path, private: bool) -> Result<(Self, File)> {
        static ID: AtomicU64 = AtomicU64::new(0);
        let mut options = File::options();
        options.create_new(true).read(true).write(true);
        if private {
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            // Not shared with any other opener; the system deletes it when the last handle
            // closes, also when the process ends abruptly.
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options
                    .share_mode(0)
                    .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
                    .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
                    .attributes(FILE_ATTRIBUTE_TEMPORARY);
            }
        }
        loop {
            let path = at(format!(
                ".regen-record-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            if path == avoid {
                continue;
            }
            match options.open(&path) {
                Ok(f) => return Ok((Self(path, true), f)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(io_error(e)),
            }
        }
    }
    fn install(mut self, file: File, dest: &Path) -> Result<()> {
        file.sync_all().map_err(io_error)?;
        drop(file);
        fs::rename(&self.0, dest).map_err(io_error)?;
        self.1 = false;
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        crate::host_fs::sync_directory(parent).map_err(io_error)
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        if self.1 {
            let _ = fs::remove_file(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_code_is_not_a_completed_or_unattempted_conversion() -> serde_json::Result<()> {
        let outcomes: [ConversionOutcome; 2] =
            serde_json::from_str(r#"[{"refused":"completed"},"not_attempted"]"#)?;
        assert_eq!(
            outcomes,
            [
                ConversionOutcome::Refused("completed".into()),
                ConversionOutcome::NotAttempted
            ]
        );
        assert!(serde_json::from_str::<ConversionOutcome>(r#""refused""#).is_err());
        Ok(())
    }

    /// With an explicit selection the environment's value is not decoded: a value that is not
    /// UTF-8 is refused only where it is the winning selection.
    #[cfg(unix)]
    #[test]
    fn a_lower_selection_is_not_decoded_under_a_higher_one() -> Result<()> {
        use std::os::unix::ffi::OsStrExt;
        let broken = std::ffi::OsStr::from_bytes(b"\xffcomplete");
        let level = Level::resolve(Some("none"), Some(broken), None)?;
        assert_eq!((level.name, level.origin), ("none", Origin::Explicit));
        let refused = Level::resolve(None, Some(broken), None)
            .err()
            .ok_or_else(|| invalid("accepted an environment value that is not UTF-8"))?;
        assert!(refused.message.contains("REGEN_EVIDENCE is not UTF-8"));
        Ok(())
    }

    /// The option wins over the environment, the environment over a project, and nothing
    /// selected is `none` from the default. An
    /// unknown value, the empty one included, names where it came from and the three valid ones.
    #[test]
    fn a_level_resolves_from_the_highest_selection() -> Result<()> {
        use std::ffi::OsStr;
        let resolved = |explicit, environment: Option<&str>, project| {
            Level::resolve(explicit, environment.map(OsStr::new), project)
                .map(|level| (level.name, level.origin, level.recording.is_some()))
        };
        assert_eq!(
            resolved(None, None, None)?,
            ("none", Origin::Default, false)
        );
        assert_eq!(
            resolved(Some("none"), Some("summary"), Some("summary"))?,
            ("none", Origin::Explicit, false)
        );
        assert_eq!(
            resolved(None, Some("summary"), Some("none"))?,
            ("summary", Origin::Environment, true)
        );
        assert_eq!(
            resolved(None, None, Some("summary"))?,
            ("summary", Origin::Project, true)
        );
        for (explicit, environment, place) in [
            (Some("full"), None, "--evidence \"full\""),
            (None, Some("quick"), "REGEN_EVIDENCE \"quick\""),
            (None, Some(""), "REGEN_EVIDENCE \"\""),
            (
                Some("Complete"),
                Some("complete"),
                "--evidence \"Complete\"",
            ),
        ] {
            let e = resolved(explicit, environment, None)
                .err()
                .ok_or_else(|| invalid("accepted an unknown level"))?;
            assert_eq!(e.code, "evidence_level");
            assert!(
                e.message.contains(place) && e.message.contains("none, summary or complete"),
                "{}",
                e.message
            );
        }
        let complete = resolved(Some("complete"), None, None);
        if cfg!(feature = "evidence-zip") {
            assert_eq!(complete?, ("complete", Origin::Explicit, true));
        } else {
            assert_eq!(
                complete.err().map(|e| e.code),
                Some("evidence_zip_unavailable")
            );
        }
        assert_eq!(
            [
                Origin::Explicit,
                Origin::Environment,
                Origin::Project,
                Origin::Default
            ]
            .map(Origin::as_str),
            ["explicit", "environment", "project", "default"]
        );
        Ok(())
    }

    #[test]
    fn not_run_check_requires_an_explicit_observation_field() -> Result<()> {
        let fields = serde_json::json!({"checker":["checker","id"], "id":"shape", "stage":"main", "outcome":"not_run", "observation":null});
        let mut missing = fields.clone();
        missing
            .as_object_mut()
            .ok_or_else(|| invalid("check object"))?
            .remove("observation");
        assert!(serde_json::from_value::<Check>(missing).is_err());
        assert!(
            serde_json::from_value::<Check>(fields)
                .map_err(io_error)?
                .observation
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn collection_callback_runs_only_for_supported_positive_levels() -> Result<()> {
        let visits = std::cell::Cell::new(0);
        let collect = |level| {
            record_if_requested(level, |_, inputs| {
                visits.set(visits.get() + 1);
                Counts::unmeasured(inputs)
            })
        };
        assert!(collect(Recording::parse("none")?).is_none());
        assert_eq!(visits.get(), 0);
        assert!(collect(Recording::parse("summary")?).is_some());
        assert_eq!(visits.get(), 1);
        let complete = Recording::parse("complete");
        if cfg!(feature = "evidence-zip") {
            assert!(collect(complete?).is_some());
            assert_eq!(visits.get(), 2);
        } else {
            let e = complete
                .err()
                .ok_or_else(|| invalid("accepted unavailable encoder"))?;
            assert_eq!(e.disposition, crate::contracts::Disposition::Unsupported);
            assert_eq!(e.code, "evidence_zip_unavailable");
            assert!(e.message.contains("--features evidence-zip"));
            assert_eq!(visits.get(), 1);
        }
        Ok(())
    }

    #[cfg(not(feature = "evidence-zip"))]
    #[test]
    fn unavailable_writer_refuses_before_opening_a_source() {
        let inputs = &Inputs(());
        let producer = Producer {
            version: "2.0.0".into(),
            sha256: crate::sha256(b"producer"),
        };
        let record = Record::new(inputs, &producer, "regen.render", &[], &[]);
        let selection = Selection {
            capacity: "bounded".into(),
            checks: vec![],
            evidence: "complete".into(),
            origin: "explicit".into(),
            parameters: Parameters::default(),
            site_capacity: None,
        };
        let run = Run::new(inputs, record.operation.into(), selection, vec![], vec![]);
        let result = Complete(()).write(Path::new(""), record, &run, &[], |_| Ok(io::empty()));
        assert_eq!(
            result.err().map(|e| e.code),
            Some("evidence_zip_unavailable")
        );
    }

    #[test]
    fn summary_safe_counts_and_empty_sets() -> Result<()> {
        let producer = Producer {
            version: "2.0.0".into(),
            sha256: crate::sha256(b"producer"),
        };
        let fields = Record::new(&Inputs(()), &producer, "regen.render", &[], &[]);
        let counts = |n| Counts {
            syntax: Some(Outcomes {
                mapped: n,
                ..Outcomes::default()
            }),
            ..Counts::unmeasured(&Inputs(()))
        };
        let (stage, file) = Stage::create(&std::env::temp_dir().join("regen-summary-test"), false)?;
        drop(file);
        Summary(()).write(&stage.0, fields, &counts(MAX_COUNT))?;
        let original = fs::read(&stage.0).map_err(io_error)?;
        let doc: serde_json::Value = serde_json::from_slice(&original).map_err(io_error)?;
        assert_eq!(
            doc.pointer("/inputs/set_sha256"),
            Some(&crate::sha256(b"[]").into())
        );
        assert!(doc.pointer("/outputs/sha256").is_none());
        assert_eq!(Summary::operation(&original)?, "regen.render");
        let grouped = Summary::with_lexical_grouping(&original, true)?;
        assert_eq!(Summary::operation(&grouped)?, "regen.render");
        for (key, wrong) in [
            ("bytes", 1.into()),
            ("set_sha256", crate::sha256(b"").into()),
        ] {
            let mut changed = doc.clone();
            *changed
                .pointer_mut(&format!("/inputs/{key}"))
                .ok_or_else(|| invalid(key))? = wrong;
            assert!(
                Summary::operation(changed.to_string().as_bytes()).is_err(),
                "{key}"
            );
        }
        assert_eq!(
            doc.pointer("/counts/syntax/denominator"),
            Some(&MAX_COUNT.into())
        );
        assert_eq!(
            doc.pointer("/counts/typed_values"),
            Some(&"not_measured".into())
        );
        assert!(
            Summary(())
                .write(&stage.0, fields, &counts(MAX_COUNT + 1))
                .is_err()
        );
        assert_eq!(fs::read(&stage.0).map_err(io_error)?, original);
        // A JSON string has two quotes. Exercise the final serializer independently
        // of the current closed summary schema, whose valid shapes are smaller.
        assert_eq!(summary_bytes(&"x".repeat(4094))?.len(), 4096);
        assert!(summary_bytes(&"x".repeat(4095)).is_err());
        Ok(())
    }
}
