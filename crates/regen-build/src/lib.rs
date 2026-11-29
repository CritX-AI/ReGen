// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
//! Pure artifact scheduling is separate from host capture and installation.
pub mod assurance;
#[cfg(feature = "json")]
pub mod baseline;
mod binding;
mod control;
mod diagnostics;
pub use diagnostics::{EvaluationFailure, ProviderDiagnosticObservation, ProviderDiagnostics};
#[cfg(feature = "executable")]
pub mod executable;
pub mod host;
#[cfg(feature = "json")]
pub mod json;
pub mod memo;
#[cfg(feature = "json")]
pub mod operations;
mod payload;
pub use payload::PayloadStore;
mod output_metadata;
mod snapshot;
#[cfg(feature = "json")]
pub mod text;
#[cfg(feature = "json")]
pub mod verification;
#[cfg(feature = "json")]
pub mod wire;
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, Cancellation, Error, OutputSink, Result,
    SinkError, StreamHandle, contracts::*, sha256,
};
#[cfg(feature = "json")]
use regen_formats::json::{Document, Node};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const COMMON_SCHEMA_SHA256: &str =
    "2eac8988b4a43f9cd0555b29edd9ea3db2bb014ff845954a3f9189405cb03f4c";
pub const PROFILES_SHA256: &str =
    "64bf6137bb749ea8e5d2aad267b6bf2b2eed160b84b0d6210eef3f2db5af614c";
pub const OUTPUT_DECLARATION_ROLE: &str = "output-declaration";
pub(crate) fn bounded_json<T: Serialize>(value: &T, maximum: u64) -> Result<Vec<u8>> {
    let mut writer = regen_core::BoundedBytes::new(maximum);
    serde_json::to_writer(&mut writer, value).map_err(|e| {
        if e.is_io() {
            Error::limit("serialized report bytes")
        } else {
            Error::invalid("report", e.to_string())
        }
    })?;
    Ok(writer.into_bytes())
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclarationStorage {
    id: String,
    role: String,
    media_type: String,
    profile: BindingStorage,
    kind: String,
    #[serde(deserialize_with = "declaration_maximum")]
    maximum_bytes: u64,
}
impl DeclarationStorage {
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        let declaration: Self = serde_json::from_slice(bytes)
            .map_err(|e| Error::invalid("output_declaration", e.to_string()))?;
        declaration.validate()?;
        Ok(declaration)
    }
    #[cfg(feature = "json")]
    pub fn from_node(n: &Node<'_>) -> Result<Self> {
        n.closed(&[
            "id",
            "role",
            "media_type",
            "profile",
            "kind",
            "maximum_bytes",
        ])?;
        let value = Self {
            id: n.field("id")?.string()?.into(),
            role: n.field("role")?.string()?.into(),
            media_type: n.field("media_type")?.string()?.into(),
            profile: wire::binding(n.field("profile")?)?,
            kind: n.field("kind")?.string()?.into(),
            maximum_bytes: n.field("maximum_bytes")?.integer(1_073_741_824)?,
        };
        value.validate()?;
        Ok(value)
    }
    pub fn new(
        id: &str,
        role: &str,
        media_type: &str,
        profile: BindingStorage,
        maximum_bytes: u64,
    ) -> Result<Self> {
        let d = Self {
            id: id.into(),
            role: role.into(),
            media_type: media_type.into(),
            profile,
            kind: "primary_required".into(),
            maximum_bytes,
        };
        d.validate()?;
        Ok(d)
    }
    fn validate(&self) -> Result<()> {
        self.profile.validate()?;
        if !regen_core::valid_id(&self.id)
            || !regen_core::valid_id(&self.role)
            || self.maximum_bytes > 1_073_741_824
            || ![
                "primary_required",
                "primary_optional",
                "inverse_support",
                "report",
            ]
            .contains(&self.kind.as_str())
        {
            return Err(Error::invalid(
                "output_declaration",
                "invalid output declaration",
            ));
        }
        self.profile.with_view(|profile| {
            let id = Id(&self.id);
            let role = Id(&self.role);
            let digest = Digest("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
            regen_core::validate_artifact(&ArtifactRef {
                id: &id,
                role: &role,
                media_type: &self.media_type,
                profile,
                bytes: 0,
                sha256: &digest,
                display_name: None,
            })
        })
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn with_view<T>(&self, f: impl FnOnce(&OutputDeclaration<'_>) -> T) -> T {
        self.profile.with_view(|profile| {
            let id = Id(&self.id);
            let role = Id(&self.role);
            let kind = match self.kind.as_str() {
                "primary_required" => OutputDeclarationKind::PrimaryRequired,
                "primary_optional" => OutputDeclarationKind::PrimaryOptional,
                "inverse_support" => OutputDeclarationKind::InverseSupport,
                _ => OutputDeclarationKind::Report,
            };
            f(&OutputDeclaration {
                id: &id,
                role: &role,
                media_type: &self.media_type,
                profile,
                kind,
                maximum_bytes: self.maximum_bytes,
            })
        })
    }
}
fn declaration_maximum<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<u64, D::Error> {
    struct Counter;
    impl serde::de::Visitor<'_> for Counter {
        type Value = u64;
        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("an unsigned integer token at most 1073741824")
        }
        fn visit_u64<E: serde::de::Error>(self, value: u64) -> std::result::Result<u64, E> {
            if value > 1_073_741_824 {
                Err(E::custom("unsigned metadata bound"))
            } else {
                Ok(value)
            }
        }
    }
    // Typed integer admission works for original JSON and already admitted
    // metadata Values. It never accepts floats, strings or synthetic maps.
    deserializer.deserialize_u64(Counter)
}
#[derive(Debug)]
pub struct AcceptedArtifact {
    pub metadata: ArtifactStorage,
    payload: payload::Payload,
    kind: String,
}
impl AcceptedArtifact {
    pub fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<usize, regen_core::ReadError> {
        self.payload.read_at(offset, buffer)
    }
    pub fn read_bytes(
        &self,
        maximum: u64,
        cancellation: &dyn Cancellation,
    ) -> Result<std::borrow::Cow<'_, [u8]>> {
        self.payload.read_bytes(maximum, cancellation)
    }
    pub fn verify(&self, cancellation: &dyn Cancellation) -> Result<()> {
        let mut hash = regen_core::StreamHasher::default();
        let mut offset = 0;
        let mut buffer = [0; payload::CHUNK];
        while offset < self.metadata.len() {
            check_cancel(cancellation)?;
            let count = (self.metadata.len() - offset).min(buffer.len() as u64) as usize;
            let n = self
                .read_at(offset, &mut buffer[..count])
                .map_err(payload::read_error)?;
            if n == 0 || n > count {
                return Err(Error::invalid(
                    "payload_stream",
                    "invalid held payload length",
                ));
            }
            hash.update(&buffer[..n]);
            offset += n as u64;
        }
        if hash.finish() != self.metadata.digest() || self.payload.len() != self.metadata.len() {
            return Err(Error::invalid(
                "changed_bytes",
                "held payload differs from observation",
            ));
        }
        check_cancel(cancellation)
    }
}
#[derive(Debug)]
pub struct AcceptedGeneration {
    request_id: String,
    outputs: Vec<AcceptedArtifact>,
    report_maximum: u64,
    custody: regen_core::ByteLedger,
}
impl AcceptedGeneration {
    pub fn custody(&self) -> &regen_core::ByteLedger {
        &self.custody
    }
    pub fn outputs(&self) -> &[AcceptedArtifact] {
        &self.outputs
    }
    pub fn get(&self, id: &str) -> Option<&AcceptedArtifact> {
        self.outputs.iter().find(|a| a.metadata.id() == id)
    }
    /// The exact shared OutputInventory fields. Unknown disclosure is explicit:
    /// this baseline makes no inverse/assurance claim for selected source data.
    pub fn inventory_json(&self) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        struct Entry<'a> {
            artifact: &'a ArtifactStorage,
            kind: &'a str,
        }
        #[derive(Serialize)]
        struct Inventory<'a> {
            format: &'static str,
            request_id: &'a str,
            entries: Vec<Entry<'a>>,
            inverse_mode: &'static str,
            disclosure_state: &'static str,
            disclosures: [(); 0],
            source_carrying_codec: bool,
        }
        let entries = self
            .outputs
            .iter()
            .map(|a| Entry {
                artifact: &a.metadata,
                kind: &a.kind,
            })
            .collect();
        bounded_json(
            &Inventory {
                format: "regen.outputs/1",
                request_id: &self.request_id,
                entries,
                inverse_mode: "primary_output_only",
                disclosure_state: "unknown",
                disclosures: [],
                source_carrying_codec: false,
            },
            self.report_maximum,
        )
    }
    pub fn with_inventory<T>(&self, use_inventory: impl FnOnce(&OutputInventory<'_>) -> T) -> T {
        let metadata: Vec<_> = self.outputs.iter().map(|a| &a.metadata).collect();
        regen_core::with_artifact_views(&metadata, |artifacts| {
            let entries: Vec<_> = artifacts
                .iter()
                .zip(&self.outputs)
                .map(|(artifact, a)| OutputEntry {
                    artifact,
                    kind: match a.kind.as_str() {
                        "primary_required" => OutputEntryKind::PrimaryRequired,
                        "primary_optional" => OutputEntryKind::PrimaryOptional,
                        "inverse_support" => OutputEntryKind::InverseSupport,
                        _ => OutputEntryKind::Report,
                    },
                })
                .collect();
            let refs: Vec<_> = entries.iter().collect();
            let request_id = Id(&self.request_id);
            let inverse_mode = InverseMode::PrimaryOutputOnly;
            let source_carrying_codec = Bool(false);
            use_inventory(&OutputInventory {
                format: OutputInventoryFormat,
                request_id: &request_id,
                entries: &refs,
                inverse_mode: &inverse_mode,
                disclosure_state: OutputInventoryDisclosureState::Unknown,
                disclosures: &[],
                source_carrying_codec: &source_carrying_codec,
            })
        })
    }
}
impl ArtifactReader for AcceptedGeneration {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> Result<usize, regen_core::ReadError> {
        let held = self
            .get(artifact.id.0)
            .ok_or(regen_core::ReadError::UnknownHandle)?;
        if !held.metadata.matches(artifact) {
            return Err(regen_core::ReadError::ChangedBytes);
        }
        held.read_at(offset, buffer)
    }
}
struct Stream {
    declaration: usize,
    payload: payload::Writer,
    ended: bool,
}
/// Bounded output acceptance. No destination paths enter the provider-facing sink.
pub struct StagingSink<'a> {
    declarations: &'a [DeclarationStorage],
    streams: Vec<Stream>,
    started: BTreeSet<String>,
    total: u64,
    allocated: u64,
    maximum: u64,
    memory_maximum: u64,
    stream_maximum: u64,
    stream_count: u64,
    diagnostics: u64,
    diagnostic_maximum: u64,
    diagnostic_bytes: u64,
    diagnostic_memory: u64,
    diagnostic_byte_maximum: u64,
    diagnostic_memory_maximum: u64,
    retained_diagnostics: Vec<Box<serde_json::value::RawValue>>,
    failure: Option<SinkError>,
    failed: bool,
    open_maximum: u64,
    report_maximum: u64,
    store: PayloadStore,
    limits: Limits,
}
impl<'a> StagingSink<'a> {
    pub fn new(declarations: &'a [DeclarationStorage], limits: &Limits) -> Result<Self> {
        Self::with_store(declarations, limits, PayloadStore::memory_bounded(limits))
    }
    pub fn with_store(
        declarations: &'a [DeclarationStorage],
        limits: &Limits,
        store: PayloadStore,
    ) -> Result<Self> {
        limits.validate()?;
        if declarations.len() as u64 > limits.outputs {
            return Err(Error::limit("output count"));
        }
        let metadata = (declarations.len() as u64)
            .checked_mul(4096)
            .ok_or_else(|| Error::limit("staging metadata"))?;
        if metadata > limits.memory_bytes / 8 {
            return Err(Error::limit("staging metadata"));
        }
        let mut ids = BTreeSet::new();
        for d in declarations {
            d.validate()?;
            if !ids.insert(d.id()) {
                return Err(Error::invalid(
                    "duplicate_output",
                    "duplicate output declaration",
                ));
            }
        }
        Ok(Self {
            declarations,
            streams: Vec::new(),
            started: BTreeSet::new(),
            total: 0,
            allocated: metadata,
            maximum: limits.output_bytes,
            memory_maximum: limits.memory_bytes / 4,
            stream_maximum: limits.stream_bytes,
            stream_count: limits.streams,
            diagnostics: 0,
            diagnostic_maximum: limits.diagnostics,
            diagnostic_bytes: 0,
            diagnostic_memory: 0,
            diagnostic_byte_maximum: limits.report_bytes.min(limits.memory_bytes / 8),
            diagnostic_memory_maximum: limits.memory_bytes / 8,
            retained_diagnostics: Vec::new(),
            failure: None,
            failed: false,
            open_maximum: limits.open_streams,
            report_maximum: limits.report_bytes.min(limits.memory_bytes / 8),
            store,
            limits: *limits,
        })
    }
    /// Complete admitted structured diagnostic prefix, even when the sink failed.
    pub fn diagnostics(&self) -> &[Box<serde_json::value::RawValue>] {
        &self.retained_diagnostics
    }
    pub fn finish(self, request_id: &str) -> Result<AcceptedGeneration> {
        if !regen_core::valid_id(request_id) {
            return Err(Error::invalid("request_id", "invalid request ID"));
        }
        self.complete()?;
        let mut outputs = Vec::with_capacity(self.streams.len());
        for stream in self.streams {
            let d = &self.declarations[stream.declaration];
            outputs.push(accepted_stream(d, stream)?);
        }
        Ok(AcceptedGeneration {
            request_id: request_id.into(),
            outputs,
            report_maximum: self.report_maximum,
            custody: self.store.custody().clone(),
        })
    }
    /// Evidence from a rejected invocation is not a successful generation.
    /// Ignore incomplete streams and every primary/support stream, including
    /// streams completed before a later sink failure.
    fn completed_reports(self) -> Result<Vec<AcceptedArtifact>> {
        let mut reports = Vec::new();
        let mut total = 0u64;
        for stream in self.streams {
            let declaration = &self.declarations[stream.declaration];
            if !stream.ended || declaration.kind != "report" {
                continue;
            }
            total = total
                .checked_add(stream.payload.len())
                .ok_or_else(|| Error::limit("completed report evidence"))?;
            if total > self.report_maximum {
                return Err(Error::limit("completed report evidence"));
            }
            reports.push(accepted_stream(declaration, stream)?);
        }
        Ok(reports)
    }
    fn complete(&self) -> Result<()> {
        if self.failed
            || self.streams.iter().any(|s| !s.ended)
            || self
                .declarations
                .iter()
                .any(|d| d.kind == "primary_required" && !self.started.contains(d.id()))
        {
            return Err(Error::invalid(
                "incomplete_outputs",
                "failed sink, required output missing, or stream not ended",
            ));
        }
        Ok(())
    }
    fn attempt<T>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<T, SinkError>,
    ) -> Result<T, SinkError> {
        if self.failed {
            return Err(SinkError::InvalidState);
        }
        let result = operation(self);
        if let Err(error) = result {
            self.failed = true;
            self.failure = Some(error);
        }
        result
    }
}
impl OutputSink for StagingSink<'_> {
    fn begin(&mut self, declaration: &OutputDeclaration<'_>) -> Result<StreamHandle, SinkError> {
        self.attempt(|this| {
            let i = this
                .declarations
                .iter()
                .position(|d| d.id == declaration.id.0)
                .ok_or(SinkError::UndeclaredOutput)?;
            let d = &this.declarations[i];
            let kind = match declaration.kind {
                OutputDeclarationKind::PrimaryRequired => "primary_required",
                OutputDeclarationKind::PrimaryOptional => "primary_optional",
                OutputDeclarationKind::InverseSupport => "inverse_support",
                OutputDeclarationKind::Report => "report",
            };
            if d.role != declaration.role.0
                || d.media_type != declaration.media_type
                || d.maximum_bytes != declaration.maximum_bytes
                || d.profile.id() != declaration.profile.id.0
                || d.profile.version() != declaration.profile.version.0
                || d.profile.digest() != declaration.profile.sha256.0
                || d.kind != kind
            {
                return Err(SinkError::UndeclaredOutput);
            }
            if this.streams.len() as u64 >= this.stream_count
                || this.streams.iter().filter(|s| !s.ended).count() as u64 >= this.open_maximum
            {
                return Err(SinkError::LimitExceeded);
            }
            if !this.started.insert(d.id.clone()) {
                return Err(SinkError::DuplicateId);
            }
            let handle = u32::try_from(this.streams.len()).map_err(|_| SinkError::LimitExceeded)?;
            this.streams.push(Stream {
                declaration: i,
                payload: this.store.begin(&this.limits).map_err(payload_sink_error)?,
                ended: false,
            });
            Ok(StreamHandle(handle))
        })
    }
    fn write(&mut self, stream: StreamHandle, bytes: &[u8]) -> Result<(), SinkError> {
        self.attempt(|this| {
            let s = this
                .streams
                .get_mut(stream.0 as usize)
                .ok_or(SinkError::InvalidState)?;
            if s.ended {
                return Err(SinkError::InvalidState);
            }
            let total = this
                .total
                .checked_add(bytes.len() as u64)
                .ok_or(SinkError::LimitExceeded)?;
            let length = s
                .payload
                .len()
                .checked_add(bytes.len() as u64)
                .ok_or(SinkError::LimitExceeded)?;
            if total > this.maximum
                || length > this.stream_maximum
                || length > this.declarations[s.declaration].maximum_bytes
            {
                return Err(SinkError::LimitExceeded);
            }
            if !this.store.is_file_backed() && length > s.payload.capacity() {
                let capacity = length
                    .max(payload::grown(s.payload.capacity()))
                    .min(this.stream_maximum)
                    .min(this.declarations[s.declaration].maximum_bytes);
                if this
                    .allocated
                    .checked_add(capacity)
                    .is_none_or(|n| n > this.memory_maximum)
                {
                    return Err(SinkError::LimitExceeded);
                }
            }
            let old = s.payload.capacity();
            s.payload
                .write(
                    bytes,
                    this.stream_maximum
                        .min(this.declarations[s.declaration].maximum_bytes),
                )
                .map_err(payload_sink_error)?;
            this.allocated = this.allocated - old + s.payload.capacity();
            this.total = total;
            Ok(())
        })
    }
    fn end(&mut self, stream: StreamHandle) -> Result<(), SinkError> {
        self.attempt(|this| {
            let s = this
                .streams
                .get_mut(stream.0 as usize)
                .ok_or(SinkError::InvalidState)?;
            if s.ended {
                return Err(SinkError::InvalidState);
            }
            s.ended = true;
            Ok(())
        })
    }
    fn diagnostic(&mut self, diagnostic: &Diagnostic<'_>) -> Result<(), SinkError> {
        self.attempt(|this| diagnostics::admit(this, diagnostic))
    }
}
fn payload_sink_error(error: Error) -> SinkError {
    match error.disposition {
        Disposition::LimitExceeded => SinkError::LimitExceeded,
        Disposition::Cancelled => SinkError::Cancelled,
        _ => SinkError::InvalidState,
    }
}
fn accepted_stream(declaration: &DeclarationStorage, stream: Stream) -> Result<AcceptedArtifact> {
    let (payload, digest) = stream.payload.finish()?;
    let metadata = declaration.profile.with_view(|profile| {
        ArtifactStorage::from_view(&ArtifactRef {
            id: &Id(&declaration.id),
            role: &Id(&declaration.role),
            media_type: &declaration.media_type,
            profile,
            bytes: payload.len(),
            sha256: &Digest(&digest),
            display_name: None,
        })
    })?;
    Ok(AcceptedArtifact {
        metadata,
        payload,
        kind: declaration.kind.clone(),
    })
}
#[cfg(feature = "json")]
fn sink_error(e: SinkError) -> Error {
    match e {
        SinkError::LimitExceeded => Error::limit("staged output acceptance"),
        _ => Error::invalid("sink_state", format!("output acceptance failed: {e:?}")),
    }
}

