// SPDX-License-Identifier: Apache-2.0
//! Reusable two-channel integer model: no host effects and no alternate browser implementation.
use crate::model_io::{OutputBudget, emit_document, load};
use crate::{Declaration, Emitted, contracts::*, wire};
use regen_core::{ArtifactReader, Cancellation, Error, OutputSink, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
pub const MODEL: &[u8] = include_bytes!("../contracts/model.json");
pub const STATE_SCHEMA: &[u8] = include_bytes!("../contracts/state.schema.json");
pub const COMMAND_SCHEMA: &[u8] = include_bytes!("../contracts/command.schema.json");
pub const PROJECTION_SCHEMA: &[u8] = include_bytes!("../contracts/projection.schema.json");
pub const SNAPSHOT_SCHEMA: &[u8] = include_bytes!("../contracts/snapshot.schema.json");
pub const NUMERIC: &[u8] = include_bytes!("../contracts/numeric.json");
pub const MAX_REVISION: u64 = 9_007_199_254_740_991;
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub revision: u64,
    pub model_revision: u64,
    pub channel_revisions: [u64; 2],
    pub channels: [i64; 2],
    pub title: String,
}
impl State {
    /// Check the authored state before packaging or evaluation.
    ///
    /// # Errors
    /// Rejects inconsistent revisions, out-of-range values and invalid titles.
    pub fn validate(&self) -> Result<()> {
        if self.revision > MAX_REVISION
            || self.model_revision > self.revision
            || self
                .channel_revisions
                .iter()
                .any(|&n| n > self.model_revision)
            || self
                .channels
                .iter()
                .any(|&n| !(-1_000_000_000..=1_000_000_000).contains(&n))
            || !title_valid(&self.title)
        {
            return Err(Error::invalid(
                "state_schema",
                "state violates closed model schema/revision invariants",
            ));
        }
        Ok(())
    }
}
#[test]
fn compact_snapshot_rejects_stale_channel_values() -> Result<()> {
    let bind = |id, bytes| regen_core::BindingStorage::new(id, "1.0.0", regen_core::sha256(bytes));
    let model = wire::Identity {
        model: bind("regen.example.two-channel", MODEL)?,
        state_schema: bind("urn:regen:example:state:1", STATE_SCHEMA)?,
        command_schema: bind("urn:regen:example:command:1", COMMAND_SCHEMA)?,
        projection_schema: bind("urn:regen:example:projection:1", PROJECTION_SCHEMA)?,
        snapshot_schema: bind("urn:regen:example:snapshots:1", SNAPSHOT_SCHEMA)?,
        numeric_policy: bind("regen.example.integer-policy", NUMERIC)?,
        abi: "regen.model.linear-memory/1".into(),
        wasm_module: Some(wire::BytesIdentity::capture(b"\0asm\x01\0\0\0")),
        source: None,
        toolchain: None,
        native_provider: None,
        dependency_inventory: None,
    };
    let mut state = State::default();
    state.validate()?;
    let book = Snapshots {
        model: model.clone(),
        revision: 1,
        snapshots: vec![Snapshot {
            id: "first".into(),
            authored_revision: 0,
            channel: 0,
            channel_revision: 0,
            value: 0,
            selection: Selection::Preview,
        }],
    };
    book.validate(&state, &model)?;
    state.channels = [1, 0];
    assert!(matches!(book.validate(&state,&model),Err(e) if e.code=="stale_snapshot"));
    Ok(())
}
fn title_valid(s: &str) -> bool {
    s.len() <= 256 && s.chars().count() <= 64 && !s.contains('\0')
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Set { channel: usize, value: i64 },
    Rename { title: String },
    Capture { id: String, channel: usize },
    Select { id: String },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Selection {
    Preview,
    Selected,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub id: String,
    pub authored_revision: u64,
    pub channel: usize,
    pub channel_revision: u64,
    pub value: i64,
    pub selection: Selection,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshots {
    pub model: wire::Identity,
    pub revision: u64,
    pub snapshots: Vec<Snapshot>,
}
impl Snapshots {
    /// Check snapshot dependencies against the selected state and identity.
    ///
    /// # Errors
    /// Rejects foreign models, stale or duplicate entries and conflicting selections.
    pub fn validate(&self, state: &State, model: &wire::Identity) -> Result<()> {
        if &self.model != model {
            return Err(wire::mismatch());
        }
        let mut ids = BTreeSet::new();
        let mut selected = 0;
        if self.snapshots.len() > 1024 || self.revision > MAX_REVISION {
            return Err(Error::limit("snapshot count/revision"));
        }
        for s in &self.snapshots {
            if !regen_core::valid_id(&s.id)
                || !ids.insert(&s.id)
                || s.channel >= 2
                || s.authored_revision > state.revision
                || s.channel_revision != state.channel_revisions[s.channel]
                || s.value != state.channels[s.channel]
            {
                return Err(Error::invalid(
                    "stale_snapshot",
                    "snapshot dependency or authored revision mismatch",
                ));
            }
            selected += usize::from(s.selection == Selection::Selected);
        }
        if selected > 1 {
            return Err(Error::invalid(
                "snapshot_selection",
                "at most one selected snapshot",
            ));
        }
        Ok(())
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Projection {
    pub authored_revision: u64,
    pub model_revision: u64,
    pub title: String,
    pub sum: i64,
    pub difference: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagnosticRecord {
    pub code: String,
    pub severity: String,
    pub message: String,
    pub phase: String,
    pub related_ids: Vec<String>,
    pub spans: Vec<()>,
    pub units: Vec<()>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultRecord {
    pub format: String,
    pub disposition: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub state: Option<wire::Document>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub projection: Option<wire::Document>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub snapshot: Option<wire::Document>,
    pub semantic_changed: bool,
    pub invalidated_snapshots: Vec<String>,
    pub diagnostics: Vec<DiagnosticRecord>,
}
impl std::fmt::Debug for ResultRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultRecord")
            .field("disposition", &self.disposition)
            .field("semantic_changed", &self.semantic_changed)
            .field("diagnostics", &self.diagnostics.len())
            .finish_non_exhaustive()
    }
}
/// The identity is borrowed from host registration, not synthesized from the call.
#[derive(Debug)]
pub struct TwoChannel<'a> {
    identity: &'a ModelIdentity<'a>,
}
impl<'a> TwoChannel<'a> {
    pub fn new(identity: &'a ModelIdentity<'a>) -> Result<Self> {
        let owned = wire::Identity::from_view(identity)?;
        supported(&owned)?;
        Ok(Self { identity })
    }
    pub(crate) fn run(
        &self,
        call: &ModelCall<'_>,
        reader: &dyn ArtifactReader,
        cancel: &dyn Cancellation,
        declarations: &[Declaration],
    ) -> Result<(Disposition, Vec<Emitted>)> {
        let identity = wire::Identity::from_view(self.identity)?;
        if wire::Identity::from_view(call.model)? != identity {
            return Err(wire::mismatch());
        }
        if declarations.len() != 4 {
            return Err(Error::invalid(
                "output_declaration",
                "model requires its four exact declared output roles",
            ));
        }
        let find = |role: &str, schema: &regen_core::BindingStorage| -> Result<&Declaration> {
            let d = declarations
                .iter()
                .find(|d| d.role == role)
                .ok_or_else(|| Error::invalid("output_declaration", role))?;
            let kind = if role == "model-result" {
                crate::DeclarationKind::Report
            } else {
                crate::DeclarationKind::PrimaryOptional
            };
            if d.media_type != "application/json" || &d.profile != schema || d.kind != kind {
                return Err(Error::invalid("output_profile", role));
            }
            Ok(d)
        };
        let result_decl = find("model-result", &identity.model)?;
        let state_decl = find("model-state", &identity.state_schema)?;
        let projection_decl = find("model-projection", &identity.projection_schema)?;
        let snapshot_decl = find("model-snapshots", &identity.snapshot_schema)?;
        let mut budget = OutputBudget::new(call.limits);
        let mut state: State = {
            let bytes = load(
                call.state,
                &identity.state_schema,
                reader,
                crate::MAX_BUNDLE,
                call.limits,
                cancel,
            )?;
            wire::decode_limited(&bytes, call.limits)?
        };
        state.validate()?;
        let mut snapshots = match call.prior_snapshot {
            Some(d) => {
                let b = load(
                    d,
                    &identity.snapshot_schema,
                    reader,
                    crate::MAX_BUNDLE,
                    call.limits,
                    cancel,
                )?;
                wire::decode_limited::<Snapshots>(&b, call.limits)?
            }
            None => Snapshots {
                model: identity.clone(),
                revision: 0,
                snapshots: Vec::new(),
            },
        };
        snapshots.validate(&state, &identity)?;
        let mut result = ResultRecord {
            format: "regen.model-result/1".into(),
            disposition: "completed".into(),
            state: Some(wire::Document::from_view(call.state)?),
            projection: None,
            snapshot: call
                .prior_snapshot
                .map(wire::Document::from_view)
                .transpose()?,
            semantic_changed: false,
            invalidated_snapshots: Vec::new(),
            diagnostics: Vec::new(),
        };
        let mut outputs = Vec::new();
        let mut state_changed = false;
        let mut snapshots_changed = false;
        let command = call
            .command
            .map(|d| {
                load(
                    d,
                    &identity.command_schema,
                    reader,
                    crate::MAX_CONTROL,
                    call.limits,
                    cancel,
                )
                .and_then(|b| wire::decode_limited::<Command>(&b, call.limits))
            })
            .transpose();
        let action = (|| -> Result<()> {
            match call.operation {
                ModelCallOperation::Reduce | ModelCallOperation::ClassifyChange => {
                    let c = command?.ok_or_else(|| {
                        Error::invalid("command_required", "reduce/classify_change require command")
                    })?;
                    match c {
                        Command::Set { channel, value } => {
                            if channel >= 2 || !(-1_000_000_000..=1_000_000_000).contains(&value) {
                                return Err(Error::invalid(
                                    "invalid_command",
                                    "channel/value outside schema",
                                ));
                            }
                            if state.channels[channel] != value {
                                let revision = increment(state.revision)?;
                                let model_revision = increment(state.model_revision)?;
                                let channel_revision = increment(state.channel_revisions[channel])?;
                                state.revision = revision;
                                state.model_revision = model_revision;
                                state.channel_revisions[channel] = channel_revision;
                                state.channels[channel] = value;
                                result.semantic_changed = true;
                                state_changed = true;
                                snapshots.snapshots.retain(|s| {
                                    if s.channel == channel {
                                        result.invalidated_snapshots.push(s.id.clone());
                                        false
                                    } else {
                                        true
                                    }
                                });
                                snapshots_changed = !result.invalidated_snapshots.is_empty();
                            }
                        }
                        Command::Rename { title } => {
                            if !title_valid(&title) {
                                return Err(Error::invalid(
                                    "invalid_command",
                                    "title outside schema",
                                ));
                            }
                            if state.title != title {
                                state.revision = increment(state.revision)?;
                                state.title = title;
                                state_changed = true;
                                result.semantic_changed = true;
                            }
                        }
                        _ => {
                            return Err(Error::invalid(
                                "invalid_command",
                                "capture/select require snapshot operation",
                            ));
                        }
                    }
                }
                ModelCallOperation::Snapshot => {
                    match command?.ok_or_else(|| {
                        Error::invalid("command_required", "snapshot requires capture/select")
                    })? {
                        Command::Capture { id, channel } => {
                            if !regen_core::valid_id(&id)
                                || channel >= 2
                                || snapshots.snapshots.iter().any(|s| s.id == id)
                            {
                                return Err(Error::invalid(
                                    "invalid_command",
                                    "invalid or duplicate snapshot",
                                ));
                            }
                            if snapshots.snapshots.len() == 1024 {
                                return Err(Error::limit("snapshot count"));
                            }
                            snapshots.snapshots.push(Snapshot {
                                id,
                                authored_revision: state.revision,
                                channel,
                                channel_revision: state.channel_revisions[channel],
                                value: state.channels[channel],
                                selection: Selection::Preview,
                            });
                            snapshots_changed = true;
                        }
                        Command::Select { id } => {
                            if !snapshots.snapshots.iter().any(|s| s.id == id) {
                                return Err(Error::invalid("invalid_command", "unknown snapshot"));
                            }
                            for s in &mut snapshots.snapshots {
                                let selection = if s.id == id {
                                    Selection::Selected
                                } else {
                                    Selection::Preview
                                };
                                snapshots_changed |= s.selection != selection;
                                s.selection = selection;
                            }
                        }
                        _ => {
                            return Err(Error::invalid(
                                "invalid_command",
                                "snapshot requires capture/select",
                            ));
                        }
                    }
                }
                ModelCallOperation::Validate | ModelCallOperation::Project => {
                    if call.command.is_some() {
                        return Err(Error::invalid(
                            "unexpected_command",
                            "read-only operation rejects command",
                        ));
                    }
                }
            }
            if snapshots_changed {
                snapshots.revision = increment(snapshots.revision)?;
            }
            Ok(())
        })();
        let disposition = match action {
            Ok(()) => Disposition::Completed,
            Err(e) if e.code != "model_mismatch" && e.disposition == Disposition::InvalidInput => {
                result.semantic_changed = false;
                result.invalidated_snapshots.clear();
                result.disposition = "invalid_input".into();
                result.diagnostics.push(DiagnosticRecord {
                    code: e.code.into(),
                    severity: "error".into(),
                    message: e.message,
                    phase: "operation".into(),
                    related_ids: Vec::new(),
                    spans: Vec::new(),
                    units: Vec::new(),
                });
                Disposition::InvalidInput
            }
            Err(e) => return Err(e),
        };
        if disposition == Disposition::Completed {
            if state_changed && call.operation == ModelCallOperation::Reduce {
                result.state = Some(emit_document(
                    state_decl,
                    &identity.state_schema,
                    &state,
                    &mut outputs,
                    &mut budget,
                )?);
            }
            if snapshots_changed && call.operation != ModelCallOperation::ClassifyChange {
                result.snapshot = Some(emit_document(
                    snapshot_decl,
                    &identity.snapshot_schema,
                    &snapshots,
                    &mut outputs,
                    &mut budget,
                )?);
            }
            if call.operation == ModelCallOperation::Project {
                let projection = Projection {
                    authored_revision: state.revision,
                    model_revision: state.model_revision,
                    title: state.title,
                    sum: state.channels[0] + state.channels[1],
                    difference: state.channels[0] - state.channels[1],
                };
                result.projection = Some(emit_document(
                    projection_decl,
                    &identity.projection_schema,
                    &projection,
                    &mut outputs,
                    &mut budget,
                )?);
            }
        }
        outputs.push(budget.emit(result_decl, &result)?);
        Ok((disposition, outputs))
    }
}
fn increment(n: u64) -> Result<u64> {
    if n >= MAX_REVISION {
        return Err(Error::invalid(
            "revision_overflow",
            "authored/model/dependency revision exhausted",
        ));
    }
    Ok(n + 1)
}
pub fn supported(identity: &wire::Identity) -> Result<()> {
    identity.validate()?;
    for (binding, id, bytes) in [
        (&identity.model, "regen.example.two-channel", MODEL),
        (
            &identity.state_schema,
            "urn:regen:example:state:1",
            STATE_SCHEMA,
        ),
        (
            &identity.command_schema,
            "urn:regen:example:command:1",
            COMMAND_SCHEMA,
        ),
        (
            &identity.projection_schema,
            "urn:regen:example:projection:1",
            PROJECTION_SCHEMA,
        ),
        (
            &identity.snapshot_schema,
            "urn:regen:example:snapshots:1",
            SNAPSHOT_SCHEMA,
        ),
        (
            &identity.numeric_policy,
            "regen.example.integer-policy",
            NUMERIC,
        ),
    ] {
        if binding.id() != id
            || binding.version() != "1.0.0"
            || binding.digest() != regen_core::sha256(bytes)
        {
            return Err(wire::mismatch());
        }
    }
    Ok(())
}
impl PureModel for TwoChannel<'_> {
    fn identity(&self) -> &ModelIdentity<'_> {
        self.identity
    }
    fn evaluate(
        &self,
        call: &ModelCall<'_>,
        reader: &dyn ArtifactReader,
        cancel: &dyn Cancellation,
        sink: &mut dyn OutputSink,
    ) -> Disposition {
        let declarations = match crate::declarations(call, reader) {
            Ok(ds) => ds,
            Err(e) => return e.disposition,
        };
        match self.run(call, reader, cancel, &declarations) {
            Ok((disposition, outputs)) => {
                if cancel.is_cancelled() {
                    return Disposition::Cancelled;
                }
                // All model computation and capacity checks finish before emitting anything.
                for output in outputs {
                    let Some(declaration) =
                        declarations.iter().find(|d| d.id == output.artifact.id())
                    else {
                        return Disposition::ProviderError;
                    };
                    let result = declaration.with_view(|declaration| {
                        let stream = sink.begin(declaration)?;
                        sink.write(stream, &output.bytes)?;
                        sink.end(stream)
                    });
                    if result.is_err() {
                        return Disposition::ProviderError;
                    }
                }
                disposition
            }
            Err(error) => error.disposition,
        }
    }
}
