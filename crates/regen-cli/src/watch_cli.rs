// SPDX-License-Identifier: Apache-2.0
//! Direct document rendering over the existing inventory-only watch/view seam.
use super::*;

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(serde_json::Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--input",
            "--template",
            "--output",
            "--source",
            "--export",
            "--http",
            "--refresh",
            "--ticks",
            "--interval-ms",
        ],
        true,
    )?;
    args.get("--input")?;
    args.get("--template")?;
    protect_paths(args, None)?;
    #[cfg(not(feature = "watch"))]
    {
        let _ = limits;
        Err(Error::new(
            Disposition::Unsupported,
            "watch_unavailable",
            "watch requires a watch-enabled binary; rebuild regen-cli with --features watch (or watch-http for explicit loopback HTTP)",
        ))
    }
    #[cfg(feature = "watch")]
    enabled::run(args, limits, None)
}

fn protect_paths(args: &Args, root: Option<&Path>) -> Result<()> {
    let output = args.get("--output")?;
    args.protect_inputs(output, root)?;
    if let Some(export) = args.values.get("--export") {
        simple::protect_sources(root, output, std::iter::once(export.as_str()))?;
        args.protect_inputs(export, root)?;
    }
    Ok(())
}

#[cfg(feature = "watch")]
pub(crate) mod enabled {
    use super::*;
    use crate::render_cli::enabled::{self as render, Renderer};
    use regen_core::Cancellation;
    use regen_dev::{
        Mode, Outcome, Route, View,
        directory::DirectoryPublisher,
        watch::{
            Builder, Built, Cancel, CapturedSource, MemoryPublisher, Publisher, Sources, Watch,
        },
    };
    use serde_json::{Value, json};
    use std::{
        borrow::Cow,
        collections::BTreeSet,
        fs,
        io::Read,
        net::SocketAddr,
        path::PathBuf,
        sync::Arc,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    struct DocumentBuilder<'a> {
        args: &'a Args,
        renderer: Renderer,
        limits: Limits,
    }
    impl Builder for DocumentBuilder<'_> {
        fn build(
            &mut self,
            sources: &[CapturedSource],
            _attempt: &str,
            cancellation: &dyn Cancellation,
        ) -> std::result::Result<Built, build::EvaluationFailure> {
            let mut inputs = render::capture(self.args, &self.limits, |path, maximum| {
                let source = sources
                    .iter()
                    .find(|source| source.path == path)
                    .ok_or_else(|| Error::missing(format!("selected watch source {path:?}")))?;
                if source.bytes.len() as u64 > maximum {
                    return Err(Error::limit("watch render capture"));
                }
                Ok(Cow::Borrowed(source.bytes.as_ref()))
            })?;
            // The pure request remains bound to the plan, not the host's clock,
            // polling sequence or physical source paths. View identity is separate.
            let rendered =
                self.renderer
                    .render(self.args, &mut inputs, &self.limits, cancellation)?;
            Ok(Built {
                generation: rendered.evaluation.generation,
                provider_diagnostics: rendered.evaluation.provider_diagnostics,
            })
        }
    }
    struct SiteBuilder<'a> {
        args: &'a Args,
        limits: Limits,
        routes: Vec<Route>,
        renderer: crate::site_cli::enabled::Renderer,
    }
    impl Builder for SiteBuilder<'_> {
        fn sources(&mut self, host: &HostRoot, current: &Sources) -> Result<Sources> {
            Ok(Sources {
                paths: crate::site_cli::enabled::paths(self.args, host, &self.limits)?,
                maximum_bytes: current.maximum_bytes,
            })
        }
        fn routes(&self) -> Option<Vec<Route>> {
            Some(self.routes.clone())
        }
        fn build(
            &mut self,
            sources: &[CapturedSource],
            _attempt: &str,
            cancellation: &dyn Cancellation,
        ) -> std::result::Result<Built, build::EvaluationFailure> {
            if cancellation.is_cancelled() {
                return Err(
                    Error::new(Disposition::Cancelled, "watch_cancelled", "cancelled").into(),
                );
            }
            crate::site_cli::enabled::evaluate(
                &self.renderer,
                self.args,
                &self.limits,
                cancellation,
                |path, maximum| {
                    let source = sources
                        .iter()
                        .find(|s| s.path == path)
                        .ok_or_else(|| Error::missing(format!("selected site source {path:?}")))?;
                    if source.bytes.len() as u64 > maximum {
                        return Err(Error::limit("site watch capture"));
                    }
                    Ok(Cow::Borrowed(source.bytes.as_ref()))
                },
                |evaluation, _| {
                    self.routes = evaluation
                        .destinations
                        .iter()
                        .map(|(id, path)| Route {
                            artifact_id: id.clone(),
                            path: path.clone(),
                            destination: path.clone(),
                        })
                        .collect();
                    Ok(Built {
                        generation: evaluation.generation,
                        provider_diagnostics: evaluation.provider_diagnostics,
                    })
                },
            )
        }
    }

    struct GuardedBuilder<'a> {
        inner: &'a mut dyn Builder,
        project: Option<&'a crate::project_cli::ProjectBinding>,
    }

    impl Builder for GuardedBuilder<'_> {
        fn sources(&mut self, host: &HostRoot, current: &Sources) -> Result<Sources> {
            let mut selected = self.inner.sources(host, current)?;
            if let Some(project) = self.project
                && !selected.paths.contains(&project.path)
            {
                selected.paths.push(project.path.clone());
            }
            Ok(selected)
        }

        fn routes(&self) -> Option<Vec<Route>> {
            self.inner.routes()
        }

        fn build(
            &mut self,
            sources: &[CapturedSource],
            attempt: &str,
            cancellation: &dyn Cancellation,
        ) -> std::result::Result<Built, build::EvaluationFailure> {
            if let Some(project) = self.project
                && !sources
                    .iter()
                    .any(|source| source.path == project.path && source.sha256 == project.sha256)
            {
                return Err(Error::invalid("project_settings_changed",
                        "project launch settings changed; restart preview explicitly to select new inputs or output").into());
            }
            self.inner.build(sources, attempt, cancellation)
        }
    }

    fn decimal(args: &Args, name: &str, minimum: u64, maximum: u64) -> Result<Option<u64>> {
        args.values
            .get(name)
            .map(|value| {
                if value.is_empty()
                    || !value.bytes().all(|b| b.is_ascii_digit())
                    || value.len() > 1 && value.starts_with('0')
                {
                    return Err(Error::invalid(
                        "usage",
                        format!("{name} requires an unsigned decimal without leading zeros"),
                    ));
                }
                value
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (minimum..=maximum).contains(n))
                    .ok_or_else(|| {
                        Error::invalid("usage", format!("{name} must be {minimum}..{maximum}"))
                    })
            })
            .transpose()
    }

    // Reuse only the caller-selected installation directory, never an old view
    // or recovery decision. Export publication has a separate fresh-root contract.
    fn directory_path(root: &Path, relative: &str, fresh: bool) -> Result<PathBuf> {
        build::host::validate_destinations(&[("watch-output".into(), relative.into())])?;
        let mut path = root.to_owned();
        let mut parts = relative.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            if parts.peek().is_some() {
                let metadata = fs::symlink_metadata(&path).map_err(|error| {
                    Error::invalid(
                        "watch_output",
                        format!("watch output parent must already exist: {error}"),
                    )
                })?;
                if !metadata.file_type().is_dir() {
                    return Err(Error::invalid(
                        "watch_output",
                        "watch output parent must be a real directory, not a link",
                    ));
                }
            }
        }
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path),
            Ok(metadata) if !fresh && metadata.file_type().is_dir() => Ok(path),
            Ok(_) => Err(Error::invalid(
                "watch_output",
                if fresh {
                    "export already exists; select a fresh output-only export directory"
                } else {
                    "watch output must be a real directory, not a file or link"
                },
            )),
            Err(error) => Err(Error::invalid("watch_output", error.to_string())),
        }
    }

    fn emit(args: &Args, value: Value, human: &str) -> Result<()> {
        if args.json {
            output(&value)
        } else {
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "{human}")
                .and_then(|_| stdout.flush())
                .map_err(|error| {
                    Error::new(Disposition::ProviderError, "stdout", error.to_string())
                })
        }
    }

    pub(crate) fn run(
        args: &Args,
        limits: &Limits,
        project: Option<&crate::project_cli::ProjectBinding>,
    ) -> Result<(Value, u8)> {
        let site = args.command == "site";
        if !site {
            render::validate_sources(args)?;
        }
        let ticks = decimal(args, "--ticks", 1, 86400)?;
        let interval =
            Duration::from_millis(decimal(args, "--interval-ms", 25, 60000)?.unwrap_or(250));
        let mode = match args
            .values
            .get("--refresh")
            .map(String::as_str)
            .unwrap_or("read-only")
        {
            "read-only" => Mode::ReadOnly,
            "disposable" => Mode::Disposable,
            _ => {
                return Err(Error::invalid(
                    "usage",
                    "--refresh requires read-only or disposable",
                ));
            }
        };
        if matches!(mode, Mode::Disposable)
            && !args.values.contains_key("--http")
            && !args.values.contains_key("--export")
        {
            return Err(Error::invalid(
                "usage",
                "disposable refresh requires an explicit --http or --export transport",
            ));
        }
        let address = args
            .values
            .get("--http")
            .map(|value| {
                value.parse::<SocketAddr>().map_err(|_| {
                    Error::invalid("usage", "--http requires a numeric loopback IP:PORT")
                })
            })
            .transpose()?;
        #[cfg(not(feature = "watch-http"))]
        if address.is_some() {
            return Err(Error::new(
                Disposition::Unsupported,
                "watch_http_unavailable",
                "explicit loopback HTTP requires --features watch-http; watch-only needs no server",
            ));
        }
        #[cfg(feature = "watch-http")]
        if let Some(address) = address {
            regen_dev::http::Config { address }.validate()?;
        }

        let root_path = args.values.get("--root").map_or(".", String::as_str);
        let physical_root = fs::canonicalize(root_path)
            .map_err(|error| Error::invalid("watch_root", error.to_string()))?;
        let host = Arc::new(HostRoot::authorize(&physical_root)?);
        let output_name = args.get("--output")?;
        let output_path = directory_path(&physical_root, output_name, false)?;
        let export_path = args
            .values
            .get("--export")
            .map(|relative| directory_path(&physical_root, relative, true))
            .transpose()?;
        protect_paths(args, Some(&physical_root))?;
        let mut paths: BTreeSet<_> = if site {
            crate::site_cli::enabled::paths(args, &host, limits)?
                .into_iter()
                .collect()
        } else {
            [args.get("--input")?, args.get("--template")?]
                .into_iter()
                .chain(args.sources.values().map(String::as_str))
                .map(str::to_owned)
                .collect()
        };
        if let Some(project) = project {
            paths.insert(project.path.clone());
        }
        let sources = Sources {
            paths: paths.into_iter().collect(),
            maximum_bytes: limits
                .input_resource_bytes
                .min(limits.memory_bytes / 8)
                .min(16 * 1024 * 1024),
        };
        let mut site_builder;
        let mut document_builder;
        let inner: &mut dyn Builder = if site {
            site_builder = SiteBuilder {
                args,
                limits: *limits,
                routes: Vec::new(),
                renderer: crate::site_cli::enabled::Renderer::new(limits)?,
            };
            &mut site_builder
        } else {
            document_builder = DocumentBuilder {
                args,
                renderer: Renderer::new(limits)?,
                limits: *limits,
            };
            &mut document_builder
        };
        let mut builder = GuardedBuilder { inner, project };
        // A host-owned launch identity prevents cross-session refresh. It is not
        // fed into the deterministic render request or any document payload.
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Error::invalid("watch_epoch", "host clock predates epoch"))?
            .as_nanos();
        let epoch = format!("watch-{}-{stamp}", std::process::id());
        let view = View::new(&epoch, &epoch, mode)?;
        let cancel = Cancel::default();
        let mut watch = Watch::new(
            view.clone(),
            host,
            sources,
            vec![
                Route {
                    artifact_id: "document".into(),
                    path: "index.html".into(),
                    destination: "index.html".into(),
                },
                Route {
                    artifact_id: "observations".into(),
                    path: "regen-render.json".into(),
                    destination: "regen-render.json".into(),
                },
            ],
            output_name,
            interval,
            *limits,
        )?;

        // Bind before creating output directories. A refused port cannot leave
        // an apparently started watch session or trigger a different transport.
        #[cfg(feature = "watch-http")]
        let prepared_server = address
            .map(|address| -> Result<_> {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_io()
                    .enable_time()
                    .build()
                    .map_err(|error| Error::invalid("watch_http", error.to_string()))?;
                let bound =
                    runtime.block_on(regen_dev::http::bind(regen_dev::http::Config { address }))?;
                Ok((runtime, bound))
            })
            .transpose()?;
        #[cfg(feature = "watch-http")]
        let address = prepared_server.as_ref().map(|(_, bound)| bound.address());
        match fs::create_dir(&output_path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                if !fs::symlink_metadata(&output_path)
                    .map_err(|error| Error::invalid("watch_output", error.to_string()))?
                    .file_type()
                    .is_dir()
                {
                    return Err(Error::invalid(
                        "watch_output",
                        "watch output changed to a file or link",
                    ));
                }
            }
            Err(error) => return Err(Error::invalid("watch_output", error.to_string())),
        }
        let mut exporter = export_path
            .as_ref()
            .map(|path| DirectoryPublisher::create(path, 64 * 1024 * 1024))
            .transpose()?;
        let mut memory = MemoryPublisher;
        let publisher: &mut dyn Publisher = match exporter.as_mut() {
            Some(exporter) => exporter,
            None => &mut memory,
        };
        #[cfg(feature = "watch-http")]
        let server = prepared_server.map(|(runtime, bound)| {
            let view = view.clone();
            let cancel = cancel.clone();
            std::thread::spawn(move || {
                let result =
                    runtime.block_on(regen_dev::http::serve_bound(bound, view, cancel.clone()));
                if result.is_err() {
                    cancel.cancel();
                }
                result
            })
        });
        let input_cancel = cancel.clone();
        std::thread::spawn(move || {
            // EOF is not cancellation: noninteractive watch processes may have
            // closed stdin. Enter is the explicit graceful stop action.
            let mut input = io::stdin().lock();
            let mut byte = [0];
            loop {
                match input.read(&mut byte) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if byte[0] == b'\n' => {
                        input_cancel.cancel();
                        break;
                    }
                    Ok(_) => {}
                }
            }
        });
        let result = (|| {
            emit(
                args,
                json!({"event":"watch_started","output":output_name,"export":args.values.get("--export"),
                "http":address.map(|value|value.to_string()),"refresh":if matches!(mode,Mode::Disposable){"disposable"}else{"read-only"},
                "launch_id":epoch,"capture_limitations":build::host::CAPTURE_LIMITATION}),
                &format!(
                    "Watching selected sources. Output: {output_name}/current/index.html. Press Enter to stop."
                ),
            )?;
            let mut previous_event = None;
            let mut count = 0u64;
            let mut code = 0;
            loop {
                if cancel.is_cancelled() || ticks.is_some_and(|maximum| count >= maximum) {
                    break;
                }
                count += 1;
                let tick = watch.tick(&mut builder, publisher, &cancel);
                let status = view.status()?;
                match tick {
                    Ok(tick) => {
                        print_provider_diagnostics(&tick.provider_diagnostics);
                        if matches!(status.latest_attempt, Outcome::Installed) {
                            code = 0;
                        }
                    }
                    Err(failure)
                        if failure.error.disposition == Disposition::Cancelled
                            && cancel.is_cancelled() =>
                    {
                        break;
                    }
                    Err(failure) => {
                        let (mut value, failure_code) = provider_failure_result(
                            failure.error,
                            &failure.provider_diagnostics,
                            limits.report_bytes.min(limits.memory_bytes / 8),
                            true,
                        )?;
                        code = if matches!(status.latest_attempt, Outcome::Uncertain) {
                            8
                        } else {
                            failure_code
                        };
                        value["event"] = json!("watch_failure");
                        if args.json {
                            output(&value)?;
                        }
                        // A publication/install uncertainty is not an invitation
                        // to retry. Reconcile that session explicitly.
                        if matches!(status.latest_attempt, Outcome::Uncertain) {
                            emit(
                                args,
                                json!({"event":"watch_status","status":status}),
                                "Watch stopped: installation or publication is uncertain; inspect retained recovery state before choosing an explicit recovery action.",
                            )?;
                            break;
                        }
                    }
                }
                if previous_event != Some(status.event_sequence) {
                    let human = if matches!(status.latest_attempt, Outcome::Installed) {
                        if let (Some(address), Some(installed)) = (address, &status.last_installed)
                        {
                            format!(
                                "Preview http://{address}/ (generation {})",
                                installed.build_id
                            )
                        } else {
                            format!("Installed {output_name}/current/index.html")
                        }
                    } else if status.last_installed.is_some() {
                        format!(
                            "View is stale: {}. Keeping the last good document.",
                            status.diagnostic
                        )
                    } else {
                        format!(
                            "No document admitted in this session: {}. Waiting for a source change.",
                            status.diagnostic
                        )
                    };
                    let url = address
                        .zip(status.last_installed.as_ref())
                        .map(|(address, installed)| format!("http://{address}{}", installed.entry));
                    emit(
                        args,
                        json!({"event":"watch_status","url":url,"preview_url":address.map(|address|format!("http://{address}/")),"status":status}),
                        &human,
                    )?;
                    previous_event = Some(status.event_sequence);
                }
                if !cancel.is_cancelled() {
                    std::thread::sleep(interval);
                }
            }
            let last_build = view.status()?;
            cancel.cancel();
            if !matches!(last_build.latest_attempt, Outcome::Uncertain)
                && let Err(failure) = watch.tick(&mut builder, publisher, &cancel)
                && failure.error.disposition != Disposition::Cancelled
            {
                print_provider_diagnostics(&failure.provider_diagnostics);
                return Err(failure.error);
            }
            let status = view.status()?;
            if !args.json {
                let message = if matches!(last_build.latest_attempt, Outcome::Uncertain) {
                    "Watch stopped. Keep this session unchanged until recovery is resolved."
                } else if last_build.last_installed.is_some() {
                    "Watch stopped; the last installed files are retained."
                } else {
                    "Watch stopped; no document was installed."
                };
                emit(args, Value::Null, message)?;
            }
            Ok((
                json!({"event":"watch_stopped","status":status,"last_build":last_build,
                "output":output_name,"ticks":count,"qualification":"not_claimed"}),
                code,
            ))
        })();
        cancel.cancel();
        #[cfg(feature = "watch-http")]
        if let Some(server) = server {
            server
                .join()
                .map_err(|_| Error::invalid("watch_http", "view server thread failed"))??;
        }
        result
    }
}
