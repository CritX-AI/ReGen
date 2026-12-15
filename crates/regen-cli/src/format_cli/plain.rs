// SPDX-License-Identifier: Apache-2.0
//! Convert an opened source into a private file. Only installation needs the result's digest.
use super::*;
use regen_core::Cancellation;
use regen_formats::source::{Budget, Holding};
use std::{fs::File, io::Read};

pub(super) struct Product<'a> {
    pub route: Route,
    pub destination: &'a str,
}

fn file_error(error: io::Error) -> Error {
    Error::invalid("host_io", error.to_string())
}

impl Product<'_> {
    fn tree(
        &self,
        file: &mut File,
        length: u64,
        bound: &regen_formats::Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let ceilings = Holding::Tree.ceilings(RunPath::Plain, limits);
        if let Some(ceiling) = ceilings.input {
            ceiling.admit(length, "input bytes")?;
        }
        let size = usize::try_from(length).map_err(|error| Error::limit(error.to_string()))?;
        // Readers account for the borrowed input in their own working budgets. Admit its initial allocation too.
        Budget::new(limits, cancel, length)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|error| Error::limit(error.to_string()))?;
        file.take(length)
            .read_to_end(&mut bytes)
            .map_err(file_error)?;
        let mut extra = [0];
        if bytes.len() != size || file.read(&mut extra).map_err(file_error)? != 0 {
            return Err(Error::invalid(
                "changed_source",
                "input length changed while reading; run again with a stable input file",
            ));
        }
        let (mode, source, target) = self.route.key();
        let converted = regen_formats::convert_plain(
            mode,
            source,
            target,
            &bytes,
            bound,
            limits,
            cancel,
            final_newline(source, target),
        )?;
        drop(bytes);
        if let Some(ceiling) = ceilings.staging {
            ceiling.admit(converted.len() as u64, "converted output bytes")?;
        }
        Ok(converted)
    }

    pub(super) fn install(
        &self,
        root: &HostRoot,
        args: &Args,
        bound: &BoundResources,
        limits: &Limits,
    ) -> Result<Result<(Value, build::host::InstallObservation)>> {
        let path = Path::new(args.get("--input")?);
        let mut file = root.open_regular_no_follow(path)?;
        let before = file.metadata().map_err(file_error)?;
        let (_, source, target) = self.route.key();
        let ctx = bound.context([Some(source), Some(target)]);
        #[cfg(feature = "sql")]
        let codec = sql::Codec {
            sort_in: Some(std::env::temp_dir()),
            ..Default::default()
        };
        #[cfg(feature = "sql")]
        let ctx = regen_formats::Context {
            sql: regen_formats::sql::Context {
                codec: Some(&codec),
                ..ctx.sql
            },
            ..ctx
        };
        let _ = regen_formats::source::take_refusal();
        let _ = regen_formats::source::take_refused_admission();
        let mut completed = false;
        #[cfg(feature = "imports")]
        let interrupt = interrupt::command()?;
        #[cfg(feature = "imports")]
        let cancel = &interrupt;
        #[cfg(not(feature = "imports"))]
        let cancel = &NeverCancel;
        #[cfg(test)]
        EVALUATIONS.set(EVALUATIONS.get() + 1);
        let output = args.get("--output")?;
        let staged = (|| {
            #[cfg(any(feature = "sql", feature = "jsonl"))]
            let plain = self.route.plain();
            #[cfg(feature = "sql")]
            if let Some(Plain::SqlSort) = plain {
                use regen_formats::sql::Codec as _;
                return codec.convert_stream(
                    self.route.key(),
                    (&mut file, before.len()),
                    ctx.sql.options,
                    limits,
                    cancel,
                    |file, emit| {
                        root.install_stream(
                            output,
                            self.destination,
                            limits,
                            &Interruption,
                            cancel,
                            |writer| {
                                emit(writer)?;
                                root.verify_read(path, file, &before)?;
                                completed = true;
                                Ok(())
                            },
                        )
                    },
                );
            }
            #[cfg(feature = "jsonl")]
            if let Some(Plain::Records(route)) = plain {
                return root.install_stream(output, self.destination, limits, &Interruption, cancel, |writer| {
                    let streamed = route.convert(io::BufReader::new(&mut file), writer, true, limits, cancel)?;
                    if streamed.input_bytes != before.len() {
                        return Err(Error::invalid("changed_source", "input length changed while streaming; run again with a stable input file"));
                    }
                    root.verify_read(path, &file, &before)?;
                    completed = true;
                    Ok(())
                });
            }
            let bytes = match self.tree(&mut file, before.len(), &ctx, limits, cancel) {
                Ok(bytes) => bytes,
                Err(error) => return Ok(Err(error)),
            };
            if let Err(error) = root.verify_read(path, &file, &before) {
                return Ok(Err(error));
            }
            completed = true;
            root.install_converted(
                output,
                self.destination,
                &bytes,
                limits,
                &Interruption,
                cancel,
            )
        })();
        let mut report = json!({"disposition":"completed","transformation":"completed"});
        let (observation, digest, length) = match staged {
            Ok(Ok(product)) => product,
            Ok(Err(error)) if error.code == "changed_source" => return Err(error),
            Ok(Err(error)) => return Ok(Err(error)),
            Err(error) if error.disposition == Disposition::LimitExceeded => {
                return Err(error.in_phase(regen_core::contracts::DiagnosticPhase::Installation));
            }
            Err(error) => {
                if !completed {
                    set(
                        &mut report,
                        "disposition",
                        json!(disposition_name(error.disposition)),
                    );
                    set(&mut report, "transformation", json!("not_accepted"));
                }
                return Ok(Ok((report, installation(Err(error)))));
            }
        };
        self.report(&mut report, args, limits, length, &digest)?;
        #[cfg(feature = "sql")]
        if let Some(summary) = codec.summary.take()
            && let Some(convenience) = report.get_mut("convenience")
        {
            set(
                convenience,
                "losses",
                json!("See sql.omitted, sql.excluded and sql.rules for this input."),
            );
            set(convenience, "sql", summary);
        }
        Ok(Ok((report, observation)))
    }

    pub(super) fn report(
        &self,
        report: &mut Value,
        args: &Args,
        limits: &Limits,
        length: u64,
        digest: &str,
    ) -> Result<()> {
        describe(
            self.route.key(),
            self.destination,
            report,
            args,
            limits,
            length,
            digest,
        )
    }
}