fn binding_equal(a: &Binding<'_>, b: &Binding<'_>) -> bool {
    a.id.0 == b.id.0 && a.version.0 == b.version.0 && a.sha256.0 == b.sha256.0
}
fn artifact_equal(a: &ArtifactRef<'_>, b: &ArtifactRef<'_>) -> bool {
    a.id.0 == b.id.0
        && a.role.0 == b.role.0
        && a.media_type == b.media_type
        && binding_equal(a.profile, b.profile)
        && a.bytes == b.bytes
        && a.sha256.0 == b.sha256.0
        && a.display_name == b.display_name
}
fn check_cancel(cancel: &dyn Cancellation) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(Error::new(
            Disposition::Cancelled,
            "cancelled",
            "evaluation cancelled before acceptance",
        ));
    }
    Ok(())
}
fn read(reader: &dyn ArtifactReader, artifact: &ArtifactRef<'_>, maximum: u64) -> Result<Vec<u8>> {
    if artifact.bytes > maximum {
        return Err(Error::limit("artifact capture"));
    }
    let length =
        usize::try_from(artifact.bytes).map_err(|_| Error::limit("artifact platform length"))?;
    let mut bytes = vec![0; length];
    let mut at = 0;
    while at < length {
        let end = (at + 65_536).min(length);
        let n = reader
            .read_at(artifact, at as u64, &mut bytes[at..end])
            .map_err(|e| Error::missing(format!("artifact {} read: {e:?}", artifact.id.0)))?;
        if n == 0 || n > end - at {
            return Err(Error::invalid(
                "short_read",
                "artifact reader returned invalid length",
            ));
        }
        at += n;
    }
    if sha256(&bytes) != artifact.sha256.0 {
        return Err(Error::invalid(
            "changed_bytes",
            format!("artifact {} digest mismatch", artifact.id.0),
        ));
    }
    Ok(bytes)
}

fn changed_source(source: &str, change: impl std::fmt::Display) -> Error {
    Error::invalid(
        "changed_source",
        format!("Source {change}. Run again once writing has stopped: {source}"),
    )
}

