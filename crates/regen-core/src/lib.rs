// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
#![cfg_attr(not(windows), forbid(unsafe_code))]
//! Byte identity and storage behind the borrowed, frozen public contracts.
pub mod capacity;
pub mod contracts;
mod custody;
pub mod graph;
#[doc(hidden)]
pub mod host_fs;
pub mod requirement_set;
pub mod unit_identity;
pub use custody::{ByteLease, ByteLedger};
/// Exact frozen public resources, owned and shipped by this package.
pub const COMMON_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/common.schema.json");
pub const PROFILES_BYTES: &[u8] = include_bytes!("../contracts/profiles.json");
/// Closed auxiliary Index report for explicitly empty domain/branch inventories.
/// This supplements `UnitRef[]`; it does not create synthetic source units.
pub const EMPTY_INVENTORIES_SCHEMA_BYTES: &[u8] =
    include_bytes!("../contracts/empty-inventories.schema.json");
/// Lossless single-artifact carrier for the unchanged logical UnitRef population.
pub const COMPACT_SOURCE_UNITS_SCHEMA_BYTES: &[u8] =
    include_bytes!("../contracts/compact-source-units.schema.json");
/// Dispositions reference independently admitted units; no unit is synthesized.
pub const COMPACT_DISPOSITIONS_SCHEMA_BYTES: &[u8] =
    include_bytes!("../contracts/compact-dispositions.schema.json");
/// Lossless carrier for the unchanged logical `ProvenanceMap`: the operation and the reasons are stated
/// once, and a location is a reference to an independently stated unit, a bare span or an unknown.
pub const COMPACT_PROVENANCE_SCHEMA_BYTES: &[u8] =
    include_bytes!("../contracts/compact-provenance.schema.json");
/// Contract `regen.transformation-metrics/1` and `regen.transformation-metrics-set/1`:
/// what a measuring host computed about one transformation or a set of them.
pub const TRANSFORMATION_METRICS_SCHEMA_BYTES: &[u8] =
    include_bytes!("../contracts/transformation-metrics.schema.json");
/// Contract `regen.element-trace/1`: artifacts as layers of elements and
/// transformations as links, ends and starts with the rule that carried each.
pub const ELEMENT_TRACE_SCHEMA_BYTES: &[u8] =
    include_bytes!("../contracts/element-trace.schema.json");
use contracts::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::{collections::BTreeMap, fmt};

