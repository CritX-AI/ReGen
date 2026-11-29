// SPDX-License-Identifier: Apache-2.0
//! Internal grammar workers use the ordinary shared registered launch/custody
//! implementation. This module adds no registry, shell, installer or confinement.
use crate::*;
use regen_build::executable::{RawInvocation, RawProcessResult, Registration};
use std::time::Instant;
mod memory;
use memory::{Retention, serialized};
pub mod control_css;
mod wire;

pub struct NativeEngine {
    family: Language,
    registrations: Vec<Registration>,
    identity: String,
}
impl NativeEngine {
    /// Registrations are ordinary host records. Sass uses ordered [Sass, CSS/JS]
    /// workers; CSS/JS uses one esbuild worker. The entire ordered set is bound.
    pub fn new(
        family: Language,
        registrations: Vec<Registration>,
        expected_identity: &str,
    ) -> Result<Self> {
        let expected = match family {
            Language::Copy => {
                return Err(Error::invalid(
                    "native_family",
                    "opaque bytes have no native worker",
                ));
            }
            Language::Css | Language::Javascript => 1,
            Language::Scss | Language::Sass => 2,
        };
        if registrations.len() != expected {
            return Err(Error::invalid(
                "native_workers",
                "exact selected grammar worker set is required; no fallback",
            ));
        }
        let bytes = serde_json::to_vec(&registrations)
            .map_err(|e| Error::invalid("native_identity", e.to_string()))?;
        let identity = regen_core::sha256(&bytes);
        if identity != expected_identity {
            return Err(Error::invalid(
                "native_identity",
                "ordered ordinary registration byte binding differs",
            ));
        }
        Ok(Self {
            family,
            registrations,
            identity,
        })
    }
}
impl Engine for NativeEngine {
    fn closure_sha256(&self) -> &str {
        &self.identity
    }
    fn start<'a>(
        &'a self,
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
    ) -> Result<Box<dyn EngineSession + 'a>> {
        let started = Instant::now();
        let raw = match self.registrations.as_slice() {
            [worker] => RawInvocation::open(worker, limits, cancel)?,
            [sass, css] => RawInvocation::open_workers(&[sass, css], limits, cancel)?,
            _ => {
                return Err(Error::invalid(
                    "native_workers",
                    "invalid fixed grammar worker population",
                ));
            }
        };
        let retention = Retention::new(limits.memory_bytes / 2);
        retention.admit(std::mem::size_of::<NativeSession<'_>>() as u64)?;
        Ok(Box::new(NativeSession {
            family: self.family,
            raw,
            limits,
            cancel,
            started,
            retention,
            retained_responses: Vec::new(),
            retained_results: Vec::new(),
            calls: 0,
            failure: None,
        }))
    }
}
#[derive(Serialize)]
struct RetainedResponse {
    worker: usize,
    reason: &'static str,
    exit_code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}
