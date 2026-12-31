// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
#![cfg_attr(
    test,
    expect(
        dead_code_pub_in_binary,
        reason = "J-TEST: the unit test binary has no downstream callers of the library's public API"
    )
)]
//! Store the current state of a registered model and reconcile an interrupted write against its previous head.
//!
//! For the `regen` command, install [`regen-cli`](https://crates.io/crates/regen-cli)
//! with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).
pub mod backend;
pub mod engine;
pub mod file;
pub mod model;
#[cfg(feature = "sqlite")]
pub mod sqlite;
pub mod storage;
pub mod time;
use backend::{BackendResult, Failure, Store};
use regen_core::{BindingStorage, Cancellation, Error, Result, contracts::Disposition};
use regen_state::{store::*, wire};
use storage::{Payload, StorageFormat, Stored};
use time::{Budget, Clock};

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Trusted native capacity selection, never deserialized from a request.
    pub capacity: regen_state::capacity::CapacityProfile,
    pub state_bytes: usize,
    pub command_bytes: usize,
    pub snapshot_bytes: usize,
    pub projection_bytes: usize,
    pub envelope_bytes: usize,
    pub receipts: usize,
    pub depth: u64,
    pub lock_wait_ms: u64,
    pub transaction_ms: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            capacity: regen_state::capacity::CapacityProfile::BoundedV1,
            state_bytes: 8_388_608,
            command_bytes: 1_048_576,
            snapshot_bytes: 8_388_608,
            projection_bytes: 8_388_608,
            envelope_bytes: 16_777_216,
            receipts: 4096,
            depth: 64,
            lock_wait_ms: 2000,
            transaction_ms: 5000,
        }
    }
}
impl Limits {
    pub fn large() -> Self {
        Self {
            capacity: regen_state::capacity::CapacityProfile::LargeV1,
            state_bytes: 128 * 1024 * 1024,
            command_bytes: 72 * 1024 * 1024,
            snapshot_bytes: 128 * 1024 * 1024,
            projection_bytes: 128 * 1024 * 1024,
            envelope_bytes: 256 * 1024 * 1024,
            transaction_ms: 60_000,
            ..Self::default()
        }
    }
    pub fn validate(&self) -> Result<()> {
        let ceiling = match self.capacity {
            regen_state::capacity::CapacityProfile::BoundedV1 => Self::default(),
            regen_state::capacity::CapacityProfile::LargeV1 => Self::large(),
        };
        if self.state_bytes == 0
            || self.command_bytes == 0
            || self.envelope_bytes == 0
            || self.receipts == 0
            || self.depth == 0
            || self.lock_wait_ms == 0
            || self.transaction_ms == 0
            || self.state_bytes > ceiling.state_bytes
            || self.command_bytes > ceiling.command_bytes
            || self.snapshot_bytes > ceiling.snapshot_bytes
            || self.projection_bytes > ceiling.projection_bytes
            || self.envelope_bytes > ceiling.envelope_bytes
            || self.receipts > ceiling.receipts
            || self.depth > ceiling.depth
            || self.lock_wait_ms > ceiling.lock_wait_ms
            || self.transaction_ms > ceiling.transaction_ms
        {
            return Err(Error::limit("selected state limits"));
        }
        Ok(())
    }
    pub fn model_limits(&self) -> regen_core::contracts::Limits {
        let mut l = self.capacity.limits();
        l.depth = self.depth;
        l.wall_ms = self.transaction_ms;
        l.cpu_ms = self.transaction_ms;
        l.control_bytes = self.envelope_bytes.min(1_048_576) as u64;
        l.stream_bytes = self.envelope_bytes as u64;
        l.input_resource_bytes = self.envelope_bytes as u64;
        l.output_bytes = self.envelope_bytes as u64;
        l.report_bytes = self.envelope_bytes as u64;
        // Frozen StateRejection retains at most 128 complete diagnostics.
        l.diagnostics = 128;
        if self.capacity == regen_state::capacity::CapacityProfile::LargeV1 {
            l.stream_bytes = l.stream_bytes.min(self.capacity.resource_bytes() as u64);
            l.report_bytes = 1_048_576;
        }
        l
    }
}
#[derive(Clone, Debug)]
pub struct Issuer {
    pub boot: String,
    pub generation: String,
}
impl Issuer {
    pub fn validate(&self) -> Result<()> {
        if !regen_core::valid_id(&self.boot) || !regen_core::valid_id(&self.generation) {
            return Err(Error::invalid(
                "issuer",
                "native boot and per-launch generation required",
            ));
        }
        Ok(())
    }
    pub fn window(&self, now: u64) -> Result<RequestWindow> {
        self.validate()?;
        Ok(RequestWindow {
            issued_at: time::timestamp(now)?,
            not_after: time::timestamp(
                now.checked_add(300)
                    .ok_or_else(|| Error::limit("request time"))?,
            )?,
            issuer_boot: self.boot.clone(),
            issuer_generation: self.generation.clone(),
        })
    }
}
/// This is an observation returned by a native authenticator, NEVER deserialized from the wire.
/// Its byte bindings identify already-verified native principal/session evidence, not actor labels.
pub struct NativeObservation {
    pub actor: wire::BytesIdentity,
    pub session: wire::BytesIdentity,
    pub request_sha256: String,
    pub workspace: String,
    pub epoch: String,
    pub capability: BindingStorage,
    pub actor_correlation: String,
    pub session_correlation: String,
    pub issuer: Issuer,
    pub not_after: u64,
}
impl std::fmt::Debug for NativeObservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeObservation")
            .field("request_sha256", &self.request_sha256)
            .field("not_after", &self.not_after)
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Copy, Debug)]
pub enum AdminOperation {
    Read,
    Initialize,
    Export,
    Import,
    ResolveUninstalled,
}
/// Implemented by the embedding native host using its real authenticated channel/session policy.
/// Implementations MUST independently verify authentication, capability, request issuance, clock
/// continuity and revocation on every call. A wire actor/session string is not such verification.
pub trait Authentication: Send + Sync {
    fn observe(
        &self,
        command: &Command,
        request_sha256: &str,
        now: u64,
    ) -> Result<NativeObservation>;
    fn admin(
        &self,
        operation: AdminOperation,
        workspace: &str,
        expected: Option<&Head>,
        now: u64,
    ) -> Result<()>;
}
#[derive(Clone, Debug)]
pub struct Response {
    pub disposition: MutationDisposition,
    pub receipt: Option<MutationReceipt>,
    /// Exact native readback of a candidate installed by this invocation. False for
    /// historical receipt lookup and pre-install conflicts; never rewrites the receipt.
    pub readback_observed: bool,
}
impl Response {
    fn rejected(code: RejectionCode) -> Self {
        Self {
            disposition: MutationDisposition::reject(code),
            receipt: None,
            readback_observed: false,
        }
    }
}
/// Complete initial bytes and identities; native authority is checked separately.
pub struct Initialization<'a> {
    pub workspace: &'a str,
    pub epoch: &'a str,
    pub lineage: &'a str,
    pub model: wire::Identity,
    pub media_type: &'a str,
    pub state: &'a [u8],
    pub sync_profile: BindingStorage,
}
impl std::fmt::Debug for Initialization<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Initialization")
            .field("media_type", &self.media_type)
            .field("state_bytes", &self.state.len())
            .finish_non_exhaustive()
    }
}
/// A retained independent anchor is input, not silently reconstructed from the file being checked.
/// Success updates only this caller's continuity. Cold start with None makes no global rollback claim.
pub struct Host<'a, B: Store> {
    pub store: B,
    pub models: model::Models<'a>,
    pub auth: &'a dyn Authentication,
    pub clock: &'a dyn Clock,
    pub issuer: Issuer,
    pub limits: Limits,
}
impl<B: Store> std::fmt::Debug for Host<'_, B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}
impl<B: Store> Host<'_, B> {
    fn budget<'a>(&'a self, cancel: &'a dyn Cancellation) -> Result<Budget<'a>> {
        self.limits.validate()?;
        self.issuer.validate()?;
        let budget = Budget::new(
            self.clock,
            cancel,
            self.limits.transaction_ms,
            self.limits.lock_wait_ms,
        )?;
        budget.check()?;
        Ok(budget)
    }
    fn authenticate(&self, c: &Command, digest: &str, now: u64) -> Result<NativeObservation> {
        let o = self.auth.observe(c, digest, now)?;
        if o.request_sha256 != digest
            || o.workspace != c.expected_head.workspace
            || o.epoch != c.expected_head.epoch
            || o.capability != c.capability
            || o.actor_correlation != c.actor_correlation
            || o.session_correlation != c.session_correlation
            || o.issuer.boot != self.issuer.boot
            || o.issuer.generation != self.issuer.generation
            || o.not_after <= now
            || !regen_core::valid_digest(&o.actor.sha256)
            || !regen_core::valid_digest(&o.session.sha256)
            || o.actor.bytes > 2_147_483_648
            || o.session.bytes > 2_147_483_648
        {
            return Err(Error::invalid(
                "unauthorized",
                "native observation does not bind request/session/capability",
            ));
        }
        Ok(o)
    }
    pub fn read(
        &self,
        workspace: &str,
        anchor: Option<&Head>,
        cancel: &dyn Cancellation,
    ) -> BackendResult<Stored> {
        let budget = self.budget(cancel)?;
        self.auth.admin(
            AdminOperation::Read,
            workspace,
            anchor,
            self.clock.wall_seconds()?,
        )?;
        self.store
            .transaction(
                "read",
                &self.limits,
                &budget,
                &|| budget.check(),
                |current| {
                    let current = current
                        .ok_or_else(|| Error::invalid("not_initialized", "no current state"))?;
                    current.validate(&self.limits, &budget)?;
                    if current.envelope.head.workspace != workspace
                        || anchor.is_some_and(|a| {
                            !matches!(continuity(a, &current.envelope.head), Ok(None))
                        })
                    {
                        return Err(Error::invalid(
                            "continuity",
                            "current state does not match independent continuity",
                        ));
                    }
                    let payload = current.state_payload.bytes(self.limits.state_bytes)?;
                    self.models.validate(
                        &current.envelope.head.model,
                        &current.envelope.state,
                        &payload,
                        &self.limits,
                        &budget,
                    )?;
                    self.auth.admin(
                        AdminOperation::Read,
                        workspace,
                        anchor,
                        self.clock.wall_seconds()?,
                    )?;
                    Ok((None, current.clone()))
                },
            )
            .map_err(|failure| failure.for_workspace(workspace))
    }
    pub fn initialize(
        &self,
        initial: Initialization<'_>,
        cancel: &dyn Cancellation,
    ) -> BackendResult<Head> {
        let Initialization {
            workspace,
            epoch,
            lineage,
            model,
            media_type,
            state,
            sync_profile,
        } = initial;
        let budget = self.budget(cancel)?;
        if state.len() > self.limits.state_bytes {
            return Err(Error::limit("initial state").into());
        }
        let now = self.clock.wall_seconds()?;
        self.auth
            .admin(AdminOperation::Initialize, workspace, None, now)?;
        self.store
            .transaction(
                "initialize",
                &self.limits,
                &budget,
                &|| {
                    self.auth.admin(
                        AdminOperation::Initialize,
                        workspace,
                        None,
                        self.clock.wall_seconds()?,
                    )
                },
                |current| {
                    if current.is_some() {
                        return Err(Error::invalid(
                            "already_initialized",
                            "explicit import required",
                        ));
                    }
                    self.auth.admin(
                        AdminOperation::Initialize,
                        workspace,
                        None,
                        self.clock.wall_seconds()?,
                    )?;
                    let document = model::capture(
                        "host-current-state",
                        &model.state_schema,
                        media_type,
                        state,
                    )?;
                    self.models
                        .validate(&model, &document, state, &self.limits, &budget)?;
                    let mut head = Head {
                        workspace: workspace.into(),
                        epoch: epoch.into(),
                        lineage: lineage.into(),
                        revision: 0,
                        state_sha256: regen_core::sha256(state),
                        metadata_revision: 0,
                        head_sha256: String::new(),
                        predecessor: None,
                        checkpoint: None,
                        model,
                        receipt_inventory_sha256: receipt_inventory(&[])?,
                    };
                    head.seal()?;
                    let stored = Stored {
                        storage_format: StorageFormat::V1,
                        schema_version: 1,
                        envelope: StateEnvelope {
                            format: EnvelopeFormat::Value,
                            head: head.clone(),
                            state: document,
                            receipts: Vec::new(),
                            backend: self.store.kind(),
                            sync_profile,
                            receipt_floor: time::timestamp(now)?,
                        },
                        state_payload: Payload::capture(state),
                        receipt_bytes: Vec::new(),
                    };
                    self.auth.admin(
                        AdminOperation::Initialize,
                        workspace,
                        None,
                        self.clock.wall_seconds()?,
                    )?;
                    Ok((Some(stored), head))
                },
            )
            .map_err(|failure| failure.for_workspace(workspace))
    }
    /// Raw command identity is preserved. No mutation occurs without fresh native observations,
    /// selected Registry admission and a second admission check under the same native transaction.
    pub fn mutate(
        &self,
        command_bytes: &[u8],
        payload: &[u8],
        anchor: Option<&Head>,
        cancel: &dyn Cancellation,
    ) -> Result<Response> {
        let budget = self.budget(cancel)?;
        if command_bytes.len() > self.limits.command_bytes
            || payload.len() > self.limits.command_bytes
        {
            return Ok(Response::rejected(RejectionCode::LimitExceeded));
        }
        let command: Command =
            match wire::decode_limited(command_bytes, &self.limits.model_limits()) {
                Ok(c) => c,
                Err(_) => return Ok(Response::rejected(RejectionCode::InvalidCommand)),
            };
        if !command_envelope_valid(&command) {
            return Ok(Response::rejected(RejectionCode::InvalidCommand));
        }
        let request_digest = regen_core::sha256(command_bytes);
        let first = match self.authenticate(&command, &request_digest, self.clock.wall_seconds()?) {
            Ok(o) => o,
            Err(_) => return Ok(Response::rejected(RejectionCode::Unauthorized)),
        };
        let mut prior = command.expected_head.clone();
        let mut proposed = None;
        let result = self.store.transaction(
            &command.request_id,
            &self.limits,
            &budget,
            &|| {
                let now = self.clock.wall_seconds()?;
                let observed = self.authenticate(&command, &request_digest, now)?;
                if observed.actor != first.actor || observed.session != first.session {
                    return Err(Error::invalid(
                        "unauthorized",
                        "native binding changed before physical install",
                    ));
                }
                if now < time::seconds(&command.request_window.issued_at)?
                    || now >= time::seconds(&command.request_window.not_after)?
                {
                    return Err(Error::invalid(
                        "reconciliation_required",
                        "original request window expired before physical install",
                    ));
                }
                budget.check()
            },
            |current| {
                let Some(current) = current else {
                    return Ok((None, Response::rejected(RejectionCode::CorruptState)));
                };
                current.validate(&self.limits, &budget)?;
                if current.envelope.head.workspace != command.expected_head.workspace {
                    return Ok((None, Response::rejected(RejectionCode::Unauthorized)));
                }
                prior = current.envelope.head.clone();
                let observation = match self.authenticate(
                    &command,
                    &request_digest,
                    self.clock.wall_seconds()?,
                ) {
                    Ok(o) => o,
                    Err(_) => return Ok((None, Response::rejected(RejectionCode::Unauthorized))),
                };
                if observation.actor != first.actor || observation.session != first.session {
                    return Ok((None, Response::rejected(RejectionCode::Unauthorized)));
                }
                if let Some(anchor) = anchor
                    && let Some(reason) = continuity(anchor, &prior)?
                {
                    return Ok((
                        None,
                        Response {
                            disposition: MutationDisposition::conflict(&prior, reason),
                            receipt: None,
                            readback_observed: false,
                        },
                    ));
                }
                // Lookup precedes expiry and live-window admission, never native authority or continuity.
                if let Some(receipt) = current.envelope.receipts.iter().find(|r| {
                    r.request_id == command.request_id
                        && r.expected_head.workspace == command.expected_head.workspace
                        && r.expected_head.epoch == command.expected_head.epoch
                }) {
                    if same_receipt_request(receipt, &command, &request_digest, &observation) {
                        return Ok((
                            None,
                            Response {
                                disposition: receipt.disposition.clone(),
                                receipt: Some(receipt.clone()),
                                readback_observed: false,
                            },
                        ));
                    }
                    return Ok((
                        None,
                        Response {
                            disposition: MutationDisposition::conflict(
                                &prior,
                                ConflictReason::SameIdChangedBinding,
                            ),
                            receipt: None,
                            readback_observed: false,
                        },
                    ));
                }
                if command.expected_head.workspace != prior.workspace
                    || command.expected_head.epoch != prior.epoch
                    || command.expected_head.lineage != prior.lineage
                    || command.expected_head.model != prior.model
                {
                    return Ok((
                        None,
                        Response {
                            disposition: MutationDisposition::conflict(
                                &prior,
                                compare_expected(&command.expected_head, &prior)
                                    .unwrap_or(ConflictReason::Fork),
                            ),
                            receipt: None,
                            readback_observed: false,
                        },
                    ));
                }
                let now = self.clock.wall_seconds()?;
                let w = &command.request_window;
                let window = match (time::seconds(&w.issued_at), time::seconds(&w.not_after)) {
                    (Ok(a), Ok(b)) => Some((a, b)),
                    _ => None,
                };
                if window.is_none_or(|(a, b)| b <= a || b - a > 300 || now < a || now >= b)
                    || w.issuer_boot != self.issuer.boot
                    || w.issuer_generation != self.issuer.generation
                {
                    return Ok((
                        None,
                        Response::rejected(RejectionCode::ReconciliationRequired),
                    ));
                }
                if now < time::seconds(&current.envelope.receipt_floor)?
                    || current
                        .envelope
                        .receipts
                        .iter()
                        .any(|r| time::seconds(&r.recorded_at).is_ok_and(|t| t > now))
                {
                    return Ok((
                        None,
                        Response::rejected(RejectionCode::ReconciliationRequired),
                    ));
                }
                let retained = current
                    .envelope
                    .receipts
                    .iter()
                    .filter(|r| time::seconds(&r.retain_until).is_ok_and(|t| t > now))
                    .count();
                if retained >= self.limits.receipts {
                    return Ok((None, Response::rejected(RejectionCode::LimitExceeded)));
                }
                if command.expected_head.revision > prior.revision
                    || command.expected_head.metadata_revision > prior.metadata_revision
                {
                    return Ok((
                        None,
                        Response {
                            disposition: MutationDisposition::conflict(
                                &prior,
                                compare_expected(&command.expected_head, &prior)
                                    .unwrap_or(ConflictReason::Fork),
                            ),
                            receipt: None,
                            readback_observed: false,
                        },
                    ));
                }
                let current_payload = current.state_payload.bytes(self.limits.state_bytes)?;
                self.models.validate(
                    &prior.model,
                    &current.envelope.state,
                    &current_payload,
                    &self.limits,
                    &budget,
                )?;
                let mut candidate = candidate(current, now)?;
                let mut disposition = if let Some(reason) =
                    compare_expected(&command.expected_head, &prior)
                {
                    MutationDisposition::conflict(&prior, reason)
                } else if command.payload.schema != prior.model.command_schema
                    || command.payload_sha256 != command.payload.artifact.digest()
                    || command.payload.artifact.verify(payload).is_err()
                {
                    MutationDisposition::reject(RejectionCode::InvalidCommand)
                } else {
                    match self.models.reduce(
                        &prior.model,
                        (&current.envelope.state, &current_payload),
                        (&command.payload, payload),
                        &self.limits,
                        &budget,
                    ) {
                        Ok(model::Reduction {
                            state,
                            outcome: model::Outcome::Applied(semantic_changed),
                        }) => {
                            if let Some((document, bytes)) = state
                                && document.artifact.digest() != prior.state_sha256
                            {
                                candidate.envelope.state = model::capture(
                                    "host-current-state",
                                    &prior.model.state_schema,
                                    document.artifact.media_type(),
                                    &bytes,
                                )?;
                                candidate.state_payload = Payload::capture(&bytes);
                                candidate.envelope.head.state_sha256 = regen_core::sha256(&bytes);
                                candidate.envelope.head.revision = next(prior.revision)?;
                            }
                            MutationDisposition::Committed(Box::new(StateCommit {
                                kind: CommittedKind::Value,
                                head: CommittedState::from(&candidate.envelope.head),
                                semantic_changed,
                                readback: Readback::NotObserved,
                                render: Render::NotRequested,
                            }))
                        }
                        Ok(model::Reduction {
                            outcome: model::Outcome::Rejected(rejection),
                            ..
                        }) => MutationDisposition::Rejected(rejection),
                        Err(e) => MutationDisposition::reject(match e.code {
                            "model_mismatch" => RejectionCode::ModelMismatch,
                            _ if e.disposition == Disposition::LimitExceeded => {
                                RejectionCode::LimitExceeded
                            }
                            _ => RejectionCode::InvalidCommand,
                        }),
                    }
                };
                budget.check()?;
                let final_observation = match self.authenticate(
                    &command,
                    &request_digest,
                    self.clock.wall_seconds()?,
                ) {
                    Ok(o) => o,
                    Err(_) => return Ok((None, Response::rejected(RejectionCode::Unauthorized))),
                };
                if final_observation.actor != observation.actor
                    || final_observation.session != observation.session
                    || self.clock.wall_seconds()? >= window.expect("admitted window").1
                {
                    return Ok((
                        None,
                        Response::rejected(RejectionCode::ReconciliationRequired),
                    ));
                }
                candidate.envelope.head.metadata_revision = next(prior.metadata_revision)?;
                candidate.envelope.head.predecessor = Some(prior.head_sha256.clone());
                if let MutationDisposition::Committed(c) = &mut disposition {
                    c.head = CommittedState::from(&candidate.envelope.head);
                }
                let receipt = MutationReceipt {
                    format: ReceiptFormat::Value,
                    request_id: command.request_id.clone(),
                    request_sha256: request_digest.clone(),
                    actor_binding: observation.actor,
                    session_binding: observation.session,
                    expected_head: command.expected_head.clone(),
                    disposition: disposition.clone(),
                    recorded_at: time::timestamp(now)?,
                    retain_until: time::timestamp(
                        now.checked_add(86400)
                            .ok_or_else(|| Error::limit("retention"))?,
                    )?,
                };
                candidate.append(receipt.clone())?;
                candidate.seal()?;
                proposed = Some(candidate.envelope.head.clone());
                Ok((
                    Some(candidate),
                    Response {
                        disposition,
                        receipt: Some(receipt),
                        readback_observed: matches!(
                            self.store.kind(),
                            Backend::JsonFile | Backend::YamlFile | Backend::Sqlite
                        ),
                    },
                ))
            },
        );
        match result {
            Ok(response) => Ok(response),
            Err(failure) if !failure.matches_workspace(&command.expected_head.workspace) => {
                Ok(Response::rejected(RejectionCode::Unauthorized))
            }
            Err(Failure {
                phase: Some(phase),
                pending,
                ..
            }) => {
                let locator = if let Some(p) = pending {
                    prior = p.prior.unwrap_or(prior);
                    proposed = Some(p.candidate);
                    p.request
                } else {
                    command.request_id
                };
                Ok(Response {
                    disposition: MutationDisposition::Unresolved(Box::new(StateUnresolved {
                        kind: UnresolvedKind::Value,
                        prior_head: prior,
                        candidate_head: proposed,
                        phase,
                        same_request_locator: locator,
                    })),
                    receipt: None,
                    readback_observed: false,
                })
            }
            Err(f) if f.error.disposition == Disposition::LimitExceeded => {
                Ok(Response::rejected(RejectionCode::LimitExceeded))
            }
            Err(f) => Err(f.error),
        }
    }
    /// Quiescent, authenticated resolution of a pre-install uncertainty. It NEVER reduces
    /// or retries the command: it retains a reconciliation_required receipt atomically with
    /// unchanged authored bytes, fencing duplicate execution while the old window is live.
    pub fn resolve_uninstalled(
        &self,
        command_bytes: &[u8],
        expected: &Head,
        quiescent: bool,
        cancel: &dyn Cancellation,
    ) -> BackendResult<Response> {
        let budget = self.budget(cancel)?;
        if !quiescent {
            return Err(
                Error::invalid("quiescence_required", "explicit quiescence required").into(),
            );
        }
        if command_bytes.len() > self.limits.command_bytes {
            return Err(Error::limit("reconciliation request bytes").into());
        }
        let c: Command = wire::decode_limited(command_bytes, &self.limits.model_limits())?;
        let digest = regen_core::sha256(command_bytes);
        let observed = self.authenticate(&c, &digest, self.clock.wall_seconds()?)?;
        self.auth.admin(
            AdminOperation::ResolveUninstalled,
            &expected.workspace,
            Some(expected),
            self.clock.wall_seconds()?,
        )?;
        let locator = c.request_id.clone();
        self.store
            .recover(
                &locator,
                &self.limits,
                &budget,
                &|| {
                    let fresh = self.authenticate(&c, &digest, self.clock.wall_seconds()?)?;
                    if fresh.actor != observed.actor || fresh.session != observed.session {
                        return Err(Error::invalid(
                            "unauthorized",
                            "native binding changed before recovery install",
                        ));
                    }
                    self.auth.admin(
                        AdminOperation::ResolveUninstalled,
                        &expected.workspace,
                        Some(expected),
                        self.clock.wall_seconds()?,
                    )?;
                    budget.check()
                },
                |current| {
                    let current = current
                        .ok_or_else(|| Error::invalid("recovery_conflict", "missing prior"))?;
                    current.validate(&self.limits, &budget)?;
                    if &current.envelope.head != expected {
                        return Err(Error::invalid(
                            "recovery_conflict",
                            "exact unchanged independent prior required",
                        ));
                    }
                    let bytes = current.state_payload.bytes(self.limits.state_bytes)?;
                    self.models.validate(
                        &expected.model,
                        &current.envelope.state,
                        &bytes,
                        &self.limits,
                        &budget,
                    )?;
                    let now = self.clock.wall_seconds()?;
                    let authenticated = self.authenticate(&c, &digest, now)?;
                    if authenticated.actor != observed.actor
                        || authenticated.session != observed.session
                    {
                        return Err(Error::invalid(
                            "unauthorized",
                            "native binding changed during recovery",
                        ));
                    }
                    self.auth.admin(
                        AdminOperation::ResolveUninstalled,
                        &expected.workspace,
                        Some(expected),
                        now,
                    )?;
                    let mut candidate = candidate(current, now)?;
                    if candidate.envelope.receipts.len() >= self.limits.receipts {
                        return Err(Error::limit("reconciliation receipt capacity"));
                    }
                    candidate.envelope.head.metadata_revision = next(expected.metadata_revision)?;
                    candidate.envelope.head.predecessor = Some(expected.head_sha256.clone());
                    let disposition =
                        MutationDisposition::reject(RejectionCode::ReconciliationRequired);
                    let receipt = MutationReceipt {
                        format: ReceiptFormat::Value,
                        request_id: c.request_id.clone(),
                        request_sha256: digest.clone(),
                        actor_binding: authenticated.actor,
                        session_binding: authenticated.session,
                        expected_head: c.expected_head.clone(),
                        disposition: disposition.clone(),
                        recorded_at: time::timestamp(now)?,
                        retain_until: time::timestamp(
                            now.checked_add(86400)
                                .ok_or_else(|| Error::limit("retention"))?,
                        )?,
                    };
                    candidate.append(receipt.clone())?;
                    candidate.seal()?;
                    budget.check()?;
                    Ok((
                        candidate,
                        Response {
                            disposition,
                            receipt: Some(receipt),
                            readback_observed: true,
                        },
                    ))
                },
            )
            .map_err(|failure| failure.for_workspace(&expected.workspace))
    }
    /// Query exactly the original request. Receipt absence is always reconciliation_required.
    pub fn reconcile(
        &self,
        command_bytes: &[u8],
        cancel: &dyn Cancellation,
    ) -> BackendResult<Response> {
        let budget = self.budget(cancel)?;
        if command_bytes.len() > self.limits.command_bytes {
            return Ok(Response::rejected(RejectionCode::LimitExceeded));
        }
        let command: Command = wire::decode_limited(command_bytes, &self.limits.model_limits())?;
        if !command_envelope_valid(&command) {
            return Ok(Response::rejected(RejectionCode::InvalidCommand));
        }
        let digest = regen_core::sha256(command_bytes);
        let first = self.authenticate(&command, &digest, self.clock.wall_seconds()?)?;
        let recheck = || -> Result<()> {
            let fresh = self.authenticate(&command, &digest, self.clock.wall_seconds()?)?;
            if fresh.actor != first.actor || fresh.session != first.session {
                return Err(Error::invalid(
                    "unauthorized",
                    "native binding changed during reconciliation",
                ));
            }
            budget.check()
        };
        let response = self.store.reconcile(
            &command.request_id, &self.limits, &budget, &recheck,
            |current, pending| {
                recheck()?;
                if current.is_some_and(|state| state.envelope.head.workspace != command.expected_head.workspace) {
                    return Err(Error::invalid("unauthorized", "native store workspace differs"));
                }
                if let Some(pending) = pending
                    && pending.request == command.request_id
                {
                    let receipt = pending.receipt.as_ref().ok_or_else(|| Error::invalid(
                        "reconciliation_required", "administrative uncertainty requires native administrative recovery",
                    ))?;
                    if pending.candidate.workspace != command.expected_head.workspace
                        || pending.prior.as_ref().is_some_and(|head| head.workspace != command.expected_head.workspace)
                        || !same_receipt_request(receipt, &command, &digest, &first)
                    {
                        return Err(Error::invalid("reconciliation_binding", "exact original request and native binding required before cleanup"));
                    }
                    if let Some(current) = current.filter(|state| state.envelope.head == pending.candidate) {
                        let index = current.envelope.receipts.iter().position(|retained| {
                            same_receipt_request(retained, &command, &digest, &first)
                        }).ok_or_else(|| Error::invalid("reconciliation_binding", "installed candidate lacks original receipt"))?;
                        if current.receipt_bytes[index].as_bytes() != regen_state::metadata_json(receipt)? {
                            return Err(Error::invalid("reconciliation_binding", "pending and installed receipt bytes differ"));
                        }
                    }
                }
                if let Some(current) = current
                    && let Some(receipt) = current.envelope.receipts.iter().find(|receipt| {
                        receipt.request_id == command.request_id
                            && receipt.expected_head.workspace == command.expected_head.workspace
                            && receipt.expected_head.epoch == command.expected_head.epoch
                    }) {
                        if !same_receipt_request(receipt, &command, &digest, &first) {
                            return Ok(Response {
                                disposition: MutationDisposition::conflict(&current.envelope.head, ConflictReason::SameIdChangedBinding),
                                receipt: None, readback_observed: false,
                            });
                        }
                        return Ok(Response {
                            disposition: receipt.disposition.clone(), receipt: Some(receipt.clone()), readback_observed: false,
                        });
                }
                Ok(Response::rejected(RejectionCode::ReconciliationRequired))
            },
        ).map_err(|failure| failure.for_workspace(&command.expected_head.workspace))?;
        recheck()?;
        Ok(response)
    }
    pub fn export(
        &self,
        workspace: &str,
        expected: &Head,
        quiescent: bool,
        cancel: &dyn Cancellation,
    ) -> BackendResult<Vec<u8>> {
        let budget = self.budget(cancel)?;
        if !quiescent {
            return Err(Error::invalid(
                "quiescence_required",
                "explicit quiescent export required",
            )
            .into());
        }
        self.auth.admin(
            AdminOperation::Export,
            workspace,
            Some(expected),
            self.clock.wall_seconds()?,
        )?;
        self.store
            .transaction(
                "export",
                &self.limits,
                &budget,
                &|| budget.check(),
                |current| {
                    let current = current
                        .ok_or_else(|| Error::invalid("not_initialized", "no current state"))?;
                    current.validate(&self.limits, &budget)?;
                    if current.envelope.head != *expected || expected.workspace != workspace {
                        return Err(Error::invalid(
                            "stale_head",
                            "export expected exact current head",
                        ));
                    }
                    let payload = current.state_payload.bytes(self.limits.state_bytes)?;
                    self.models.validate(
                        &current.envelope.head.model,
                        &current.envelope.state,
                        &payload,
                        &self.limits,
                        &budget,
                    )?;
                    self.auth.admin(
                        AdminOperation::Export,
                        workspace,
                        Some(expected),
                        self.clock.wall_seconds()?,
                    )?;
                    Ok((None, storage::encode_json(current, &self.limits)?))
                },
            )
            .map_err(|failure| failure.for_workspace(workspace))
    }
    /// Explicit recovery import. Destination head is exact; new epoch/lineage revoke all old
    /// issuance and receipts. This imports current authored bytes, not request authority/history.
    pub fn import(
        &self,
        source: &[u8],
        expected: &Head,
        new_epoch: &str,
        new_lineage: &str,
        quiescent: bool,
        cancel: &dyn Cancellation,
    ) -> BackendResult<Head> {
        let budget = self.budget(cancel)?;
        if !quiescent {
            return Err(Error::invalid(
                "quiescence_required",
                "explicit quiescent import required",
            )
            .into());
        }
        let imported = storage::decode_json(source, &self.limits, &budget)?;
        let bytes = imported.state_payload.bytes(self.limits.state_bytes)?;
        self.auth.admin(
            AdminOperation::Import,
            &expected.workspace,
            Some(expected),
            self.clock.wall_seconds()?,
        )?;
        self.store
            .transaction(
                "import",
                &self.limits,
                &budget,
                &|| {
                    self.auth.admin(
                        AdminOperation::Import,
                        &expected.workspace,
                        Some(expected),
                        self.clock.wall_seconds()?,
                    )
                },
                |current| {
                    let current = current.ok_or_else(|| {
                        Error::invalid("not_initialized", "initialize destination before import")
                    })?;
                    current.validate(&self.limits, &budget)?;
                    if &current.envelope.head != expected
                        || new_epoch == expected.epoch
                        || new_lineage == expected.lineage
                        || !regen_core::valid_id(new_epoch)
                        || !regen_core::valid_id(new_lineage)
                    {
                        return Err(Error::invalid(
                            "invalid_import",
                            "exact destination and distinct recovery epoch/lineage required",
                        ));
                    }
                    if imported.envelope.head.model != expected.model {
                        return Err(wire::mismatch());
                    }
                    let document = model::capture(
                        "host-current-state",
                        &expected.model.state_schema,
                        imported.envelope.state.artifact.media_type(),
                        &bytes,
                    )?;
                    self.models.validate(
                        &expected.model,
                        &document,
                        &bytes,
                        &self.limits,
                        &budget,
                    )?;
                    let mut head = expected.clone();
                    head.epoch = new_epoch.into();
                    head.lineage = new_lineage.into();
                    head.revision = next(expected.revision)?;
                    head.metadata_revision = next(expected.metadata_revision)?;
                    head.predecessor = Some(expected.head_sha256.clone());
                    head.checkpoint = None;
                    head.state_sha256 = regen_core::sha256(&bytes);
                    head.receipt_inventory_sha256 = receipt_inventory(&[])?;
                    head.seal()?;
                    let stored = Stored {
                        storage_format: StorageFormat::V1,
                        schema_version: 1,
                        envelope: StateEnvelope {
                            format: EnvelopeFormat::Value,
                            head: head.clone(),
                            state: document,
                            receipts: Vec::new(),
                            backend: self.store.kind(),
                            sync_profile: current.envelope.sync_profile.clone(),
                            receipt_floor: time::timestamp(self.clock.wall_seconds()?)?,
                        },
                        state_payload: imported.state_payload.clone(),
                        receipt_bytes: Vec::new(),
                    };
                    self.auth.admin(
                        AdminOperation::Import,
                        &expected.workspace,
                        Some(expected),
                        self.clock.wall_seconds()?,
                    )?;
                    Ok((Some(stored), head))
                },
            )
            .map_err(|failure| failure.for_workspace(&expected.workspace))
    }
}
/// Copy only live receipts and their original encodings into the next state.
fn candidate(current: &Stored, now: u64) -> Result<Stored> {
    let mut receipts = Vec::new();
    let mut receipt_bytes = Vec::new();
    for (receipt, bytes) in current.envelope.receipts.iter().zip(&current.receipt_bytes) {
        if time::seconds(&receipt.retain_until)? > now {
            receipts.push(receipt.clone());
            receipt_bytes.push(bytes.clone());
        }
    }
    Ok(Stored {
        storage_format: current.storage_format.clone(),
        schema_version: current.schema_version,
        state_payload: current.state_payload.clone(),
        receipt_bytes,
        envelope: StateEnvelope {
            head: current.envelope.head.clone(),
            state: current.envelope.state.clone(),
            sync_profile: current.envelope.sync_profile.clone(),
            receipt_floor: current.envelope.receipt_floor.clone(),
            format: current.envelope.format,
            backend: current.envelope.backend,
            receipts,
        },
    })
}

