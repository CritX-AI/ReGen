// SPDX-License-Identifier: Apache-2.0
//! Actual native finite Boolean experiment capture shared by source regressions
//! and the explicit supplied-receipt example. No claimed qualification follows.
use regen_build::{self as build, AcceptedArtifact, verification::*};
use regen_core::{contracts::*, *};
use serde_json::Value;
use std::{cell::Cell, collections::BTreeMap};
#[expect(
    dead_code,
    reason = "J-TEST: shared test support; the receipt fixture uses its setup, not its runners"
)]
#[path = "../../tests/support/assurance.rs"]
mod fixture;

struct Reader<'a> {
    original: &'a dyn ArtifactReader,
    accepted: Vec<&'a AcceptedArtifact>,
    extras: BorrowedReader<'a>,
}
impl ArtifactReader for Reader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        match self.extras.read_at(artifact, offset, buffer) {
            Err(ReadError::UnknownHandle) => (),
            other => return other,
        }
        if let Some(accepted) = self
            .accepted
            .iter()
            .find(|a| a.metadata.id() == artifact.id.0)
        {
            if !accepted.metadata.matches(artifact) {
                return Err(ReadError::ChangedBytes);
            }
            return accepted.read_at(offset, buffer);
        }
        self.original.read_at(artifact, offset, buffer)
    }
}
pub struct Receipt<'a> {
    pub report: &'a [u8],
    pub manifest: &'a [u8],
    pub invocation: &'a [u8],
    pub bindings: Vec<&'a ArtifactStorage>,
    pub reader: &'a dyn ArtifactReader,
    pub calls: &'a Cell<usize>,
}
impl Receipt<'_> {
    pub fn verify(&self) -> Result<VerifiedAssurance<'_>> {
        verify_assurance_json(
            self.report,
            self.manifest,
            self.invocation,
            &self.bindings,
            self.reader,
            &Limits::bounded(),
            &NeverCancel,
        )
    }
    #[cfg(test)]
    pub fn changed_report(&self, value: &Value) -> Result<()> {
        verify_assurance_json(
            &serde_json::to_vec(value).unwrap(),
            self.manifest,
            self.invocation,
            &self.bindings,
            self.reader,
            &Limits::bounded(),
            &NeverCancel,
        )
        .map(|_| ())
    }
}
/// Run the real native SDK experiment once and lend the complete observed byte
/// closure to a consumer. Identity observes this actual executable, not a label.
pub fn capture<T>(inverse: &str, inspect: impl FnOnce(Receipt<'_>) -> Result<T>) -> Result<T> {
    fixture::with_fixture_provider(
        "identity",
        inverse,
        false,
        None,
        |_| {},
        |plan, manifest, original, registry, calls, provider| {
            let evaluation = build::assurance::evaluate_bound(
                plan,
                manifest,
                "boolean-experiment",
                original,
                registry,
                &NeverCancel,
            )?;
            let before = calls.get();
            let report: Value = serde_json::from_slice(evaluation.report_json()).unwrap();
            let invocation = evaluation
                .evidence
                .iter()
                .find(|a| a.metadata.id() == report["invocation"]["id"].as_str().unwrap())
                .unwrap()
                .read_bytes(plan.limits.control_bytes, &NeverCancel)?;
            let package = std::fs::read(std::env::current_exe().unwrap()).unwrap();
            let descriptor =
                build::descriptor_json(provider.descriptor(), plan.limits.control_bytes)?;
            let runtime = b"{\"format\":\"example.boolean.runtime/1\",\"ambient\":false}";
            let profile = BindingStorage::new(
                "asset-inventory-and-opaque-copy",
                "1.0.0",
                build::PROFILES_SHA256,
            )?;
            let extras = [
                (
                    ArtifactStorage::capture(
                        "verification-package",
                        "implementation",
                        "application/octet-stream",
                        profile.clone(),
                        &package,
                    )?,
                    package.as_slice(),
                ),
                (
                    ArtifactStorage::capture(
                        "verification-descriptor",
                        "descriptor",
                        "application/json",
                        profile.clone(),
                        &descriptor,
                    )?,
                    descriptor.as_slice(),
                ),
                (
                    ArtifactStorage::capture(
                        "verification-runtime",
                        "runtime",
                        "application/json",
                        profile,
                        runtime,
                    )?,
                    runtime.as_slice(),
                ),
            ];
            let accepted: Vec<_> = evaluation
                .forward
                .outputs()
                .iter()
                .chain(evaluation.reconstruction.iter().flat_map(|g| g.outputs()))
                .chain(evaluation.evidence.iter())
                .collect();
            let mut metadata = BTreeMap::new();
            for artifact in plan
                .inputs
                .iter()
                .copied()
                .chain(plan.nodes.iter().flat_map(|node| {
                    std::iter::once(node.operation.config.artifact)
                        .chain(node.resources.resources.iter().map(|r| r.artifact))
                }))
            {
                metadata.insert(
                    artifact.id.0.to_owned(),
                    ArtifactStorage::from_view(artifact)?,
                );
            }
            for artifact in &accepted {
                metadata.insert(artifact.metadata.id().to_owned(), artifact.metadata.clone());
            }
            for (artifact, _) in &extras {
                metadata.insert(artifact.id().to_owned(), artifact.clone());
            }
            let mut extra_reader = BorrowedReader::default();
            for (artifact, bytes) in &extras {
                extra_reader.insert(artifact, bytes)?;
            }
            let reader = Reader {
                original,
                accepted,
                extras: extra_reader,
            };
            let result = inspect(Receipt {
                report: evaluation.report_json(),
                manifest,
                invocation: &invocation,
                bindings: metadata.values().collect(),
                reader: &reader,
                calls,
            });
            assert_eq!(
                calls.get(),
                before,
                "receipt inspection reexecuted a provider"
            );
            result
        },
    )
}
#[cfg(test)]
pub fn with_receipt(inverse: &str, inspect: impl FnOnce(Receipt<'_>)) {
    capture(inverse, |receipt| {
        inspect(receipt);
        Ok(())
    })
    .unwrap();
}
