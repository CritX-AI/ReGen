// SPDX-License-Identifier: Apache-2.0
//! Owning, closed storage for the frozen current-state wire. No I/O or authentication.
use crate::{contracts as c, wire};
use regen_core::{BindingStorage, Error, Result, required_nullable};
use serde::{Deserialize, Serialize};

macro_rules! singleton {
    ($name:ident, $wire:literal) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name {
            #[serde(rename = $wire)]
            Value,
        }
    };
}
singleton!(EnvelopeFormat, "regen.state/1");
singleton!(CommandFormat, "regen.command/1");
singleton!(ReceiptFormat, "regen.mutation-receipt/1");
singleton!(RejectedKind, "rejected");
singleton!(ConflictKind, "conflict");
singleton!(CommittedKind, "committed");
singleton!(UnresolvedKind, "unresolved");
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Memory,
    JsonFile,
    YamlFile,
    Sqlite,
    Delegated,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectionCode {
    InvalidCommand,
    ModelMismatch,
    Unauthorized,
    Expired,
    ReconciliationRequired,
    LimitExceeded,
    CorruptState,
    InvalidImport,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictReason {
    StaleHead,
    SameIdChangedBinding,
    SameRevisionDivergence,
    EpochMismatch,
    Rollback,
    Fork,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Readback {
    Matched,
    Failed,
    NotObserved,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Render {
    NotRequested,
    Pending,
    Installed,
    Failed,
    Uncertain,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Lock,
    Sync,
    Replace,
    DirectorySync,
    Readback,
    Cleanup,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Head {
    pub workspace: String,
    pub epoch: String,
    pub lineage: String,
    pub revision: u64,
    pub state_sha256: String,
    pub metadata_revision: u64,
    pub head_sha256: String,
    #[serde(deserialize_with = "required_nullable")]
    pub predecessor: Option<String>,
    #[serde(deserialize_with = "required_nullable")]
    pub checkpoint: Option<wire::BytesIdentity>,
    pub model: wire::Identity,
    pub receipt_inventory_sha256: String,
}
impl Head {
    pub fn with_view<T>(&self, f: impl FnOnce(&c::Head<'_>) -> T) -> Result<T> {
        self.model.with_view(|model| {
            let workspace = c::Id(&self.workspace);
            let epoch = c::Id(&self.epoch);
            let lineage = c::Id(&self.lineage);
            let revision = c::Count(self.revision);
            let state_sha256 = c::Digest(&self.state_sha256);
            let metadata_revision = c::Count(self.metadata_revision);
            let head_sha256 = c::Digest(&self.head_sha256);
            let predecessor = self.predecessor.as_deref().map(c::Digest);
            let checkpoint_digest = self
                .checkpoint
                .as_ref()
                .map(|b| c::Digest(b.sha256.as_str()));
            let checkpoint = self
                .checkpoint
                .as_ref()
                .zip(checkpoint_digest.as_ref())
                .map(|(b, d)| c::ByteBinding {
                    sha256: d,
                    bytes: b.bytes,
                });
            let receipt_inventory_sha256 = c::Digest(&self.receipt_inventory_sha256);
            f(&c::Head {
                workspace: &workspace,
                epoch: &epoch,
                lineage: &lineage,
                revision: &revision,
                state_sha256: &state_sha256,
                metadata_revision: &metadata_revision,
                head_sha256: &head_sha256,
                predecessor: predecessor.as_ref(),
                checkpoint: checkpoint.as_ref(),
                model,
                receipt_inventory_sha256: &receipt_inventory_sha256,
            })
        })
    }
    pub fn seal(&mut self) -> Result<()> {
        self.head_sha256 = self.with_view(crate::revisions::head_sha256)??;
        self.validate()
    }
    pub fn validate(&self) -> Result<()> {
        if ![&self.workspace, &self.epoch, &self.lineage]
            .into_iter()
            .all(|s| regen_core::valid_id(s))
            || ![
                &self.state_sha256,
                &self.head_sha256,
                &self.receipt_inventory_sha256,
            ]
            .into_iter()
            .all(|s| regen_core::valid_digest(s))
            || self
                .predecessor
                .as_ref()
                .is_some_and(|d| !regen_core::valid_digest(d))
            || self
                .checkpoint
                .as_ref()
                .is_some_and(|b| !regen_core::valid_digest(&b.sha256) || b.bytes > 2_147_483_648)
            || self.revision > MAX_COUNT
            || self.metadata_revision > MAX_COUNT
            || self.with_view(crate::revisions::head_sha256)?? != self.head_sha256
        {
            return Err(Error::invalid(
                "head_identity",
                "invalid current-state head",
            ));
        }
        self.model.validate()
    }
}
pub const MAX_COUNT: u64 = 9_007_199_254_740_991;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestWindow {
    pub issued_at: String,
    pub not_after: String,
    pub issuer_boot: String,
    pub issuer_generation: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub format: CommandFormat,
    pub request_id: String,
    pub expected_head: Head,
    pub capability: BindingStorage,
    pub payload: wire::Document,
    pub payload_sha256: String,
    pub request_window: RequestWindow,
    pub actor_correlation: String,
    pub session_correlation: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub artifact_id: String,
    pub sha256: String,
    pub start: u64,
    pub end: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unit {
    pub id: String,
    pub universe: c::Universe,
    pub universe_version: String,
    #[serde(deserialize_with = "required_nullable")]
    pub span: Option<Span>,
    pub occurrence: u64,
    pub path: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Error,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub message: String,
    pub phase: c::DiagnosticPhase,
    pub related_ids: Vec<String>,
    pub spans: Vec<Span>,
    pub units: Vec<Unit>,
}
impl Diagnostic {
    pub fn validate(&self) -> Result<()> {
        let text = |s: &str| s.chars().count() <= 16384;
        let span = |s: &Span| {
            regen_core::valid_id(&s.artifact_id)
                && regen_core::valid_digest(&s.sha256)
                && s.start <= s.end
                && s.end <= 2_147_483_648
        };
        let mut related = std::collections::BTreeSet::new();
        if !regen_core::valid_id(&self.code)
            || !text(&self.message)
            || self.related_ids.len() > 128
            || self.spans.len() > 128
            || self.units.len() > 128
            || self
                .related_ids
                .iter()
                .any(|id| !regen_core::valid_id(id) || !related.insert(id))
            || self.spans.iter().any(|s| !span(s))
            || self.units.iter().any(|u| {
                !regen_core::valid_id(&u.id)
                    || !regen_core::valid_version(&u.universe_version)
                    || u.occurrence > MAX_COUNT
                    || u.path.len() > 64
                    || u.path.iter().any(|s| !text(s))
                    || u.span.as_ref().is_some_and(|s| !span(s))
            })
        {
            return Err(Error::invalid("diagnostic", "invalid frozen diagnostic"));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateRejection {
    pub kind: RejectedKind,
    pub code: RejectionCode,
    pub diagnostics: Vec<Diagnostic>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateConflict {
    pub kind: ConflictKind,
    pub actual_head: Head,
    pub reason: ConflictReason,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommittedState {
    pub workspace: String,
    pub epoch: String,
    pub lineage: String,
    pub revision: u64,
    pub state_sha256: String,
    pub metadata_revision: u64,
    pub model: BindingStorage,
}
impl From<&Head> for CommittedState {
    fn from(h: &Head) -> Self {
        Self {
            workspace: h.workspace.clone(),
            epoch: h.epoch.clone(),
            lineage: h.lineage.clone(),
            revision: h.revision,
            state_sha256: h.state_sha256.clone(),
            metadata_revision: h.metadata_revision,
            model: h.model.model.clone(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateCommit {
    pub kind: CommittedKind,
    pub head: CommittedState,
    pub semantic_changed: bool,
    pub readback: Readback,
    pub render: Render,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateUnresolved {
    pub kind: UnresolvedKind,
    pub prior_head: Head,
    #[serde(deserialize_with = "required_nullable")]
    pub candidate_head: Option<Head>,
    pub phase: Phase,
    pub same_request_locator: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MutationDisposition {
    Rejected(StateRejection),
    Conflict(Box<StateConflict>),
    Committed(Box<StateCommit>),
    Unresolved(Box<StateUnresolved>),
}
impl MutationDisposition {
    pub fn reject(code: RejectionCode) -> Self {
        Self::Rejected(StateRejection {
            kind: RejectedKind::Value,
            code,
            diagnostics: Vec::new(),
        })
    }
    pub fn conflict(actual: &Head, reason: ConflictReason) -> Self {
        Self::Conflict(Box::new(StateConflict {
            kind: ConflictKind::Value,
            actual_head: actual.clone(),
            reason,
        }))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MutationReceipt {
    pub format: ReceiptFormat,
    pub request_id: String,
    pub request_sha256: String,
    pub actor_binding: wire::BytesIdentity,
    pub session_binding: wire::BytesIdentity,
    pub expected_head: Head,
    pub disposition: MutationDisposition,
    pub recorded_at: String,
    pub retain_until: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateEnvelope {
    pub format: EnvelopeFormat,
    pub head: Head,
    pub state: wire::Document,
    pub receipts: Vec<MutationReceipt>,
    pub backend: Backend,
    pub sync_profile: BindingStorage,
    pub receipt_floor: String,
}
/// Identity of the ordered canonical receipt artifacts, not the pretty envelope's substrings.
pub fn receipt_inventory(receipts: &[MutationReceipt]) -> Result<String> {
    let identities: Vec<_> = receipts
        .iter()
        .map(|r| crate::metadata_json(r).map(|b| wire::BytesIdentity::capture(&b)))
        .collect::<Result<_>>()?;
    Ok(regen_core::sha256(&crate::metadata_json(&identities)?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelResult {
    pub format: String,
    pub disposition: c::Disposition,
    #[serde(deserialize_with = "required_nullable")]
    pub state: Option<wire::Document>,
    #[serde(deserialize_with = "required_nullable")]
    pub projection: Option<wire::Document>,
    #[serde(deserialize_with = "required_nullable")]
    pub snapshot: Option<wire::Document>,
    pub semantic_changed: bool,
    pub invalidated_snapshots: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
}
impl std::fmt::Debug for ModelResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelResult")
            .field("disposition", &self.disposition)
            .field("semantic_changed", &self.semantic_changed)
            .field("diagnostics", &self.diagnostics.len())
            .finish_non_exhaustive()
    }
}