/// Identity of bytes actually observed, not a claim about a loaded image.
/// Construction always reads and hashes bytes; claimed digests cannot be imported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageIdentity {
    bytes: u64,
    sha256: String,
}
impl PackageIdentity {
    pub fn from_bytes(bytes: &[u8], maximum: u64, cancel: &dyn Cancellation) -> Result<Self> {
        check_cancel(cancel)?;
        if bytes.len() as u64 > maximum {
            return Err(Error::limit("implementation package bytes"));
        }
        let mut hash = regen_core::StreamHasher::new();
        for chunk in bytes.chunks(16_384) {
            check_cancel(cancel)?;
            hash.update(chunk);
        }
        check_cancel(cancel)?;
        Ok(Self {
            bytes: bytes.len() as u64,
            sha256: hash.finish(),
        })
    }
    /// Observe exactly `bytes` from the reader's current position, then require EOF.
    /// Storage is fixed regardless of package length. The caller owns reader custody.
    pub fn from_reader(
        reader: &mut impl std::io::Read,
        bytes: u64,
        maximum: u64,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        Self::from_named_reader(reader, bytes, maximum, cancel, "package stream")
    }
    fn from_named_reader(
        reader: &mut impl std::io::Read,
        bytes: u64,
        maximum: u64,
        cancel: &dyn Cancellation,
        source: &str,
    ) -> Result<Self> {
        check_cancel(cancel)?;
        if bytes > maximum {
            return Err(Error::limit("implementation package bytes"));
        }
        let mut hash = regen_core::StreamHasher::new();
        let mut buffer = [0u8; 16_384];
        let mut remaining = bytes;
        while remaining != 0 {
            let count = usize::try_from(remaining)
                .unwrap_or(usize::MAX)
                .min(buffer.len());
            let (chunk, _) = buffer.split_at_mut(count);
            let n = package_read(reader, chunk, cancel)?;
            if n == 0 {
                return Err(changed_source(source, "ended before its observed length"));
            }
            hash.update(chunk.split_at(n).0);
            remaining -= n as u64;
        }
        if package_read(reader, &mut [0], cancel)? != 0 {
            return Err(changed_source(source, "grew beyond its observed length"));
        }
        check_cancel(cancel)?;
        Ok(Self {
            bytes,
            sha256: hash.finish(),
        })
    }
    pub fn len(&self) -> u64 {
        self.bytes
    }
    pub fn is_empty(&self) -> bool {
        self.bytes == 0
    }
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}
fn package_read(
    reader: &mut impl std::io::Read,
    buffer: &mut [u8],
    cancel: &dyn Cancellation,
) -> Result<usize> {
    loop {
        check_cancel(cancel)?;
        match reader.read(buffer) {
            Ok(n) if n <= buffer.len() => {
                check_cancel(cancel)?;
                return Ok(n);
            }
            Ok(_) => {
                return Err(Error::invalid(
                    "package_read",
                    "reader exceeded supplied buffer",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(package_io(error)),
        }
    }
}
fn package_io(error: std::io::Error) -> Error {
    Error::new(
        Disposition::ProviderError,
        "package_read",
        error.to_string(),
    )
}

/// Host-selected observations, separate from requirements. Package identity
/// identifies the bytes read, not immutable loaded bytes or trusted runtime custody.
pub struct ExecutionIdentity<'a> {
    pub adapter_id: &'a str,
    pub version: &'a str,
    pub package: &'a PackageIdentity,
    pub descriptor: &'a [u8],
    pub runtime_closure: &'a [u8],
}
#[derive(Clone, Serialize)]
pub struct ExecutionObservation {
    pub adapter_id: String,
    pub version: String,
    pub package_sha256: String,
    pub descriptor_sha256: String,
    pub runtime_closure_sha256: String,
    pub isolation: &'static str,
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Occurrence {
    pub source: u32,
    pub occurrence: u64,
    pub start: u64,
    pub end: u64,
}
#[derive(Serialize)]
pub struct NodeObservation {
    pub node_id: String,
    pub inputs: Vec<String>,
    pub output_declarations: Vec<String>,
    pub implementation: ExecutionObservation,
    pub evaluation_policy: ArtifactStorage,
    pub policy: Box<serde_json::value::RawValue>,
    pub format_validators: Vec<ArtifactStorage>,
    pub limits: Limits,
    pub format_validity: &'static str,
    pub provenance: &'static str,
    pub sources: Vec<String>,
    pub selected_occurrences: Vec<Occurrence>,
    pub excluded_occurrences: Vec<Occurrence>,
    /// Reused or recreated, when the host selected a memo; absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memo: Option<memo::NodeOutcome>,
}
pub struct Evaluation {
    pub generation: AcceptedGeneration,
    pub nodes: Vec<NodeObservation>,
    pub destinations: Vec<(String, String)>,
    pub closure: Vec<ArtifactStorage>,
    pub provider_diagnostics: ProviderDiagnostics,
    plan: Box<serde_json::value::RawValue>,
}
#[derive(Serialize)]
struct EvaluationReport<'a> {
    disposition: &'static str,
    transformation: &'static str,
    installation: &'static str,
    assurance: &'static str,
    source_unit_extraction: &'static str,
    independent_semantics: &'static str,
    round_trip: &'static str,
    coverage: &'static str,
    input_isolation: &'static str,
    plan: &'a serde_json::value::RawValue,
    nodes: &'a [NodeObservation],
    closure: &'a [ArtifactStorage],
    inventory: &'a serde_json::value::RawValue,
    provider_diagnostics: &'a ProviderDiagnostics,
}
impl Evaluation {
    fn with_report<T>(
        &self,
        use_report: impl FnOnce(&EvaluationReport<'_>) -> Result<T>,
    ) -> Result<T> {
        let inventory_bytes = self.generation.inventory_json()?;
        let inventory = serde_json::from_slice(&inventory_bytes)
            .map_err(|e| Error::invalid("inventory", e.to_string()))?;
        use_report(&EvaluationReport {
            disposition: "completed",
            transformation: "completed",
            installation: "not_attempted",
            assurance: "not_claimed",
            source_unit_extraction: "not_run",
            independent_semantics: "not_run",
            round_trip: "not_run",
            coverage: "not_claimed",
            input_isolation: "not_enforced",
            plan: &self.plan,
            nodes: &self.nodes,
            closure: &self.closure,
            inventory,
            provider_diagnostics: &self.provider_diagnostics,
        })
    }
    /// Re-admits the current public fields; caller mutation can change size.
    pub fn report_json(&self) -> Result<Vec<u8>> {
        self.with_report(|report| bounded_json(report, self.generation.report_maximum))
    }
    fn admit_report(&self) -> Result<()> {
        self.with_report(|report| {
            diagnostics::serialized_len(report, self.generation.report_maximum).map(|_| ())
        })
    }
}
/// Domain-separated regen.metadata-json/1 over the complete ResourceSet with
/// only closure_sha256 omitted. Field order below is explicit ASCII order,
/// independent of serde_json::Map representation or preserve_order features.
pub fn resource_closure_sha256(resources: &ResourceSet<'_>) -> Result<String> {
    resource_closure_bounded(resources, 1_048_576)
}
fn resource_closure_bounded(resources: &ResourceSet<'_>, maximum: u64) -> Result<String> {
    use serde::ser::{SerializeSeq, SerializeStruct};
    struct ResourceList<'a>(&'a [&'a Resource<'a>]);
    struct ResourceRecord<'a>(&'a Resource<'a>);
    #[derive(Serialize)]
    struct Profile<'a> {
        id: &'a str,
        sha256: &'a str,
        version: &'a str,
    }
    #[derive(Serialize)]
    struct Artifact<'a> {
        bytes: u64,
        display_name: Option<&'a str>,
        id: &'a str,
        media_type: &'a str,
        profile: Profile<'a>,
        role: &'a str,
        sha256: &'a str,
    }
    impl Serialize for ResourceRecord<'_> {
        fn serialize<S: serde::Serializer>(
            &self,
            serializer: S,
        ) -> std::result::Result<S::Ok, S::Error> {
            let r = self.0;
            let a = r.artifact;
            let mut out = serializer.serialize_struct("Resource", 4)?;
            out.serialize_field(
                "artifact",
                &Artifact {
                    bytes: a.bytes,
                    display_name: a.display_name,
                    id: a.id.0,
                    media_type: a.media_type,
                    profile: Profile {
                        id: a.profile.id.0,
                        sha256: a.profile.sha256.0,
                        version: a.profile.version.0,
                    },
                    role: a.role.0,
                    sha256: a.sha256.0,
                },
            )?;
            out.serialize_field("base", &r.base.map(|b| b.0))?;
            out.serialize_field(
                "kind",
                match r.kind {
                    ResourceKind::Template => "template",
                    ResourceKind::Include => "include",
                    ResourceKind::Import => "import",
                    ResourceKind::Partial => "partial",
                    ResourceKind::Schema => "schema",
                    ResourceKind::Locale => "locale",
                    ResourceKind::Model => "model",
                    ResourceKind::Data => "data",
                    ResourceKind::Seed => "seed",
                    ResourceKind::Time => "time",
                },
            )?;
            out.serialize_field("logical_id", r.logical_id.0)?;
            out.end()
        }
    }
    impl Serialize for ResourceList<'_> {
        fn serialize<S: serde::Serializer>(
            &self,
            serializer: S,
        ) -> std::result::Result<S::Ok, S::Error> {
            let mut out = serializer.serialize_seq(Some(self.0.len()))?;
            for r in self.0 {
                out.serialize_element(&ResourceRecord(r))?;
            }
            out.end()
        }
    }
    #[derive(Serialize)]
    struct OmittedSet<'a> {
        format: &'static str,
        resolution: &'static str,
        resources: ResourceList<'a>,
    }
    struct HashWriter {
        hash: regen_core::StreamHasher,
        count: u64,
        maximum: u64,
    }
    impl std::io::Write for HashWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let count = self
                .count
                .checked_add(bytes.len() as u64)
                .ok_or_else(|| std::io::Error::other("metadata byte overflow"))?;
            if count > self.maximum {
                return Err(std::io::Error::other("metadata byte limit"));
            }
            self.count = count;
            self.hash.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = HashWriter {
        hash: regen_core::StreamHasher::new(),
        count: 0,
        maximum: maximum.saturating_sub(1),
    };
    writer.hash.update(b"regen.resources/1\n");
    serde_json::to_writer(
        &mut writer,
        &OmittedSet {
            format: "regen.resources/1",
            resolution: "portable-relative-exact/1",
            resources: ResourceList(resources.resources),
        },
    )
    .map_err(|e| {
        if e.is_io() {
            Error::limit("resource closure metadata bytes")
        } else {
            Error::invalid("resource_closure", e.to_string())
        }
    })?;
    writer.hash.update(b"\n");
    Ok(writer.hash.finish())
}

