// SPDX-License-Identifier: Apache-2.0
//! Owning storage and native composition for the frozen common Engine* wire.
//!
//! No scheduler, enrollment, credential storage or action replay. Serialized
//! actor/session labels and leases are observations, not authenticated handles.
//! The installed engine owns atomic admission, current authority, native clock
//! continuity, original identities, fencing and same-request reconciliation.
use regen_core::{ArtifactStorage, BindingStorage, Cancellation, Error, Result, contracts::Limits};
use regen_formats::json::Document;
use regen_state::wire::BytesIdentity;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeSet;

/// These storage types implement the existing frozen common schema; no parallel
/// engine schema or native admission vocabulary is introduced here.
pub const SCHEMA: &[u8] = regen_core::COMMON_SCHEMA_BYTES;
const MAX_COUNT: u64 = 9_007_199_254_740_991;
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub metadata_bytes: u64,
    pub payload_bytes: u64,
    pub artifacts: usize,
    pub maximum_events: usize,
}
impl Default for Bounds {
    fn default() -> Self {
        Self {
            metadata_bytes: 1_048_576,
            payload_bytes: 16_777_216,
            artifacts: 1024,
            maximum_events: 512,
        }
    }
}
impl Bounds {
    pub fn validate(&self) -> Result<()> {
        let maximum = Self::default();
        if self.metadata_bytes == 0
            || self.metadata_bytes > maximum.metadata_bytes
            || self.payload_bytes == 0
            || self.payload_bytes > maximum.payload_bytes
            || self.artifacts == 0
            || self.artifacts > maximum.artifacts
            || self.maximum_events == 0
            || self.maximum_events > maximum.maximum_events
        {
            return Err(Error::limit("engine native composition bounds"));
        }
        Ok(())
    }
}
fn invalid(message: &'static str) -> Error {
    Error::invalid("engine_binding", message)
}
fn id(value: &str) -> Result<()> {
    if regen_core::valid_id(value) {
        Ok(())
    } else {
        Err(invalid("invalid opaque engine identity"))
    }
}
fn digest(value: &str) -> Result<()> {
    if regen_core::valid_digest(value) {
        Ok(())
    } else {
        Err(invalid("invalid engine digest"))
    }
}
fn count(value: u64) -> Result<()> {
    if value <= MAX_COUNT {
        Ok(())
    } else {
        Err(invalid("engine count exceeds exact JSON integer range"))
    }
}
fn artifact(value: &ArtifactStorage, maximum: u64) -> Result<()> {
    value.validate()?;
    if value.len() > maximum {
        return Err(Error::limit("engine artifact"));
    }
    Ok(())
}
fn decode<T: DeserializeOwned>(
    bytes: &[u8],
    bounds: &Bounds,
    cancel: &dyn Cancellation,
) -> Result<T> {
    bounds.validate()?;
    if bytes.len() as u64 > bounds.metadata_bytes {
        return Err(Error::limit("engine metadata"));
    }
    let mut limits = Limits::bounded();
    limits.control_bytes = bounds.metadata_bytes;
    limits.depth = 32;
    Document::parse_with_cancel(bytes, &limits, cancel)?;
    serde_json::from_slice(bytes).map_err(|_| invalid("invalid closed engine document"))
}

