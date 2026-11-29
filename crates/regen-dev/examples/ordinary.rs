// SPDX-License-Identifier: Apache-2.0
use regen_build::host::HostRoot;
use regen_core::{Cancellation, Error, contracts::Limits};
use regen_dev::{
    Mode, Route, View,
    directory::DirectoryPublisher,
    ordinary::OrdinaryBuilder,
    watch::{Cancel, Sources, Watch},
};
use std::{
    io::{self, Write},
    path::Path,
    sync::Arc,
    time::Duration,
};

fn main() -> std::result::Result<(), regen_build::EvaluationFailure> {
    let args = std::env::args_os()
        .skip(1)
        .map(|s| {
            s.into_string()
                .map_err(|_| regen_core::Error::invalid("usage", "UTF-8 arguments required"))
        })
        .collect::<regen_core::Result<Vec<_>>>()?;
    run(&args)
}

fn run(args: &[String]) -> std::result::Result<(), regen_build::EvaluationFailure> {
    if args.len() < 4 {
        return Err(Error::invalid(
            "usage",
            "ordinary ROOT NEW_EXPORT LAUNCH EPOCH [--ticks N] [--disposable] [--http IP:PORT]",
        )
        .into());
    }
    let mut ticks = 120u64;
    let mut disposable = false;
    let mut address: Option<std::net::SocketAddr> = None;
    let mut at = 4;
    while at < args.len() {
        match args[at].as_str() {
            "--disposable" if !disposable => disposable = true,
            "--ticks" => {
                at += 1;
                ticks = args
                    .get(at)
                    .and_then(|s| s.parse().ok())
                    .filter(|n| *n > 0 && *n <= 86400)
                    .ok_or_else(|| Error::invalid("usage", "ticks must be 1..86400"))?;
            }
            "--http" if address.is_none() => {
                at += 1;
                address = Some(args.get(at).and_then(|s| s.parse().ok()).ok_or_else(|| {
                    Error::invalid("usage", "exact numeric loopback IP:PORT required")
                })?);
            }
            _ => return Err(Error::invalid("usage", "unknown or duplicate option").into()),
        }
        at += 1;
    }
    #[cfg(not(feature = "http"))]
    if address.is_some() {
        return Err(Error::missing(
            "embedded view requires http feature; external export remains available",
        )
        .into());
    }
    #[cfg(feature = "http")]
    if let Some(address) = address {
        regen_dev::http::Config { address }.validate()?;
    }
    let limits = Limits::bounded();
    let host = Arc::new(HostRoot::authorize(Path::new(&args[0]))?);
    let view = View::new(
        &args[2],
        &args[3],
        if disposable {
            Mode::Disposable
        } else {
            Mode::ReadOnly
        },
    )?;
    let mut builder = OrdinaryBuilder::current_executable(limits)?;
    let mut publisher = DirectoryPublisher::create(Path::new(&args[1]), 64 * 1024 * 1024)?;
    // A fresh explicit native directory, not a scanned or served source tree.
    let prefix = format!("view-{}", args[2]);
    if !regen_core::portable_path(&prefix) {
        return Err(Error::invalid("view_launch", "invalid launch output directory").into());
    }
    std::fs::create_dir(Path::new(&args[0]).join(&prefix)).map_err(io_error)?;
    let mut watch = Watch::new(
        view.clone(),
        host,
        Sources {
            paths: vec![
                "input.json".into(),
                "selection.json".into(),
                "declaration.json".into(),
            ],
            maximum_bytes: 2 * 1024 * 1024,
        },
        vec![Route {
            artifact_id: "page".into(),
            path: "index.html".into(),
            destination: "index.html".into(),
        }],
        &prefix,
        Duration::from_millis(100),
        limits,
    )?;
    let cancel = Cancel::default();
    let input_cancel = cancel.clone();
    std::thread::spawn(move || {
        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_ok_and(|n| n > 0) {
            input_cancel.cancel();
        }
    });
    #[cfg(feature = "http")]
    let server = address.map(|address| {
        let view = view.clone();
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_io()
                    .enable_time()
                    .build()
                    .map_err(io_error)?;
                runtime.block_on(regen_dev::http::serve(
                    regen_dev::http::Config { address },
                    view,
                    cancel.clone(),
                ))
            })();
            if result.is_err() {
                cancel.cancel();
            }
            result
        })
    });
    let result = (|| {
        let mut emitted_event = None;
        for _ in 0..ticks {
            let result = watch.tick(&mut builder, &mut publisher, &cancel);
            let observed_error = |error| regen_build::EvaluationFailure {
                error,
                provider_diagnostics: match &result {
                    Ok(tick) => tick.provider_diagnostics.clone(),
                    Err(failure) => failure.provider_diagnostics.clone(),
                },
            };
            let status = view.status().map_err(observed_error)?;
            if (result.is_ok() || status.last_installed.is_some())
                && emitted_event != Some(status.event_sequence)
            {
                serde_json::to_writer(io::stdout().lock(), &status).map_err(|_| {
                    observed_error(Error::invalid("view_stdout", "status write failed"))
                })?;
                writeln!(io::stdout().lock()).map_err(|error| observed_error(io_error(error)))?;
                emitted_event = Some(status.event_sequence);
            }
            if let Err(failure) = &result {
                if status.last_installed.is_none() || cancel.is_cancelled() {
                    return result.map(|_| ());
                }
                // Native CLI channel only. Never publish source-bearing details
                // in Status, the export, HTTP resources, or refresh events.
                #[derive(serde::Serialize)]
                struct NativeFailure<'a> {
                    event: &'static str,
                    disposition: regen_core::contracts::Disposition,
                    code: &'a str,
                    message: &'a str,
                    provider_diagnostics: &'a regen_build::ProviderDiagnostics,
                }
                serde_json::to_writer(
                    io::stderr().lock(),
                    &NativeFailure {
                        event: "build_failed",
                        disposition: failure.error.disposition,
                        code: failure.error.code,
                        message: &failure.error.message,
                        provider_diagnostics: &failure.provider_diagnostics,
                    },
                )
                .map_err(|_| regen_build::EvaluationFailure {
                    error: Error::invalid("view_stderr", "native failure write failed"),
                    provider_diagnostics: failure.provider_diagnostics.clone(),
                })?;
                writeln!(io::stderr().lock()).map_err(|error| regen_build::EvaluationFailure {
                    error: io_error(error),
                    provider_diagnostics: failure.provider_diagnostics.clone(),
                })?;
            }
            if let Ok(tick) = result
                && tick.provider_diagnostics.with_records(|records| {
                    records.iter().any(|record| !record.diagnostics.is_empty())
                })
            {
                #[derive(serde::Serialize)]
                struct NativeDiagnostics<'a> {
                    event: &'static str,
                    provider_diagnostics: &'a regen_build::ProviderDiagnostics,
                }
                serde_json::to_writer(
                    io::stderr().lock(),
                    &NativeDiagnostics {
                        event: "provider_diagnostics",
                        provider_diagnostics: &tick.provider_diagnostics,
                    },
                )
                .map_err(|_| regen_build::EvaluationFailure {
                    error: Error::invalid("view_stderr", "native diagnostics write failed"),
                    provider_diagnostics: tick.provider_diagnostics.clone(),
                })?;
                writeln!(io::stderr().lock()).map_err(|error| regen_build::EvaluationFailure {
                    error: io_error(error),
                    provider_diagnostics: tick.provider_diagnostics,
                })?;
            }
            if cancel.is_cancelled() {
                break;
            }
            std::thread::sleep(watch.interval());
        }
        Ok(())
    })();
    cancel.cancel();
    #[cfg(feature = "http")]
    if let Some(server) = server {
        server
            .join()
            .map_err(|_| Error::invalid("view_http", "server thread failed"))??;
    }
    result
}
fn io_error(_: std::io::Error) -> Error {
    Error::invalid("view_example_io", "native example I/O failed")
}