fn registration_is_executable(registration: &Registration<'_>) -> bool {
    #[cfg(feature = "executable")]
    {
        registration.executable.is_some()
    }
    #[cfg(not(feature = "executable"))]
    {
        let _ = registration;
        false
    }
}
struct Registration<'a> {
    node_id: Option<&'a str>,
    provider: &'a dyn regen_core::OperationProvider,
    identity: &'a ExecutionIdentity<'a>,
    observed: ExecutionObservation,
    #[cfg(feature = "executable")]
    executable: Option<&'a executable::ExecutableProvider<'a>>,
}
enum Policy<'a> {
    Borrowed(&'a EvaluationPolicy<'a>),
    Owned(usize),
}
struct NodePolicy<'a> {
    node_id: &'a str,
    evaluation: Policy<'a>,
}
/// Explicit compiled implementations and bound per-node policies. Forward and
/// format-parser implementations resolve by full identity through one registry.
#[derive(Default)]
pub struct ProviderRegistry<'a> {
    entries: Vec<Registration<'a>>,
    nodes: Vec<NodePolicy<'a>>,
    policy_storage: u64,
    owned_policies: Vec<binding::PolicyStorage>,
    payload_store: std::cell::RefCell<PayloadStore>,
    diagnostics: std::cell::RefCell<std::rc::Rc<std::cell::RefCell<diagnostics::Retention>>>,
    memo: std::cell::RefCell<Option<memo::Memo>>,
}
pub fn descriptor_json(descriptor: &AdapterDescriptor<'_>, maximum: u64) -> Result<Vec<u8>> {
    bounded_json(descriptor, maximum)
}
pub fn policy_json(policy: &EvaluationPolicy<'_>, maximum: u64) -> Result<Vec<u8>> {
    bounded_json(policy, maximum)
}
pub fn operation_json(operation: &OperationBinding<'_>, maximum: u64) -> Result<Vec<u8>> {
    bounded_json(operation, maximum)
}
impl<'a> ProviderRegistry<'a> {
    pub fn set_payload_store(&self, store: PayloadStore) {
        self.payload_store.replace(store);
    }
    /// Select an explicit memo for later evaluations through this registry.
    /// Evaluation without one is unchanged and records no memo outcome.
    pub fn set_memo(&self, memo: memo::Memo) {
        self.memo.replace(Some(memo));
    }
    pub fn take_memo(&self) -> Option<memo::Memo> {
        self.memo.take()
    }
    pub fn register(
        &mut self,
        node_id: Option<&'a str>,
        provider: &'a dyn regen_core::OperationProvider,
        identity: &'a ExecutionIdentity<'a>,
        limits: &Limits,
    ) -> Result<()> {
        limits.validate()?;
        if node_id.is_some_and(|id| !regen_core::valid_id(id)) {
            return Err(Error::invalid(
                "provider_scope",
                "invalid provider node scope",
            ));
        }
        if self.entries.len() as u64 >= limits.resources
            || (self.entries.len() as u64 + 1).saturating_mul(2048) > limits.memory_bytes / 8
        {
            return Err(Error::limit("provider registrations"));
        }
        if !regen_core::valid_id(identity.adapter_id)
            || !regen_core::valid_version(identity.version)
        {
            return Err(Error::invalid(
                "implementation_binding",
                "invalid implementation identity",
            ));
        }
        if identity.package.len() > limits.stream_bytes
            || identity.descriptor.len() as u64 > limits.control_bytes.min(limits.memory_bytes / 8)
            || identity.runtime_closure.len() as u64 > limits.control_bytes
        {
            return Err(Error::limit("implementation identity bytes"));
        }
        let descriptor = provider.descriptor();
        let package_sha256 = identity.package.sha256();
        let descriptor_known = self.entries.iter().any(|r| {
            std::ptr::eq(r.provider.descriptor(), descriptor)
                && std::ptr::eq(r.identity.descriptor, identity.descriptor)
        });
        if descriptor.id.0 != identity.adapter_id
            || descriptor.version.0 != identity.version
            || descriptor.package_sha256.0 != package_sha256
            || (!descriptor_known
                && descriptor_json(
                    descriptor,
                    limits.control_bytes.min(limits.memory_bytes / 8),
                )? != identity.descriptor)
        {
            return Err(Error::invalid(
                "descriptor_binding",
                "provider descriptor differs from supplied implementation bytes",
            ));
        }
        if descriptor.operations.is_empty()
            || descriptor.operations.len() > 6
            || descriptor.targets.is_empty()
            || descriptor.targets.len() > 16
            || !valid_license(descriptor.license_expression)
            || descriptor.dependencies.len() > 1024
        {
            return Err(Error::invalid("descriptor", "invalid compiled descriptor"));
        }
        validate_ids(descriptor.targets, 16)?;
        validate_notices(descriptor.notices)?;
        let mut dependencies = BTreeSet::new();
        for dependency in descriptor.dependencies {
            if !regen_core::valid_id(dependency.id.0)
                || !regen_core::valid_version(dependency.version.0)
                || !regen_core::valid_digest(dependency.sha256.0)
                || !valid_license(dependency.license_expression)
                || !dependencies.insert(dependency.id.0)
            {
                return Err(Error::invalid(
                    "descriptor_dependency",
                    "invalid or duplicate dependency",
                ));
            }
            validate_notices(dependency.notices)?;
        }
        let mut operations = BTreeSet::new();
        for operation in descriptor.operations {
            operation.limits.validate()?;
            validate_binding(operation.config_schema)?;
            validate_binding(operation.result_schema)?;
            if !operations.insert(*operation.operation as u8)
                || operation.inputs.is_empty()
                || operation.inputs.len() > 64
                || operation.outputs.is_empty()
                || operation.outputs.len() > 64
                || operation.inverse_relations.len() > 64
            {
                return Err(Error::invalid(
                    "descriptor",
                    "duplicate operation or invalid media alternatives",
                ));
            }
            validate_media(operation.inputs)?;
            validate_media(operation.outputs)?;
            for relation in operation.inverse_relations {
                validate_binding(relation.inverse_adapter)?;
                validate_ids(relation.required_support_roles, 64)?;
            }
            if operation.determinism != OperationDescriptorDeterminism::PureDeterministic
                || !operation.required_capabilities.is_empty()
            {
                return Err(Error::new(
                    Disposition::Unsupported,
                    "compiled_pure",
                    "compiled pure operations require deterministic, capability-free declarations",
                ));
            }
        }
        let descriptor_sha256 = self
            .entries
            .iter()
            .find(|r| std::ptr::eq(r.identity.descriptor, identity.descriptor))
            .map(|r| r.observed.descriptor_sha256.clone())
            .unwrap_or_else(|| sha256(identity.descriptor));
        let runtime_closure_sha256 = self
            .entries
            .iter()
            .find(|r| std::ptr::eq(r.identity.runtime_closure, identity.runtime_closure))
            .map(|r| r.observed.runtime_closure_sha256.clone())
            .unwrap_or_else(|| sha256(identity.runtime_closure));
        let observed = ExecutionObservation {
            adapter_id: identity.adapter_id.into(),
            version: identity.version.into(),
            package_sha256: package_sha256.into(),
            descriptor_sha256,
            runtime_closure_sha256,
            isolation: "input_isolation_not_enforced",
        };
        if self.entries.iter().any(|r| {
            r.node_id == node_id
                && r.observed.adapter_id == observed.adapter_id
                && r.observed.version == observed.version
                && r.observed.package_sha256 == observed.package_sha256
                && r.observed.descriptor_sha256 == observed.descriptor_sha256
                && r.observed.runtime_closure_sha256 == observed.runtime_closure_sha256
        }) {
            return Err(Error::invalid(
                "duplicate_registration",
                "duplicate compiled implementation in selected scope",
            ));
        }
        self.entries.push(Registration {
            node_id,
            provider,
            identity,
            observed,
            #[cfg(feature = "executable")]
            executable: None,
        });
        Ok(())
    }
    /// Same registry and byte admission, with an enforced executable boundary.
    #[cfg(feature = "executable")]
    pub fn register_executable(
        &mut self,
        node_id: Option<&'a str>,
        provider: &'a executable::ExecutableProvider<'a>,
        identity: &'a ExecutionIdentity<'a>,
        limits: &Limits,
    ) -> Result<()> {
        self.register(node_id, provider, identity, limits)?;
        self.entries
            .last_mut()
            .expect("registration was just inserted")
            .executable = Some(provider);
        self.entries
            .last_mut()
            .expect("registration was just inserted")
            .observed
            .isolation = if executable::ISOLATION_ENFORCED {
            executable::ISOLATION
        } else {
            "input_isolation_not_enforced"
        };
        Ok(())
    }
    pub fn bind_node(
        &mut self,
        node_id: &'a str,
        evaluation: &'a EvaluationPolicy<'a>,
        limits: &Limits,
    ) -> Result<()> {
        limits.validate()?;
        if !regen_core::valid_id(node_id) || self.nodes.iter().any(|n| n.node_id == node_id) {
            return Err(Error::invalid(
                "duplicate_registration",
                "invalid or duplicate node policy",
            ));
        }
        if self.nodes.len() as u64 >= limits.dag_nodes
            || (self.nodes.len() as u64 + 1).saturating_mul(1024) > limits.memory_bytes / 8
        {
            return Err(Error::limit("node policies"));
        }
        if evaluation.dimensions.is_empty()
            || evaluation.dimensions.len() > 8
            || evaluation
                .dimensions
                .iter()
                .map(|d| **d)
                .collect::<BTreeSet<_>>()
                .len()
                != evaluation.dimensions.len()
            || (evaluation.isolation == EvaluationPolicyIsolation::ConfinedProcess
                && !cfg!(feature = "executable"))
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "evaluation_policy",
                "invalid dimension selection or unavailable confined execution",
            ));
        }
        validate_binding(evaluation.equivalence.id)?;
        validate_ids(evaluation.equivalence.allowed_losses, 256)?;
        self.nodes.push(NodePolicy {
            node_id,
            evaluation: Policy::Borrowed(evaluation),
        });
        Ok(())
    }
    fn node(&self, id: &str) -> Result<&NodePolicy<'a>> {
        self.nodes.iter().find(|n| n.node_id == id).ok_or_else(|| {
            Error::missing(format!("no bound evaluation policy supplied for node {id}"))
        })
    }
    fn with_policy<T>(
        &self,
        id: &str,
        use_policy: impl FnOnce(&EvaluationPolicy<'_>) -> Result<T>,
    ) -> Result<T> {
        match &self.node(id)?.evaluation {
            Policy::Borrowed(policy) => use_policy(policy),
            Policy::Owned(index) => self.owned_policies[*index].with_view(use_policy),
        }
    }
    pub fn bind_policy_bytes(
        &mut self,
        node_id: &'a str,
        bytes: &[u8],
        limits: &Limits,
    ) -> Result<()> {
        limits.validate()?;
        assurance::metadata::preflight(bytes, limits, limits.control_bytes)?;
        let value = control::parse(bytes, limits)?;
        control::Schemas::new()?.check("EvaluationPolicy", &value)?;
        if !regen_core::valid_id(node_id) || self.nodes.iter().any(|n| n.node_id == node_id) {
            return Err(Error::invalid(
                "duplicate_registration",
                "invalid or duplicate node policy",
            ));
        }
        let storage = self
            .policy_storage
            .checked_add((bytes.len() as u64).saturating_mul(16).saturating_add(1024))
            .ok_or_else(|| Error::limit("policy storage"))?;
        if self.nodes.len() as u64 >= limits.dag_nodes || storage > limits.memory_bytes / 8 {
            return Err(Error::limit("policy storage"));
        }
        let policy = binding::PolicyStorage::from_json(
            bytes,
            limits.control_bytes.min(limits.memory_bytes / 128),
        )?;
        let index = self.owned_policies.len();
        self.owned_policies.push(policy);
        self.nodes.push(NodePolicy {
            node_id,
            evaluation: Policy::Owned(index),
        });
        self.policy_storage = storage;
        Ok(())
    }
    fn implementation(
        &self,
        node_id: &str,
        implementation: &Implementation<'_>,
    ) -> Result<&Registration<'a>> {
        if !regen_core::valid_version(implementation.version.0) {
            return Err(Error::invalid(
                "implementation_binding",
                "malformed implementation version",
            ));
        }
        let matches = |r: &&Registration<'a>| {
            let e = &r.observed;
            implementation.adapter_id.0 == e.adapter_id
                && implementation.version.0 == e.version
                && implementation.package_sha256.0 == e.package_sha256
                && implementation.descriptor_sha256.0 == e.descriptor_sha256
                && implementation.runtime_closure.sha256.0 == e.runtime_closure_sha256
                && implementation.runtime_closure.bytes == r.identity.runtime_closure.len() as u64
        };
        self.entries.iter().filter(|r| r.node_id==Some(node_id)).find(matches).or_else(|| self.entries.iter().filter(|r| r.node_id.is_none()).find(matches)).ok_or_else(|| Error::invalid("implementation_binding","requirement does not identify any explicitly supplied compiled implementation for this node"))
    }
    fn operation(
        &self,
        node_id: &str,
        binding: &OperationBinding<'_>,
    ) -> Result<(&Registration<'a>, &OperationDescriptor<'_>)> {
        let registration = self.implementation(node_id, binding.implementation)?;
        validate_binding(binding.profile)?;
        validate_binding(binding.config.schema)?;
        let operation = *registration
            .provider
            .descriptor()
            .operations
            .iter()
            .find(|o| *o.operation == *binding.operation)
            .ok_or_else(|| {
                Error::new(
                    Disposition::Unsupported,
                    "operation_binding",
                    "registered provider does not supply selected operation",
                )
            })?;
        if !binding_equal(operation.config_schema, binding.config.schema) {
            return Err(Error::invalid(
                "config_schema",
                "configuration schema differs from registered operation",
            ));
        }
        if !operation
            .inputs
            .iter()
            .chain(operation.outputs)
            .any(|m| binding_equal(m.profile, binding.profile))
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "profile",
                "operation profile is not registered",
            ));
        }
        Ok((registration, operation))
    }
}
fn validate_binding(binding: &Binding<'_>) -> Result<()> {
    if !regen_core::valid_id(binding.id.0)
        || !regen_core::valid_version(binding.version.0)
        || !regen_core::valid_digest(binding.sha256.0)
    {
        return Err(Error::invalid("binding", "invalid exact binding"));
    }
    Ok(())
}
fn validate_media(media: &[&MediaProfile<'_>]) -> Result<()> {
    let mut alternatives = BTreeSet::new();
    for m in media {
        validate_binding(m.profile)?;
        if m.media_type.is_empty()
            || m.media_type.chars().count() > 128
            || !alternatives.insert((
                m.media_type,
                m.profile.id.0,
                m.profile.version.0,
                m.profile.sha256.0,
            ))
        {
            return Err(Error::invalid(
                "media_profiles",
                "invalid or duplicate media alternative",
            ));
        }
    }
    Ok(())
}
fn supports(media: &[&MediaProfile<'_>], media_type: &str, profile: &Binding<'_>) -> bool {
    media
        .iter()
        .any(|m| m.media_type == media_type && binding_equal(m.profile, profile))
}
fn selected_limits(selected: &Limits, supported: &Limits) -> Limits {
    macro_rules! minimum {($($field:ident),+)=>{Limits {$($field:selected.$field.min(supported.$field)),+}};}
    minimum!(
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
    )
}
fn valid_license(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 256 && !value.contains('\0')
}
fn validate_ids(ids: &[&Id<'_>], maximum: usize) -> Result<()> {
    if ids.len() > maximum {
        return Err(Error::limit("descriptor ID count"));
    }
    let mut seen = BTreeSet::new();
    for id in ids {
        if !regen_core::valid_id(id.0) || !seen.insert(id.0) {
            return Err(Error::invalid("descriptor_id", "invalid or duplicate ID"));
        }
    }
    Ok(())
}
fn validate_notices(notices: &[&ByteBinding<'_>]) -> Result<()> {
    if notices.len() > 64 {
        return Err(Error::limit("descriptor notices"));
    }
    for notice in notices {
        if !regen_core::valid_digest(notice.sha256.0) || notice.bytes > 2_147_483_648 {
            return Err(Error::invalid(
                "descriptor_notice",
                "invalid exact byte binding",
            ));
        }
    }
    Ok(())
}
struct NodeReader<'a> {
    captured: &'a dyn ArtifactReader,
    generated: &'a [AcceptedArtifact],
    additional: &'a [AcceptedArtifact],
    node: &'a BuildNode<'a>,
    inputs: &'a [&'a ArtifactStorage],
}
impl ArtifactReader for NodeReader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> Result<usize, regen_core::ReadError> {
        let admitted = self.inputs.iter().any(|a| a.matches(artifact))
            || artifact_equal(self.node.operation.config.artifact, artifact)
            || self
                .node
                .resources
                .resources
                .iter()
                .any(|r| artifact_equal(r.artifact, artifact));
        if !admitted {
            return Err(regen_core::ReadError::UnknownHandle);
        }
        if let Some(a) = self
            .generated
            .iter()
            .chain(self.additional)
            .find(|a| a.metadata.id() == artifact.id.0)
        {
            if !a.metadata.matches(artifact) {
                return Err(regen_core::ReadError::ChangedBytes);
            }
            a.read_at(offset, buffer)
        } else {
            self.captured.read_at(artifact, offset, buffer)
        }
    }
}
fn bound_policy_resource<'a>(node: &'a BuildNode<'a>) -> Result<&'a ArtifactRef<'a>> {
    let mut policies = node
        .resources
        .resources
        .iter()
        .filter(|r| r.kind == ResourceKind::Data && r.artifact.role.0 == "evaluation-policy");
    let artifact = policies
        .next()
        .ok_or_else(|| Error::missing("explicit evaluation-policy resource is required"))?
        .artifact;
    if policies.next().is_some()
        || artifact.media_type != "application/json"
        || artifact.profile.id.0 != "urn:regen:contract:common:1"
        || artifact.profile.version.0 != "1.0.0"
        || artifact.profile.sha256.0 != COMMON_SCHEMA_SHA256
    {
        return Err(Error::invalid(
            "evaluation_policy_binding",
            "exactly one common-schema evaluation policy resource is required",
        ));
    }
    Ok(artifact)
}
struct FormatContext<'scope, 'providers> {
    reader: &'scope dyn ArtifactReader,
    registry: &'scope ProviderRegistry<'providers>,
    request_id: &'scope str,
    limits: &'scope Limits,
    diagnostic_limits: &'scope Limits,
    cancel: &'scope dyn Cancellation,
    phase: DiagnosticPhase,
    stage: &'static str,
}
type FormatObserver<'a> = dyn FnMut(
        &Invocation<'_>,
        &Registration<'_>,
        Disposition,
        Vec<AcceptedArtifact>,
        Option<&Error>,
    ) -> Result<()>
    + 'a;

