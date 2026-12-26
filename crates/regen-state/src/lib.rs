// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
#![cfg_attr(
    test,
    expect(
        dead_code_pub_in_binary,
        reason = "J-TEST: the unit test binary has no downstream callers of the library's public API"
    )
)]
//! Run the same Rust state model in a native application and a browser.
//!
//! For the `regen` command, install [`regen-cli`](https://crates.io/crates/regen-cli)
//! with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).
pub mod bundle;
pub mod contracts;
#[cfg(feature = "diagram-palette")]
pub mod diagram_palette;
pub mod example;
#[cfg(feature = "four-part")]
pub mod four_part;
#[cfg(feature = "four-part")]
pub mod four_part_projection;
pub mod logo;
mod model_io;
mod rejection;
pub mod revisions;
pub mod store;
mod store_contracts;
#[cfg(all(target_arch = "wasm32", feature = "builtin-model-wasm"))]
mod wasm;
pub mod wire;

/// Exact optional browser ABI transport sources for explicit native asset inventories.
/// No serving, runtime discovery, JavaScript engine, or network dependency is added.
#[cfg(all(feature = "browser-host", not(target_arch = "wasm32")))]
pub mod browser_host {
    pub const MODEL_HOST: &[u8] = include_bytes!("../browser/model-host.mjs");
    #[cfg(not(test))]
    pub const COMPONENT: &[u8] = include_bytes!("../browser/component.mjs");
    pub const BUNDLE: &[u8] = include_bytes!("../browser/bundle.mjs");
}

use contracts::*;
use regen_core::{ArtifactReader, Cancellation, Error, OutputSink, Result, StreamHandle};
use std::collections::{BTreeMap, BTreeSet};
pub const MAX_BUNDLE: usize = 8_388_608;
pub const MAX_CONTROL: usize = 1_048_576;
pub mod capacity;

