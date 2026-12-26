// SPDX-License-Identifier: Apache-2.0
use crate::{Limits, time::Budget};
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, Error, ReadError, Result, contracts::*,
};
use regen_state::{Registry, store::ModelResult, wire};

pub fn document(id: &str, schema: &BindingStorage, bytes: &[u8]) -> Result<wire::Document> {
    capture(id, schema, "application/json", bytes)
}
pub fn capture(
    id: &str,
    schema: &BindingStorage,
    media_type: &str,
    bytes: &[u8],
) -> Result<wire::Document> {
    Ok(wire::Document {
        artifact: ArtifactStorage::capture(id, "model-input", media_type, schema.clone(), bytes)?,
        schema: schema.clone(),
    })
}
/// Selected resources and their independent reader are supplied by the native embedding host.
/// The Registry was populated only through byte-observed PureModel registration.
pub struct Models<'a> {
    pub registry: &'a Registry<'a>,
    pub resources: &'a wire::Resources,
    pub reader: &'a dyn ArtifactReader,
}
impl std::fmt::Debug for Models<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Models")
            .field("registry", &self.registry)
            .finish_non_exhaustive()
    }
}
/// Exact admitted model output or retained prior bytes, not an authored-state mutation.
pub struct ObservedModelOutput {
    pub document: wire::Document,
    pub bytes: Vec<u8>,
}
impl std::fmt::Debug for ObservedModelOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObservedModelOutput")
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
pub(crate) struct Reduction {
    pub state: Option<(wire::Document, Vec<u8>)>,
    pub outcome: Outcome,
}
pub(crate) enum Outcome {
    Applied(bool),
    Rejected(regen_state::store::StateRejection),
}
#[derive(Clone, Copy)]
struct ModelInputs<'a> {
    state: (&'a wire::Document, &'a [u8]),
    command: Option<(&'a wire::Document, &'a [u8])>,
    prior_snapshot: Option<(&'a wire::Document, &'a [u8])>,
}
struct Reader<'a> {
    documents: [Option<(&'a ArtifactStorage, &'a [u8])>; 3],
    parent: &'a dyn ArtifactReader,
}
impl ArtifactReader for Reader<'_> {
    fn read_at(
        &self,
        a: &ArtifactRef<'_>,
        offset: u64,
        out: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        if let Some((metadata, bytes)) = self
            .documents
            .iter()
            .flatten()
            .find(|(d, _)| d.id() == a.id.0)
        {
            if !metadata.matches(a) {
                return Err(ReadError::ChangedBytes);
            }
            let offset = usize::try_from(offset).map_err(|_| ReadError::OutOfBounds)?;
            if offset > bytes.len() {
                return Err(ReadError::OutOfBounds);
            }
            let n = out.len().min(bytes.len() - offset);
            out[..n].copy_from_slice(&bytes[offset..offset + n]);
            Ok(n)
        } else {
            self.parent.read_at(a, offset, out)
        }
    }
}
impl Models<'_> {
    fn call(
        &self,
        model: &wire::Identity,
        inputs: ModelInputs<'_>,
        operation: regen_state::contracts::ModelCallOperation,
        limits: &Limits,
        budget: &Budget<'_>,
    ) -> Result<(ModelResult, regen_state::Evaluation)> {
        let ModelInputs {
            state: (state, bytes),
            command,
            prior_snapshot,
        } = inputs;
        budget.check()?;
        limits.validate()?;
        if self.registry.capacity() != limits.capacity {
            return Err(Error::invalid(
                "model_capacity",
                "native registry and host capacity differ",
            ));
        }
        if bytes.len() > limits.state_bytes || state.schema != model.state_schema {
            return Err(Error::invalid(
                "model_mismatch",
                "state schema/size differs",
            ));
        }
        state.artifact.verify(bytes)?;
        let mut documents = [Some((&state.artifact, bytes)), None, None];
        if let Some((document, bytes)) = command {
            if bytes.len() > limits.command_bytes || document.schema != model.command_schema {
                return Err(Error::invalid(
                    "model_mismatch",
                    "command schema/size differs",
                ));
            }
            document.artifact.verify(bytes)?;
            documents[1] = Some((&document.artifact, bytes));
        }
        if let Some((document, bytes)) = prior_snapshot {
            if bytes.len() > limits.snapshot_bytes || document.schema != model.snapshot_schema {
                return Err(Error::invalid(
                    "model_mismatch",
                    "prior snapshot schema/size differs",
                ));
            }
            document.artifact.verify(bytes)?;
            documents[2] = Some((&document.artifact, bytes));
        }
        let reader = Reader {
            documents,
            parent: self.reader,
        };
        let selected_limits = limits.model_limits();
        let evaluated = model.with_view(|model| {
            state.with_view(|state| {
                self.resources.with_view(|resources| {
                    let invoke = |prior_snapshot: Option<&BoundDocument<'_>>| {
                        let call = regen_state::contracts::ModelCall {
                            format: regen_state::contracts::ModelCallFormat,
                            operation,
                            model,
                            state,
                            command: None,
                            prior_snapshot,
                            resources,
                            limits: &selected_limits,
                        };
                        match command {
                            Some((document, _)) => document.with_view(|command| {
                                self.registry.evaluate(
                                    &regen_state::contracts::ModelCall {
                                        command: Some(command),
                                        ..call
                                    },
                                    &reader,
                                    budget,
                                )
                            }),
                            None => self.registry.evaluate(&call, &reader, budget),
                        }
                    };
                    match prior_snapshot {
                        Some((document, _)) => document.with_view(|prior| invoke(Some(prior))),
                        None => invoke(None),
                    }
                })
            })
        })???;
        budget.check()?;
        for resource in &self.resources.resources {
            budget.check()?;
            let mut extra = [0; 1];
            let n = resource
                .artifact
                .with_view(|a| self.reader.read_at(a, a.bytes, &mut extra))
                .map_err(|_| Error::invalid("artifact_eof", "resource EOF observation failed"))?;
            if n != 0 {
                return Err(Error::invalid(
                    "artifact_eof",
                    "resource contains trailing bytes",
                ));
            }
        }
        let mut results = evaluated
            .outputs
            .iter()
            .filter(|o| o.artifact.role() == "model-result");
        let report = results
            .next()
            .ok_or_else(|| Error::invalid("model_output", "missing model-result"))?;
        if results.next().is_some() || report.artifact.profile() != &model.model {
            return Err(Error::invalid(
                "model_output",
                "ambiguous/unbound model-result",
            ));
        }
        let result: ModelResult = wire::decode_limited(&report.bytes, &limits.model_limits())?;
        if result.format != "regen.model-result/1"
            || result.disposition != evaluated.disposition
            || result.diagnostics.len() as u64 > selected_limits.diagnostics
            || result.invalidated_snapshots.len() > 1024
            || result
                .invalidated_snapshots
                .iter()
                .any(|id| !regen_core::valid_id(id))
        {
            return Err(Error::invalid("model_output", "result disposition/limits"));
        }
        for diagnostic in &result.diagnostics {
            diagnostic.validate()?;
        }
        if evaluated.disposition != Disposition::Completed {
            return Ok((result, evaluated));
        }
        for (doc, schema, maximum) in [
            (&result.state, &model.state_schema, limits.state_bytes),
            (
                &result.projection,
                &model.projection_schema,
                limits.projection_bytes,
            ),
            (
                &result.snapshot,
                &model.snapshot_schema,
                limits.snapshot_bytes,
            ),
        ] {
            if let Some(doc) = doc {
                doc.artifact.validate()?;
                if &doc.schema != schema || doc.artifact.len() > maximum as u64 {
                    return Err(Error::invalid("model_output", "output schema/size differs"));
                }
                let source = if doc.artifact.id() == state.artifact.id() {
                    if !doc.artifact.with_view(|v| state.artifact.matches(v)) {
                        return Err(Error::invalid("model_output", "changed input reference"));
                    }
                    bytes
                } else if let Some((prior, bytes)) =
                    prior_snapshot.filter(|(prior, _)| prior.artifact.id() == doc.artifact.id())
                {
                    if !doc.artifact.with_view(|v| prior.artifact.matches(v)) {
                        return Err(Error::invalid("model_output", "changed prior reference"));
                    }
                    bytes
                } else {
                    let out = evaluated
                        .outputs
                        .iter()
                        .find(|o| o.artifact.id() == doc.artifact.id())
                        .ok_or_else(|| {
                            Error::invalid("model_output", "referenced output missing")
                        })?;
                    if !doc.artifact.with_view(|v| out.artifact.matches(v)) {
                        return Err(Error::invalid("model_output", "output inventory differs"));
                    }
                    out.bytes.as_slice()
                };
                doc.artifact.verify(source)?;
            }
        }
        Ok((result, evaluated))
    }
    /// Project the exact captured state without changing it.
    pub fn project(
        &self,
        model: &wire::Identity,
        state: (&wire::Document, &[u8]),
        limits: &Limits,
        budget: &Budget<'_>,
    ) -> Result<ObservedModelOutput> {
        self.observe(
            model,
            ModelInputs {
                state,
                command: None,
                prior_snapshot: None,
            },
            regen_state::contracts::ModelCallOperation::Project,
            limits,
            budget,
        )
    }

    /// Evaluate a real snapshot command, optionally extending an exact prior collection.
    /// This does not select, apply, or persist authored state.
    /// The prior document is a call input: its ID must not alias an output declaration
    /// or resource. Explicitly capture retained output bytes under a caller-owned input
    /// ID before reusing them. A no-op preserves that exact supplied input document.
    pub fn snapshot(
        &self,
        model: &wire::Identity,
        state: (&wire::Document, &[u8]),
        command: (&wire::Document, &[u8]),
        prior_snapshot: Option<(&wire::Document, &[u8])>,
        limits: &Limits,
        budget: &Budget<'_>,
    ) -> Result<ObservedModelOutput> {
        self.observe(
            model,
            ModelInputs {
                state,
                command: Some(command),
                prior_snapshot,
            },
            regen_state::contracts::ModelCallOperation::Snapshot,
            limits,
            budget,
        )
    }

    fn observe(
        &self,
        model: &wire::Identity,
        inputs: ModelInputs<'_>,
        operation: regen_state::contracts::ModelCallOperation,
        limits: &Limits,
        budget: &Budget<'_>,
    ) -> Result<ObservedModelOutput> {
        let ModelInputs {
            state,
            prior_snapshot,
            ..
        } = inputs;
        let (result, mut evaluated) = self.call(model, inputs, operation, limits, budget)?;
        if result.disposition != Disposition::Completed {
            return Err(Error::new(
                result.disposition,
                "model_output",
                "read operation did not complete",
            ));
        }
        if result.semantic_changed
            || result.state.as_ref().is_none_or(|output| {
                output.schema != state.0.schema
                    || !output.artifact.with_view(|a| state.0.artifact.matches(a))
            })
        {
            return Err(Error::invalid(
                "model_output",
                "read operation cannot mutate state",
            ));
        }
        let document = match operation {
            regen_state::contracts::ModelCallOperation::Project => result.projection,
            regen_state::contracts::ModelCallOperation::Snapshot => result.snapshot,
            _ => unreachable!(),
        }
        .ok_or_else(|| Error::invalid("model_output", "requested output missing"))?;
        let bytes = if let Some(index) = evaluated
            .outputs
            .iter()
            .position(|output| output.artifact.id() == document.artifact.id())
        {
            evaluated.outputs.swap_remove(index).bytes
        } else if let Some((_, bytes)) = prior_snapshot.filter(|(prior, _)| {
            document.artifact.with_view(|a| prior.artifact.matches(a))
                && document.schema == prior.schema
        }) {
            // A borrowed retained input needs one owning copy; emitted buffers are moved.
            bytes.to_vec()
        } else {
            return Err(Error::invalid(
                "model_output",
                "requested emitted output missing",
            ));
        };
        budget.check()?;
        Ok(ObservedModelOutput { document, bytes })
    }
    pub(crate) fn validate(
        &self,
        model: &wire::Identity,
        state: &wire::Document,
        bytes: &[u8],
        limits: &Limits,
        budget: &Budget<'_>,
    ) -> Result<()> {
        let (result, _) = self.call(
            model,
            ModelInputs {
                state: (state, bytes),
                command: None,
                prior_snapshot: None,
            },
            regen_state::contracts::ModelCallOperation::Validate,
            limits,
            budget,
        )?;
        if result.disposition != Disposition::Completed {
            return Err(Error::new(
                result.disposition,
                "invalid_state",
                "selected model rejected current state",
            ));
        }
        if result.semantic_changed
            || result
                .state
                .as_ref()
                .is_none_or(|s| s.artifact.digest() != state.artifact.digest())
        {
            return Err(Error::invalid(
                "model_output",
                "validation cannot mutate state",
            ));
        }
        Ok(())
    }
    pub(crate) fn reduce(
        &self,
        model: &wire::Identity,
        (state, bytes): (&wire::Document, &[u8]),
        command: (&wire::Document, &[u8]),
        limits: &Limits,
        budget: &Budget<'_>,
    ) -> Result<Reduction> {
        let (result, mut evaluated) = self.call(
            model,
            ModelInputs {
                state: (state, bytes),
                command: Some(command),
                prior_snapshot: None,
            },
            regen_state::contracts::ModelCallOperation::Reduce,
            limits,
            budget,
        )?;
        if result.disposition != Disposition::Completed {
            return Ok(Reduction {
                state: None,
                outcome: Outcome::Rejected(regen_state::store::StateRejection {
                    kind: regen_state::store::RejectedKind::Value,
                    code: regen_state::store::RejectionCode::InvalidCommand,
                    diagnostics: result.diagnostics,
                }),
            });
        }
        let output = result.state.ok_or_else(|| {
            Error::invalid("model_output", "reduce must retain a state reference")
        })?;
        if output.artifact.digest() == state.artifact.digest() {
            if result.semantic_changed {
                return Err(Error::invalid(
                    "model_output",
                    "semantic mutation without changed current state",
                ));
            }
            return Ok(Reduction {
                state: None,
                outcome: Outcome::Applied(false),
            });
        }
        let index = evaluated
            .outputs
            .iter()
            .position(|o| o.artifact.id() == output.artifact.id())
            .ok_or_else(|| Error::invalid("model_output", "new state missing"))?;
        let emitted = evaluated.outputs.swap_remove(index);
        // Validate the proposed exact bytes with the SAME registered model, using a new input
        // occurrence so a declared output cannot alias an input in the validation invocation.
        let proposed = capture(
            "host-proposed-state",
            &model.state_schema,
            output.artifact.media_type(),
            &emitted.bytes,
        )?;
        self.validate(model, &proposed, &emitted.bytes, limits, budget)?;
        Ok(Reduction {
            state: Some((output, emitted.bytes)),
            outcome: Outcome::Applied(result.semantic_changed),
        })
    }
}