fn format_check_observe(
    node: &BuildNode<'_>,
    policy: &EvaluationPolicy<'_>,
    binding: &OperationBinding<'_>,
    input: &ArtifactStorage,
    context: &FormatContext<'_, '_>,
    observe: Option<&mut FormatObserver<'_>>,
) -> Result<()> {
    let FormatContext {
        reader,
        registry,
        request_id,
        limits,
        diagnostic_limits,
        cancel,
        phase,
        stage,
    } = *context;
    let (registration, operation) = registry.operation(node.id.0, binding)?;
    if *binding.operation != Operation::Parse
        || !input.profile().with_view(|profile| {
            binding_equal(profile, binding.profile)
                && supports(operation.inputs, input.media_type(), profile)
        })
    {
        return Err(Error::new(
            Disposition::Unsupported,
            "format_profile",
            "bound parser does not accept the artifact's actual media/profile",
        ));
    }
    let effective = selected_limits(limits, operation.limits);
    let schemas = control::Schemas::new()?;
    let mut declarations = Vec::new();
    for resource in node
        .resources
        .resources
        .iter()
        .filter(|resource| resource.artifact.role.0 == OUTPUT_DECLARATION_ROLE)
    {
        let bytes = read(reader, resource.artifact, effective.control_bytes)?;
        let value = control::parse(&bytes, &effective)?;
        schemas.check("OutputDeclaration", &value)?;
        let declaration = DeclarationStorage::from_json(&bytes)?;
        if declaration.kind == "report"
            && declaration
                .profile
                .with_view(|profile| supports(operation.outputs, &declaration.media_type, profile))
        {
            declarations.push(declaration);
        }
    }
    let result_schema = (!declarations.is_empty())
        .then(|| {
            assurance::load_report_schema(
                operation.result_schema,
                node.resources,
                reader,
                &effective,
                &schemas,
            )
        })
        .transpose()?;
    let mut sink = StagingSink::with_store(
        &declarations,
        &effective,
        registry.payload_store.borrow().clone(),
    )?;
    input.with_view(|artifact| -> Result<()> {
        let request = Id(request_id);
        let inputs = [artifact];
        let role = Id("format-validity");
        let media = MediaProfile {
            media_type: artifact.media_type,
            profile: artifact.profile,
        };
        let media_refs = [&media];
        let expected = ExpectedOutput {
            role: &role,
            kind: ExpectedOutputKind::PrimaryOptional,
            minimum: 0,
            maximum: 0,
            media_profiles: &media_refs,
        };
        let expected_refs = [&expected];
        let invocation = Invocation {
            format: InvocationFormat,
            request_id: &request,
            contract_major: InvocationContractMajor,
            contract_minor: InvocationContractMinor,
            operation: binding,
            inputs: &inputs,
            resources: node.resources,
            expected_outputs: &expected_refs,
            evaluation: policy,
            limits: &effective,
        };
        let context = regen_core::InvocationContext {
            invocation: &invocation,
            reader,
            cancellation: cancel,
        };
        check_cancel(cancel)?;
        let invoked = diagnostics::invoke(
            registry,
            registration,
            node.id.0,
            &context,
            (stage, phase),
            diagnostic_limits,
            &mut sink,
        );
        let disposition = invoked
            .as_ref()
            .copied()
            .unwrap_or_else(|error| error.disposition);
        let completion_error = if disposition == Disposition::Completed {
            sink.complete().err()
        } else {
            None
        };
        let disposition = completion_error
            .as_ref()
            .map_or(disposition, |error| error.disposition);
        let (mut reports, mut report_error) = match sink.completed_reports() {
            Ok(reports) => (reports, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        if report_error.is_none() {
            report_error = assurance::admit_report_evidence(
                &reports,
                result_schema.as_ref(),
                &effective,
                &schemas,
            )
            .err();
        }
        if report_error.is_some() {
            reports.clear();
        }
        let retained = if let Some(observe) = observe {
            observe(
                &invocation,
                registration,
                disposition,
                reports,
                report_error.as_ref(),
            )
        } else {
            Ok(())
        };
        // Retain the actual attempt even when diagnostic or completion admission
        // failed. Those earlier infrastructure errors keep their original type
        // and precedence; they are not parser-invalid subject results.
        invoked?;
        if let Some(error) = completion_error {
            return Err(error);
        }
        retained?;
        if disposition != Disposition::Completed {
            let (invocation_sha256, _) =
                diagnostics::actual_invocation_identity(registration, &invocation);
            let Some(invocation_sha256) = invocation_sha256 else {
                return Err(Error::new(
                    disposition,
                    "validation_provenance_unavailable",
                    "provider did not complete; actual invocation identity unavailable",
                )
                .in_phase(phase));
            };
            let provenance = assurance::metadata::ValidationFailure {
                stage: stage.into(),
                phase,
                artifact: input.clone(),
                invocation_sha256,
            };
            return Err(Error::new(
                disposition,
                stage,
                String::from_utf8(bounded_json(&provenance, effective.control_bytes)?).map_err(
                    |_| {
                        Error::invalid(
                            "validation_provenance",
                            "host validation provenance encoding",
                        )
                    },
                )?,
            )
            .in_phase(phase));
        }
        if let Some(error) = report_error {
            return Err(error);
        }
        check_cancel(cancel)?;
        Ok(())
    })
}
fn format_check(
    node: &BuildNode<'_>,
    policy: &EvaluationPolicy<'_>,
    binding: &OperationBinding<'_>,
    input: &ArtifactStorage,
    context: &FormatContext<'_, '_>,
) -> Result<()> {
    format_check_observe(node, policy, binding, input, context, None)
}
fn validate_parser_binding(
    node: &BuildNode<'_>,
    binding: &OperationBinding<'_>,
    registry: &ProviderRegistry<'_>,
) -> Result<()> {
    registry.operation(node.id.0, binding)?;
    if *binding.operation != Operation::Parse
        || !node
            .resources
            .resources
            .iter()
            .any(|r| artifact_equal(r.artifact, binding.config.artifact))
    {
        return Err(Error::invalid(
            "format_parser",
            "callable parser configuration is not an explicit node resource",
        ));
    }
    for selected in [binding.profile, binding.config.schema] {
        if !node
            .resources
            .resources
            .iter()
            .any(|r| r.kind == ResourceKind::Schema && r.artifact.sha256.0 == selected.sha256.0)
        {
            return Err(Error::missing(
                "parser profile/configuration schema resource is not supplied",
            ));
        }
    }
    Ok(())
}
fn format_validator<'a>(
    validators: &'a [binding::OperationStorage],
    node: &BuildNode<'_>,
    media: &str,
    profile: &Binding<'_>,
    registry: &ProviderRegistry<'_>,
) -> Result<&'a binding::OperationStorage> {
    let mut selected = None;
    for validator in validators {
        let matches = validator.with_view(|binding| -> Result<bool> {
            let (_, operation) = registry.operation(node.id.0, binding)?;
            Ok(binding_equal(profile, binding.profile)
                && supports(operation.inputs, media, profile))
        })?;
        if matches && selected.replace(validator).is_some() {
            return Err(Error::invalid(
                "format_validator",
                "ambiguous format validators",
            ));
        }
    }
    selected.ok_or_else(|| Error::missing("explicit format-validator binding is required"))
}