fn command_envelope_valid(command: &Command) -> bool {
    command.expected_head.validate().is_ok()
        && command.capability.validate().is_ok()
        && [
            &command.request_id,
            &command.actor_correlation,
            &command.session_correlation,
        ]
        .into_iter()
        .all(|id| regen_core::valid_id(id))
}
fn same_receipt_request(
    receipt: &MutationReceipt,
    command: &Command,
    digest: &str,
    observation: &NativeObservation,
) -> bool {
    receipt.request_id == command.request_id
        && receipt.request_sha256 == digest
        && receipt.actor_binding == observation.actor
        && receipt.session_binding == observation.session
        && receipt.expected_head == command.expected_head
}
fn next(n: u64) -> Result<u64> {
    if n >= MAX_COUNT {
        return Err(Error::limit("revision exhausted"));
    }
    Ok(n + 1)
}
pub fn compare_expected(expected: &Head, actual: &Head) -> Option<ConflictReason> {
    if expected.workspace != actual.workspace || expected.epoch != actual.epoch {
        Some(ConflictReason::EpochMismatch)
    } else if expected.lineage != actual.lineage || expected.model != actual.model {
        Some(ConflictReason::Fork)
    } else if expected.revision == actual.revision
        && expected.metadata_revision == actual.metadata_revision
        && expected != actual
    {
        Some(ConflictReason::SameRevisionDivergence)
    } else if expected.revision > actual.revision
        || expected.metadata_revision > actual.metadata_revision
    {
        Some(ConflictReason::Rollback)
    } else if expected != actual {
        Some(ConflictReason::StaleHead)
    } else {
        None
    }
}
pub fn continuity(anchor: &Head, current: &Head) -> Result<Option<ConflictReason>> {
    anchor.validate()?;
    current.validate()?;
    if anchor.workspace != current.workspace || anchor.epoch != current.epoch {
        return Ok(Some(ConflictReason::EpochMismatch));
    }
    if anchor.lineage != current.lineage || anchor.model != current.model {
        return Ok(Some(ConflictReason::Fork));
    }
    if current.revision < anchor.revision || current.metadata_revision < anchor.metadata_revision {
        return Ok(Some(ConflictReason::Rollback));
    }
    if current.metadata_revision == anchor.metadata_revision {
        return Ok((current != anchor).then_some(ConflictReason::SameRevisionDivergence));
    }
    // This bounded current-state store has one predecessor, not a history chain. A gap cannot
    // establish continuity, so an independent writer must resynchronize via explicit recovery.
    if current.metadata_revision != anchor.metadata_revision + 1
        || current.predecessor.as_deref() != Some(&anchor.head_sha256)
    {
        return Ok(Some(ConflictReason::Fork));
    }
    if current.revision == anchor.revision && current.state_sha256 != anchor.state_sha256 {
        return Ok(Some(ConflictReason::SameRevisionDivergence));
    }
    Ok(None)
}
