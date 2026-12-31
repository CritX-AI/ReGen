// SPDX-License-Identifier: Apache-2.0
//! Exact borrowed selector-r6 current-state signatures. Owning serde storage lives in `store`.
use crate::contracts::{
    Binding, Bool, BoundDocument, ByteBinding, Count, Diagnostic, Digest, Head, Id, Timestamp,
};
pub use crate::store::{
    Backend as StateEnvelopeBackend, ConflictReason as StateConflictReason,
    Phase as StateUnresolvedPhase, Readback as StateCommitReadback,
    RejectionCode as StateRejectionCode, Render as StateCommitRender,
};
macro_rules! constant {
    ($name:ident,$wire:literal) => {
        #[derive(Clone, Copy, Debug)]
        pub struct $name;
        impl $name {
            pub const fn as_str(self) -> &'static str {
                $wire
            }
        }
        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str($wire)
            }
        }
    };
}
constant!(StateEnvelopeFormat, "regen.state/1");
constant!(CommandFormat, "regen.command/1");
constant!(StateRejectionKind, "rejected");
constant!(StateConflictKind, "conflict");
constant!(StateCommitKind, "committed");
constant!(StateUnresolvedKind, "unresolved");
constant!(MutationReceiptFormat, "regen.mutation-receipt/1");
#[derive(Debug)]
pub struct StateEnvelope<'a> {
    pub format: StateEnvelopeFormat,
    pub head: &'a Head<'a>,
    pub state: &'a BoundDocument<'a>,
    pub receipts: &'a [&'a MutationReceipt<'a>],
    pub backend: StateEnvelopeBackend,
    pub sync_profile: &'a Binding<'a>,
    pub receipt_floor: &'a Timestamp<'a>,
}
#[derive(Debug)]
pub struct RequestWindow<'a> {
    pub issued_at: &'a Timestamp<'a>,
    pub not_after: &'a Timestamp<'a>,
    pub issuer_boot: &'a Id<'a>,
    pub issuer_generation: &'a Id<'a>,
}
#[derive(Debug)]
pub struct Command<'a> {
    pub format: CommandFormat,
    pub request_id: &'a Id<'a>,
    pub expected_head: &'a Head<'a>,
    pub capability: &'a Binding<'a>,
    pub payload: &'a BoundDocument<'a>,
    pub payload_sha256: &'a Digest<'a>,
    pub request_window: &'a RequestWindow<'a>,
    pub actor_correlation: &'a Id<'a>,
    pub session_correlation: &'a Id<'a>,
}
#[derive(Debug)]
pub struct StateRejection<'a> {
    pub kind: StateRejectionKind,
    pub code: StateRejectionCode,
    pub diagnostics: &'a [&'a Diagnostic<'a>],
}
#[derive(Debug)]
pub struct StateConflict<'a> {
    pub kind: StateConflictKind,
    pub actual_head: &'a Head<'a>,
    pub reason: StateConflictReason,
}
#[derive(Debug)]
pub struct CommittedState<'a> {
    pub workspace: &'a Id<'a>,
    pub epoch: &'a Id<'a>,
    pub lineage: &'a Id<'a>,
    pub revision: &'a Count,
    pub state_sha256: &'a Digest<'a>,
    pub metadata_revision: &'a Count,
    pub model: &'a Binding<'a>,
}
#[derive(Debug)]
pub struct StateCommit<'a> {
    pub kind: StateCommitKind,
    pub head: &'a CommittedState<'a>,
    pub semantic_changed: &'a Bool,
    pub readback: StateCommitReadback,
    pub render: StateCommitRender,
}
#[derive(Debug)]
pub struct StateUnresolved<'a> {
    pub kind: StateUnresolvedKind,
    pub prior_head: &'a Head<'a>,
    pub candidate_head: Option<&'a Head<'a>>,
    pub phase: StateUnresolvedPhase,
    pub same_request_locator: &'a Id<'a>,
}
#[derive(Debug)]
pub enum MutationDisposition<'a> {
    V0(&'a StateRejection<'a>),
    V1(&'a StateConflict<'a>),
    V2(&'a StateCommit<'a>),
    V3(&'a StateUnresolved<'a>),
}
#[derive(Debug)]
pub struct MutationReceipt<'a> {
    pub format: MutationReceiptFormat,
    pub request_id: &'a Id<'a>,
    pub request_sha256: &'a Digest<'a>,
    pub actor_binding: &'a ByteBinding<'a>,
    pub session_binding: &'a ByteBinding<'a>,
    pub expected_head: &'a Head<'a>,
    pub disposition: &'a MutationDisposition<'a>,
    pub recorded_at: &'a Timestamp<'a>,
    pub retain_until: &'a Timestamp<'a>,
}
impl crate::store::RequestWindow {
    pub fn with_view<T>(&self, f: impl FnOnce(&RequestWindow<'_>) -> T) -> T {
        let issued_at = Timestamp(&self.issued_at);
        let not_after = Timestamp(&self.not_after);
        let issuer_boot = Id(&self.issuer_boot);
        let issuer_generation = Id(&self.issuer_generation);
        f(&RequestWindow {
            issued_at: &issued_at,
            not_after: &not_after,
            issuer_boot: &issuer_boot,
            issuer_generation: &issuer_generation,
        })
    }
}
impl crate::store::Command {
    pub fn with_view<T>(&self, f: impl FnOnce(&Command<'_>) -> T) -> regen_core::Result<T> {
        self.expected_head.with_view(|expected_head| {
            self.capability.with_view(|capability| {
                self.payload.with_view(|payload| {
                    self.request_window.with_view(|request_window| {
                        let request_id = Id(&self.request_id);
                        let payload_sha256 = Digest(&self.payload_sha256);
                        let actor_correlation = Id(&self.actor_correlation);
                        let session_correlation = Id(&self.session_correlation);
                        f(&Command {
                            format: CommandFormat,
                            request_id: &request_id,
                            expected_head,
                            capability,
                            payload,
                            payload_sha256: &payload_sha256,
                            request_window,
                            actor_correlation: &actor_correlation,
                            session_correlation: &session_correlation,
                        })
                    })
                })
            })
        })
    }
}
impl crate::store::CommittedState {
    pub fn with_view<T>(&self, f: impl FnOnce(&CommittedState<'_>) -> T) -> regen_core::Result<T> {
        Ok(self.model.with_view(|model| {
            let workspace = Id(&self.workspace);
            let epoch = Id(&self.epoch);
            let lineage = Id(&self.lineage);
            let revision = Count(self.revision);
            let state_sha256 = Digest(&self.state_sha256);
            let metadata_revision = Count(self.metadata_revision);
            f(&CommittedState {
                workspace: &workspace,
                epoch: &epoch,
                lineage: &lineage,
                revision: &revision,
                state_sha256: &state_sha256,
                metadata_revision: &metadata_revision,
                model,
            })
        }))
    }
}

struct SpanAtoms<'a> {
    id: Id<'a>,
    digest: Digest<'a>,
    source: &'a crate::store::Span,
}
impl<'a> SpanAtoms<'a> {
    fn new(s: &'a crate::store::Span) -> Self {
        Self {
            id: Id(&s.artifact_id),
            digest: Digest(&s.sha256),
            source: s,
        }
    }
    fn view(&self) -> crate::contracts::Span<'_> {
        crate::contracts::Span {
            artifact_id: &self.id,
            sha256: &self.digest,
            start: self.source.start,
            end: self.source.end,
        }
    }
}
struct UnitAtoms<'a> {
    source: &'a crate::store::Unit,
    id: Id<'a>,
    version: crate::contracts::Version<'a>,
    occurrence: Count,
    path: Vec<crate::contracts::Text<'a>>,
    span: Option<SpanAtoms<'a>>,
}
struct DiagnosticAtoms<'a> {
    source: &'a crate::store::Diagnostic,
    code: Id<'a>,
    message: crate::contracts::Text<'a>,
    related: Vec<Id<'a>>,
    spans: Vec<SpanAtoms<'a>>,
    units: Vec<UnitAtoms<'a>>,
}
fn with_diagnostics<T>(
    source: &[crate::store::Diagnostic],
    f: impl FnOnce(&[&Diagnostic<'_>]) -> T,
) -> T {
    use crate::contracts::{DiagnosticSeverity, Text, UnitRef, Version};
    let atoms: Vec<_> = source
        .iter()
        .map(|d| DiagnosticAtoms {
            source: d,
            code: Id(&d.code),
            message: Text(&d.message),
            related: d.related_ids.iter().map(|s| Id(s)).collect(),
            spans: d.spans.iter().map(SpanAtoms::new).collect(),
            units: d
                .units
                .iter()
                .map(|u| UnitAtoms {
                    source: u,
                    id: Id(&u.id),
                    version: Version(&u.universe_version),
                    occurrence: Count(u.occurrence),
                    path: u.path.iter().map(|s| Text(s)).collect(),
                    span: u.span.as_ref().map(SpanAtoms::new),
                })
                .collect(),
        })
        .collect();
    let spans: Vec<Vec<_>> = atoms
        .iter()
        .map(|d| d.spans.iter().map(SpanAtoms::view).collect())
        .collect();
    let span_refs: Vec<Vec<_>> = spans.iter().map(|v| v.iter().collect()).collect();
    let related: Vec<Vec<_>> = atoms.iter().map(|d| d.related.iter().collect()).collect();
    let unit_spans: Vec<Vec<_>> = atoms
        .iter()
        .map(|d| {
            d.units
                .iter()
                .map(|u| u.span.as_ref().map(SpanAtoms::view))
                .collect()
        })
        .collect();
    let paths: Vec<Vec<Vec<_>>> = atoms
        .iter()
        .map(|d| d.units.iter().map(|u| u.path.iter().collect()).collect())
        .collect();
    let units: Vec<Vec<_>> = atoms
        .iter()
        .enumerate()
        .map(|(i, d)| {
            d.units
                .iter()
                .enumerate()
                .map(|(j, u)| UnitRef {
                    id: &u.id,
                    universe: &u.source.universe,
                    universe_version: &u.version,
                    span: unit_spans[i][j].as_ref(),
                    occurrence: &u.occurrence,
                    path: &paths[i][j],
                })
                .collect()
        })
        .collect();
    let unit_refs: Vec<Vec<_>> = units.iter().map(|v| v.iter().collect()).collect();
    let diagnostics: Vec<_> = atoms
        .iter()
        .enumerate()
        .map(|(i, d)| Diagnostic {
            code: &d.code,
            severity: match d.source.severity {
                crate::store::Severity::Info => DiagnosticSeverity::Info,
                crate::store::Severity::Warning => DiagnosticSeverity::Warning,
                crate::store::Severity::Error => DiagnosticSeverity::Error,
            },
            message: &d.message,
            phase: d.source.phase,
            related_ids: &related[i],
            spans: &span_refs[i],
            units: &unit_refs[i],
        })
        .collect();
    let refs: Vec<_> = diagnostics.iter().collect();
    f(&refs)
}
impl crate::store::MutationDisposition {
    pub fn with_view<T>(
        &self,
        f: impl FnOnce(&MutationDisposition<'_>) -> T,
    ) -> regen_core::Result<T> {
        match self {
            Self::Rejected(r) => {
                if r.diagnostics.len() > 128 {
                    return Err(regen_core::Error::limit("state rejection diagnostics"));
                }
                for diagnostic in &r.diagnostics {
                    diagnostic.validate()?;
                }
                Ok(with_diagnostics(&r.diagnostics, |diagnostics| {
                    f(&MutationDisposition::V0(&StateRejection {
                        kind: StateRejectionKind,
                        code: r.code,
                        diagnostics,
                    }))
                }))
            }
            Self::Conflict(c) => c.actual_head.with_view(|actual_head| {
                f(&MutationDisposition::V1(&StateConflict {
                    kind: StateConflictKind,
                    actual_head,
                    reason: c.reason,
                }))
            }),
            Self::Committed(c) => c.head.with_view(|head| {
                let semantic_changed = Bool(c.semantic_changed);
                f(&MutationDisposition::V2(&StateCommit {
                    kind: StateCommitKind,
                    head,
                    semantic_changed: &semantic_changed,
                    readback: c.readback,
                    render: c.render,
                }))
            }),
            Self::Unresolved(u) => u.prior_head.with_view(|prior_head| {
                let locator = Id(&u.same_request_locator);
                match &u.candidate_head {
                    Some(candidate) => candidate.with_view(|candidate_head| {
                        f(&MutationDisposition::V3(&StateUnresolved {
                            kind: StateUnresolvedKind,
                            prior_head,
                            candidate_head: Some(candidate_head),
                            phase: u.phase,
                            same_request_locator: &locator,
                        }))
                    }),
                    None => Ok(f(&MutationDisposition::V3(&StateUnresolved {
                        kind: StateUnresolvedKind,
                        prior_head,
                        candidate_head: None,
                        phase: u.phase,
                        same_request_locator: &locator,
                    }))),
                }
            })?,
        }
    }
}
impl crate::store::MutationReceipt {
    pub fn with_view<T>(&self, f: impl FnOnce(&MutationReceipt<'_>) -> T) -> regen_core::Result<T> {
        self.expected_head.with_view(|expected_head| {
            self.disposition.with_view(|disposition| {
                let request_id = Id(&self.request_id);
                let request_sha256 = Digest(&self.request_sha256);
                let actor_digest = Digest(&self.actor_binding.sha256);
                let session_digest = Digest(&self.session_binding.sha256);
                let actor_binding = ByteBinding {
                    sha256: &actor_digest,
                    bytes: self.actor_binding.bytes,
                };
                let session_binding = ByteBinding {
                    sha256: &session_digest,
                    bytes: self.session_binding.bytes,
                };
                let recorded_at = Timestamp(&self.recorded_at);
                let retain_until = Timestamp(&self.retain_until);
                f(&MutationReceipt {
                    format: MutationReceiptFormat,
                    request_id: &request_id,
                    request_sha256: &request_sha256,
                    actor_binding: &actor_binding,
                    session_binding: &session_binding,
                    expected_head,
                    disposition,
                    recorded_at: &recorded_at,
                    retain_until: &retain_until,
                })
            })
        })?
    }
}