pub fn evaluate(
    plan: &BuildPlan<'_>,
    request_id: &str,
    reader: &dyn ArtifactReader,
    registry: &ProviderRegistry<'_>,
    cancel: &dyn Cancellation,
) -> Result<Evaluation> {
    let diagnostic_pool = registry.diagnostics.borrow().clone();
    let diagnostic_start = diagnostics::len(&diagnostic_pool);
    let limits = plan.limits;
    limits.validate()?;
    check_cancel(cancel)?;
    if !regen_core::valid_id(request_id) {
        return Err(Error::invalid("request_id", "invalid request ID"));
    }
    if plan.inputs.len() as u64 > limits.artifacts
        || plan.nodes.len() as u64 > limits.dag_nodes
        || plan.destinations.len() as u64 > limits.outputs
    {
        return Err(Error::limit("plan counts"));
    }
    let metadata = (plan.nodes.len() as u64)
        .saturating_mul(8192)
        .saturating_add(
            (plan.inputs.len() as u64 + limits.resources.min(1024)).saturating_mul(2048),
        )
        .saturating_add(limits.dag_edges.min(16384).saturating_mul(32));
    if metadata > limits.memory_bytes / 4 {
        return Err(Error::limit("DAG admission tables"));
    }
    if registry.nodes.len() != plan.nodes.len()
        || registry
            .nodes
            .iter()
            .any(|r| !plan.nodes.iter().any(|n| n.id.0 == r.node_id))
    {
        return Err(Error::invalid(
            "provider_registration",
            "policies must cover exactly the plan nodes",
        ));
    }
    let plan_json = String::from_utf8(bounded_json(
        plan,
        limits.control_bytes.min(limits.memory_bytes / 8),
    )?)
    .map_err(|e| Error::invalid("plan_encoding", e.to_string()))?;
    let plan_json = serde_json::value::RawValue::from_string(plan_json)
        .map_err(|e| Error::invalid("plan_encoding", e.to_string()))?;
    let mut declared = BTreeMap::new();
    let mut input_ids = BTreeSet::new();
    let mut artifact_ids = BTreeSet::new();
    let mut resource_ids = BTreeSet::new();
    for a in plan.inputs {
        regen_core::validate_artifact(a)?;
        if !input_ids.insert(a.id.0) {
            return Err(Error::invalid(
                "duplicate_input",
                "duplicate input artifact ID",
            ));
        }
        artifact_ids.insert(a.id.0);
        declared.insert(a.id.0, *a);
    }
    let mut node_indices = BTreeMap::new();
    let mut edges = 0u64;
    for (i, n) in plan.nodes.iter().enumerate() {
        if !regen_core::valid_id(n.id.0) || node_indices.insert(n.id.0, i).is_some() {
            return Err(Error::invalid(
                "duplicate_node",
                "invalid or duplicate node ID",
            ));
        }
        if n.inputs.len() as u64 > limits.artifacts
            || n.resources.resources.len() as u64 > limits.resources
            || n.outputs.len() as u64 > limits.outputs
            || n.outputs.is_empty()
        {
            return Err(Error::limit("node port/resource/output counts"));
        }
        edges = edges
            .checked_add(n.depends_on.len() as u64)
            .ok_or_else(|| Error::limit("DAG edges"))?;
        registry.node(n.id.0)?;
        let (registration, operation) = registry.operation(n.id.0, n.operation)?;
        registry.with_policy(n.id.0, |policy| {
            if policy.dimensions.len() != 1 || *policy.dimensions[0] != Dimension::FormatValidity
                || policy.inverse.is_some() || policy.comparator.is_some() || policy.expected_relation.is_some()
                || policy.payload_disclosure_required.0 {
                return Err(Error::new(Disposition::Unsupported, "assurance_experiment_required", "use assurance::evaluate with the prebound experiment manifest for independent assurance"));
            }
            if policy.isolation == EvaluationPolicyIsolation::ConfinedProcess
                && !matches!(
                    registration.observed.isolation,
                    "linux-landlock-seccomp/2" | "macos-seatbelt/2"
                )
            {
                return Err(Error::new(
                    Disposition::Unsupported,
                    "isolation_unavailable",
                    "selected provider is not an explicitly registered confined executable",
                ));
            }
            Ok(())
        })?;
        let effective = selected_limits(limits, operation.limits);
        if n.inputs.len() as u64 > effective.artifacts
            || n.resources.resources.len() as u64 > effective.resources
            || n.outputs.len() as u64 > effective.outputs
            || n.operation.config.artifact.bytes > effective.control_bytes
        {
            return Err(Error::limit("negotiated node bounds"));
        }
        let mut logical = BTreeSet::new();
        for r in n.resources.resources {
            regen_core::validate_artifact(r.artifact)?;
            resource_ids.insert(r.artifact.id.0);
            if resource_ids.len() as u64 > limits.resources {
                return Err(Error::limit("complete resource closure count"));
            }
            if !regen_core::portable_path(r.logical_id.0)
                || !logical.insert(r.logical_id.0)
                || r.base.is_some_and(|b| !regen_core::portable_path(b.0))
            {
                return Err(Error::invalid(
                    "resource_id",
                    "invalid/duplicate logical resource",
                ));
            }
            if let Some(old) = declared.insert(r.artifact.id.0, r.artifact)
                && !artifact_equal(old, r.artifact)
            {
                return Err(Error::invalid(
                    "conflicting_artifact",
                    "same artifact ID has different metadata",
                ));
            }
        }
        let config = n.operation.config;
        regen_core::validate_artifact(config.artifact)?;
        if config.artifact.bytes > limits.control_bytes {
            return Err(Error::limit("config control bytes"));
        }
        artifact_ids.insert(config.artifact.id.0);
        if artifact_ids.len() as u64 > limits.artifacts {
            return Err(Error::limit("complete input/config artifact count"));
        }
        if let Some(old) = declared.insert(config.artifact.id.0, config.artifact)
            && !artifact_equal(old, config.artifact)
        {
            return Err(Error::invalid(
                "conflicting_config",
                "same config ID changed binding",
            ));
        }
        if resource_closure_bounded(n.resources, limits.control_bytes)?
            != n.resources.closure_sha256.0
        {
            return Err(Error::invalid(
                "resource_closure",
                "resource closure byte binding mismatch",
            ));
        }
    }
    if edges > limits.dag_edges {
        return Err(Error::limit("DAG edges"));
    }
    // Kahn traversal is iterative and checks duplicate/missing dependencies.
    let mut remaining = vec![0usize; plan.nodes.len()];
    let mut outgoing = vec![Vec::new(); plan.nodes.len()];
    for (i, n) in plan.nodes.iter().enumerate() {
        let mut deps = BTreeSet::new();
        for d in n.depends_on {
            if !deps.insert(d.0) {
                return Err(Error::invalid(
                    "duplicate_dependency",
                    "duplicate dependency edge",
                ));
            }
            let source = *node_indices
                .get(d.0)
                .ok_or_else(|| Error::missing("missing DAG dependency"))?;
            remaining[i] += 1;
            outgoing[source].push(i);
        }
    }
    let mut ready: BTreeSet<_> = remaining
        .iter()
        .enumerate()
        .filter_map(|(i, n)| (*n == 0).then_some(i))
        .collect();
    let mut order = Vec::with_capacity(plan.nodes.len());
    while let Some(i) = ready.pop_first() {
        order.push(i);
        for target in &outgoing[i] {
            remaining[*target] -= 1;
            if remaining[*target] == 0 {
                ready.insert(*target);
            }
        }
    }
    if order.len() != plan.nodes.len() {
        return Err(Error::invalid("cycle", "pure DAG contains a cycle"));
    }
    let words = plan.nodes.len().div_ceil(64);
    if (plan.nodes.len() as u64)
        .checked_mul(words as u64)
        .and_then(|n| n.checked_mul(8))
        .is_none_or(|n| n > limits.memory_bytes / 8)
    {
        return Err(Error::limit("dependency closure storage"));
    }
    let mut ancestors = vec![vec![0u64; words]; plan.nodes.len()];
    for i in &order {
        let mut row = vec![0u64; words];
        for dependency in plan.nodes[*i].depends_on {
            let source = node_indices[dependency.0];
            row[source / 64] |= 1u64 << (source % 64);
            for (word, parent) in row.iter_mut().zip(&ancestors[source]) {
                *word |= *parent;
            }
        }
        ancestors[*i] = row;
    }
    let store = registry.payload_store.borrow().clone();
    let originals: Vec<_> = declared.values().copied().collect();
    let captured_reader = snapshot::Snapshot::capture(&originals, reader, &store, limits, cancel)?;
    let closure: Vec<_> = captured_reader
        .entries
        .values()
        .map(|(metadata, _)| metadata.clone())
        .collect();
    let mut all_declarations = Vec::new();
    let mut per_node = Vec::with_capacity(plan.nodes.len());
    let mut producers = BTreeMap::new();
    let mut validators = Vec::<Vec<binding::OperationStorage>>::with_capacity(plan.nodes.len());
    let mut report_schemas = Vec::new();
    let mut report_schema_keys = BTreeMap::new();
    let mut report_schema_indices = Vec::with_capacity(plan.nodes.len());
    let mut report_schema_storage = 0u64;
    let mut report_contracts = None;
    let mut validator_storage = 0u64;
    let mut observation_storage = 0u64;
    for (i, n) in plan.nodes.iter().enumerate() {
        registry.with_policy(n.id.0, |evaluation| -> Result<()> {
            let policy = bound_policy_resource(n)?;
            let actual = binding::PolicyStorage::from_json(
                &captured_reader.read_bytes(
                    policy.id.0,
                    limits.control_bytes.min(limits.memory_bytes / 8),
                    cancel,
                )?,
                limits.control_bytes.min(limits.memory_bytes / 128),
            )?;
            if actual.with_view(|bound| {
                policy_json(bound, limits.control_bytes.min(limits.memory_bytes / 128))
            })? != policy_json(
                evaluation,
                limits.control_bytes.min(limits.memory_bytes / 128),
            )? {
                return Err(Error::invalid(
                    "evaluation_policy_binding",
                    "typed policy differs from the actual declared resource value",
                ));
            }
            validate_parser_binding(n, evaluation.extractor, registry)
        })?;
        let mut node_validators = Vec::new();
        for resource in n.resources.resources {
            if resource.kind == ResourceKind::Data && resource.artifact.role.0 == "format-validator"
            {
                let artifact = resource.artifact;
                if artifact.media_type != "application/json"
                    || artifact.profile.id.0 != "urn:regen:contract:common:1"
                    || artifact.profile.version.0 != "1.0.0"
                    || artifact.profile.sha256.0 != COMMON_SCHEMA_SHA256
                {
                    return Err(Error::invalid(
                        "format_validator",
                        "validator binding requires the common schema",
                    ));
                }
                validator_storage = validator_storage
                    .checked_add(artifact.bytes.saturating_mul(16).saturating_add(1024))
                    .ok_or_else(|| Error::limit("validator storage"))?;
                if validator_storage > limits.memory_bytes / 8 {
                    return Err(Error::limit("validator storage"));
                }
                let validator = binding::OperationStorage::from_json(
                    &captured_reader.read_bytes(
                        artifact.id.0,
                        limits.control_bytes.min(limits.memory_bytes / 8),
                        cancel,
                    )?,
                    limits.control_bytes.min(limits.memory_bytes / 128),
                )?;
                validator.with_view(|binding| validate_parser_binding(n, binding, registry))?;
                node_validators.push(validator);
            }
        }
        validators.push(node_validators);
        for binding in [n.operation.profile, n.operation.config.schema] {
            if !n
                .resources
                .resources
                .iter()
                .any(|r| r.kind == ResourceKind::Schema && r.artifact.sha256.0 == binding.sha256.0)
            {
                return Err(Error::missing(
                    "selected profile/configuration schema resource is not supplied",
                ));
            }
        }
        let mut own = Vec::new();
        let mut expected_roles = BTreeSet::new();
        for e in n.outputs {
            if !regen_core::valid_id(e.role.0)
                || !expected_roles.insert(e.role.0)
                || e.minimum > e.maximum
                || e.maximum > 1024
                || e.media_profiles.is_empty()
                || e.media_profiles.len() > 32
            {
                return Err(Error::invalid(
                    "expected_outputs",
                    "duplicate roles or invalid cardinality",
                ));
            }
            validate_media(e.media_profiles)?;
        }
        for r in n.resources.resources {
            if r.kind == ResourceKind::Data && r.artifact.role.0 == OUTPUT_DECLARATION_ROLE {
                if r.artifact.bytes > limits.control_bytes
                    || r.artifact.profile.id.0 != "urn:regen:contract:common:1"
                    || r.artifact.profile.version.0 != "1.0.0"
                    || r.artifact.profile.sha256.0 != COMMON_SCHEMA_SHA256
                {
                    return Err(Error::invalid(
                        "output_declaration_schema",
                        "output declaration must select the supplied common schema and control bound",
                    ));
                }
                if r.artifact.media_type != "application/json" {
                    return Err(Error::invalid(
                        "output_declaration_media",
                        "declaration is metadata JSON",
                    ));
                }
                let d = DeclarationStorage::from_json(&captured_reader.read_bytes(
                    r.artifact.id.0,
                    limits.control_bytes.min(limits.memory_bytes / 8),
                    cancel,
                )?)?;
                if declared.contains_key(d.id()) || producers.insert(d.id.clone(), i).is_some() {
                    return Err(Error::invalid(
                        "duplicate_output",
                        "output ID duplicates input/resource/other output",
                    ));
                }
                let (_, operation) = registry.operation(n.id.0, n.operation)?;
                if !d
                    .profile
                    .with_view(|profile| supports(operation.outputs, &d.media_type, profile))
                {
                    return Err(Error::new(
                        Disposition::Unsupported,
                        "output_profile",
                        "declaration is outside registered output profiles",
                    ));
                }
                if d.kind != "report" {
                    d.profile.with_view(|profile| {
                        format_validator(&validators[i], n, &d.media_type, profile, registry)
                            .map(|_| ())
                    })?;
                }
                let e = n
                    .outputs
                    .iter()
                    .find(|e| e.role.0 == d.role)
                    .ok_or_else(|| {
                        Error::invalid(
                            "output_role",
                            "output declaration belongs to no expected role on this node",
                        )
                    })?;
                let expected_kind = match e.kind {
                    ExpectedOutputKind::PrimaryRequired => "primary_required",
                    ExpectedOutputKind::PrimaryOptional => "primary_optional",
                    ExpectedOutputKind::InverseSupport => "inverse_support",
                    ExpectedOutputKind::Report => "report",
                };
                if d.kind != expected_kind
                    || !e.media_profiles.iter().any(|m| {
                        m.media_type == d.media_type
                            && m.profile.id.0 == d.profile.id()
                            && m.profile.version.0 == d.profile.version()
                            && m.profile.sha256.0 == d.profile.digest()
                    })
                {
                    return Err(Error::invalid(
                        "output_media",
                        "declaration kind/media/profile differs from expected output",
                    ));
                }
                if all_declarations.len() as u64 >= limits.outputs {
                    return Err(Error::limit("complete output declarations"));
                }
                own.push(all_declarations.len());
                all_declarations.push(d);
            }
        }
        for e in n.outputs {
            let count = own
                .iter()
                .filter(|j| all_declarations[**j].role == e.role.0)
                .count() as u64;
            if count < e.minimum || count > e.maximum {
                return Err(Error::invalid(
                    "output_cardinality",
                    "complete per-node output declarations required before evaluation",
                ));
            }
        }
        let (_, operation) = registry.operation(n.id.0, n.operation)?;
        let schema_index = if own.iter().any(|j| all_declarations[*j].kind == "report") {
            if report_contracts.is_none() {
                report_contracts = Some(control::Schemas::new()?);
            }
            let contracts = report_contracts
                .as_ref()
                .expect("report contracts initialized");
            // Every node still supplies its own exact schema resource, even when
            // identical decoded bytes can be shared under identical admissions.
            let resource = assurance::report_schema_resource(operation.result_schema, n.resources)?;
            let effective = selected_limits(limits, operation.limits);
            let key = (
                assurance::report_schema_key(operation.result_schema, n.resources),
                resource.bytes,
                [
                    effective.control_bytes,
                    effective.memory_bytes,
                    effective.units,
                    effective.depth,
                ],
            );
            if let Some(index) = report_schema_keys.get(&key) {
                Some(*index)
            } else {
                let remaining = (limits.memory_bytes / 4)
                    .checked_sub(report_schema_storage)
                    .and_then(|n| n.checked_sub(4096))
                    .ok_or_else(|| Error::limit("retained result schemas"))?;
                let mut schema_limits = effective;
                // control::parse reserves half this ceiling for its decoded
                // value. Bound the next allocation by the remaining shared pool.
                schema_limits.memory_bytes =
                    effective.memory_bytes.min(remaining.saturating_mul(2));
                let schema = assurance::load_report_schema(
                    operation.result_schema,
                    n.resources,
                    &captured_reader,
                    &schema_limits,
                    contracts,
                )?;
                report_schema_storage += schema.retained_storage + 4096;
                let index = report_schemas.len();
                report_schemas.push(schema);
                report_schema_keys.insert(key, index);
                Some(index)
            }
        } else {
            None
        };
        report_schema_indices.push(schema_index);
        per_node.push(own);
    }
    // Validate the full declared port closure, not just whichever input is used.
    for (i, n) in plan.nodes.iter().enumerate() {
        let (_, operation) = registry.operation(n.id.0, n.operation)?;
        for p in n.inputs {
            let supported = if let Some(input) =
                plan.inputs.iter().find(|a| a.id.0 == p.artifact_id.0)
            {
                supports(operation.inputs, input.media_type, input.profile)
            } else if let Some(d) = all_declarations.iter().find(|d| d.id() == p.artifact_id.0) {
                d.profile
                    .with_view(|profile| supports(operation.inputs, &d.media_type, profile))
            } else {
                true
            };
            if !supported {
                return Err(Error::new(
                    Disposition::Unsupported,
                    "input_profile",
                    "input is outside registered media/profile alternatives",
                ));
            }
        }
        let mut ports = BTreeSet::new();
        for p in n.inputs {
            if !ports.insert((p.artifact_id.0, p.role.0)) {
                return Err(Error::invalid("duplicate_port", "duplicate input port"));
            }
            if !input_ids.contains(p.artifact_id.0) {
                let producer = *producers
                    .get(p.artifact_id.0)
                    .ok_or_else(|| Error::missing(format!("missing input {}", p.artifact_id.0)))?;
                if producer == i || ancestors[i][producer / 64] & (1u64 << (producer % 64)) == 0 {
                    return Err(Error::missing(
                        "input producer is outside declared dependency closure",
                    ));
                }
            }
        }
    }
    let mut paths = Vec::new();
    let mut dest_ids = BTreeSet::new();
    for d in plan.destinations {
        if !producers.contains_key(d.artifact_id.0) || !dest_ids.insert(d.artifact_id.0) {
            return Err(Error::invalid(
                "destination_artifact",
                "missing or duplicate destination artifact",
            ));
        }
        paths.push((d.artifact_id.0.to_owned(), d.relative_path.0.to_owned()));
    }
    host::validate_destinations(&paths)?;
    let mut generated = Vec::<AcceptedArtifact>::new();
    let mut observations = Vec::with_capacity(order.len());
    let mut total_outputs = 0u64;
    let mut total_streams = 0u64;
    // Diagnostic quotas include auxiliary Parse through the shared registry pool.
    for i in order {
        check_cancel(cancel)?;
        let n = plan.nodes[i];
        let (registration, operation) = registry.operation(n.id.0, n.operation)?;
        registry.with_policy(n.id.0, |evaluation| -> Result<()> {
            let effective = selected_limits(limits, operation.limits);
            let declarations: Vec<_> = per_node[i]
                .iter()
                .map(|j| all_declarations[*j].clone())
                .collect();
            let mut sink = StagingSink::with_store(&declarations, &effective, store.clone())?;
            sink.maximum = sink.maximum.min(
                limits
                    .output_bytes
                    .checked_sub(total_outputs)
                    .ok_or_else(|| Error::limit("aggregate output bytes"))?,
            );
            sink.stream_count = sink.stream_count.min(
                limits
                    .streams
                    .checked_sub(total_streams)
                    .ok_or_else(|| Error::limit("aggregate output streams"))?,
            );
            let retained = generated.iter().try_fold(0u64, |sum, a| {
                sum.checked_add(a.payload.capacity())
                    .ok_or_else(|| Error::limit("retained output capacities"))
            })?;
            sink.memory_maximum = sink.memory_maximum.min(
                (limits.memory_bytes / 4)
                    .checked_sub(retained)
                    .ok_or_else(|| Error::limit("aggregate output capacities"))?,
            );
            if sink.allocated > sink.memory_maximum {
                return Err(Error::limit("aggregate staging metadata"));
            }
            let mut input_metadata = Vec::with_capacity(n.inputs.len());
            for port in n.inputs {
                input_metadata.push(
                    if let Some(a) = generated
                        .iter()
                        .find(|a| a.metadata.id() == port.artifact_id.0)
                    {
                        &a.metadata
                    } else {
                        closure
                            .iter()
                            .find(|a| a.id() == port.artifact_id.0)
                            .ok_or_else(|| Error::missing("input metadata unavailable"))?
                    },
                );
            }
            let mut input_bytes = n.operation.config.artifact.bytes;
            for bytes in input_metadata
                .iter()
                .map(|a| a.len())
                .chain(n.resources.resources.iter().map(|r| r.artifact.bytes))
            {
                if bytes > effective.stream_bytes {
                    return Err(Error::limit("negotiated input stream bytes"));
                }
                input_bytes = input_bytes
                    .checked_add(bytes)
                    .ok_or_else(|| Error::limit("negotiated input sum"))?;
            }
            if input_bytes > effective.input_resource_bytes {
                return Err(Error::limit("negotiated input/resource bytes"));
            }
            let invocation_reader = NodeReader {
                captured: &captured_reader,
                generated: &generated,
                additional: &[],
                node: n,
                inputs: &input_metadata,
            };
            let input_context = FormatContext {
                reader: &invocation_reader,
                registry,
                request_id,
                limits: &effective,
                diagnostic_limits: limits,
                cancel,
                phase: DiagnosticPhase::Input,
                stage: "original_format_validity",
            };
            let (_, source_parser) = registry.operation(n.id.0, evaluation.extractor)?;
            for input in &input_metadata {
                let primary = input.profile().with_view(|profile| {
                    binding_equal(profile, evaluation.extractor.profile)
                        && supports(source_parser.inputs, input.media_type(), profile)
                });
                if primary {
                    format_check(n, evaluation, evaluation.extractor, input, &input_context)?;
                } else {
                    let validator = input.profile().with_view(|profile| {
                        format_validator(&validators[i], n, input.media_type(), profile, registry)
                    })?;
                    validator.with_view(|binding| {
                        format_check(n, evaluation, binding, input, &input_context)
                    })?;
                }
            }
            let memo = registry.memo.borrow();
            let mut planned = match memo.as_ref() {
                Some(memo) => Some(memo.plan(
                    &memo::NodeInputs {
                        node: n,
                        implementation: &registration.observed,
                        executable: registration_is_executable(registration),
                        request_id,
                        inputs: &input_metadata,
                        limits: &effective,
                        policy_sha256: bound_policy_resource(n)?.sha256.0,
                    },
                    cancel,
                )?),
                None => None,
            };
            if let (Some(memo), Some(outputs)) =
                (memo.as_ref(), planned.as_ref().and_then(|p| p.hit.as_ref()))
            {
                // Stored bytes enter the same sink, bounds and checks as a provider's.
                memo.replay(outputs, &declarations, &mut sink, cancel)
                    .map_err(|error| error.in_phase(DiagnosticPhase::Operation))?;
            } else {
                regen_core::with_artifact_views(&input_metadata, |views| -> Result<()> {
                    let refs: Vec<_> = views.iter().collect();
                    let request = Id(request_id);
                    let invocation = Invocation {
                        format: InvocationFormat,
                        request_id: &request,
                        contract_major: InvocationContractMajor,
                        contract_minor: InvocationContractMinor,
                        operation: n.operation,
                        inputs: &refs,
                        resources: n.resources,
                        expected_outputs: n.outputs,
                        evaluation,
                        limits: &effective,
                    };
                    let context = regen_core::InvocationContext {
                        invocation: &invocation,
                        reader: &invocation_reader,
                        cancellation: cancel,
                    };
                    let disposition = diagnostics::invoke(
                        registry,
                        registration,
                        n.id.0,
                        &context,
                        ("provider_operation", DiagnosticPhase::Operation),
                        limits,
                        &mut sink,
                    )?;
                    if disposition != Disposition::Completed {
                        return Err(Error::new(
                            disposition,
                            "provider_operation",
                            "compiled provider did not complete",
                        )
                        .in_phase(DiagnosticPhase::Operation));
                    }
                    Ok(())
                })?;
            }
            // Only a silent completed invocation is stored: diagnostics are not replayed.
            let silent = sink.diagnostics == 0;
            check_cancel(cancel)?;
            total_streams = total_streams
                .checked_add(sink.streams.len() as u64)
                .ok_or_else(|| Error::limit("aggregate stream count"))?;
            let mut accepted = sink.finish(request_id)?;
            for e in n.outputs {
                let count = accepted
                    .outputs
                    .iter()
                    .filter(|a| a.metadata.role() == e.role.0)
                    .count() as u64;
                if count < e.minimum || count > e.maximum {
                    return Err(Error::invalid(
                        "output_cardinality",
                        "actual outputs differ from expected cardinality",
                    ));
                }
            }
            if let Some(schemas) = &report_contracts {
                assurance::admit_report_evidence(
                    &accepted.outputs,
                    report_schema_indices[i].map(|index| &report_schemas[index]),
                    &effective,
                    schemas,
                )
                .map_err(|error| error.in_phase(DiagnosticPhase::Output))?;
            }
            output_metadata::finalize(request_id, &mut accepted, &effective)
                .map_err(|error| error.in_phase(DiagnosticPhase::Output))?;
            let output_metadata: Vec<_> = accepted
                .outputs
                .iter()
                .filter(|a| a.kind != "report")
                .map(|a| &a.metadata)
                .collect();
            let output_reader = NodeReader {
                captured: &captured_reader,
                generated: &generated,
                additional: &accepted.outputs,
                node: n,
                inputs: &output_metadata,
            };
            let output_context = FormatContext {
                reader: &output_reader,
                registry,
                request_id,
                limits: &effective,
                diagnostic_limits: limits,
                cancel,
                phase: DiagnosticPhase::Output,
                stage: "forward_output_format_validity",
            };
            for output in &output_metadata {
                let validator = output.profile().with_view(|profile| {
                    format_validator(&validators[i], n, output.media_type(), profile, registry)
                })?;
                validator.with_view(|binding| {
                    format_check(n, evaluation, binding, output, &output_context)
                })?;
            }
            if let (Some(memo), Some(planned)) = (memo.as_ref(), planned.as_mut()) {
                match &planned.hit {
                    Some(outputs) => memo::Memo::readback(outputs, &accepted.outputs)?,
                    None if silent => memo.record(planned, &accepted.outputs, cancel),
                    None => (),
                }
            }
            drop(memo);
            for a in accepted.outputs {
                total_outputs = total_outputs
                    .checked_add(a.metadata.len())
                    .ok_or_else(|| Error::limit("aggregate output bytes"))?;
                generated.push(a);
            }
            let policy = bound_policy_resource(n)?;
            let policy_bytes = captured_reader.read_bytes(
                policy.id.0,
                limits.control_bytes.min(limits.memory_bytes / 8),
                cancel,
            )?;
            observation_storage = observation_storage
                .checked_add(
                    (policy_bytes.len() as u64)
                        .saturating_mul(4)
                        .saturating_add(4096)
                        .saturating_add(
                            ((n.inputs.len() + n.resources.resources.len()) as u64)
                                .saturating_mul(2048),
                        ),
                )
                .ok_or_else(|| Error::limit("observation storage"))?;
            if observation_storage > limits.report_bytes.min(limits.memory_bytes / 8) {
                return Err(Error::limit("observation storage"));
            }
            let policy_value = serde_json::value::RawValue::from_string(
                String::from_utf8(policy_bytes.into_owned())
                    .map_err(|e| Error::invalid("evaluation_policy", e.to_string()))?,
            )
            .map_err(|e| Error::invalid("evaluation_policy", e.to_string()))?;
            observations.push(NodeObservation {
                node_id: n.id.0.into(),
                inputs: n.inputs.iter().map(|p| p.artifact_id.0.into()).collect(),
                output_declarations: n
                    .resources
                    .resources
                    .iter()
                    .filter(|r| r.artifact.role.0 == OUTPUT_DECLARATION_ROLE)
                    .map(|r| r.artifact.id.0.into())
                    .collect(),
                implementation: registration.observed.clone(),
                evaluation_policy: ArtifactStorage::from_view(policy)?,
                policy: policy_value,
                format_validators: n
                    .resources
                    .resources
                    .iter()
                    .filter(|r| r.artifact.role.0 == "format-validator")
                    .map(|r| ArtifactStorage::from_view(r.artifact))
                    .collect::<Result<_>>()?,
                limits: effective,
                format_validity: "actual_inputs_and_outputs_checked_by_registered_parser",
                provenance: "not_reported_by_generic_host",
                sources: Vec::new(),
                selected_occurrences: Vec::new(),
                excluded_occurrences: Vec::new(),
                memo: planned.map(|planned| planned.outcome),
            });
            Ok(())
        })?;
    }
    check_cancel(cancel)?;
    drop(captured_reader);
    let evaluation = Evaluation {
        generation: AcceptedGeneration {
            request_id: request_id.into(),
            outputs: generated,
            report_maximum: limits.report_bytes.min(limits.memory_bytes / 8),
            custody: registry.payload_store.borrow().custody().clone(),
        },
        nodes: observations,
        destinations: paths,
        closure,
        plan: plan_json,
        provider_diagnostics: diagnostics::snapshot(&diagnostic_pool, diagnostic_start),
    };
    // A successful return promises the complete current report, not two
    // independent uses of report_bytes for its base body and diagnostics.
    evaluation.admit_report()?;
    Ok(evaluation)
}

