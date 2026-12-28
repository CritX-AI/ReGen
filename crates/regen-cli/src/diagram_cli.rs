// SPDX-License-Identifier: Apache-2.0
//! Exchange a diagram or render its views, then install the complete directory.
use super::*;

pub(super) const SOURCES: &[&str] = &[
    "regen",
    "mermaid",
    "plantuml",
    "trace",
    "workload",
    "rollout",
    "repo-graph",
    "requirements",
    "metrics",
    "measurement",
];
pub(super) const EXCHANGE_PROJECTIONS: &[(&str, &str)] = &[
    ("architecture", "portable-graph"),
    ("flowchart", "flowchart"),
    ("state_machine", "flat-state-machine"),
    ("uml_class", "uml-class"),
    ("sequence", "sequence"),
    ("database_schema", "er-diagram"),
    ("sankey", "sankey"),
];
pub(super) const DEPTHS: &[&str] = &["summary", "steps", "structure", "full"];
pub(super) const TARGETS: &[&str] = &[
    "html",
    "tikz",
    "cetz",
    "svg",
    #[cfg(feature = "diagram-png")]
    "png",
    "regen",
    "mermaid",
    "plantuml",
];

fn is_source_target(name: &str) -> bool {
    matches!(name, "regen" | "mermaid" | "plantuml")
}

fn is_generated_source(name: &str) -> bool {
    SOURCES.contains(&name) && !is_source_target(name)
}

pub(super) fn validate_depth(name: &str) -> Result<&'static str> {
    match name {
        "summary" => Ok("summary"),
        "steps" => Ok("steps"),
        "structure" => Ok("structure"),
        "full" => Ok("full"),
        _ => Err(Error::invalid(
            "usage",
            "--depth requires summary, steps, structure or full",
        )),
    }
}

#[cfg(feature = "diagram")]
pub(super) use enabled::install_generated_book;

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(serde_json::Value, u8)> {
    if args.command == "gsn" {
        args.allowed(
            &["--root", "--input", "--output", "--request", "--capacity"],
            true,
        )?;
        if args.sources.len() > 32 {
            return Err(Error::limit("gsn accepts at most 32 sources"));
        }
    } else {
        args.allowed(
            &[
                "--root",
                "--input",
                "--output",
                "--config",
                "--from",
                "--to",
                "--depth",
                "--layout",
                "--projection",
                "--view",
                "--request",
                "--capacity",
            ],
            false,
        )?;
    }
    let from = args.values.get("--from").map_or("regen", String::as_str);
    let to = args.values.get("--to").map_or("html", String::as_str);
    if !SOURCES.contains(&from) {
        return Err(Error::invalid(
            "usage",
            "--from requires regen, mermaid, plantuml, trace, workload, rollout, repo-graph, requirements, metrics or measurement",
        ));
    }
    if !TARGETS.contains(&to) && to != "png" {
        return Err(Error::invalid(
            "usage",
            "--to requires html, tikz, cetz, svg, png, regen, mermaid or plantuml",
        ));
    }
    if let Some(layout) = args.values.get("--layout")
        && (from != "repo-graph"
            || !matches!(layout.as_str(), "architecture" | "bubble" | "bubble_graph"))
    {
        return Err(Error::invalid(
            "usage",
            "use --layout architecture, bubble or bubble_graph only with --from repo-graph",
        ));
    }
    if let Some(depth) = args.values.get("--depth") {
        if !is_generated_source(from) {
            return Err(Error::invalid(
                "usage",
                "use --depth only with --from trace, workload, rollout, repo-graph, requirements, metrics or measurement",
            ));
        }
        validate_depth(depth)?;
    }
    if let Some(projection) = args.values.get("--projection")
        && (projection != "topology" || !matches!(to, "mermaid" | "plantuml"))
    {
        return Err(Error::invalid(
            "usage",
            "use --projection topology only with --to mermaid or --to plantuml",
        ));
    }
    if is_source_target(to) && args.values.contains_key("--config") {
        return Err(Error::invalid(
            "usage",
            "omit --config when writing diagram source; it configures rendering only",
        ));
    }
    if to == "regen" && args.values.contains_key("--view") {
        return Err(Error::invalid(
            "usage",
            "--to regen preserves the entire diagram; omit --view",
        ));
    }
    args.get("--input")?;
    let output = args.get("--output")?;
    if args.values.contains_key("--config") && args.values.contains_key("--view") {
        return Err(Error::invalid(
            "usage",
            "--config cannot be mixed with --view",
        ));
    }
    for flag in ["--view", "--request"] {
        if args
            .values
            .get(flag)
            .is_some_and(|id| !regen_core::valid_id(id))
        {
            return Err(Error::invalid(
                "usage",
                format!("{flag} requires a valid ID"),
            ));
        }
    }
    args.protect_inputs(output, Some(args.root_path()))?;
    #[cfg(not(feature = "diagram-png"))]
    if to == "png" {
        return Err(Error::new(
            Disposition::Unsupported,
            "diagram_png_unavailable",
            "PNG output needs --features diagram-png. Rebuild regen-cli or use --to svg with the diagram feature.",
        ));
    }
    #[cfg(not(feature = "diagram"))]
    {
        let _ = limits;
        Err(Error::new(
            Disposition::Unsupported,
            "diagram_unavailable",
            "diagram requires an explicitly diagram-enabled regen binary; rebuild regen-cli with --features diagram",
        ))
    }
    #[cfg(feature = "diagram")]
    enabled::run(args, from, to, limits)
}

