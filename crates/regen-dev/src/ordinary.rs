// SPDX-License-Identifier: Apache-2.0
//! Real ordinary baseline extraction -> explicit opaque HTML acceptance ->
//! selected installation/readback -> watch/status. No fake build receipts.
use crate::watch::{Builder, CapturedSource};
use regen_build::{AcceptedGeneration, DeclarationStorage, ExecutionIdentity, StagingSink};
use regen_core::{BindingStorage, Cancellation, Error, OutputSink, Result, contracts::Limits};
use regen_formats::json::Document;

pub struct OrdinaryBuilder {
    package: regen_build::PackageIdentity,
    descriptor: Vec<u8>,
    runtime: Vec<u8>,
    limits: Limits,
}
impl std::fmt::Debug for OrdinaryBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrdinaryBuilder")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}
impl OrdinaryBuilder {
    pub fn current_executable(limits: Limits) -> Result<Self> {
        let package = regen_build::host::observe_running_package(limits.stream_bytes)?;
        let descriptor = regen_build::json::with_descriptor(&package, |d| {
            regen_build::descriptor_json(d, limits.control_bytes)
        })?;
        let runtime = serde_json::to_vec(&serde_json::json!({"compiled_package_sha256":package.sha256(),"isolation":"trusted_in_process","runtime_custody":"not_independently_qualified"})).map_err(|_| Error::invalid("view_identity", "runtime encoding failed"))?;
        Ok(Self {
            package,
            descriptor,
            runtime,
            limits,
        })
    }
}
impl Builder for OrdinaryBuilder {
    fn build(
        &mut self,
        sources: &[CapturedSource],
        attempt: &str,
        cancellation: &dyn Cancellation,
    ) -> std::result::Result<crate::watch::Built, regen_build::EvaluationFailure> {
        let source = |path: &str| -> Result<&[u8]> {
            sources
                .iter()
                .find(|s| s.path == path)
                .map(|s| s.bytes.as_ref())
                .ok_or_else(|| Error::invalid("view_sources", "missing selected source"))
        };
        let input = source("input.json")?;
        let selection = source("selection.json")?;
        let declaration = source("declaration.json")?;
        if cancellation.is_cancelled() {
            return Err(Error::new(
                regen_core::contracts::Disposition::Cancelled,
                "view_cancelled",
                "cancelled",
            )
            .into());
        }
        let identity = ExecutionIdentity {
            adapter_id: "regen-build",
            version: env!("CARGO_PKG_VERSION"),
            package: &self.package,
            descriptor: &self.descriptor,
            runtime_closure: &self.runtime,
        };
        let extracted = regen_build::baseline::extract_text(
            &Document::parse(input, &self.limits)?,
            &Document::parse(selection, &self.limits)?,
            &Document::parse(declaration, &self.limits)?,
            attempt,
            &identity,
            &self.limits,
        )?;
        let result = (|| -> Result<AcceptedGeneration> {
            let text = extracted
                .generation
                .outputs()
                .first()
                .ok_or_else(|| Error::invalid("view_example", "missing extracted artifact"))?;
            let bytes = text.read_bytes(1_048_576, cancellation)?;
            // The example is intentionally opaque authored HTML, not a protected
            // shell or a second renderer/evaluator. This media change is explicit
            // at native composition, before output acceptance and installation.
            let output = DeclarationStorage::new(
                "page",
                "primary",
                "text/html",
                BindingStorage::new(
                    "asset-inventory-and-opaque-copy",
                    "1.0.0",
                    regen_build::PROFILES_SHA256,
                )?,
                1_048_576,
            )?;
            let declarations = [output];
            let mut sink = StagingSink::new(&declarations, &self.limits)?;
            declarations[0].with_view(|d| -> Result<()> {
                let stream = sink
                    .begin(d)
                    .map_err(|_| Error::invalid("view_sink", "begin failed"))?;
                sink.write(stream, &bytes)
                    .map_err(|_| Error::invalid("view_sink", "write failed"))?;
                sink.end(stream)
                    .map_err(|_| Error::invalid("view_sink", "end failed"))
            })?;
            if cancellation.is_cancelled() {
                return Err(Error::new(
                    regen_core::contracts::Disposition::Cancelled,
                    "view_cancelled",
                    "cancelled",
                ));
            }
            sink.finish(attempt)
        })();
        match result {
            Ok(generation) => Ok(crate::watch::Built {
                generation,
                provider_diagnostics: extracted.provider_diagnostics,
            }),
            Err(error) => Err(regen_build::EvaluationFailure {
                error,
                provider_diagnostics: extracted.provider_diagnostics,
            }),
        }
    }
}