/// Independently obtained by the embedding host, never read by the pure provider.
pub struct Observations<'a> {
    pub model: &'a [u8],
    pub state_schema: &'a [u8],
    pub command_schema: &'a [u8],
    pub projection_schema: &'a [u8],
    pub snapshot_schema: &'a [u8],
    pub source: &'a [u8],
    pub toolchain: &'a [u8],
    pub native_provider: &'a [u8],
    pub wasm_module: Option<&'a [u8]>,
    pub numeric_policy: &'a [u8],
    pub dependency_inventory: &'a [u8],
}
impl std::fmt::Debug for Observations<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Observations")
            .field("model_bytes", &self.model.len())
            .field("state_schema_bytes", &self.state_schema.len())
            .finish_non_exhaustive()
    }
}
impl Observations<'_> {
    pub fn verify(&self, identity: &wire::Identity) -> Result<()> {
        identity.validate()?;
        for (binding, bytes) in [
            (&identity.model, self.model),
            (&identity.state_schema, self.state_schema),
            (&identity.command_schema, self.command_schema),
            (&identity.projection_schema, self.projection_schema),
            (&identity.snapshot_schema, self.snapshot_schema),
            (
                identity.toolchain.as_ref().ok_or_else(wire::mismatch)?,
                self.toolchain,
            ),
            (
                identity
                    .native_provider
                    .as_ref()
                    .ok_or_else(wire::mismatch)?,
                self.native_provider,
            ),
            (&identity.numeric_policy, self.numeric_policy),
        ] {
            if binding.digest() != regen_core::sha256(bytes) {
                return Err(wire::mismatch());
            }
        }
        identity
            .source
            .as_ref()
            .ok_or_else(wire::mismatch)?
            .verify(self.source)?;
        identity
            .dependency_inventory
            .as_ref()
            .ok_or_else(wire::mismatch)?
            .verify(self.dependency_inventory)?;
        match (&identity.wasm_module, self.wasm_module) {
            (Some(binding), Some(bytes)) => binding.verify(bytes)?,
            (None, None) => (),
            _ => return Err(wire::mismatch()),
        }
        Ok(())
    }
}
#[derive(Default)]
pub struct Registry<'a> {
    models: BTreeMap<String, (&'a dyn PureModel, wire::Identity)>,
    capacity: capacity::CapacityProfile,
}
impl std::fmt::Debug for Registry<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry")
            .field("models", &self.models.len())
            .field("capacity", &self.capacity)
            .finish_non_exhaustive()
    }
}
impl<'a> Registry<'a> {
    /// The native embedding selects capacity before admitting candidate bytes.
    pub fn with_profile(capacity: capacity::CapacityProfile) -> Self {
        Self {
            models: BTreeMap::new(),
            capacity,
        }
    }
    pub fn capacity(&self) -> capacity::CapacityProfile {
        self.capacity
    }
    pub fn register(
        &mut self,
        model: &'a dyn PureModel,
        observed: &Observations<'_>,
    ) -> Result<()> {
        let identity = wire::Identity::from_view(model.identity())?;
        observed.verify(&identity)?;
        if self.models.contains_key(identity.model.id()) {
            return Err(Error::invalid(
                "duplicate_model",
                "model already registered",
            ));
        }
        self.models
            .insert(identity.model.id().to_owned(), (model, identity));
        Ok(())
    }
    pub fn evaluate(
        &self,
        call: &ModelCall<'_>,
        reader: &dyn ArtifactReader,
        cancel: &dyn Cancellation,
    ) -> Result<Evaluation> {
        let requested = wire::Identity::from_view(call.model)?;
        let (model, known) = self
            .models
            .get(requested.model.id())
            .ok_or_else(wire::mismatch)?;
        if known != &requested {
            return Err(wire::mismatch());
        }
        admit_with_profile(call, reader, cancel, self.capacity)?;
        let mut sink = CollectSink::new(call, reader, self.capacity)?;
        let disposition = model.evaluate(call, reader, cancel, &mut sink);
        if sink.limit_failed {
            return Err(Error::limit("selected model output bound"));
        }
        if sink.failed || sink.open.is_some() {
            return Err(Error::invalid(
                "model_output",
                "incomplete or rejected model output",
            ));
        }
        if disposition == Disposition::Completed
            && sink.declarations.iter().any(|d| {
                d.kind == DeclarationKind::PrimaryRequired
                    && !sink.outputs.iter().any(|o| o.artifact.id() == d.id)
            })
        {
            return Err(Error::invalid(
                "model_output",
                "required model output missing",
            ));
        }
        if cancel.is_cancelled() {
            return Err(Error::new(
                Disposition::Cancelled,
                "cancelled",
                "model evaluation cancelled",
            ));
        }
        // A rejected command may retain only a reconciled ModelResult, never domain outputs.
        if disposition == Disposition::InvalidInput {
            rejection::reconcile(call, &sink.declarations, &sink.outputs)?;
        } else if disposition != Disposition::Completed {
            sink.outputs.clear();
        }
        Ok(Evaluation {
            disposition,
            outputs: sink.outputs,
        })
    }
}
pub struct Emitted {
    pub artifact: regen_core::ArtifactStorage,
    pub bytes: Vec<u8>,
}
impl std::fmt::Debug for Emitted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emitted")
            .field("artifact", &self.artifact)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
#[derive(Debug)]
pub struct Evaluation {
    pub disposition: Disposition,
    pub outputs: Vec<Emitted>,
}

pub fn read_exact(
    artifact: &ArtifactRef<'_>,
    reader: &dyn ArtifactReader,
    maximum: u64,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    regen_core::validate_artifact(artifact)?;
    if artifact.bytes > maximum {
        return Err(Error::limit("artifact exceeds selected bound"));
    }
    let mut bytes =
        vec![0; usize::try_from(artifact.bytes).map_err(|_| Error::limit("artifact length"))?];
    let mut offset = 0;
    while offset < bytes.len() {
        if cancel.is_cancelled() {
            return Err(Error::new(
                Disposition::Cancelled,
                "cancelled",
                "read cancelled",
            ));
        }
        let n = reader
            .read_at(artifact, offset as u64, &mut bytes[offset..])
            .map_err(|e| Error::invalid("artifact_read", format!("{e:?}")))?;
        if n == 0 || n > bytes.len() - offset {
            return Err(Error::invalid("short_read", "artifact read incomplete"));
        }
        offset += n;
    }
    if regen_core::sha256(&bytes) != artifact.sha256.0 {
        return Err(Error::invalid("changed_bytes", "artifact digest mismatch"));
    }
    Ok(bytes)
}