/// Exact owning representation of common.schema.json#/\$defs/EngineBinding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub descriptor: BindingStorage,
    pub projection_schema: BindingStorage,
    pub intent_schema: BindingStorage,
    pub receipt_schema: BindingStorage,
    pub subscription_schema: BindingStorage,
    pub implementation: BindingStorage,
}
impl Binding {
    pub fn validate(&self) -> Result<()> {
        for binding in [
            &self.descriptor,
            &self.projection_schema,
            &self.intent_schema,
            &self.receipt_schema,
            &self.subscription_schema,
            &self.implementation,
        ] {
            binding.validate()?;
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoundDocument {
    pub artifact: ArtifactStorage,
    pub schema: BindingStorage,
}
impl BoundDocument {
    fn validate(&self, bounds: &Bounds) -> Result<()> {
        artifact(&self.artifact, bounds.payload_bytes)?;
        self.schema.validate()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanRef {
    pub native_plan: ArtifactStorage,
    pub compiled_mapping: ArtifactStorage,
    pub registry: ArtifactStorage,
    pub inputs: Vec<ArtifactStorage>,
}
impl PlanRef {
    fn validate(&self, bounds: &Bounds) -> Result<()> {
        if self.inputs.len() > bounds.artifacts {
            return Err(Error::limit("engine plan inputs"));
        }
        let mut ids = BTreeSet::new();
        for value in [&self.native_plan, &self.compiled_mapping, &self.registry]
            .into_iter()
            .chain(&self.inputs)
        {
            artifact(value, bounds.payload_bytes)?;
            if !ids.insert(value.id()) {
                return Err(invalid("duplicate pinned engine artifact identity"));
            }
        }
        Ok(())
    }
}
/// Frozen common Lease metadata. Native boot/process/monotonic continuity is
/// independently checked by EngineBinding, never inferred from this JSON.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lease {
    pub boot_id: String,
    pub process_generation: String,
    pub issued_boottime_ns: String,
    pub duration_ms: u64,
    pub expires_at: String,
    pub permission_binding: BytesIdentity,
}
impl Lease {
    fn validate(&self) -> Result<u64> {
        id(&self.boot_id)?;
        id(&self.process_generation)?;
        if self.issued_boottime_ns.is_empty()
            || self.issued_boottime_ns.len() > 20
            || (self.issued_boottime_ns.len() > 1 && self.issued_boottime_ns.starts_with('0'))
            || !self
                .issued_boottime_ns
                .bytes()
                .all(|byte| byte.is_ascii_digit())
            || self.issued_boottime_ns.parse::<u64>().is_err()
            || self.duration_ms == 0
            || self.duration_ms > 30_000
        {
            return Err(invalid("invalid native lease observation"));
        }
        digest(&self.permission_binding.sha256)?;
        if self.permission_binding.bytes > 2_147_483_648 {
            return Err(invalid("permission binding exceeds the frozen byte bound"));
        }
        crate::time::seconds(&self.expires_at)
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Projection {
    pub format: String,
    pub engine: Binding,
    pub stream_id: String,
    pub epoch: String,
    pub lineage: String,
    pub revision: u64,
    pub run_id: String,
    pub operation_id: String,
    pub provider_history: String,
    pub plan: PlanRef,
    pub payload: BoundDocument,
    pub observed_at: String,
    pub lease: Lease,
    pub queued: u64,
    pub running: u64,
    pub settling: u64,
    pub blocked: u64,
    pub terminal: u64,
    pub runtime_lane: BoundDocument,
    pub assessment_lane: BoundDocument,
    pub acceptance_lane: BoundDocument,
    pub authority_lane: BoundDocument,
}
impl Projection {
    pub fn decode(
        bytes: &[u8],
        bounds: &Bounds,
        now: u64,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let value: Self = decode(bytes, bounds, cancel)?;
        if value.format != "regen.engine-projection/1" {
            return Err(invalid("unsupported engine projection"));
        }
        value.engine.validate()?;
        for field in [
            &value.stream_id,
            &value.epoch,
            &value.lineage,
            &value.run_id,
            &value.operation_id,
            &value.provider_history,
        ] {
            id(field)?;
        }
        count(value.revision)?;
        let observed = crate::time::seconds(&value.observed_at)?;
        let expires = value.lease.validate()?;
        if observed > now
            || now >= expires
            || expires <= observed
            || expires - observed > value.lease.duration_ms.div_ceil(1000)
        {
            return Err(invalid("stale or invalid engine observation window"));
        }
        value.plan.validate(bounds)?;
        for document in [
            &value.payload,
            &value.runtime_lane,
            &value.assessment_lane,
            &value.acceptance_lane,
            &value.authority_lane,
        ] {
            document.validate(bounds)?;
        }
        for population in [
            value.queued,
            value.running,
            value.settling,
            value.blocked,
            value.terminal,
        ] {
            if population > 1_000_000 {
                return Err(Error::limit("engine projection population"));
            }
        }
        Ok(value)
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub format: String,
    pub engine: Binding,
    pub request_id: String,
    pub actor_correlation: String,
    pub session_correlation: String,
    pub target_id: String,
    pub action_id: String,
    pub payload: BoundDocument,
    pub expected_epoch: String,
    pub expected_revision: u64,
    pub expected_projection_sha256: String,
}
impl Intent {
    pub fn decode(
        bytes: &[u8],
        payload: &[u8],
        bounds: &Bounds,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let value: Self = decode(bytes, bounds, cancel)?;
        if value.format != "regen.engine-intent/1" {
            return Err(invalid("unsupported engine intent"));
        }
        value.engine.validate()?;
        for field in [
            &value.request_id,
            &value.actor_correlation,
            &value.session_correlation,
            &value.target_id,
            &value.action_id,
            &value.expected_epoch,
        ] {
            id(field)?;
        }
        count(value.expected_revision)?;
        digest(&value.expected_projection_sha256)?;
        value.payload.validate(bounds)?;
        value.payload.artifact.verify(payload)?;
        Ok(value)
    }
}
/// Native admission/control vocabulary remains in the separately schema-bound
/// requested/applied/reconciled documents. Requested is not observed applied.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub format: String,
    pub engine: Binding,
    pub request_id: String,
    pub request_sha256: String,
    pub receipt_id: String,
    pub requested: BoundDocument,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub applied: Option<BoundDocument>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub reconciled: Option<BoundDocument>,
}
impl Receipt {
    pub fn decode(bytes: &[u8], bounds: &Bounds, cancel: &dyn Cancellation) -> Result<Self> {
        let value: Self = decode(bytes, bounds, cancel)?;
        if value.format != "regen.engine-receipt/1" {
            return Err(invalid("unsupported engine receipt"));
        }
        value.engine.validate()?;
        id(&value.request_id)?;
        id(&value.receipt_id)?;
        digest(&value.request_sha256)?;
        for document in std::iter::once(&value.requested)
            .chain(&value.applied)
            .chain(&value.reconciled)
        {
            document.validate(bounds)?;
        }
        Ok(value)
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubscriptionRequest {
    pub format: String,
    pub engine: Binding,
    pub run_id: String,
    pub stream_id: String,
    pub epoch: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub after_revision: Option<u64>,
    pub maximum_events: u64,
    pub maximum_bytes: u64,
}
impl SubscriptionRequest {
    pub fn decode(bytes: &[u8], bounds: &Bounds, cancel: &dyn Cancellation) -> Result<Self> {
        let value: Self = decode(bytes, bounds, cancel)?;
        value.validate(bounds)?;
        Ok(value)
    }
    fn validate(&self, bounds: &Bounds) -> Result<()> {
        if self.format != "regen.engine-subscription/1" {
            return Err(invalid("unsupported engine subscription"));
        }
        self.engine.validate()?;
        id(&self.run_id)?;
        id(&self.stream_id)?;
        id(&self.epoch)?;
        if let Some(revision) = self.after_revision {
            count(revision)?;
        }
        if self.maximum_events == 0
            || self.maximum_events > bounds.maximum_events as u64
            || self.maximum_bytes == 0
            || self.maximum_bytes > bounds.metadata_bytes
        {
            return Err(Error::limit("engine subscription population"));
        }
        Ok(())
    }
}

pub struct Artifact {
    pub identity: ArtifactStorage,
    pub bytes: Vec<u8>,
}
impl std::fmt::Debug for Artifact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Artifact")
            .field("identity", &self.identity)
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
/// Original wire bytes plus explicitly supplied bodies. Plan/input references
/// remain metadata unless their bodies were separately authorized and supplied.
pub struct Snapshot {
    pub bytes: Vec<u8>,
    pub artifacts: Vec<Artifact>,
}
impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Snapshot")
            .field("bytes", &self.bytes.len())
            .field("artifacts", &self.artifacts.len())
            .finish_non_exhaustive()
    }
}
pub struct Response {
    pub bytes: Vec<u8>,
    pub artifacts: Vec<Artifact>,
}
impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Response")
            .field("bytes", &self.bytes.len())
            .field("artifacts", &self.artifacts.len())
            .finish_non_exhaustive()
    }
}
pub struct IntentRequest<'a> {
    pub intent: &'a Intent,
    pub exact_intent_bytes: &'a [u8],
    pub payload: &'a [u8],
}
impl std::fmt::Debug for IntentRequest<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IntentRequest")
            .field("intent_bytes", &self.exact_intent_bytes.len())
            .field("payload_bytes", &self.payload.len())
            .finish_non_exhaustive()
    }
}
/// The host-qualified native provider boundary. Implementations must verify
/// schema/capability declarations against the exact descriptor and independently
/// authenticate every read/action. No method may enroll from serialized data.
pub trait EngineBinding {
    type ReadAuthority;
    type ActionAuthority;
    fn binding(&self) -> &Binding;
    fn descriptor_bytes(&self) -> &[u8];
    fn snapshot(
        &self,
        target_id: &str,
        authority: &Self::ReadAuthority,
        bounds: &Bounds,
        cancel: &dyn Cancellation,
    ) -> Result<Snapshot>;
    /// Recheck current authority, native clock/lease continuity and exact
    /// expected projection atomically under existing engine custody, not here.
    fn submit(
        &self,
        request: IntentRequest<'_>,
        authority: &Self::ActionAuthority,
        bounds: &Bounds,
        cancel: &dyn Cancellation,
    ) -> Result<Response>;
    /// Lookup the original request/target and exact intent digest. No retry.
    fn reconcile(
        &self,
        request_id: &str,
        exact_intent_sha256: &str,
        target_id: &str,
        authority: &Self::ReadAuthority,
        bounds: &Bounds,
        cancel: &dyn Cancellation,
    ) -> Result<Response>;
    /// One bounded read-only subscription step; None is not action replay.
    fn next(
        &self,
        request: &SubscriptionRequest,
        authority: &Self::ReadAuthority,
        bounds: &Bounds,
        cancel: &dyn Cancellation,
    ) -> Result<Option<Snapshot>>;
}
fn delivered(artifacts: &[Artifact], bounds: &Bounds) -> Result<()> {
    if artifacts.len() > bounds.artifacts {
        return Err(Error::limit("engine delivered artifacts"));
    }
    let mut ids = BTreeSet::new();
    let mut total = 0u64;
    for artifact in artifacts {
        if !ids.insert(artifact.identity.id()) {
            return Err(invalid("duplicate delivered engine artifact"));
        }
        total = total
            .checked_add(artifact.bytes.len() as u64)
            .filter(|total| *total <= bounds.payload_bytes)
            .ok_or_else(|| Error::limit("engine delivered artifact bytes"))?;
        artifact.identity.verify(&artifact.bytes)?;
    }
    Ok(())
}
fn supplied(document: &BoundDocument, artifacts: &[Artifact]) -> Result<()> {
    if !document.artifact.with_view(|expected| {
        artifacts
            .iter()
            .any(|artifact| artifact.identity.matches(expected))
    }) {
        return Err(invalid("required engine document body is not supplied"));
    }
    Ok(())
}
/// Ephemeral subscriber continuity only, never authoritative provider history.
#[derive(Default)]
pub struct Subscription {
    cursor: Option<Cursor>,
}
impl std::fmt::Debug for Subscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subscription")
            .field("has_cursor", &self.cursor.is_some())
            .finish_non_exhaustive()
    }
}
#[derive(Debug)]
pub struct Cursor {
    pub engine: Binding,
    pub operation_id: String,
    pub provider_history: String,
    pub stream_id: String,
    pub epoch: String,
    pub lineage: String,
    pub run_id: String,
    pub revision: u64,
    pub projection_sha256: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observation {
    Initial,
    Advanced,
    Unchanged,
    ResyncRequired,
}
impl Subscription {
    pub fn cursor(&self) -> Option<&Cursor> {
        self.cursor.as_ref()
    }
    pub fn observe(
        &mut self,
        bytes: &[u8],
        bounds: &Bounds,
        now: u64,
        full_snapshot: bool,
        cancel: &dyn Cancellation,
    ) -> Result<Observation> {
        let projection = Projection::decode(bytes, bounds, now, cancel)?;
        self.observe_projection(&projection, bytes, full_snapshot)
    }
    fn observe_projection(
        &mut self,
        projection: &Projection,
        bytes: &[u8],
        full: bool,
    ) -> Result<Observation> {
        let initial = self.cursor.is_none();
        if let Some(previous) = &self.cursor {
            if previous.stream_id != projection.stream_id
                || previous.run_id != projection.run_id
                || previous.engine != projection.engine
                || previous.operation_id != projection.operation_id
                || previous.provider_history != projection.provider_history
            {
                return Err(invalid("engine subscription target changed"));
            }
            if previous.epoch != projection.epoch || previous.lineage != projection.lineage {
                if !full {
                    return Ok(Observation::ResyncRequired);
                }
            } else {
                if projection.revision < previous.revision {
                    return Err(invalid("engine observation regressed"));
                }
                if projection.revision == previous.revision {
                    if regen_core::sha256(bytes) != previous.projection_sha256 {
                        return Err(invalid("same engine revision changed bytes"));
                    }
                    return Ok(Observation::Unchanged);
                }
                if !full && previous.revision.checked_add(1) != Some(projection.revision) {
                    return Ok(Observation::ResyncRequired);
                }
            }
        } else if !full {
            return Ok(Observation::ResyncRequired);
        }
        if let Some(cursor) = &mut self.cursor {
            cursor.epoch.clone_from(&projection.epoch);
            cursor.lineage.clone_from(&projection.lineage);
            cursor.revision = projection.revision;
            cursor.projection_sha256 = regen_core::sha256(bytes);
        } else {
            self.cursor = Some(Cursor {
                engine: projection.engine.clone(),
                operation_id: projection.operation_id.clone(),
                provider_history: projection.provider_history.clone(),
                stream_id: projection.stream_id.clone(),
                epoch: projection.epoch.clone(),
                lineage: projection.lineage.clone(),
                run_id: projection.run_id.clone(),
                revision: projection.revision,
                projection_sha256: regen_core::sha256(bytes),
            });
        }
        Ok(if initial {
            Observation::Initial
        } else {
            Observation::Advanced
        })
    }
}
/// Bounded source-bound composition. Native handles never come from wire data.
pub struct Bridge<E: EngineBinding> {
    engine: E,
    binding: Binding,
    bounds: Bounds,
}
impl<E: EngineBinding> std::fmt::Debug for Bridge<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bridge")
            .field("bounds", &self.bounds)
            .finish_non_exhaustive()
    }
}
impl<E: EngineBinding> Bridge<E> {
    pub fn new(engine: E, bounds: Bounds, cancel: &dyn Cancellation) -> Result<Self> {
        bounds.validate()?;
        engine.binding().validate()?;
        let binding = engine.binding().clone();
        let bridge = Self {
            engine,
            binding,
            bounds,
        };
        bridge.recheck(cancel)?;
        Ok(bridge)
    }
    pub fn binding(&self) -> &Binding {
        &self.binding
    }
    fn recheck(&self, cancel: &dyn Cancellation) -> Result<()> {
        if cancel.is_cancelled() {
            return Err(Error::new(
                regen_core::contracts::Disposition::Cancelled,
                "cancelled",
                "engine operation cancelled before native dispatch",
            ));
        }
        if self.engine.binding() != &self.binding
            || self.engine.descriptor_bytes().len() as u64 > self.bounds.metadata_bytes
            || regen_core::sha256(self.engine.descriptor_bytes())
                != self.binding.descriptor.digest()
        {
            return Err(invalid("installed engine declaration changed"));
        }
        Ok(())
    }
    fn projection(
        &self,
        snapshot: &Snapshot,
        now: u64,
        cancel: &dyn Cancellation,
    ) -> Result<Projection> {
        let projection = Projection::decode(&snapshot.bytes, &self.bounds, now, cancel)?;
        if projection.engine != self.binding {
            return Err(invalid("engine projection binding changed"));
        }
        delivered(&snapshot.artifacts, &self.bounds)?;
        for document in [
            &projection.payload,
            &projection.runtime_lane,
            &projection.assessment_lane,
            &projection.acceptance_lane,
            &projection.authority_lane,
        ] {
            supplied(document, &snapshot.artifacts)?;
        }
        Ok(projection)
    }
    fn response(
        &self,
        response: Response,
        request_id: &str,
        request_sha256: &str,
        cancel: &dyn Cancellation,
    ) -> Result<Response> {
        let receipt = Receipt::decode(&response.bytes, &self.bounds, cancel)?;
        if receipt.engine != self.binding
            || receipt.request_id != request_id
            || receipt.request_sha256 != request_sha256
            || receipt.requested.artifact.digest() != request_sha256
            || receipt.requested.schema != self.binding.intent_schema
        {
            return Err(invalid("engine receipt changed original request binding"));
        }
        delivered(&response.artifacts, &self.bounds)?;
        for document in std::iter::once(&receipt.requested)
            .chain(&receipt.applied)
            .chain(&receipt.reconciled)
        {
            supplied(document, &response.artifacts)?;
        }
        Ok(response)
    }
    pub fn snapshot(
        &self,
        target_id: &str,
        authority: &E::ReadAuthority,
        now: u64,
        cancel: &dyn Cancellation,
    ) -> Result<Snapshot> {
        self.recheck(cancel)?;
        id(target_id)?;
        let snapshot = self
            .engine
            .snapshot(target_id, authority, &self.bounds, cancel)?;
        self.projection(&snapshot, now, cancel)?;
        Ok(snapshot)
    }
    pub fn submit(
        &self,
        bytes: &[u8],
        payload: &[u8],
        authority: &E::ActionAuthority,
        cancel: &dyn Cancellation,
    ) -> Result<Response> {
        self.recheck(cancel)?;
        let intent = Intent::decode(bytes, payload, &self.bounds, cancel)?;
        if intent.engine != self.binding {
            return Err(invalid("intent selects a different installed engine"));
        }
        let digest = regen_core::sha256(bytes);
        let response = self.engine.submit(
            IntentRequest {
                intent: &intent,
                exact_intent_bytes: bytes,
                payload,
            },
            authority,
            &self.bounds,
            cancel,
        )?;
        // After dispatch an error/cancellation is not evidence that no effect
        // occurred. Keep original request ID/digest and use reconcile, not submit.
        self.response(response, &intent.request_id, &digest, cancel)
    }
    pub fn reconcile(
        &self,
        request_id: &str,
        exact_intent_sha256: &str,
        target_id: &str,
        authority: &E::ReadAuthority,
        cancel: &dyn Cancellation,
    ) -> Result<Response> {
        self.recheck(cancel)?;
        id(request_id)?;
        id(target_id)?;
        digest(exact_intent_sha256)?;
        self.response(
            self.engine.reconcile(
                request_id,
                exact_intent_sha256,
                target_id,
                authority,
                &self.bounds,
                cancel,
            )?,
            request_id,
            exact_intent_sha256,
            cancel,
        )
    }
    pub fn next(
        &self,
        subscription: &mut Subscription,
        authority: &E::ReadAuthority,
        now: u64,
        cancel: &dyn Cancellation,
    ) -> Result<Observation> {
        self.recheck(cancel)?;
        let cursor = subscription
            .cursor()
            .ok_or_else(|| invalid("subscription requires an explicit initial snapshot"))?;
        let request = SubscriptionRequest {
            format: "regen.engine-subscription/1".into(),
            engine: self.binding.clone(),
            run_id: cursor.run_id.clone(),
            stream_id: cursor.stream_id.clone(),
            epoch: cursor.epoch.clone(),
            after_revision: Some(cursor.revision),
            maximum_events: 1,
            maximum_bytes: self.bounds.metadata_bytes,
        };
        let Some(snapshot) = self
            .engine
            .next(&request, authority, &self.bounds, cancel)?
        else {
            return Ok(Observation::Unchanged);
        };
        let projection = self.projection(&snapshot, now, cancel)?;
        subscription.observe_projection(&projection, &snapshot.bytes, false)
    }
}