fn hex_digest(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        result.push(char::from(HEX[usize::from(byte >> 4)]));
        result.push(char::from(HEX[usize::from(byte & 15)]));
    }
    result
}
pub fn sha256(bytes: &[u8]) -> String {
    hex_digest(Sha256::digest(bytes).as_ref())
}
pub struct StreamHasher(Sha256);
impl Default for StreamHasher {
    fn default() -> Self {
        Self::new()
    }
}
impl StreamHasher {
    pub fn new() -> Self {
        Self(Sha256::new())
    }
    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }
    pub fn finish(self) -> String {
        hex_digest(self.0.finalize().as_ref())
    }
    /// Complete a digest without allocating an owned hexadecimal string.
    pub fn finish_bytes(self) -> [u8; 32] {
        self.0.finalize().into()
    }
}
pub fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
}
pub fn portable_path(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 4096
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._@+/-".contains(&b))
        && s.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
}
pub fn disposition_name(d: Disposition) -> &'static str {
    match d {
        Disposition::Completed => "completed",
        Disposition::Unsupported => "unsupported",
        Disposition::InvalidInput => "invalid_input",
        Disposition::DependencyIncomplete => "dependency_incomplete",
        Disposition::LimitExceeded => "limit_exceeded",
        Disposition::Cancelled => "cancelled",
        Disposition::Timeout => "timeout",
        Disposition::ProtocolError => "protocol_error",
        Disposition::ProviderError => "provider_error",
    }
}
pub fn phase_name(phase: DiagnosticPhase) -> &'static str {
    match phase {
        DiagnosticPhase::Admission => "admission",
        DiagnosticPhase::Negotiation => "negotiation",
        DiagnosticPhase::Input => "input",
        DiagnosticPhase::Operation => "operation",
        DiagnosticPhase::Comparison => "comparison",
        DiagnosticPhase::Output => "output",
        DiagnosticPhase::Installation => "installation",
        DiagnosticPhase::Recovery => "recovery",
    }
}
/// Caller-selectable report mapping budgets (native parser ceilings are separate).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MapLimit {
    MappingBytes,
    ReportBytes,
    Steps,
    Rows,
    Work,
    OutputBytes,
}
impl MapLimit {
    pub fn name(self) -> &'static str {
        match self {
            Self::MappingBytes => "mapping_bytes",
            Self::ReportBytes => "report_bytes",
            Self::Steps => "steps",
            Self::Rows => "rows",
            Self::Work => "work",
            Self::OutputBytes => "output_bytes",
        }
    }
}
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Error {
    pub disposition: Disposition,
    pub code: &'static str,
    pub message: String,
    pub offset: Option<u64>,
    /// One-based mapping line; offset, when present, is in the report.
    pub mapping_line: Option<usize>,
    pub map_limit: Option<MapLimit>,
    pub phase: DiagnosticPhase,
}
impl Error {
    pub fn new(disposition: Disposition, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            disposition,
            code,
            message: message.into(),
            offset: None,
            mapping_line: None,
            map_limit: None,
            phase: DiagnosticPhase::Admission,
        }
    }
    /// Next action for a located report mapping fault (no mapping context on other errors).
    pub fn mapping_next_action(&self) -> Option<&'static str> {
        if self.map_limit.is_some() {
            return Some("raise_limit");
        }
        self.mapping_line.map(|_| match self.disposition {
            Disposition::Cancelled | Disposition::Timeout => "retry_later",
            Disposition::LimitExceeded | Disposition::InvalidInput | Disposition::Unsupported => {
                if self.phase == DiagnosticPhase::Admission {
                    "fix_mapping"
                } else {
                    "fix_report"
                }
            }
            _ => "report",
        })
    }
    pub fn mapping_limit(limit: MapLimit) -> Self {
        let mut error = Self::limit(format!("exceeds {}", limit.name()));
        error.map_limit = Some(limit);
        error
    }
    pub fn invalid(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(Disposition::InvalidInput, code, message)
    }
    pub fn limit(message: impl Into<String>) -> Self {
        Self::new(Disposition::LimitExceeded, "limit_exceeded", message)
    }
    pub fn missing(message: impl Into<String>) -> Self {
        Self::new(
            Disposition::DependencyIncomplete,
            "dependency_incomplete",
            message,
        )
    }
    pub fn with_code(mut self, code: &'static str) -> Self {
        self.code = code;
        self
    }
    pub fn at(mut self, offset: usize) -> Self {
        self.offset = Some(offset as u64);
        self.phase = DiagnosticPhase::Input;
        self
    }
    pub fn in_phase(mut self, phase: DiagnosticPhase) -> Self {
        self.phase = phase;
        self
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(n) = self.offset {
            write!(f, " (byte {n})")?;
        }
        Ok(())
    }
}
impl std::error::Error for Error {}
pub type Result<T, E = Error> = std::result::Result<T, E>;

