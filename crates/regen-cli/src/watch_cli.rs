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
    use crate::site_cli::enabled::{
        SiteControl, asset_media,
        copying::{Copier, Options},
        delivery::private_path,
        evaluate_copied, watch_sources,
    };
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

    #[derive(Default)]
    struct Additional {
        previous: components::Bindings,
        changed: bool,
    }
    impl Additional {
        fn observe(&mut self, current: components::Bindings) {
            self.changed = self.previous != current;
            self.previous = current;
        }
    }
    struct DocumentBuilder<'a> {
        additional: Additional,
        args: &'a Args,
        renderer: Renderer,
        limits: Limits,
    }
    impl Builder for DocumentBuilder<'_> {
        fn sources(&mut self, _: &HostRoot, current: &Sources) -> Result<Sources> {
            self.additional
                .observe(components::Plan::document(self.args, &self.limits, true)?.bindings);
            Ok(current.clone())
        }
        fn additional_inputs_changed(&self) -> bool {
            self.additional.changed
        }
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
    /// A site preview builds and installs as `regen run` does: parsed sources
    /// are captured, assets and exact files go through the host's copy path
    /// and are installed by identity, never held in memory.
    struct SiteBuilder<'a> {
        additional: Additional,
        args: &'a Args,
        /// The same selection, installing into the preview's own slot.
        install_args: Args,
        host: &'a HostRoot,
        limits: Limits,
        routes: Vec<Route>,
        renderer: crate::site_cli::enabled::Renderer,
        copied_sources: Vec<String>,
        copier: Option<Copier<'a>>,
        copies: Vec<regen_dev::Copied>,
        verify_copies: bool,
        cleaned: bool,
        skip_compaction: bool,
        notice_shown: bool,
    }
    /// The same arguments, installing into `output`.
    fn installing_into(args: &Args, output: String) -> Args {
        let mut values = args.values.clone();
        values.insert("--output".into(), output);
        Args {
            rendering: args.rendering.clone(),
            command: args.command.clone(),
            values,
            selected: args.selected.clone(),
            sources: args.sources.clone(),
            registrations: args.registrations.clone(),
            adapter_descriptors: args.adapter_descriptors.clone(),
            json: args.json,
        }
    }
    impl Builder for SiteBuilder<'_> {
        fn skips_compaction(&self) -> bool {
            self.skip_compaction
        }
        fn disk_pages(&self) -> bool {
            true
        }
        fn sources(&mut self, host: &HostRoot, current: &Sources) -> Result<Sources> {
            let (paths, copied, bindings) = watch_sources(self.args, host, &self.limits)?;
            self.additional.observe(bindings);
            self.copied_sources = copied;
            Ok(Sources {
                paths,
                maximum_bytes: current.maximum_bytes,
            })
        }
        fn additional_inputs_changed(&self) -> bool {
            self.additional.changed
        }
        fn copied_sources(&self) -> Vec<String> {
            self.copied_sources.clone()
        }
        fn copies(&self) -> Vec<regen_dev::Copied> {
            self.copies.clone()
        }
        fn installed_clean(&self) -> bool {
            self.cleaned
        }
        fn verify_copies(&mut self) {
            self.verify_copies = true;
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
            let by_path: BTreeMap<_, _> = sources.iter().map(|s| (s.path.as_str(), s)).collect();
            let read = |path: &str, maximum| {
                let source = by_path
                    .get(path)
                    .ok_or_else(|| Error::missing(format!("selected site source {path:?}")))?;
                if source.bytes.len() as u64 > maximum {
                    return Err(Error::limit(format!(
                        "site watch source {path:?}: observed {} bytes, allowed {maximum} bytes; reduce the source size or split the site",
                        source.bytes.len(),
                    )));
                }
                Ok(Cow::Borrowed(source.bytes.as_ref()))
            };
            let config = read(
                self.args.get("--config")?,
                regen_core::site_accounting::configuration_bytes(&self.limits),
            )?;
            let mut config =
                regen_render::site::Config::decode(&config, &self.limits, cancellation)?;
            let components =
                components::Plan::site(self.args, self.host, &mut config, &self.limits, false)?;
            self.skip_compaction = !config.minify.disabled();
            if self.skip_compaction && !self.notice_shown {
                notice!(
                    "regen: warning: Preview does not compact HTML, CSS or JavaScript. Use regen run to check the compacted files."
                );
                self.notice_shown = true;
            }
            config.minify = Default::default();
            // Staged as `regen run` stages them, for the preview's own slot.
            self.copier = None;
            let mut copier = Copier::stage(
                self.host,
                &self.install_args,
                &config,
                &self.limits,
                Options {
                    components: &components,
                    verify: std::mem::take(&mut self.verify_copies),
                    complete: false,
                    package: self.renderer.package_sha256(),
                },
                cancellation,
            )?;
            let sitemap = std::cell::RefCell::new(None);
            let keep_sitemap = |product| {
                sitemap.replace(Some(product));
                Ok(())
            };
            let built = {
                let limits = copier.remaining_limits();
                let pages = copier.page_store(&limits)?;
                let copy_data = copier.take_copy_data();
                let markup = copier.reader();
                let copies = copy_data.with_markup(&markup);
                evaluate_copied(
                    &self.renderer,
                    &self.install_args,
                    &limits,
                    cancellation,
                    regen_core::evidence::Level::resolve(Some("none"), None, None)?,
                    Some(&copies),
                    pages,
                    SiteControl {
                        components: &components,
                        capacity: regen_core::capacity::SiteCapacity::of(&self.limits),
                        sitemap: &keep_sitemap,
                    },
                    true,
                    read,
                    |evaluation, _, _, _, _, _| {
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
                )?
            };
            let sitemap = sitemap
                .into_inner()
                .ok_or_else(|| Error::missing("preview sitemap"))?;
            copier.stage_sitemap(&sitemap, cancellation)?;
            self.copies = copier
                .bindings()
                .iter()
                .map(|binding| regen_dev::Copied {
                    path: binding.destination.clone(),
                    destination: binding.destination.clone(),
                    media_type: asset_media(&binding.destination).into(),
                    bytes: binding.length,
                    sha256: binding.sha256.clone(),
                })
                .collect();
            self.copier = Some(copier);
            Ok(built)
        }
        fn install(
            &mut self,
            _: &HostRoot,
            generation: &build::AcceptedGeneration,
            destinations: &[(String, String)],
            output: &str,
            _: &Limits,
        ) -> Result<build::host::InstallObservation> {
            self.cleaned = false;
            let copier = self
                .copier
                .take()
                .ok_or_else(|| Error::missing("staged site"))?;
            if output != self.install_args.get("--output")? {
                return Err(Error::invalid(
                    "watch_output",
                    "copies were staged for another output",
                ));
            }
            // The run command's installation: copies adopted by identity, cleaned
            // up under the stage's lock.
            let (observation, trust) = copier.install(generation, destinations);
            let observation = observation?;
            // What this build trusted and copied, as `regen run` states it.
            self.cleaned = observation.synchronized && observation.recovery.is_none();
            if !self.args.json && self.cleaned && observation.outcome.holds_accepted() {
                notice!("regen: preview installed. {}", trust.line());
            }
            Ok(observation)
        }
    }

    struct GuardedBuilder<'a> {
        inner: &'a mut dyn Builder,
        project: Option<&'a crate::project_cli::ProjectBinding>,
    }

    impl Builder for GuardedBuilder<'_> {
        fn skips_compaction(&self) -> bool {
            self.inner.skips_compaction()
        }
        fn disk_pages(&self) -> bool {
            self.inner.disk_pages()
        }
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

        fn additional_inputs_changed(&self) -> bool {
            self.inner.additional_inputs_changed()
        }
        fn copied_sources(&self) -> Vec<String> {
            self.inner.copied_sources()
        }

        fn verify_copies(&mut self) {
            self.inner.verify_copies();
        }

        fn copies(&self) -> Vec<regen_dev::Copied> {
            self.inner.copies()
        }

        fn installed_clean(&self) -> bool {
            self.inner.installed_clean()
        }

        fn install(
            &mut self,
            host: &HostRoot,
            generation: &build::AcceptedGeneration,
            destinations: &[(String, String)],
            output: &str,
            limits: &Limits,
        ) -> Result<build::host::InstallObservation> {
            self.inner
                .install(host, generation, destinations, output, limits)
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
            print_line(human)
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
        // This is a poll interval, not a deadline for delivery.
        let interval =
            Duration::from_millis(decimal(args, "--interval-ms", 25, 60000)?.unwrap_or(50));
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
        // The site builder's own handle on the root, which outlives it.
        let builder_host = Arc::clone(&host);
        let output_name = args.get("--output")?;
        if site && private_path(output_name) {
            return Err(Error::invalid(
                "site_output",
                "choose an output outside .regen",
            ));
        }
        let output_path = directory_path(&physical_root, output_name, false)?;
        let export_path = args
            .values
            .get("--export")
            .map(|relative| directory_path(&physical_root, relative, true))
            .transpose()?;
        protect_paths(args, Some(&physical_root))?;
        let mut copied_sources = Vec::new();
        let mut paths: BTreeSet<_> = if site {
            let (parsed, copied, _) = watch_sources(args, &host, limits)?;
            copied_sources = copied;
            parsed.into_iter().collect()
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
        // The capture admits what the same build admits under `regen run`.
        let sources = Sources {
            paths: paths.into_iter().collect(),
            maximum_bytes: limits.input_resource_bytes.min(limits.memory_bytes / 8),
        };
        let mut site_builder;
        let mut document_builder;
        let inner: &mut dyn Builder = if site {
            site_builder = SiteBuilder {
                additional: Default::default(),
                args,
                install_args: installing_into(args, format!("{output_name}/current")),
                host: &builder_host,
                limits: *limits,
                routes: Vec::new(),
                renderer: crate::site_cli::enabled::Renderer::new(limits)?,
                copied_sources,
                copier: None,
                copies: Vec::new(),
                verify_copies: false,
                cleaned: false,
                skip_compaction: false,
                notice_shown: false,
            };
            &mut site_builder
        } else {
            document_builder = DocumentBuilder {
                additional: Default::default(),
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
                        let failure_code = if args.json {
                            let (mut value, failure_code) = provider_failure_result(
                                failure.error,
                                &failure.provider_diagnostics,
                                limits.report_bytes.min(limits.memory_bytes / 8),
                                true,
                            )?;
                            value["event"] = json!("watch_failure");
                            output(&value)?;
                            failure_code
                        } else {
                            provider_notices(&failure.provider_diagnostics, "build failed: ");
                            print_failure("build failed: ", failure.error)
                        };
                        code = if matches!(status.latest_attempt, Outcome::Uncertain) {
                            8
                        } else {
                            failure_code
                        };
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
                            "View is stale: {}. Keeping the last good {}{}; save a fix to replace it.",
                            status.diagnostic,
                            if site { "site" } else { "document" },
                            address
                                .map(|address| format!(" at http://{address}/"))
                                .unwrap_or_default()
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
                if !args.json {
                    print_provider_diagnostics(&failure.provider_diagnostics);
                }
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