/// Verify immutable input bytes without retaining a second whole-resource allocation.
fn verify_exact(
    artifact: &ArtifactRef<'_>,
    reader: &dyn ArtifactReader,
    maximum: u64,
    memory: u64,
    cancel: &dyn Cancellation,
) -> Result<()> {
    regen_core::validate_artifact(artifact)?;
    if artifact.bytes > maximum {
        return Err(Error::limit("artifact exceeds selected bound"));
    }
    let mut buffer = [0u8; 8192];
    let chunk = usize::try_from(memory.min(buffer.len() as u64))
        .map_err(|_| Error::limit("verification buffer"))?;
    if chunk == 0 {
        return Err(Error::limit("verification memory"));
    }
    let mut hash = regen_core::StreamHasher::new();
    let mut offset = 0u64;
    while offset < artifact.bytes {
        if cancel.is_cancelled() {
            return Err(Error::new(
                Disposition::Cancelled,
                "cancelled",
                "read cancelled",
            ));
        }
        let size = (artifact.bytes - offset).min(chunk as u64) as usize;
        let n = reader
            .read_at(artifact, offset, &mut buffer[..size])
            .map_err(|e| Error::invalid("artifact_read", format!("{e:?}")))?;
        if n == 0 || n > size {
            return Err(Error::invalid("short_read", "artifact read incomplete"));
        }
        hash.update(&buffer[..n]);
        offset += n as u64;
    }
    if hash.finish() != artifact.sha256.0 {
        return Err(Error::invalid("changed_bytes", "artifact digest mismatch"));
    }
    Ok(())
}