pub(super) fn describe(
    (mode, source, target): (&str, Profile, Profile),
    destination: &str,
    report: &mut Value,
    args: &Args,
    limits: &Limits,
    length: u64,
    digest: &str,
) -> Result<()> {
    let request = args
        .values
        .get("--request")
        .cloned()
        .unwrap_or_else(|| format!("format-{digest}"));
    let profile = data_profile(target)?;
    let artifact = json!({"id":"result","role":"primary","media_type":media(target),"profile":profile,"bytes":length,"sha256":digest,"display_name":null});
    set(
        report,
        "inventory",
        json!({"format":"regen.outputs/1","request_id":request,"entries":[{"artifact":artifact,"kind":"primary_required"}],"inverse_mode":"primary_output_only","disclosure_state":"unknown","disclosures":[],"source_carrying_codec":false}),
    );
    let losses = if mode == "chain" {
        Cow::Borrowed(
            "Each step applies its own conversion rules. See chain.steps for the modes and chain.resources for the selected policies.",
        )
    } else {
        loss_summary(mode, source, target)
    };
    let mut convenience = json!({"request_id":request, "configuration":{"profile":profile,"unsupported":"reject","final_newline":final_newline(source, target)}, "destination":destination, "source_format":source.id(), "target_format":target.id(), "conversion":mode, "losses":losses, "assurance_scope":"format_validity; no independent semantic-equivalence qualification"});
    if mode == "commonmark-to-html-checked" {
        set(
            &mut convenience,
            "losses",
            json!(
                "Markdown spelling is not preserved. Raw HTML and link destinations pass through without sanitization."
            ),
        );
        set(
            &mut convenience,
            "assurance_scope",
            json!(
                "Format validity only. If the Markdown is not yours, the result is not safe to open as a page."
            ),
        );
    }
    if let Some(capacity) = stated_capacity(args, limits) {
        set(&mut convenience, "capacity", json!(capacity));
    }
    set(report, "convenience", convenience);
    Ok(())
}

pub(super) fn failure(error: Error, limits: &Limits, args: &Args) -> Result<(Value, u8)> {
    if !args.json {
        notice!("regen: conversion: {}", error.diagnostic_without_advice());
    }
    let (cause, document) = refusal(error, limits, None);
    if !args.json {
        return Err(cause);
    }
    Ok((document, error_code(&cause)))
}

pub(crate) fn refusal(
    error: Error,
    limits: &Limits,
    stage: Option<(usize, &Route)>,
) -> (Error, Value) {
    let refusal = regen_formats::source::take_refusal();
    let admission = regen_formats::source::take_refused_admission();
    let phase = if error.offset.is_some() {
        "input"
    } else {
        regen_core::phase_name(error.phase)
    };
    let mut diagnostic = json!({"code":error.code,"severity":"error","message":bounded_message(&error.message),"phase":phase,"related_ids":[],"spans":[],"units":[]});
    if let Some(start) = error.offset {
        let artifact = match stage {
            Some((index, _)) if index > 0 => Cow::Owned(format!("layer-{index}")),
            _ => Cow::Borrowed("input"),
        };
        set(
            &mut diagnostic,
            "spans",
            json!([{"artifact_id":artifact,"start":start,"end":start}]),
        );
    }
    let mut cause = Error::new(
        error.disposition,
        "provider_operation",
        "compiled provider did not complete",
    )
    .in_phase(regen_core::contracts::DiagnosticPhase::Operation);
    if error.disposition == Disposition::LimitExceeded
        && let Some(prefix) = plain_refusal(limits, &error.message, refusal, admission)
    {
        cause.message.insert_str(0, &prefix);
    }
    if let Some((index, route)) = stage {
        let (mode, from, to) = route.key();
        cause.message = format!(
            "step {} ({} to {}, {mode}): {}",
            index + 1,
            chain::name(from),
            chain::name(to),
            cause.message
        );
    }
    let mut value = error_value(&cause);
    set(
        &mut value,
        "provider_diagnostics",
        json!([{"stage":"provider_operation","node_id":"serialize","diagnostics":[diagnostic]}]),
    );
    (cause, value)
}