impl RetainedResponse {
    fn stderr(worker: usize, response: RawProcessResult) -> Option<Self> {
        if response.stderr.is_empty() {
            None
        } else {
            Some(Self {
                worker,
                reason: "native_stderr",
                exit_code: response.exit_code,
                stdout: Vec::new(),
                stderr: response.stderr,
            })
        }
    }
}
struct NativeSession<'a> {
    family: Language,
    raw: RawInvocation<'a>,
    limits: &'a Limits,
    cancel: &'a dyn Cancellation,
    started: Instant,
    retention: Retention,
    retained_responses: Vec<RetainedResponse>,
    retained_results: Vec<NativeResult>,
    calls: usize,
    failure: Option<Error>,
}
impl NativeSession<'_> {
    fn reject_response(
        &mut self,
        worker: usize,
        response: RawProcessResult,
        error: Error,
    ) -> Error {
        // A slot and both raw buffer realloc peaks were admitted before launch.
        self.retained_responses.push(RetainedResponse {
            worker,
            reason: error.code,
            exit_code: response.exit_code,
            stdout: response.stdout,
            stderr: response.stderr,
        });
        error
    }
    fn hold_failure(&mut self, error: Error) {
        if self.failure.is_none() {
            self.failure = Some(error);
        }
    }
    fn merge(&mut self, result: &mut NativeResult, child: NativeResult) -> Result<()> {
        let admission = (|| {
            self.retention
                .vector(&mut result.events, child.events.len())?;
            self.retention
                .vector(&mut result.imports, child.imports.len())?;
            Ok(())
        })();
        if let Err(error) = admission {
            self.retained_results.push(child);
            return Err(error);
        }
        result.events.extend(child.events);
        result.imports.extend(child.imports);
        Ok(())
    }
    fn evaluate_inner(&mut self, request: &NativeRequest<'_>) -> Result<NativeResult> {
        let limits = self.limits;
        let cancel = self.cancel;
        check_deadline(limits, cancel, self.started)?;
        let worker = match (self.family, request.language) {
            (_, Language::Copy) => {
                return Err(Error::invalid(
                    "native_language",
                    "opaque bytes have no native grammar",
                ));
            }
            (Language::Scss | Language::Sass, Language::Css | Language::Javascript) => 1,
            (Language::Scss | Language::Sass, Language::Scss | Language::Sass) => 0,
            (Language::Css | Language::Javascript, Language::Css | Language::Javascript) => 0,
            _ => {
                return Err(Error::missing(
                    "exact selected grammar worker is unavailable; no fallback",
                ));
            }
        };
        // Cumulative admission also covers the destination during moving realloc.
        // Reserve one possible rejected response and recursive prefix per call.
        self.calls = self
            .calls
            .checked_add(1)
            .ok_or_else(|| Error::limit("native call count"))?;
        let response_slots = self.calls - self.retained_responses.len();
        let result_slots = self.calls - self.retained_results.len();
        self.retention
            .vector(&mut self.retained_responses, response_slots)?;
        self.retention
            .vector(&mut self.retained_results, result_slots)?;
        let bytes = serialized(
            request,
            limits
                .input_resource_bytes
                .min(limits.stream_bytes)
                .min(limits.memory_bytes / 4),
            cancel,
            Some(&self.retention),
        )?;
        check_deadline(limits, cancel, self.started)?;
        let share = self.retention.remaining() / 8;
        let output_maximum = limits
            .report_bytes
            .min(limits.stream_bytes)
            .min(limits.output_bytes)
            .min(limits.memory_bytes / 8)
            .min(share);
        let stderr_maximum = limits.stderr_bytes.min(limits.memory_bytes / 8).min(share);
        // Shared read_once caps each requested Vec capacity at its stream max.
        // Old+new buffers can coexist on realloc, so charge twice their maxima,
        // plus the shared worker's fixed 65,536-byte pipe scratch buffer.
        let raw_peak = output_maximum
            .checked_add(stderr_maximum)
            .and_then(|n| n.checked_mul(2))
            .and_then(|n| n.checked_add(65_536))
            .ok_or_else(|| Error::limit("native raw buffer peak"))?;
        if output_maximum == 0 {
            return Err(Error::limit("native remaining response allowance"));
        }
        self.retention.admit(raw_peak)?;
        let response = self
            .raw
            .run_worker(worker, &bytes, output_maximum, stderr_maximum)?;
        drop(bytes);
        if !response.completed {
            return Err(self.reject_response(worker,response,Error::new(Disposition::ProviderError,"native_exit","native grammar worker failed; captured response retained in execution evidence")));
        }
        let mut result = match wire::decode(&response.stdout, limits, cancel, &self.retention) {
            Ok(result) => result,
            Err(error) => return Err(self.reject_response(worker, response, error)),
        };
        if result.format != "regen.asset-native-result/1"
            || result.events.len() as u64 > limits.units
            || result.diagnostics.len() as u64 > limits.diagnostics
            || result.output.len() as u64 > limits.output_bytes
            || result.events.iter().any(|e| {
                e.path.len() != e.path_encodings.len()
                    || !encoding(&e.value_encoding)
                    || e.path_encodings.iter().any(|v| !encoding(v))
            })
            || !encoding(&result.output_encoding)
            || result
                .imports
                .iter()
                .any(|i| !encoding(&i.request_encoding))
            || result
                .dependency_fragments
                .iter()
                .any(|f| !encoding(&f.css_encoding))
        {
            return Err(self.reject_response(
                worker,
                response,
                Error::new(
                    Disposition::ProviderError,
                    "native_result",
                    "native result identity/count/encoding differs",
                ),
            ));
        }
        // Successful stdout has exactly one decoded representation. Stderr alone
        // is moved to evidence; never retain a second copy of successful stdout.
        if let Some(response) = RetainedResponse::stderr(worker, response) {
            self.retained_responses.push(response);
        }
        let post = (|| -> Result<()> {
            let invalid_owner = result.events.iter().any(|event| {
                !event.artifact.as_deref().is_some_and(|a| {
                    a == request.path || request.resources.iter().any(|r| r.path == a)
                })
            });
            if invalid_owner {
                return Err(Error::new(
                    Disposition::ProviderError,
                    "native_owner",
                    "explicit admitted source owner is absent",
                ));
            }
            for import in &mut result.imports {
                if import.language.is_none() {
                    import.language = Some(request.language);
                }
            }
            if result.disposition != Disposition::Completed {
                return Ok(());
            }
            if !result.dependency_fragments.is_empty() {
                // Import rules precede other CSS, stably, without sorting scratch
                // or mutating the original native fragment evidence population.
                let length = result
                    .dependency_fragments
                    .iter()
                    .try_fold(0usize, |n, f| {
                        n.checked_add(decoded_length(&f.css, &f.css_encoding)?)
                            .and_then(|n| n.checked_add(1))
                            .ok_or_else(|| Error::limit("Sass dependency fragment bytes"))
                    })?;
                self.retention.admit(length as u64)?;
                let mut css = String::new();
                css.try_reserve_exact(length)
                    .map_err(|_| Error::limit("Sass dependency fragment allocation"))?;
                let mut ranges = Vec::new();
                self.retention
                    .vector(&mut ranges, result.dependency_fragments.len())?;
                for fragment in result
                    .dependency_fragments
                    .iter()
                    .filter(|f| f.import_rule)
                    .chain(
                        result
                            .dependency_fragments
                            .iter()
                            .filter(|f| !f.import_rule),
                    )
                {
                    if fragment.css_encoding != "text" {
                        self.retention
                            .admit(decoded_length(&fragment.css, &fragment.css_encoding)? as u64)?;
                    }
                    let decoded = decode_text(&fragment.css, &fragment.css_encoding)?;
                    let start = css.len();
                    css.push_str(&decoded);
                    ranges.push((start, css.len(), fragment));
                    css.push('\n');
                }
                let available = limits.units.saturating_sub(result.events.len() as u64);
                if available == 0 {
                    return Err(Error::limit("native fragment observation population"));
                }
                let fragment_request = NativeRequest {
                    format: "regen.asset-native/1",
                    language: Language::Css,
                    mode: "stylesheet",
                    path: "@dependency-fragments",
                    source: &css,
                    transform: false,
                    minify: false,
                    maximum_units: request.maximum_units.min(available),
                    resources: &[],
                };
                let mut parsed = self.evaluate(&fragment_request)?;
                if let Some(error) = &self.failure {
                    let error = copy_error(error);
                    self.retained_results.push(parsed);
                    return Err(error);
                }
                let rewrite = (|| -> Result<()> {
                    for import in &mut parsed.imports {
                        let start = import
                            .start
                            .ok_or_else(|| Error::missing("unlocated CSS dependency fragment"))?;
                        let fragment = ranges
                            .iter()
                            .find(|(a, b, _)| *a <= start && start < *b)
                            .ok_or_else(|| {
                                Error::invalid(
                                    "native_fragment",
                                    "CSS import has no native Sass source fragment",
                                )
                            })?
                            .2;
                        import.start = Some(fragment.start);
                        import.end = Some(fragment.end);
                        import.artifact = Some(self.retention.string(&fragment.artifact)?);
                        import.kind = self.retention.string("sass-css-source-import")?;
                    }
                    Ok(())
                })();
                if let Err(error) = rewrite {
                    self.retained_results.push(parsed);
                    return Err(error);
                }
                self.merge(&mut result, parsed)?;
                if let Some(error) = &self.failure {
                    return Err(copy_error(error));
                }
            }
            if request.transform {
                let language = if matches!(request.language, Language::Scss | Language::Sass) {
                    Language::Css
                } else {
                    request.language
                };
                let decoded = result.decoded_output()?;
                let available = limits.units.saturating_sub(result.events.len() as u64);
                if available == 0 {
                    return Err(Error::limit("native output observation population"));
                }
                let output_request = NativeRequest {
                    format: "regen.asset-native/1",
                    language,
                    mode: if language == Language::Javascript {
                        request.mode
                    } else {
                        "stylesheet"
                    },
                    path: "@output",
                    source: &decoded,
                    transform: false,
                    minify: false,
                    maximum_units: request.maximum_units.min(available),
                    resources: &[],
                };
                let mut output = self.evaluate(&output_request)?;
                if let Some(error) = &self.failure {
                    let error = copy_error(error);
                    self.retained_results.push(output);
                    return Err(error);
                }
                // Event ownership was already validated against @output. Only
                // missing/different import owners need another owned string.
                let rewrite = (|| -> Result<()> {
                    for import in &mut output.imports {
                        if import.artifact.as_deref() != Some("@output") {
                            import.artifact = Some(self.retention.string("@output")?);
                        }
                        import.kind = self.retention.string("generated-output-import")?;
                    }
                    Ok(())
                })();
                if let Err(error) = rewrite {
                    self.retained_results.push(output);
                    return Err(error);
                }
                if result.events.len().saturating_add(output.events.len()) as u64 > limits.units {
                    self.retained_results.push(output);
                    return Err(Error::limit("native source/output observation units"));
                }
                drop(decoded);
                self.merge(&mut result, output)?;
                if let Some(error) = &self.failure {
                    return Err(copy_error(error));
                }
            }
            check_deadline(limits, cancel, self.started)
        })();
        if let Err(error) = post {
            self.hold_failure(error);
            result.disposition = self.failure.as_ref().expect("held failure").disposition;
        }
        Ok(result)
    }
}
impl EngineSession for NativeSession<'_> {
    fn failure(&self) -> Option<&Error> {
        self.failure.as_ref()
    }
    fn retained_results(&self) -> &[NativeResult] {
        &self.retained_results
    }
    fn evidence(&self, maximum: u64, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        struct Evidence<'a> {
            custody: &'a regen_build::executable::RawCustodyObservation,
            processes: &'a [regen_build::executable::RawProcessObservation],
            retained_responses: &'a [RetainedResponse],
        }
        // A separate memory/8 failure-drain workspace is protected from ordinary
        // retention exhaustion; held data only, no source read or native call.
        serialized(
            &Evidence {
                custody: self.raw.custody(),
                processes: self.raw.observations(),
                retained_responses: &self.retained_responses,
            },
            maximum.min(self.limits.memory_bytes / 8),
            cancel,
            None,
        )
    }
    fn evaluate(&mut self, request: &NativeRequest<'_>) -> Result<NativeResult> {
        if let Some(error) = &self.failure {
            return Err(copy_error(error));
        }
        match self.evaluate_inner(request) {
            Ok(result) => {
                if result.disposition != Disposition::Completed && self.failure.is_none() {
                    self.hold_failure(Error::new(
                        result.disposition,
                        "asset_native",
                        "native grammar rejected; exact diagnostics retained in the native result",
                    ));
                }
                Ok(result)
            }
            Err(error) => {
                self.hold_failure(error);
                Err(copy_error(self.failure.as_ref().expect("held failure")))
            }
        }
    }
}
fn encoding(value: &str) -> bool {
    matches!(value, "text" | "utf8-bytes-hex" | "utf16-code-units-hex")
}
fn check_deadline(limits: &Limits, cancel: &dyn Cancellation, started: Instant) -> Result<()> {
    cancelled(cancel)?;
    if started.elapsed().as_millis() >= u128::from(limits.wall_ms) {
        return Err(Error::new(
            Disposition::Timeout,
            "native_deadline",
            "complete native operation deadline includes custody and every grammar worker",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn successful_stderr_retention_never_duplicates_stdout() {
        let response = RawProcessResult {
            stdout: b"already decoded native result".to_vec(),
            stderr: b"exact stderr\0bytes".to_vec(),
            exit_code: Some(0),
            completed: true,
        };
        let retained = RetainedResponse::stderr(1, response).unwrap();
        assert!(retained.stdout.is_empty());
        assert_eq!(retained.stderr, b"exact stderr\0bytes");
        assert_eq!(retained.worker, 1);
        assert_eq!(retained.exit_code, Some(0));
        assert!(
            RetainedResponse::stderr(
                0,
                RawProcessResult {
                    stdout: b"decoded".to_vec(),
                    stderr: vec![],
                    exit_code: Some(0),
                    completed: true
                }
            )
            .is_none()
        );
    }
}
