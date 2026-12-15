// SPDX-License-Identifier: Apache-2.0
//! A packed exchange is a transport around the XML artifact, not a document profile.
use super::{
    exchange::{Exchange, Installed},
    *,
};
use regen_core::Cancellation;
use std::io::{Read, Seek};

pub(super) fn open<'a>(
    root: &HostRoot,
    args: &'a Args,
    source: Profile,
    target: Profile,
    limits: &Limits,
) -> Result<Option<Exchange<'a>>> {
    let input = args.get("--input")?;
    let packed = source == Profile::Reqif && packed_path(input);
    let pack_output = args
        .values
        .get("--destination")
        .is_some_and(|dest| packed_path(dest));
    if pack_output && (source != Profile::Reqif || target != Profile::Reqif) {
        return Err(Error::invalid(
            "usage",
            "a .reqifz destination requires a ReqIF to ReqIF conversion",
        ));
    }
    (packed || pack_output)
        .then(|| Exchange::open(root, input, packed, limits).map_err(|e| archive_error(e, limits)))
        .transpose()
}

fn archive_error(mut error: Error, limits: &Limits) -> Error {
    if error.disposition == Disposition::LimitExceeded
        && let Some(message) = plain_refusal(
            limits,
            &error.message,
            regen_formats::source::take_refusal(),
            None,
        )
    {
        error.message = message;
    }
    error
}

/// Capture just the evaluator's XML artifact. A supplied file digest still identifies the container.
pub(crate) fn capture(
    root: &HostRoot,
    path: &str,
    digest: Option<&str>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let path = Path::new(path);
    let mut file = root.open_regular_no_follow(path)?;
    let before = file
        .metadata()
        .map_err(|e| Error::invalid("host_io", e.to_string()))?;
    if let Some(expected) = digest {
        let mut hash = regen_core::StreamHasher::default();
        let mut chunk = [0; 8192];
        loop {
            regen_formats::source::check_cancel(cancel)?;
            let n = file
                .read(&mut chunk)
                .map_err(|e| Error::invalid("host_io", e.to_string()))?;
            if n == 0 {
                break;
            }
            hash.update(chunk.split_at(n).0);
        }
        if hash.finish() != expected {
            return Err(Error::invalid(
                "artifact_digest",
                "the stated sha256 is not the digest of the archive",
            ));
        }
        file.rewind()
            .map_err(|e| Error::invalid("host_io", e.to_string()))?;
    }
    let mut archive = regen_formats::reqifz::Reqifz::open(&file, limits, cancel)
        .map_err(|e| archive_error(e, limits))?;
    let bytes = archive
        .read_document(limits, cancel)
        .map_err(|e| archive_error(e, limits))?;
    root.verify_read(path, &file, &before)?;
    Ok(bytes)
}

pub(super) fn run(
    exchange: &mut Exchange<'_>,
    root: &HostRoot,
    args: &Args,
    product: &plain::Product<'_>,
    resources: &BoundResources,
    level: &evidence::Level,
    limits: &Limits,
) -> Result<(Value, u8)> {
    #[cfg(feature = "imports")]
    let cancel = &interrupt::command()?;
    #[cfg(not(feature = "imports"))]
    let cancel = &NeverCancel;
    let xml = exchange
        .read_document(limits, cancel)
        .map_err(|e| archive_error(e, limits))?;
    let packed = packed_path(product.destination);
    let (mode, source, target) = product.route.key();
    let bound = resources.context([Some(source), Some(target)]);
    let evaluation;
    let (bytes, mut report, companion) = if level.recording.is_some() {
        let at = At {
            renderer: &Renderer::new(limits)?,
            args,
            level,
            source,
            target,
            mode,
            destination: if packed {
                exchange.document_name()
            } else {
                product.destination
            },
            bound,
        };
        let converted = match at.convert(&xml, limits) {
            Ok(converted) => converted,
            Err(failure) => {
                return provider_failure_result(
                    failure.error,
                    &failure.provider_diagnostics,
                    limits.report_bytes.min(limits.memory_bytes / 8),
                    args.json,
                );
            }
        };
        evaluation = converted.evaluation;
        let artifact = evaluation
            .generation
            .get("result")
            .ok_or_else(|| Error::missing("converted result"))?;
        (
            artifact.read_bytes(limits.output_bytes, cancel)?,
            converted.report,
            converted.companion,
        )
    } else {
        let _ = regen_formats::source::take_refusal();
        let _ = regen_formats::source::take_refused_admission();
        let converted = match regen_formats::convert_plain(
            mode, source, target, &xml, &bound, limits, cancel, true,
        ) {
            Ok(converted) => converted,
            Err(error) => return plain::failure(error, limits, args),
        };
        (
            Cow::Owned(converted),
            json!({"disposition":"completed","transformation":"completed"}),
            None,
        )
    };
    drop(xml);
    let Installed {
        observation,
        primary,
        attachments,
        document_member,
        companion: installed_companion,
    } = match exchange.install(
        root,
        args.get("--output")?,
        product.destination,
        &bytes,
        companion.as_ref(),
        packed,
        limits,
        cancel,
    ) {
        Ok(installed) => installed,
        Err(error)
            if error.code.starts_with("reqifz_")
                || matches!(error.code, "target_collision" | "changed_source")
                || matches!(
                    error.disposition,
                    Disposition::Cancelled | Disposition::Timeout
                ) =>
        {
            return Err(error);
        }
        Err(error) if error.disposition == Disposition::LimitExceeded => {
            return Err(error.in_phase(regen_core::contracts::DiagnosticPhase::Installation));
        }
        Err(error) => {
            return finish(
                Delivery {
                    report,
                    companion: None,
                    destinations: Vec::new(),
                    initial: installation(Err(error)),
                },
                root,
                args,
                product.destination,
                level,
                limits,
            );
        }
    };
    if level.recording.is_none() {
        let artifact = document_member.as_ref().unwrap_or(&primary);
        product.report(&mut report, args, limits, artifact.length, &artifact.sha256)?;
    }
    let mut destinations = vec![
        json!({"artifact_id": if packed {"archive"} else {"result"}, "relative_path":product.destination}),
    ];
    if let Some(kept) = installed_companion {
        destinations.push(json!({"artifact_id":"evidence","relative_path":kept.destination}));
    }
    if !packed {
        destinations.extend(attachments.iter().enumerate().map(|(i, binding)| json!({"artifact_id":format!("attachment-{i}"),"relative_path":binding.destination})));
    }
    set(
        &mut report,
        "exchange",
        json!({"source_document": exchange.document_name(), "document_member":document_member, "primary":primary, "attachments":attachments}),
    );
    finish(
        Delivery {
            report,
            companion,
            destinations,
            initial: observation,
        },
        root,
        args,
        product.destination,
        level,
        limits,
    )
}