pub fn valid_version(s: &str) -> bool {
    if s.is_empty() || s.len() > 64 {
        return false;
    }
    let (numbers, suffix) = s
        .find(['-', '+'])
        .map_or((s, None), |i| (&s[..i], Some(&s[i + 1..])));
    let mut count = 0;
    let numbers_valid = numbers.split('.').all(|p| {
        count += 1;
        !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())
    });
    numbers_valid
        && count == 3
        && suffix.is_none_or(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        })
}
/// Convert an already lexically validated decimal number token to a bounded
/// mathematical unsigned integer. No allocation, floating point or data IR.
pub fn unsigned_integer_token(s: &str, maximum: u64) -> Result<u64> {
    let n = if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        s.parse::<u64>()
            .map_err(|_| Error::limit("integer overflow"))?
    } else {
        let negative = s.starts_with('-');
        let unsigned = s.strip_prefix('-').unwrap_or(s);
        let (coefficient, exponent) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
        if coefficient.is_empty()
            || !coefficient.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            || !coefficient.bytes().any(|b| b.is_ascii_digit())
            || !exponent
                .trim_start_matches(['-', '+'])
                .bytes()
                .all(|b| b.is_ascii_digit())
        {
            return Err(Error::invalid("integer", "expected decimal number"));
        }
        if !coefficient.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
            return Ok(0);
        }
        if negative {
            return Err(Error::invalid(
                "integer",
                "expected nonnegative mathematical integer",
            ));
        }
        let magnitude = exponent
            .trim_start_matches(['-', '+'])
            .bytes()
            .fold(0i64, |n, b| {
                n.saturating_mul(10).saturating_add(i64::from(b - b'0'))
            });
        let exponent = if exponent.starts_with('-') {
            -magnitude
        } else {
            magnitude
        };
        let fractional = coefficient
            .split_once('.')
            .map_or(0, |(_, s)| s.len() as i64);
        let scale = exponent.saturating_sub(fractional);
        let trailing = coefficient
            .bytes()
            .rev()
            .filter(|b| *b != b'.')
            .take_while(|b| *b == b'0')
            .count() as u64;
        let removed = if scale < 0 {
            let n = scale.unsigned_abs();
            if n > trailing {
                return Err(Error::invalid(
                    "integer",
                    "fractional value is not an integer",
                ));
            }
            n as usize
        } else {
            0
        };
        let digits = coefficient.bytes().filter(u8::is_ascii_digit).count();
        let leading = coefficient
            .bytes()
            .filter(u8::is_ascii_digit)
            .take_while(|b| *b == b'0')
            .count();
        if ((digits - leading) as i64).saturating_add(scale) > 20 {
            return Err(Error::limit("integer overflow"));
        }
        let mut value = 0u64;
        for digit in coefficient
            .bytes()
            .filter(u8::is_ascii_digit)
            .take(digits - removed)
        {
            value = value
                .checked_mul(10)
                .and_then(|n| n.checked_add(u64::from(digit - b'0')))
                .ok_or_else(|| Error::limit("integer overflow"))?;
        }
        if scale > 0 {
            for _ in 0..scale {
                value = value
                    .checked_mul(10)
                    .ok_or_else(|| Error::limit("integer overflow"))?;
            }
        }
        value
    };
    if n > maximum {
        return Err(Error::limit("integer bound"));
    }
    Ok(n)
}
/// Owning storage for the exact Binding fields; `with_view` borrows without copies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BindingStorage {
    id: String,
    version: String,
    sha256: String,
}
impl BindingStorage {
    pub fn new(
        id: impl Into<String>,
        version: impl Into<String>,
        digest: impl Into<String>,
    ) -> Result<Self> {
        let value = Self {
            id: id.into(),
            version: version.into(),
            sha256: digest.into(),
        };
        value.validate()?;
        Ok(value)
    }
    pub fn validate(&self) -> Result<()> {
        if !valid_id(&self.id) || !valid_version(&self.version) || !valid_digest(&self.sha256) {
            return Err(Error::invalid("binding", "invalid exact binding"));
        }
        Ok(())
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn digest(&self) -> &str {
        &self.sha256
    }
    pub fn with_view<T>(&self, f: impl FnOnce(&Binding<'_>) -> T) -> T {
        let id = Id(&self.id);
        let version = Version(&self.version);
        let sha256 = Digest(&self.sha256);
        f(&Binding {
            id: &id,
            version: &version,
            sha256: &sha256,
        })
    }
}
pub fn required_nullable<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactStorage {
    id: String,
    role: String,
    media_type: String,
    profile: BindingStorage,
    bytes: u64,
    sha256: String,
    #[serde(deserialize_with = "required_nullable")]
    display_name: Option<String>,
}
pub fn validate_artifact(a: &ArtifactRef<'_>) -> Result<()> {
    let token = |s: &str| {
        s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && s.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"!#$&^_.+-".contains(&c))
    };
    let media_ok = a.media_type.len() <= 128
        && a.media_type
            .split_once('/')
            .is_some_and(|(a, b)| token(a) && token(b));
    if !valid_id(a.id.0)
        || !valid_id(a.role.0)
        || !media_ok
        || a.bytes > 1_073_741_824
        || !valid_digest(a.sha256.0)
        || !valid_id(a.profile.id.0)
        || !valid_version(a.profile.version.0)
        || !valid_digest(a.profile.sha256.0)
        || a.display_name.is_some_and(|s| {
            s.chars().count() > 256
                || s.chars()
                    .any(|c| u32::from(c) <= 31 || [47, 92, 127].contains(&u32::from(c)))
        })
    {
        return Err(Error::invalid(
            "artifact",
            "invalid exact artifact metadata",
        ));
    }
    Ok(())
}
impl ArtifactStorage {
    pub fn capture(
        id: &str,
        role: &str,
        media_type: &str,
        profile: BindingStorage,
        bytes: &[u8],
    ) -> Result<Self> {
        let value = Self {
            id: id.into(),
            role: role.into(),
            media_type: media_type.into(),
            profile,
            bytes: bytes.len() as u64,
            sha256: sha256(bytes),
            display_name: None,
        };
        value.validate()?;
        Ok(value)
    }
    /// Attach validated descriptive metadata without changing any byte binding
    /// or allocating/copying the other owning fields. A name is never a path.
    pub fn with_display_name(mut self, display_name: Option<String>) -> Result<Self> {
        self.display_name = display_name;
        self.validate()?;
        Ok(self)
    }
    pub fn validate(&self) -> Result<()> {
        self.with_view(validate_artifact)
    }
    pub fn verify(&self, bytes: &[u8]) -> Result<()> {
        self.validate()?;
        if self.bytes != bytes.len() as u64 || self.sha256 != sha256(bytes) {
            return Err(Error::invalid(
                "changed_bytes",
                format!("artifact {} does not match exact bytes", self.id),
            ));
        }
        Ok(())
    }
    pub fn from_view(a: &ArtifactRef<'_>) -> Result<Self> {
        let value = Self {
            id: a.id.0.into(),
            role: a.role.0.into(),
            media_type: a.media_type.into(),
            profile: BindingStorage::new(a.profile.id.0, a.profile.version.0, a.profile.sha256.0)?,
            bytes: a.bytes,
            sha256: a.sha256.0.into(),
            display_name: a.display_name.map(str::to_owned),
        };
        value.validate()?;
        Ok(value)
    }
    pub fn matches(&self, a: &ArtifactRef<'_>) -> bool {
        self.id == a.id.0
            && self.role == a.role.0
            && self.media_type == a.media_type
            && self.bytes == a.bytes
            && self.sha256 == a.sha256.0
            && self.display_name.as_deref() == a.display_name
            && self.profile.id() == a.profile.id.0
            && self.profile.version() == a.profile.version.0
            && self.profile.digest() == a.profile.sha256.0
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn role(&self) -> &str {
        &self.role
    }
    pub fn media_type(&self) -> &str {
        &self.media_type
    }
    pub fn profile(&self) -> &BindingStorage {
        &self.profile
    }
    pub fn len(&self) -> u64 {
        self.bytes
    }
    pub fn is_empty(&self) -> bool {
        self.bytes == 0
    }
    pub fn digest(&self) -> &str {
        &self.sha256
    }
    pub fn with_view<T>(&self, f: impl FnOnce(&ArtifactRef<'_>) -> T) -> T {
        self.profile.with_view(|profile| {
            let id = Id(&self.id);
            let role = Id(&self.role);
            let digest = Digest(&self.sha256);
            f(&ArtifactRef {
                id: &id,
                role: &role,
                media_type: &self.media_type,
                profile,
                bytes: self.bytes,
                sha256: &digest,
                display_name: self.display_name.as_deref(),
            })
        })
    }
}

impl Limits {
    pub fn bounded() -> Self {
        Self {
            control_bytes: 1_048_576,
            frame_bytes: 1_048_576,
            stream_bytes: 1_073_741_824,
            input_resource_bytes: 1_073_741_824,
            output_bytes: 1_073_741_824,
            report_bytes: 16_777_216,
            stderr_bytes: 65_536,
            spool_bytes: 2_147_483_648,
            memory_bytes: 268_435_456,
            artifacts: 1024,
            resources: 1024,
            outputs: 1024,
            streams: 2048,
            open_streams: 16,
            frames: 1_048_576,
            units: 1_000_000,
            diagnostics: 1024,
            depth: 64,
            dag_nodes: 4096,
            dag_edges: 16384,
            wall_ms: 300_000,
            cpu_ms: 300_000,
            cancel_grace_ms: 5000,
            kill_grace_ms: 2000,
            handshake_ms: 5000,
            credit_bytes: 4_194_304,
            queue_bytes: 8_388_608,
            expansion_nodes: 1_000_000,
            alias_depth: 32,
        }
    }
    /// Explicit native manual assembly profile. Default operations and WASM
    /// model capacity stay unchanged; this is admission, not an OS allocation.
    /// These are the limits of `capacity::SiteCapacity::LargeV1`, the largest
    /// named site capacity, and the hard ceiling of `validate`.
    pub fn native_documentation() -> Self {
        let mut limits = Self::bounded();
        limits.memory_bytes = 1_073_741_824;
        limits.report_bytes = 67_108_864;
        limits
    }
    pub fn validate(&self) -> Result<()> {
        // The ordinary selection is deliberately smaller than the hard native
        // ceiling. A caller must select and bind every larger limit explicitly.
        let max = Self::native_documentation();
        macro_rules! bound { ($($n:ident),*) => { $(if self.$n == 0 || self.$n > max.$n { return Err(Error::limit(concat!(stringify!($n), " outside selected positive bound"))); })* }; }
        bound!(
            control_bytes,
            frame_bytes,
            stream_bytes,
            input_resource_bytes,
            output_bytes,
            report_bytes,
            stderr_bytes,
            spool_bytes,
            memory_bytes,
            artifacts,
            resources,
            outputs,
            streams,
            open_streams,
            frames,
            units,
            diagnostics,
            depth,
            dag_nodes,
            dag_edges,
            wall_ms,
            cpu_ms,
            cancel_grace_ms,
            kill_grace_ms,
            handshake_ms,
            credit_bytes,
            queue_bytes,
            expansion_nodes,
            alias_depth
        );
        Ok(())
    }
}

pub trait Cancellation {
    fn is_cancelled(&self) -> bool;
}
pub struct NeverCancel;
impl Cancellation for NeverCancel {
    fn is_cancelled(&self) -> bool {
        false
    }
}
pub trait ArtifactReader {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError>;
}
#[derive(Clone, Copy, Debug)]
pub enum ReadError {
    UnknownHandle,
    OutOfBounds,
    ChangedBytes,
    Cancelled,
    LimitExceeded,
    Unavailable,
}
#[derive(Clone, Copy, Debug)]
pub enum SinkError {
    UndeclaredOutput,
    DuplicateId,
    LimitExceeded,
    InvalidState,
    Cancelled,
    IoUncertain,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamHandle(pub u32);
pub trait OutputSink {
    fn begin(
        &mut self,
        declaration: &OutputDeclaration<'_>,
    ) -> std::result::Result<StreamHandle, SinkError>;
    fn write(&mut self, stream: StreamHandle, bytes: &[u8]) -> std::result::Result<(), SinkError>;
    fn end(&mut self, stream: StreamHandle) -> std::result::Result<(), SinkError>;
    fn diagnostic(&mut self, diagnostic: &Diagnostic<'_>) -> std::result::Result<(), SinkError>;
}
pub struct InvocationContext<'a> {
    pub invocation: &'a Invocation<'a>,
    pub reader: &'a dyn ArtifactReader,
    pub cancellation: &'a dyn Cancellation,
}
pub trait OperationProvider {
    fn descriptor(&self) -> &AdapterDescriptor<'_>;
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition;
}
/// Immutable borrowed bytes. Registration checks the host-observed identity once.
#[derive(Default)]
pub struct BorrowedReader<'a> {
    entries: BTreeMap<&'a str, (&'a ArtifactStorage, &'a [u8])>,
}
impl<'a> BorrowedReader<'a> {
    pub fn insert(&mut self, artifact: &'a ArtifactStorage, bytes: &'a [u8]) -> Result<()> {
        artifact.verify(bytes)?;
        if self.entries.contains_key(artifact.id()) {
            return Err(Error::invalid("duplicate_id", artifact.id()));
        }
        self.entries.insert(artifact.id(), (artifact, bytes));
        Ok(())
    }
}
impl ArtifactReader for BorrowedReader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let (known, bytes) = self
            .entries
            .get(artifact.id.0)
            .ok_or(ReadError::UnknownHandle)?;
        if !known.matches(artifact) {
            return Err(ReadError::ChangedBytes);
        }
        let start = usize::try_from(offset).map_err(|_| ReadError::OutOfBounds)?;
        let remaining = bytes.get(start..).ok_or(ReadError::OutOfBounds)?;
        let n = remaining.len().min(buffer.len());
        buffer[..n].copy_from_slice(&remaining[..n]);
        Ok(n)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnUnit {
    UnicodeScalar,
    Utf16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coordinates {
    pub line: u64,
    pub column: u64,
}
/// CRLF is one line break. A byte between CR and LF is not a navigation point.
pub fn coordinates(text: &str, offset: u64, unit: ColumnUnit) -> Result<Coordinates> {
    let n = usize::try_from(offset).map_err(|_| Error::invalid("span", "offset overflow"))?;
    if n > text.len()
        || !text.is_char_boundary(n)
        || (n > 0 && text.as_bytes().get(n) == Some(&b'\n') && text.as_bytes()[n - 1] == b'\r')
    {
        return Err(Error::invalid("span", "not a source navigation boundary"));
    }
    let mut result = Coordinates { line: 1, column: 1 };
    let mut chars = text[..n].chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' || c == '\n' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            result.line += 1;
            result.column = 1;
        } else {
            result.column += match unit {
                ColumnUnit::UnicodeScalar => 1,
                ColumnUnit::Utf16 => c.len_utf16() as u64,
            };
        }
    }
    Ok(result)
}

/// Bound a borrowed set of metadata records into the exact ArtifactRef shape.
pub fn with_artifact_views<T>(
    metadata: &[&ArtifactStorage],
    f: impl FnOnce(&[ArtifactRef<'_>]) -> T,
) -> T {
    struct Primitives<'a> {
        id: Id<'a>,
        role: Id<'a>,
        digest: Digest<'a>,
        profile_id: Id<'a>,
        profile_version: Version<'a>,
        profile_digest: Digest<'a>,
    }
    let parts: Vec<_> = metadata
        .iter()
        .map(|a| Primitives {
            id: Id(&a.id),
            role: Id(&a.role),
            digest: Digest(&a.sha256),
            profile_id: Id(a.profile.id()),
            profile_version: Version(a.profile.version()),
            profile_digest: Digest(a.profile.digest()),
        })
        .collect();
    let profiles: Vec<_> = parts
        .iter()
        .map(|p| Binding {
            id: &p.profile_id,
            version: &p.profile_version,
            sha256: &p.profile_digest,
        })
        .collect();
    let views: Vec<_> = metadata
        .iter()
        .zip(&parts)
        .zip(&profiles)
        .map(|((a, p), profile)| ArtifactRef {
            id: &p.id,
            role: &p.role,
            media_type: &a.media_type,
            profile,
            bytes: a.bytes,
            sha256: &p.digest,
            display_name: a.display_name.as_deref(),
        })
        .collect();
    f(&views)
}

pub struct BoundedBytes {
    bytes: Vec<u8>,
    maximum: u64,
}
impl BoundedBytes {
    pub fn new(maximum: u64) -> Self {
        Self {
            bytes: Vec::new(),
            maximum,
        }
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}
impl std::io::Write for BoundedBytes {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if (self.bytes.len() as u64)
            .checked_add(bytes.len() as u64)
            .is_none_or(|n| n > self.maximum)
        {
            return Err(std::io::Error::other("bounded report byte limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