fn binding_matches(binding: &Binding<'_>, expected: &Binding<'_>) -> bool {
    regen_core::valid_id(binding.id.0)
        && regen_core::valid_version(binding.version.0)
        && regen_core::valid_digest(binding.sha256.0)
        && binding.id.0 == expected.id.0
        && binding.version.0 == expected.version.0
        && binding.sha256.0 == expected.sha256.0
}
/// Metadata-only canonicalization; never used for domain source bytes.
pub fn metadata_json<T: serde::Serialize>(value: &T) -> Result<Vec<u8>> {
    fn emit(value: &serde_json::Value, out: &mut Vec<u8>) -> Result<()> {
        match value {
            serde_json::Value::Object(map) => {
                out.push(b'{');
                let sorted: BTreeMap<_, _> = map.iter().collect();
                for (i, (key, value)) in sorted.into_iter().enumerate() {
                    if i != 0 {
                        out.push(b',');
                    }
                    serde_json::to_writer(&mut *out, key).map_err(wire::json_error)?;
                    out.push(b':');
                    emit(value, out)?;
                }
                out.push(b'}');
            }
            serde_json::Value::Array(array) => {
                out.push(b'[');
                for (i, value) in array.iter().enumerate() {
                    if i != 0 {
                        out.push(b',');
                    }
                    emit(value, out)?;
                }
                out.push(b']');
            }
            _ => serde_json::to_writer(out, value).map_err(wire::json_error)?,
        }
        Ok(())
    }
    let value = serde_json::to_value(value).map_err(wire::json_error)?;
    let mut out = Vec::new();
    emit(&value, &mut out)?;
    out.push(b'\n');
    Ok(out)
}
pub fn resource_closure(resources: &ResourceSet<'_>) -> Result<String> {
    #[derive(serde::Serialize)]
    struct Body<'a> {
        format: ResourceSetFormat,
        resolution: ResourceSetResolution,
        resources: &'a [&'a Resource<'a>],
    }
    let body = Body {
        format: ResourceSetFormat,
        resolution: ResourceSetResolution,
        resources: resources.resources,
    };
    let mut hasher = regen_core::StreamHasher::default();
    hasher.update(b"regen.resources/1\n");
    hasher.update(&metadata_json(&body)?);
    Ok(hasher.finish())
}
pub fn admit_with_profile(
    call: &ModelCall<'_>,
    reader: &dyn ArtifactReader,
    cancel: &dyn Cancellation,
    capacity: capacity::CapacityProfile,
) -> Result<()> {
    capacity.validate_limits(call.limits)?;
    if call.resources.resources.len() as u64 > call.limits.resources {
        return Err(Error::limit("resource count"));
    }
    if resource_closure(call.resources)? != call.resources.closure_sha256.0 {
        return Err(Error::invalid(
            "resource_closure",
            "resource identity mismatch",
        ));
    }
    let mut logical = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut total = 0u64;
    for r in call.resources.resources {
        if !regen_core::portable_path(r.logical_id.0)
            || !logical.insert(r.logical_id.0)
            || !ids.insert(r.artifact.id.0)
            || r.base.is_some_and(|p| !regen_core::portable_path(p.0))
        {
            return Err(Error::invalid(
                "resource",
                "duplicate or invalid resource identity",
            ));
        }
        total = total
            .checked_add(r.artifact.bytes)
            .ok_or_else(|| Error::limit("input sum overflow"))?;
        if total > call.limits.input_resource_bytes || total > capacity.bundle_bytes() as u64 {
            return Err(Error::limit("aggregate input bytes"));
        }
        let maximum = if r.artifact.role.0 == "output-declaration" {
            call.limits.control_bytes.min(MAX_CONTROL as u64)
        } else {
            capacity.resource_bytes() as u64
        };
        verify_exact(
            r.artifact,
            reader,
            maximum.min(call.limits.stream_bytes),
            call.limits.memory_bytes,
            cancel,
        )?;
    }
    for (document, expected, control) in [
        (Some(call.state), call.model.state_schema, false),
        (call.command, call.model.command_schema, true),
        (call.prior_snapshot, call.model.snapshot_schema, false),
    ] {
        let Some(d) = document else { continue };
        if !binding_matches(d.schema, expected) {
            return Err(wire::mismatch());
        }
        if !ids.insert(d.artifact.id.0) {
            return Err(Error::invalid(
                "artifact_alias",
                "domain artifact aliases another input/resource",
            ));
        }
        total = total
            .checked_add(d.artifact.bytes)
            .ok_or_else(|| Error::limit("input sum overflow"))?;
        if total > call.limits.input_resource_bytes || total > capacity.bundle_bytes() as u64 {
            return Err(Error::limit("aggregate input bytes"));
        }
        let maximum = if control {
            capacity.command_bytes() as u64
        } else {
            capacity.resource_bytes() as u64
        };
        verify_exact(
            d.artifact,
            reader,
            maximum
                .min(call.limits.stream_bytes)
                .min(call.limits.memory_bytes),
            call.limits.memory_bytes,
            cancel,
        )?;
        let supplied = call.resources.resources.iter().any(|r| {
            r.kind == ResourceKind::Schema
                && r.artifact.sha256.0 == expected.sha256.0
                && binding_matches(r.artifact.profile, expected)
        });
        if !supplied {
            return Err(Error::invalid(
                "schema_unavailable",
                "closed schema bytes must be an explicit resource",
            ));
        }
    }
    if ids.len() as u64 > call.limits.artifacts {
        return Err(Error::limit("aggregate input artifact count"));
    }
    Ok(())
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declaration {
    pub id: String,
    pub role: String,
    pub media_type: String,
    pub profile: regen_core::BindingStorage,
    pub kind: DeclarationKind,
    pub maximum_bytes: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeclarationKind {
    PrimaryRequired,
    PrimaryOptional,
    InverseSupport,
    Report,
}
impl Declaration {
    pub fn with_view<T>(&self, f: impl FnOnce(&OutputDeclaration<'_>) -> T) -> T {
        let id = Id(&self.id);
        let role = Id(&self.role);
        self.profile.with_view(|profile| {
            f(&OutputDeclaration {
                id: &id,
                role: &role,
                media_type: &self.media_type,
                profile,
                maximum_bytes: self.maximum_bytes,
                kind: match self.kind {
                    DeclarationKind::PrimaryRequired => OutputDeclarationKind::PrimaryRequired,
                    DeclarationKind::PrimaryOptional => OutputDeclarationKind::PrimaryOptional,
                    DeclarationKind::InverseSupport => OutputDeclarationKind::InverseSupport,
                    DeclarationKind::Report => OutputDeclarationKind::Report,
                },
            })
        })
    }
}
pub fn declarations(call: &ModelCall<'_>, reader: &dyn ArtifactReader) -> Result<Vec<Declaration>> {
    let mut result = Vec::new();
    let mut ids = BTreeSet::new();
    let mut roles = BTreeSet::new();
    let common_digest = env!("REGEN_COMMON_SCHEMA_SHA256");
    for r in call
        .resources
        .resources
        .iter()
        .filter(|r| r.artifact.role.0 == "output-declaration")
    {
        if r.kind != ResourceKind::Data
            || r.artifact.media_type != "application/json"
            || r.artifact.profile.id.0 != "urn:regen:contract:common:1"
            || r.artifact.profile.version.0 != "1.0.0"
            || r.artifact.profile.sha256.0 != common_digest
        {
            return Err(Error::invalid(
                "output_declaration",
                "declaration requires exact common-schema Data resource",
            ));
        }
        let bytes = read_exact(
            r.artifact,
            reader,
            call.limits
                .control_bytes
                .min(MAX_CONTROL as u64)
                .min(call.limits.memory_bytes),
            &regen_core::NeverCancel,
        )?;
        let d: Declaration = wire::decode_limited(&bytes, call.limits)?;
        d.profile.validate()?;
        if !regen_core::valid_id(&d.id)
            || !regen_core::valid_id(&d.role)
            || d.maximum_bytes == 0
            || d.maximum_bytes > call.limits.output_bytes
            || d.maximum_bytes > call.limits.stream_bytes
            || !ids.insert(d.id.clone())
            || !roles.insert(d.role.clone())
        {
            return Err(Error::invalid(
                "output_declaration",
                "invalid or duplicate declaration",
            ));
        }
        if call
            .resources
            .resources
            .iter()
            .any(|r| r.artifact.id.0 == d.id)
            || std::iter::once(call.state)
                .chain(call.command)
                .chain(call.prior_snapshot)
                .any(|doc| doc.artifact.id.0 == d.id)
        {
            return Err(Error::invalid("output_alias", "output aliases an input"));
        }
        result.push(d);
    }
    if result.len() as u64 > call.limits.outputs {
        return Err(Error::limit("output declaration count"));
    }
    Ok(result)
}
struct CollectSink {
    declarations: Vec<Declaration>,
    outputs: Vec<Emitted>,
    open: Option<(usize, Vec<u8>)>,
    failed: bool,
    limit_failed: bool,
    total: u64,
    maximum: u64,
    reports: u64,
    report_maximum: u64,
    memory: u64,
    retained_capacity: u64,
    diagnostics: u64,
    diagnostic_maximum: u64,
}
impl CollectSink {
    fn new(
        call: &ModelCall<'_>,
        reader: &dyn ArtifactReader,
        capacity: capacity::CapacityProfile,
    ) -> Result<Self> {
        Ok(Self {
            declarations: declarations(call, reader)?,
            outputs: Vec::new(),
            open: None,
            failed: false,
            limit_failed: false,
            total: 0,
            maximum: call.limits.output_bytes.min(capacity.bundle_bytes() as u64),
            reports: 0,
            report_maximum: call.limits.report_bytes,
            memory: call.limits.memory_bytes,
            retained_capacity: 0,
            diagnostics: 0,
            diagnostic_maximum: call.limits.diagnostics,
        })
    }
    fn reject<T>(
        &mut self,
        error: regen_core::SinkError,
    ) -> std::result::Result<T, regen_core::SinkError> {
        self.failed = true;
        self.limit_failed |= matches!(error, regen_core::SinkError::LimitExceeded);
        Err(error)
    }
}
impl OutputSink for CollectSink {
    fn begin(
        &mut self,
        d: &OutputDeclaration<'_>,
    ) -> std::result::Result<StreamHandle, regen_core::SinkError> {
        use regen_core::SinkError as E;
        if self.open.is_some() {
            return self.reject(E::InvalidState);
        }
        let Some(i) = self
            .declarations
            .iter()
            .position(|known| known.id == d.id.0)
        else {
            return self.reject(E::UndeclaredOutput);
        };
        let same = self.declarations[i].with_view(|known| {
            known.role.0 == d.role.0
                && known.media_type == d.media_type
                && known.profile.id.0 == d.profile.id.0
                && known.profile.version.0 == d.profile.version.0
                && known.profile.sha256.0 == d.profile.sha256.0
                && known.kind == d.kind
                && known.maximum_bytes == d.maximum_bytes
        });
        if !same || self.outputs.iter().any(|o| o.artifact.id() == d.id.0) {
            return self.reject(E::DuplicateId);
        }
        self.open = Some((i, Vec::new()));
        Ok(StreamHandle(i as u32))
    }
    fn write(
        &mut self,
        stream: StreamHandle,
        bytes: &[u8],
    ) -> std::result::Result<(), regen_core::SinkError> {
        let Some((i, buffer)) = self.open.as_mut() else {
            return self.reject(regen_core::SinkError::InvalidState);
        };
        if *i != stream.0 as usize {
            return self.reject(regen_core::SinkError::InvalidState);
        }
        let maximum = self.declarations[*i]
            .maximum_bytes
            .min(self.maximum.saturating_sub(self.total));
        let maximum = if self.declarations[*i].kind == DeclarationKind::Report {
            maximum.min(self.report_maximum.saturating_sub(self.reports))
        } else {
            maximum
        };
        if append_bounded(
            buffer,
            bytes,
            maximum,
            self.memory.saturating_sub(self.retained_capacity),
        )
        .is_err()
        {
            return self.reject(regen_core::SinkError::LimitExceeded);
        }
        Ok(())
    }
    fn end(&mut self, stream: StreamHandle) -> std::result::Result<(), regen_core::SinkError> {
        let Some((i, bytes)) = self.open.take() else {
            return self.reject(regen_core::SinkError::InvalidState);
        };
        if i != stream.0 as usize {
            return self.reject(regen_core::SinkError::InvalidState);
        }
        let d = &self.declarations[i];
        let artifact = match regen_core::ArtifactStorage::capture(
            &d.id,
            &d.role,
            &d.media_type,
            d.profile.clone(),
            &bytes,
        ) {
            Ok(artifact) => artifact,
            Err(_) => return self.reject(regen_core::SinkError::InvalidState),
        };
        self.total += bytes.len() as u64;
        self.retained_capacity += bytes.capacity() as u64;
        if d.kind == DeclarationKind::Report {
            self.reports += bytes.len() as u64;
        }
        self.outputs.push(Emitted { artifact, bytes });
        Ok(())
    }
    fn diagnostic(
        &mut self,
        diagnostic: &Diagnostic<'_>,
    ) -> std::result::Result<(), regen_core::SinkError> {
        // Like the shared staging sink, enforce the advisory channel's quota. Retained diagnostic
        // content is the model's exact declared ModelResult report, never an invented second report.
        if self.diagnostics >= self.diagnostic_maximum
            || diagnostic.message.0.chars().count() > 16_384
            || diagnostic.related_ids.len() > 1024
            || diagnostic.spans.len() > 1024
            || diagnostic.units.len() > 1024
        {
            return self.reject(regen_core::SinkError::LimitExceeded);
        }
        if !regen_core::valid_id(diagnostic.code.0)
            || diagnostic.message.0.contains('\0')
            || diagnostic
                .related_ids
                .iter()
                .any(|id| !regen_core::valid_id(id.0))
        {
            return self.reject(regen_core::SinkError::InvalidState);
        }
        self.diagnostics += 1;
        Ok(())
    }
}

/// Admit both the retained payload and the old/new allocation peak before growing.
fn append_bounded(buffer: &mut Vec<u8>, bytes: &[u8], maximum: u64, memory: u64) -> Result<()> {
    let length = buffer
        .len()
        .checked_add(bytes.len())
        .ok_or_else(|| Error::limit("output length overflow"))?;
    if length as u64 > maximum || length as u64 > memory {
        return Err(Error::limit("selected output/report/memory bound"));
    }
    if length > buffer.capacity() {
        let available = memory.saturating_sub(buffer.capacity() as u64).min(maximum);
        if length as u64 > available {
            return Err(Error::limit("output allocation peak"));
        }
        let capacity = length
            .max(buffer.capacity().saturating_mul(2))
            .min(usize::try_from(available).unwrap_or(usize::MAX));
        buffer
            .try_reserve_exact(capacity - buffer.len())
            .map_err(|_| Error::limit("output allocation"))?;
        if buffer.capacity() as u64 > available {
            return Err(Error::limit("output allocation capacity"));
        }
    }
    buffer.extend_from_slice(bytes);
    Ok(())
}

pub(crate) fn json_bounded<T: serde::Serialize>(
    value: &T,
    maximum: u64,
    memory: u64,
) -> Result<Vec<u8>> {
    struct Writer {
        bytes: Vec<u8>,
        maximum: u64,
        memory: u64,
        limited: bool,
    }
    impl std::io::Write for Writer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if append_bounded(&mut self.bytes, bytes, self.maximum, self.memory).is_err() {
                self.limited = true;
                return Err(std::io::Error::other("selected output bound"));
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = Writer {
        bytes: Vec::new(),
        maximum,
        memory,
        limited: false,
    };
    let result = serde_json::to_writer(&mut writer, value);
    if writer.limited {
        return Err(Error::limit("selected output/report/memory bound"));
    }
    result.map_err(wire::json_error)?;
    Ok(writer.bytes)
}