#[derive(Debug, Serialize)]
#[cfg(feature = "json")]
pub struct InventoryVerification {
    pub request_id: String,
    pub artifacts: Vec<ArtifactStorage>,
    pub total_bytes: u64,
}
/// Verify the baseline OutputInventory against bytes read independently through
/// the supplied reader. This checks complete declared entries, not an inverse
/// relation, domain acceptance, or disclosure/assurance qualification.
#[cfg(feature = "json")]
pub fn verify_inventory_json(
    bytes: &[u8],
    reader: &dyn ArtifactReader,
    limits: &Limits,
) -> Result<InventoryVerification> {
    if bytes.len() as u64 > limits.report_bytes {
        return Err(Error::limit("inventory bytes"));
    }
    let document = Document::parse(bytes, limits)?;
    let root = document.root();
    root.closed(&[
        "format",
        "request_id",
        "entries",
        "inverse_mode",
        "disclosure_state",
        "disclosures",
        "source_carrying_codec",
    ])?;
    root.field("format")?.constant("regen.outputs/1")?;
    let request_id = root.field("request_id")?.string()?;
    if !regen_core::valid_id(request_id) {
        return Err(Error::invalid("request_id", "invalid inventory request ID"));
    }
    if ![
        "primary_output_only",
        "primary_plus_declared_inverse_support",
    ]
    .contains(&root.field("inverse_mode")?.string()?)
    {
        return Err(Error::invalid("inverse_mode", "unknown inverse mode"));
    }
    if root.field("disclosure_state")?.string()? != "unknown"
        || !root.field("disclosures")?.array()?.is_empty()
    {
        return Err(Error::new(
            Disposition::Unsupported,
            "disclosure",
            "baseline verifier accepts explicit unknown disclosure only, not an assurance claim",
        ));
    }
    root.field("source_carrying_codec")?.boolean()?;
    let entries = root.field("entries")?.array()?;
    if entries.len() as u64 > limits.outputs {
        return Err(Error::limit("inventory entry count"));
    }
    let mut ids = BTreeSet::new();
    let mut artifacts = Vec::with_capacity(entries.len());
    let mut total_bytes = 0u64;
    let buffer_len = usize::try_from((limits.memory_bytes / 8).min(65_536))
        .map_err(|_| Error::limit("verification buffer"))?;
    if buffer_len == 0 {
        return Err(Error::limit("verification buffer"));
    }
    let mut buffer = vec![0u8; buffer_len];
    for entry in entries {
        entry.closed(&["artifact", "kind"])?;
        if ![
            "primary_required",
            "primary_optional",
            "inverse_support",
            "report",
        ]
        .contains(&entry.field("kind")?.string()?)
        {
            return Err(Error::invalid(
                "output_kind",
                "unknown inventory entry kind",
            ));
        }
        let metadata = wire::artifact(entry.field("artifact")?)?;
        if !ids.insert(metadata.id().to_owned()) {
            return Err(Error::invalid(
                "duplicate_output",
                "duplicate inventory artifact ID",
            ));
        }
        total_bytes = total_bytes
            .checked_add(metadata.len())
            .ok_or_else(|| Error::limit("inventory output sum"))?;
        if total_bytes > limits.output_bytes || metadata.len() > limits.stream_bytes {
            return Err(Error::limit("inventory output bytes"));
        }
        metadata.with_view(|artifact| -> Result<()> {
            let mut hash = regen_core::StreamHasher::new();
            let mut offset = 0u64;
            while offset < artifact.bytes {
                let size = usize::try_from((artifact.bytes - offset).min(buffer.len() as u64))
                    .map_err(|_| Error::limit("verification chunk"))?;
                let count = reader
                    .read_at(artifact, offset, &mut buffer[..size])
                    .map_err(|e| Error::missing(format!("inventory artifact read: {e:?}")))?;
                if count == 0 || count > size {
                    return Err(Error::invalid(
                        "inventory_read",
                        "short/invalid independent output read",
                    ));
                }
                hash.update(&buffer[..count]);
                offset += count as u64;
            }
            let end = reader
                .read_at(artifact, offset, &mut buffer[..1])
                .map_err(|e| Error::missing(format!("inventory EOF read: {e:?}")))?;
            if end != 0 || hash.finish() != artifact.sha256.0 {
                return Err(Error::invalid(
                    "inventory_digest",
                    "host output length/digest differs from accepted inventory",
                ));
            }
            Ok(())
        })?;
        artifacts.push(metadata);
    }
    Ok(InventoryVerification {
        request_id: request_id.into(),
        artifacts,
        total_bytes,
    })
}

#[cfg(test)]
mod numeric_metadata_tests {
    #[derive(serde::Deserialize)]
    struct Count {
        #[serde(deserialize_with = "super::declaration_maximum")]
        value: u64,
    }
    #[test]
    fn native_counter_admits_exact_integers_without_raw_value_coercion() {
        let raw = br#"{"value":513}"#;
        assert_eq!(serde_json::from_slice::<Count>(raw).unwrap().value, 513);
        let admitted =
            super::control::parse(raw, &regen_core::contracts::Limits::bounded()).unwrap();
        assert_eq!(
            serde_json::from_value::<Count>(admitted).unwrap().value,
            513
        );
        for raw in [
            br#"{"value":-0}"#.as_slice(),
            br#"{"value":-1}"#,
            br#"{"value":1.0}"#,
            br#"{"value":1e0}"#,
            br#"{"value":"513"}"#,
            br#"{"value":1073741825}"#,
            br#"{"value":{"$serde_json::private::Number":"513"}}"#,
        ] {
            assert!(serde_json::from_slice::<Count>(raw).is_err());
        }
    }
}
