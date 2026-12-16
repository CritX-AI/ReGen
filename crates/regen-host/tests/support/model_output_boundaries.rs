// SPDX-License-Identifier: Apache-2.0
//! Deliberately corrupted provider reports exercise native output admission, not a model fallback.
use super::{prepared, support};
use regen_core::{ArtifactReader, Cancellation, OutputSink, SinkError, StreamHandle};
use regen_host::{
    Limits,
    model::{self, Models},
    time::{Budget, SystemClock},
};
use regen_state::{Observations, Registry, contracts::*, example, wire};

#[derive(Clone, Copy)]
enum Corruption {
    SemanticMutation,
    ChangedStateReference,
    MissingProjection,
    WrongProjectionSchema,
    MissingReferencedOutput,
}
struct CorruptReport<'a> {
    inner: example::TwoChannel<'a>,
    corruption: Corruption,
}
struct ReportSink<'a> {
    target: &'a mut dyn OutputSink,
    corruption: Corruption,
    report: Option<StreamHandle>,
    bytes: Vec<u8>,
}
impl OutputSink for ReportSink<'_> {
    fn begin(&mut self, declaration: &OutputDeclaration<'_>) -> Result<StreamHandle, SinkError> {
        let stream = self.target.begin(declaration)?;
        if declaration.role.0 == "model-result" {
            self.report = Some(stream);
        }
        Ok(stream)
    }
    fn write(&mut self, stream: StreamHandle, bytes: &[u8]) -> Result<(), SinkError> {
        if self.report == Some(stream) {
            self.bytes.extend_from_slice(bytes);
            Ok(())
        } else {
            self.target.write(stream, bytes)
        }
    }
    fn end(&mut self, stream: StreamHandle) -> Result<(), SinkError> {
        if self.report == Some(stream) {
            let mut value: serde_json::Value = serde_json::from_slice(&self.bytes).unwrap();
            match self.corruption {
                Corruption::SemanticMutation => value["semantic_changed"] = true.into(),
                Corruption::ChangedStateReference => {
                    value["state"]["artifact"]["id"] = "different-state".into()
                }
                Corruption::MissingProjection => value["projection"] = serde_json::Value::Null,
                Corruption::WrongProjectionSchema => {
                    value["projection"]["schema"] = value["state"]["schema"].clone()
                }
                Corruption::MissingReferencedOutput => {
                    value["projection"]["artifact"]["id"] = "not-emitted".into()
                }
            }
            self.target
                .write(stream, &regen_state::metadata_json(&value).unwrap())?;
            self.report = None;
        }
        self.target.end(stream)
    }
    fn diagnostic(&mut self, diagnostic: &Diagnostic<'_>) -> Result<(), SinkError> {
        self.target.diagnostic(diagnostic)
    }
}
impl PureModel for CorruptReport<'_> {
    fn identity(&self) -> &ModelIdentity<'_> {
        self.inner.identity()
    }
    fn evaluate(
        &self,
        call: &ModelCall<'_>,
        reader: &dyn ArtifactReader,
        cancel: &dyn Cancellation,
        sink: &mut dyn OutputSink,
    ) -> Disposition {
        let mut sink = ReportSink {
            target: sink,
            corruption: self.corruption,
            report: None,
            bytes: Vec::new(),
        };
        self.inner.evaluate(call, reader, cancel, &mut sink)
    }
}

#[test]
fn completed_does_not_admit_mutation_missing_or_mismatched_referenced_projection() {
    let mut prepared = prepared();
    let source = [
        include_bytes!("model_output_boundaries.rs").as_slice(),
        include_bytes!("../../../regen-state/src/example.rs").as_slice(),
    ]
    .concat();
    prepared.identity.source = Some(wire::BytesIdentity::capture(&source));
    let native = support::read_observation(&std::env::current_exe().unwrap(), 268_435_456).unwrap();
    let observations = Observations {
        model: example::MODEL,
        state_schema: example::STATE_SCHEMA,
        command_schema: example::COMMAND_SCHEMA,
        projection_schema: example::PROJECTION_SCHEMA,
        snapshot_schema: example::SNAPSHOT_SCHEMA,
        source: &source,
        toolchain: include_bytes!("../../../../rust-toolchain.toml"),
        native_provider: &native,
        wasm_module: None,
        numeric_policy: example::NUMERIC,
        dependency_inventory: include_bytes!("../../../../Cargo.lock"),
    };
    prepared
        .identity
        .with_view(|identity| {
            for corruption in [
                Corruption::SemanticMutation,
                Corruption::ChangedStateReference,
                Corruption::MissingProjection,
                Corruption::WrongProjectionSchema,
                Corruption::MissingReferencedOutput,
            ] {
                let provider = CorruptReport {
                    inner: example::TwoChannel::new(identity).unwrap(),
                    corruption,
                };
                let mut registry = Registry::default();
                registry.register(&provider, &observations).unwrap();
                let models = Models {
                    registry: &registry,
                    resources: &prepared.resources,
                    reader: &prepared.reader,
                };
                let state_bytes = regen_state::metadata_json(&example::State::default()).unwrap();
                let state =
                    model::document("read-state", &prepared.identity.state_schema, &state_bytes)
                        .unwrap();
                let clock = SystemClock::default();
                let budget = Budget::new(&clock, &regen_core::NeverCancel, 5000, 2000).unwrap();
                assert!(
                    models
                        .project(
                            &prepared.identity,
                            (&state, &state_bytes),
                            &Limits::default(),
                            &budget
                        )
                        .is_err()
                );
            }
        })
        .unwrap();
}