#[cfg(feature = "diagram")]
mod enabled {
    use super::*;
    use regen_core::{ArtifactStorage, BindingStorage, BoundedBytes};
    use regen_render::{
        diagram,
        diagram::{
            exchange::{self, Notation, Origin},
            transformation::{self, TransformationDepth},
        },
        html,
    };
    use serde_json::{Value, json};

    fn encode(value: &impl serde::Serialize, limits: &Limits) -> Result<Vec<u8>> {
        let mut bytes = BoundedBytes::new(
            limits
                .control_bytes
                .max(1 << 20)
                .min(limits.memory_bytes / 8),
        );
        serde_json::to_writer(&mut bytes, value)
            .map_err(|_| Error::limit("diagram CLI control bytes"))?;
        Ok(bytes.into_bytes())
    }

    fn notation(name: &str) -> Option<Notation> {
        match name {
            "mermaid" => Some(Notation::Mermaid),
            "plantuml" => Some(Notation::PlantUml),
            _ => None,
        }
    }

    fn profile(name: &str) -> Option<&'static str> {
        match name {
            "regen" => Some("regen.diagram/1"),
            "mermaid" => Some("mermaid/12.4.1"),
            "plantuml" => Some("plantuml/1.2026.10"),
            _ => None,
        }
    }

    /// The geometry's source is the native diagram, not the input notation.
    /// Bind the two separately and keep the original spelling out of the sidecar.
    struct Exchange<'a> {
        from: &'a str,
        to: &'a str,
        source_profile: Option<&'static str>,
        original: &'a [u8],
        input_spans: Option<&'a [Origin]>,
        topology: Option<&'a exchange::Topology>,
    }

    impl Exchange<'_> {
        fn publish(
            &self,
            files: Vec<project_cli::File<'_>>,
            mut report: Value,
            view: Option<&diagram::View>,
            output_spans: Option<&[Origin]>,
            limits: &Limits,
            install: impl FnOnce(&[project_cli::File<'_>], Value) -> Result<(Value, u8)>,
        ) -> Result<(Value, u8)> {
            if self.from == "regen" && !is_source_target(self.to) {
                return install(&files, report);
            }
            let layout = view.map(|v| v.layout.kind());
            let projection = match self.to {
                "regen" => "book",
                "mermaid" | "plantuml" if self.topology.is_some() => "topology",
                "mermaid" | "plantuml" => EXCHANGE_PROJECTIONS
                    .iter()
                    .find(|(kind, _)| Some(*kind) == layout)
                    .map(|(_, name)| *name)
                    .ok_or_else(|| Error::missing("diagram text projection"))?,
                _ => "presentation",
            };
            let normalization = match (self.from, layout) {
                ("regen", _) => None,
                (name, _) if is_generated_source(name) => Some(
                    "projected from a structured JSON artifact into bounded regen.diagram/1 views",
                ),
                (_, Some("database_schema")) => Some(
                    "public schema, visible FK endpoints, NO ACTION and cardinalities in the FK description",
                ),
                (_, Some("sankey")) => Some(
                    "node IDs follow first appearance, stages follow longest paths and throughput uses the larger flow total",
                ),
                (_, Some("sequence")) => Some(
                    "explicit participants, canonical arrows, activation suffixes and generated fragment and message IDs",
                ),
                (_, Some("state_machine")) => Some(
                    "text syntax, comments and spacing; diagram and edge identifiers generated; [*] maps to start and end, absent events to ε",
                ),
                _ => Some(
                    "text syntax, comments and spacing; diagram and edge identifiers generated",
                ),
            };
            let omitted = self
                .topology
                .map(|projection| projection.omitted.as_slice())
                .or_else(|| {
                    output_spans.map(|_| {
                        if layout == Some("sankey") {
                            return &[
                                "other views and links to child views",
                                "diagram and view titles, descriptions and size",
                                "node and edge identifiers, stage names and units",
                            ][..];
                        }
                        &[
                            "other views",
                            "diagram and view titles, descriptions and size",
                            "edge identifiers",
                        ][..]
                    })
                });
            let media_type = if self.from == "regen" || is_generated_source(self.from) {
                "application/json"
            } else {
                "text/plain"
            };
            let mut trace = json!({
                "format":"regen.diagram-exchange/1",
                "source":{"notation":self.from,"profile":self.source_profile.or_else(|| profile(self.from)),"sha256":sha256(self.original),"bytes":self.original.len(),
                    "media_type":media_type,
                    "origins":self.input_spans},
                "view":view.filter(|_| self.to != "regen").map(|v| &v.id),
                "target":{"notation":self.to,"profile":profile(self.to),"origins":output_spans,
                    "files":files.iter().map(|f| json!({"path":f.path,"bytes":f.bytes.len(),
                        "media_type":f.media,"sha256":sha256(f.bytes)})).collect::<Vec<_>>()},
                "projection":projection,
                "normalization":normalization,
                "omitted_from_text":omitted,
                "evidence_status":"presentation-not-evidence"
            });
            if let Some(topology) = self.topology {
                let fields = trace
                    .as_object_mut()
                    .ok_or_else(|| Error::missing("diagram exchange record"))?;
                fields.insert("source_layout".into(), json!(layout));
                fields.insert("aliases".into(), json!(topology.aliases));
            }
            let bytes = encode(&trace, limits)?;
            let sidecar = "diagram-exchange.json";
            let fields = report
                .as_object_mut()
                .ok_or_else(|| Error::missing("diagram publication record"))?;
            fields.insert(
                "exchange".into(),
                json!({"path":sidecar,"sha256":sha256(&bytes),"bytes":bytes.len()}),
            );
            if let Some(paths) = fields.get_mut("files").and_then(Value::as_array_mut) {
                paths.push(json!(sidecar));
            }
            let mut products = files;
            products.push(project_cli::File {
                path: sidecar.into(),
                media: "application/json",
                bytes: &bytes,
            });
            install(&products, report)
        }
    }

    pub(super) fn run(args: &Args, from: &str, to: &str, limits: &Limits) -> Result<(Value, u8)> {
        let root_path = args.values.get("--root").map_or(".", String::as_str);
        let root = HostRoot::authorize(Path::new(root_path))?;
        let install = |files: &[project_cli::File<'_>], mut report: Value| {
            let request = args
                .values
                .get("--request")
                .map_or("diagram-publication", String::as_str);
            let (generation, destinations) = project_cli::stage(files, request, limits)?;
            let output = args.get("--output")?;
            let initial = installation(root.install(&generation, &destinations, output, limits));
            let code = report_installation(&mut report, &root, output, initial, limits, true);
            Ok((report, code))
        };
        if args.command == "gsn" {
            let input = root.capture(args.get("--input")?, limits.control_bytes.min(1 << 20))?;
            let projection = project(args, &root, &input, limits)?;
            let mut files = products(&projection.rendered, limits)?;
            files.push(project_cli::File {
                path: "trace.json".into(),
                bytes: &projection.trace,
                media: "application/json",
            });
            let report = json!({"format":"regen.gsn-publication/1","transformation":"completed",
                "convenience":{"entry":"index.html"},"files":files.iter().map(|f| &f.path).collect::<Vec<_>>(),
                "evidence":"not_checked","completeness":"not_assessed"});
            return install(&files, report);
        }
        let input = args.get("--input")?;
        let original = if is_generated_source(from) {
            let maximum = transformation::input_maximum(limits);
            root.capture(input, maximum).map_err(|error| {
                if let Some(charge) = error.refusal.as_deref()
                    && charge.budget == "capture_bytes"
                {
                    return transformation::input_refusal(charge.observed, maximum);
                }
                error
            })?
        } else {
            root.capture(input, limits.control_bytes.min(1 << 20))?
        };
        let imported = notation(from)
            .map(|language| exchange::read(language, &original, limits, &NeverCancel))
            .transpose()?;
        let generated = if is_generated_source(from) {
            let depth = args
                .values
                .get("--depth")
                .and_then(|d| TransformationDepth::named(d))
                .unwrap_or(TransformationDepth::Full);
            Some(match from {
                "trace" => transformation::from_trace(&original, depth, limits, &NeverCancel)?,
                "workload" => {
                    transformation::from_workload(&original, None, depth, limits, &NeverCancel)?
                }
                "requirements" => {
                    transformation::from_requirements(&original, depth, limits, &NeverCancel)?
                }
                "metrics" => transformation::from_metrics(&original, depth, limits, &NeverCancel)?,
                "measurement" => {
                    transformation::from_measurement(&original, depth, limits, &NeverCancel)?
                }
                "rollout" => transformation::from_rollout(&original, depth, limits, &NeverCancel)?,
                "repo-graph"
                    if matches!(
                        args.values.get("--layout").map(String::as_str),
                        Some("bubble" | "bubble_graph")
                    ) =>
                {
                    transformation::repo_graph_to_bubble_book(
                        &original,
                        depth,
                        limits,
                        &NeverCancel,
                    )?
                }
                "repo-graph" => {
                    transformation::from_repo_graph(&original, depth, limits, &NeverCancel)?
                }
                _ => {
                    return Err(Error::invalid(
                        "usage",
                        "--from requires regen, mermaid, plantuml, trace, workload, rollout, repo-graph, requirements, metrics or measurement",
                    ));
                }
            })
        } else {
            None
        };
        let mut exchange = Exchange {
            from,
            to,
            source_profile: generated
                .as_ref()
                .map(|item| item.detected_profile)
                .or_else(|| profile(from)),
            original: &original,
            input_spans: imported.as_ref().map(|item| item.origins.as_slice()),
            topology: None,
        };
        let selection = args.values.get("--view").map(String::as_str);
        let imported_view = imported
            .as_ref()
            .and_then(|item| item.book.views.first())
            .or_else(|| {
                generated.as_ref().and_then(|item| {
                    selection
                        .and_then(|id| item.book.views.iter().find(|view| view.id == id))
                        .or_else(|| item.book.views.first())
                })
            });
        if is_source_target(to) {
            let native;
            let book = if let Some(input) = &imported {
                &input.book
            } else if let Some(input) = &generated {
                &input.book
            } else {
                native = diagram::decode(&original, limits, &NeverCancel)?;
                &native
            };
            let strict;
            let reduced;
            let serialized;
            let (path, media, bytes, spans) = if let Some(language) = notation(to) {
                let written = if args.values.contains_key("--projection") {
                    reduced =
                        exchange::write_topology(language, book, selection, limits, &NeverCancel)?;
                    exchange.topology = Some(&reduced);
                    &reduced.written
                } else {
                    strict = exchange::write(language, book, selection, limits, &NeverCancel)?;
                    &strict
                };
                let name = match language {
                    Notation::Mermaid => "diagram.mmd",
                    Notation::PlantUml => "diagram.puml",
                };
                (
                    name,
                    "text/plain",
                    written.bytes.as_slice(),
                    Some(written.origins.as_slice()),
                )
            } else {
                let bytes = if imported.is_some() || generated.is_some() {
                    serialized = encode(book, limits)?;
                    serialized.as_slice()
                } else {
                    original.as_slice()
                };
                ("diagram-data.json", "application/json", bytes, None)
            };
            let files = vec![project_cli::File {
                path: path.into(),
                media,
                bytes,
            }];
            let report = json!({"format":"regen.diagram-publication/1","transformation":"completed",
                "convenience":{"entry":path},"files":[path]});
            let view = if spans.is_some() {
                let id = selection.unwrap_or(&book.root);
                book.views.iter().find(|view| view.id == id)
            } else {
                imported_view
            };
            return exchange.publish(files, report, view, spans, limits, install);
        }
        let normalized = if let Some(item) = &imported {
            Some(encode(&item.book, limits)?)
        } else if let Some(item) = &generated {
            Some(encode(&item.book, limits)?)
        } else {
            None
        };
        let input = normalized.as_deref().unwrap_or(&original);
        let config = if let Some(path) = args.values.get("--config") {
            root.capture(path, limits.control_bytes)?
        } else {
            let value = json!({
                "format": "regen.diagram-config/1",
                "theme": "critx-ai-2026",
                "appearance": "system",
                "view": args.values.get("--view"),
            });
            encode(&value, limits)?
        };
        if to != "html" {
            use diagram::publication::{self, Format, ImageFormat};
            Document::parse(&config, limits)?;
            let config = serde_json::from_slice(&config)
                .map_err(|error| Error::invalid("diagram_render", error.to_string()))?;
            let (figures, extension, media, preview) = match to {
                "svg" => (
                    publication::render_images(
                        input,
                        &config,
                        ImageFormat::Svg,
                        limits,
                        &NeverCancel,
                    )?,
                    "svg",
                    "image/svg+xml",
                    None,
                ),
                #[cfg(feature = "diagram-png")]
                "png" => (
                    publication::render_images(
                        input,
                        &config,
                        ImageFormat::Png,
                        limits,
                        &NeverCancel,
                    )?,
                    "png",
                    "image/png",
                    None,
                ),
                "tikz" | "cetz" => {
                    let format = if to == "tikz" {
                        Format::Tikz
                    } else {
                        Format::Cetz
                    };
                    (
                        publication::render(input, &config, format, limits, &NeverCancel)?,
                        format.extension(),
                        "text/plain",
                        Some(format.preview()),
                    )
                }
                _ => return Err(Error::missing("diagram publication target")),
            };
            let mut files =
                Vec::with_capacity(figures.len() * if preview.is_some() { 2 } else { 1 });
            for figure in &figures {
                files.push(project_cli::File {
                    path: format!("{}/figure.{extension}", figure.directory),
                    bytes: &figure.source,
                    media,
                });
                if let Some(wrapper) = preview {
                    files.push(project_cli::File {
                        path: format!("{}/preview.{extension}", figure.directory),
                        bytes: wrapper.as_bytes(),
                        media,
                    });
                }
            }
            let entry = files
                .get(usize::from(preview.is_some()))
                .ok_or_else(|| Error::missing("publication entry"))?;
            let report = json!({"format":"regen.diagram-publication/1","transformation":"completed",
                "convenience":{"entry":entry.path,"media_type":entry.media},"files":files.iter().map(|f| &f.path).collect::<Vec<_>>()});
            return exchange.publish(files, report, imported_view, None, limits, install);
        }
        let source = ArtifactStorage::capture(
            "diagram-source",
            "diagram-source",
            "application/json",
            diagram::data_profile()?,
            input,
        )?;
        let configuration = ArtifactStorage::capture(
            "diagram-config",
            "configuration",
            "application/json",
            BindingStorage::new(diagram::CONFIG_ID, "1.0.0", sha256(diagram::CONFIG_SCHEMA))?,
            &config,
        )?;
        let rendered = diagram::render(
            &configuration,
            &config,
            &source,
            input,
            limits,
            &NeverCancel,
        )?;
        let files = products(&rendered, limits)?;
        let mut destinations = Vec::new();
        let mut geometry = None;
        if args.json {
            for product in &rendered.products {
                if product.report {
                    geometry = Some(parse_json(&product.bytes)?);
                }
                destinations.push(json!({"artifact_id":product.artifact.id(),"relative_path":product.destination}));
            }
        }
        let report = json!({"format":"regen.diagram-publication/1","transformation":"completed",
            "convenience":{"entry":"index.html","capacity":regen_core::capacity::SiteCapacity::of(limits).map(|c| c.id())},
            "diagram":geometry,"destinations":destinations});
        exchange.publish(files, report, imported_view, None, limits, install)
    }

    fn project(
        args: &Args,
        root: &HostRoot,
        input: &[u8],
        limits: &Limits,
    ) -> Result<diagram::gsn::Projection> {
        let mut sources = BTreeMap::new();
        let mut remaining = 16 << 20;
        for (key, path) in &args.sources {
            let bytes = root
                .capture(path, remaining.min(1 << 20))
                .map_err(|mut error| {
                    error.message = format!("{key} ({path}): {}", error.message);
                    error
                })?;
            remaining -= bytes.len() as u64;
            sources.insert(key.clone(), bytes);
        }
        diagram::gsn::transform(input, &sources, limits, &NeverCancel)
    }

    pub(crate) fn install_generated_book(
        root: &HostRoot,
        output_dir: &str,
        book: &diagram::Book,
        depth: &str,
        limits: &Limits,
    ) -> Result<(Value, u8)> {
        let site_limits = regen_core::capacity::SiteCapacity::SITE.limits();
        let effective = if limits.report_bytes >= site_limits.report_bytes {
            limits
        } else {
            &site_limits
        };
        let book_bytes = encode(book, effective)?;
        let config_value = json!({
            "format": "regen.diagram-config/1",
            "theme": "critx-ai-2026",
            "appearance": "system",
            "view": Value::Null,
        });
        let config_bytes = encode(&config_value, effective)?;
        let source = ArtifactStorage::capture(
            "diagram-source",
            "diagram-source",
            "application/json",
            diagram::data_profile()?,
            &book_bytes,
        )?;
        let configuration = ArtifactStorage::capture(
            "diagram-config",
            "configuration",
            "application/json",
            BindingStorage::new(diagram::CONFIG_ID, "1.0.0", sha256(diagram::CONFIG_SCHEMA))?,
            &config_bytes,
        )?;
        let rendered = diagram::render(
            &configuration,
            &config_bytes,
            &source,
            &book_bytes,
            effective,
            &NeverCancel,
        )?;
        let files = products(&rendered, effective)?;
        let file_names: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
        let (generation, destinations) =
            project_cli::stage(&files, "diagram-publication", effective)?;
        let initial = installation(root.install(&generation, &destinations, output_dir, effective));
        let mut install_report = json!({});
        let code = report_installation(
            &mut install_report,
            root,
            output_dir,
            initial,
            effective,
            true,
        );
        let summary = json!({
            "path": output_dir,
            "depth": depth,
            "views": book.views.len(),
            "entry": "index.html",
            "files": file_names,
            "installation": install_report["installation"],
        });
        Ok((summary, code))
    }

    fn products<'a>(
        rendered: &'a diagram::Rendered,
        limits: &Limits,
    ) -> Result<Vec<project_cli::File<'a>>> {
        let mut files = Vec::with_capacity(rendered.products.len());
        for product in &rendered.products {
            if product.artifact.media_type() == "text/html" {
                html::validate(
                    &product.bytes,
                    product.artifact.id(),
                    &html::ParsePolicy {
                        recovery: html::Recovery::Strict,
                        fragment: None,
                        scripting: false,
                    },
                    limits,
                    &NeverCancel,
                )?;
            }
            files.push(project_cli::File {
                path: product.destination.into(),
                bytes: &product.bytes,
                media: product.artifact.media_type(),
            });
        }
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(extra: &[&str]) -> Args {
        Args::parse(
            ["diagram", "--input", "absent.json", "--output", "out"]
                .into_iter()
                .chain(extra.iter().copied())
                .map(str::to_owned)
                .collect(),
        )
        .unwrap()
    }

    #[test]
    fn conflicting_configuration_refuses_before_source_capture() {
        let error = run(
            &args(&["--config", "absent-config.json", "--view", "root"]),
            &Limits::bounded(),
        )
        .unwrap_err();
        assert_eq!(error.code, "usage");
    }

    #[test]
    fn source_output_refuses_render_controls_before_capture() {
        for options in [
            ["--to", "regen", "--view", "diagram"],
            ["--to", "regen", "--config", "config.json"],
            ["--to", "mermaid", "--config", "config.json"],
            ["--to", "plantuml", "--config", "config.json"],
        ] {
            assert!(
                matches!(run(&args(&options), &Limits::bounded()), Err(e) if e.code == "usage")
            );
        }
    }

    #[test]
    fn capacity_is_a_diagram_control() {
        for name in ["bounded", "large"] {
            let limits = regen_core::capacity::SiteCapacity::from_name(name)
                .unwrap()
                .limits();
            // Admitted as a control: the absent source is what refuses.
            assert_ne!(
                run(&args(&["--capacity", name]), &limits).unwrap_err().code,
                "usage"
            );
        }
    }

    #[test]
    fn layout_is_exclusive_to_repository_graphs() {
        for (from, layout, allowed) in [
            ("repo-graph", "architecture", true),
            ("repo-graph", "bubble", true),
            ("repo-graph", "bubble_graph", true),
            ("repo-graph", "tree", false),
            ("regen", "bubble", false),
            ("trace", "architecture", false),
        ] {
            let input = args(&["--from", from, "--layout", layout]);
            let usage = matches!(run(&input, &Limits::bounded()), Err(e) if e.code == "usage");
            assert_ne!(usage, allowed, "{from} {layout}");
        }
    }

    #[test]
    fn graph_selection_is_not_a_diagram_control() {
        assert!(
            Args::parse(
                ["diagram", "--select", "node"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            )
            .is_err()
        );
    }

    #[test]
    fn output_cannot_replace_its_presentation_source() {
        let args = Args::parse(
            ["diagram", "--input", "out/source.json", "--output", "out"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        )
        .unwrap();
        assert!(run(&args, &Limits::bounded()).is_err());
    }

    #[cfg(not(feature = "diagram"))]
    #[test]
    fn unavailable_feature_refuses_before_reading_absent_source() {
        let error = run(&args(&[]), &Limits::bounded()).unwrap_err();
        assert_eq!(error.disposition, Disposition::Unsupported);
        assert_eq!(error.code, "diagram_unavailable");
    }
}
