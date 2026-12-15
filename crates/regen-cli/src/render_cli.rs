// SPDX-License-Identifier: Apache-2.0
//! Direct JSON context over the generic renderer and ordinary build/install path.
use super::*;

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(serde_json::Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--input",
            "--template",
            "--output",
            "--request",
            "--capacity",
        ],
        true,
    )?;
    args.get("--input")?;
    args.get("--template")?;
    let output = args.get("--output")?;
    if args
        .values
        .get("--request")
        .is_some_and(|id| !regen_core::valid_id(id))
    {
        return Err(Error::invalid("usage", "--request requires a valid ID"));
    }
    args.protect_inputs(output, Some(args.root_path()))?;
    #[cfg(not(feature = "site"))]
    {
        let _ = limits;
        Err(Error::new(
            Disposition::Unsupported,
            "site_unavailable",
            "render requires an explicitly site-enabled binary; rebuild regen-cli with --features site",
        ))
    }
    #[cfg(feature = "site")]
    enabled::run(args, limits)
}

#[cfg(feature = "site")]
pub(crate) mod enabled {
    use super::*;
    use crate::site_cli::enabled::{
        CaptureMetadata, Controls, INTERNAL, admit_report, binding, encode, operation, profile,
        resource,
    };
    use regen_core::contracts::*;
    use regen_render::{
        provider::{self, Profile, RenderProvider},
        site::ResourceKind,
    };
    use serde_json::{Value, json};
    use std::{borrow::Cow, path::Path};

    fn implementation(identity: &ExecutionIdentity<'_>) -> Value {
        json!({"adapter_id":identity.adapter_id,"version":identity.version,
            "package_sha256":identity.package.sha256(),"descriptor_sha256":sha256(identity.descriptor),
            "runtime_closure":{"sha256":sha256(identity.runtime_closure),"bytes":identity.runtime_closure.len()}})
    }

    // Describe the actual compiled generic providers, including their separate
    // render input/resource profiles and zero-output native parser capabilities.
    fn with_descriptor<T>(
        selected: Profile,
        package: &build::PackageIdentity,
        limits: &Limits,
        use_descriptor: impl FnOnce(&AdapterDescriptor<'_>) -> Result<T>,
    ) -> Result<T> {
        let common = regen_core::CommonContract::V2.binding()?;
        let config = binding("urn:regen:render:config:1", provider::CONFIG_SCHEMA)?;
        let results = binding("urn:regen:render:results:1", provider::RESULT_SCHEMA)?;
        let json_profile = profile("json-rfc8259-unique-utf8")?;
        let tera = profile("tera-pinned-renderer")?;
        let html = profile("html-pinned-tree-construction")?;
        common.with_view(|common| {
            config.with_view(|config| {
                results.with_view(|results| {
                    json_profile.with_view(|json_profile| {
                        tera.with_view(|tera| {
                            html.with_view(|html| {
                                let json_input = MediaProfile {
                                    media_type: "application/json",
                                    profile: json_profile,
                                };
                                let template = MediaProfile {
                                    media_type: "text/x-tera",
                                    profile: tera,
                                };
                                let document = MediaProfile {
                                    media_type: "text/html",
                                    profile: html,
                                };
                                let report = MediaProfile {
                                    media_type: "application/json",
                                    profile: common,
                                };
                                let parser_report = MediaProfile {
                                    media_type: "application/json",
                                    profile: results,
                                };
                                let render_inputs = [&json_input, &template];
                                let render_outputs = [&document, &report];
                                let parse_inputs = [if selected == Profile::Tera {
                                    &template
                                } else {
                                    &document
                                }];
                                let parse_outputs = [&parser_report];
                                let streaming = Bool(false);
                                let render = OperationDescriptor {
                                    operation: &Operation::Render,
                                    inputs: &render_inputs,
                                    outputs: &render_outputs,
                                    config_schema: config,
                                    result_schema: results,
                                    determinism: OperationDescriptorDeterminism::PureDeterministic,
                                    inverse_relations: &[],
                                    limits,
                                    required_capabilities: &[],
                                    streaming: &streaming,
                                };
                                let parse = OperationDescriptor {
                                    operation: &Operation::Parse,
                                    inputs: &parse_inputs,
                                    outputs: &parse_outputs,
                                    config_schema: config,
                                    result_schema: results,
                                    determinism: OperationDescriptorDeterminism::PureDeterministic,
                                    inverse_relations: &[],
                                    limits,
                                    required_capabilities: &[],
                                    streaming: &streaming,
                                };
                                let render_operations = [&render, &parse];
                                let parse_operations = [&parse];
                                use_descriptor(&AdapterDescriptor {
                                    format: AdapterDescriptorFormat,
                                    id: &Id(if selected == Profile::Tera {
                                        "regen-render-tera"
                                    } else {
                                        "regen-render-html"
                                    }),
                                    version: &Version(env!("CARGO_PKG_VERSION")),
                                    package_sha256: &Digest(package.sha256()),
                                    contract_major: AdapterDescriptorContractMajor::new(
                                        regen_core::CommonContract::V2,
                                    ),
                                    minor_min: AdapterDescriptorMinorMin,
                                    minor_max: AdapterDescriptorMinorMax,
                                    operations: if selected == Profile::Tera {
                                        &render_operations
                                    } else {
                                        &parse_operations
                                    },
                                    license_expression: "Apache-2.0",
                                    notices: &[],
                                    dependencies: &[],
                                    targets: &[&Id("compiled-pure")],
                                })
                            })
                        })
                    })
                })
            })
        })
    }

    fn prepare(
        controls: &mut Controls<'_>,
        input: &Value,
        template: &Value,
        implementations: &[Value; 3],
        limits: &Limits,
    ) -> Result<(Vec<u8>, Value)> {
        let common = regen_core::CommonContract::V2.binding()?;
        let json_schema = regen_core::CommonContract::V1.binding()?;
        let config_profile = binding("urn:regen:render:config:1", provider::CONFIG_SCHEMA)?;
        let mut resources = Vec::new();
        for blob in &controls.blobs {
            if blob.artifact.id()
                != input["id"]
                    .as_str()
                    .ok_or_else(|| Error::missing("context identity"))?
            {
                resources.push(resource(
                    &blob.name,
                    serde_json::to_value(&blob.artifact)
                        .map_err(|e| Error::invalid("render_controls", e.to_string()))?,
                    "template",
                ));
            }
        }
        let mut domain = Value::Null;
        for (index, (id, bytes)) in [
            (
                "urn:regen:contract:common:1",
                regen_core::COMMON_SCHEMA_BYTES,
            ),
            ("regen.profiles/1", regen_core::PROFILES_BYTES),
            ("urn:regen:render:config:1", provider::CONFIG_SCHEMA),
            ("urn:regen:render:results:1", provider::RESULT_SCHEMA),
            ("urn:regen:render:domain:1", provider::DOMAIN_SCHEMA),
            ("urn:regen:render:escaping:1", provider::ESCAPING_SCHEMA),
            (
                "urn:regen:render:html-policy:1",
                provider::HTML_POLICY_SCHEMA,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("schema-{index}");
            let artifact = controls.control(&name, "schema", binding(id, bytes)?, bytes, limits)?;
            if bytes == provider::DOMAIN_SCHEMA {
                domain = artifact.clone();
            }
            resources.push(resource(
                &format!("{INTERNAL}{name}.json"),
                artifact,
                "schema",
            ));
        }
        let escaping = controls.control(
            "escaping",
            "escaping-policy",
            profile("json-rfc8259-unique-utf8")?,
            encode(
                &json!({"format":"regen.escape-policy/1","conversion":"string_only",
                "embedded_html":false,"environment":{},"attributes":"safe_quoted_site"}),
                limits,
            )?,
            limits,
        )?;
        resources.push(resource(
            &format!("{INTERNAL}escaping.json"),
            escaping.clone(),
            "data",
        ));
        let html_policy = controls.control(
            "html-policy",
            "html-policy",
            profile("json-rfc8259-unique-utf8")?,
            encode(
                &json!({"recovery":"strict","fragment":null,"scripting":false}),
                limits,
            )?,
            limits,
        )?;
        resources.push(resource(
            &format!("{INTERNAL}html-policy.json"),
            html_policy,
            "data",
        ));
        let configuration = json!({"format":"regen.render-config/1","profile":profile("tera-pinned-renderer")?,
            "context":"html_text","template":template["id"],
            "escaping_policy":{"id":escaping["id"],"version":"1.0.0","sha256":escaping["sha256"]},
            "trusted_safe_inputs":[],"domain_schema":{"id":domain["id"],"version":"1.0.0","sha256":domain["sha256"]}});
        let config = controls.control(
            "render-config",
            "configuration",
            config_profile.clone(),
            encode(&configuration, limits)?,
            limits,
        )?;
        let mut parsers = Vec::new();
        for (index, selected) in [
            profile("json-rfc8259-unique-utf8")?,
            profile("tera-pinned-renderer")?,
            profile("html-pinned-tree-construction")?,
        ]
        .into_iter()
        .enumerate()
        {
            let schema = if index == 0 {
                &json_schema
            } else {
                &config_profile
            };
            let name = format!("parse-{index}");
            let artifact = controls.control(&name, "configuration", schema.clone(),
                encode(&json!({"format":"regen.parse-config/1","profile":selected,"mode":"strict",
                    "frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"}), limits)?, limits)?;
            resources.push(resource(
                &format!("{INTERNAL}{name}.json"),
                artifact.clone(),
                "data",
            ));
            let parser = operation(
                &implementations[index],
                "parse",
                &selected,
                &artifact,
                schema,
            );
            let name = format!("validator-{index}");
            let artifact = controls.control(
                &name,
                "format-validator",
                common.clone(),
                encode(&parser, limits)?,
                limits,
            )?;
            resources.push(resource(
                &format!("{INTERNAL}{name}.json"),
                artifact,
                "data",
            ));
            parsers.push(parser);
        }
        let policy = json!({"dimensions":["format_validity"],
            "equivalence":{"id":{"id":"render-exact-payload","version":"1.0.0","sha256":sha256(regen_core::PROFILES_BYTES)},
                "object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"unsupported",
                "unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved",
                "trivia":"significant","datetime":"typed_components","allowed_losses":[]},
            "inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":parsers[0],
            "expected_relation":null,"isolation":"trusted_in_process","payload_disclosure_required":false});
        let artifact = controls.control(
            "policy",
            "evaluation-policy",
            common.clone(),
            encode(&policy, limits)?,
            limits,
        )?;
        resources.push(resource(
            &format!("{INTERNAL}policy.json"),
            artifact,
            "data",
        ));
        let mut expected = Vec::new();
        let mut destinations = Vec::new();
        for (role, media, selected, kind, destination) in [
            (
                "document",
                "text/html",
                profile("html-pinned-tree-construction")?,
                "primary_required",
                "index.html",
            ),
            (
                "observations",
                "application/json",
                common.clone(),
                "report",
                "regen-render.json",
            ),
        ] {
            let declaration = json!({"id":role,"role":role,"media_type":media,"profile":selected,"kind":kind,
                "maximum_bytes":limits.output_bytes.min(limits.stream_bytes).min(limits.memory_bytes / 8)});
            let name = format!("declaration-{role}");
            let artifact = controls.control(
                &name,
                "output-declaration",
                common.clone(),
                encode(&declaration, limits)?,
                limits,
            )?;
            resources.push(resource(
                &format!("{INTERNAL}{name}.json"),
                artifact,
                "data",
            ));
            expected.push(json!({"role":role,"kind":kind,"minimum":1,"maximum":1,
                "media_profiles":[{"media_type":media,"profile":selected}]}));
            destinations.push(json!({"artifact_id":role,"relative_path":destination}));
        }
        let mut plan = json!({"format":"regen.build-plan/1","inputs":[input],"nodes":[{"id":"render","kind":"adapter",
            "operation":operation(&implementations[1], "render", &profile("tera-pinned-renderer")?, &config, &config_profile),
            "inputs":[{"role":input["role"],"artifact_id":input["id"]}],
            "resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},
            "outputs":expected,"depends_on":[]}],"destinations":destinations,"limits":limits});
        let provisional = encode(&plan, limits)?;
        if provisional.len() as u64 > controls.maximum(limits)? {
            return Err(Error::limit("render CLI plan capture"));
        }
        let document = Document::parse(&provisional, limits)?;
        build::wire::with_plan(&document, |typed| {
            plan["nodes"][0]["resources"]["closure_sha256"] =
                json!(build::resource_closure_sha256(typed.nodes[0].resources)?);
            Ok(())
        })?;
        Ok((encode(&plan, limits)?, configuration))
    }

    pub(crate) fn validate_sources(args: &Args) -> Result<()> {
        for name in args.sources.keys() {
            let folded = name.to_ascii_lowercase();
            if folded.starts_with(INTERNAL)
                || matches!(folded.as_str(), "document.json" | "document.html")
            {
                return Err(Error::invalid(
                    "render_resource",
                    format!(
                        "reserved logical resource name {name:?}; --input and --template cannot be overridden"
                    ),
                ));
            }
        }
        Ok(())
    }

    pub(crate) struct Inputs<'a> {
        controls: Controls<'a>,
        input: Value,
        template: Value,
        sources: Vec<Value>,
    }

    pub(crate) fn capture<'a>(
        args: &Args,
        limits: &Limits,
        mut read: impl FnMut(&str, u64) -> Result<Cow<'a, [u8]>>,
    ) -> Result<Inputs<'a>> {
        let mut controls = Controls::default();
        let mut capture = |name: &str, path: &str, context: bool| -> Result<Value> {
            let maximum = controls.maximum(limits)?.min(limits.stream_bytes);
            let bytes = read(path, maximum).map_err(|error| {
                Error::new(
                    error.disposition,
                    error.code,
                    format!("render source {name:?} at {path:?}: {}", error.message),
                )
            })?;
            controls.add(
                name,
                if context {
                    ResourceKind::Data
                } else {
                    ResourceKind::Template
                },
                CaptureMetadata {
                    id: &format!("source-{}", sha256(name.as_bytes())),
                    role: if context { "source" } else { "template" },
                    media: if context {
                        "application/json"
                    } else {
                        "text/x-tera"
                    },
                    profile: profile(if context {
                        "json-rfc8259-unique-utf8"
                    } else {
                        "tera-pinned-renderer"
                    })?,
                },
                bytes,
                limits,
            )
        };
        let input = capture("document.json", args.get("--input")?, true)?;
        let template = capture("document.html", args.get("--template")?, false)?;
        let mut sources = vec![
            json!({"name":"document.json","file":args.get("--input")?,"artifact":input}),
            json!({"name":"document.html","file":args.get("--template")?,"artifact":template}),
        ];
        for (name, path) in &args.sources {
            let artifact = capture(name, path, false)?;
            sources.push(json!({"name":name,"file":path,"artifact":artifact}));
        }
        let components = components::Plan::document(args, limits, false)?;
        for (name, bytes) in components.templates {
            let artifact = controls.add(
                &name,
                ResourceKind::Template,
                CaptureMetadata {
                    id: &format!("source-{}", sha256(name.as_bytes())),
                    role: "template",
                    media: "text/x-tera",
                    profile: profile("tera-pinned-renderer")?,
                },
                bytes,
                limits,
            )?;
            sources.push(json!({"name":name,"file":format!("library:{name}"),"artifact":artifact}));
        }
        Ok(Inputs {
            controls,
            input,
            template,
            sources,
        })
    }

    /// The actual executable is observed once per invocation, not on every tick.
    pub(crate) struct Renderer {
        package: build::PackageIdentity,
        baseline_descriptor: Vec<u8>,
        runtime: Vec<u8>,
    }

    pub(crate) struct Rendered {
        pub(crate) evaluation: build::Evaluation,
        configuration: Value,
        request: String,
    }

    impl Renderer {
        pub(crate) fn new(limits: &Limits) -> Result<Self> {
            let package = build::host::observe_running_package(limits.stream_bytes)
                .map_err(|e| project_cli::hint(e, "stream_bytes"))?;
            let baseline_descriptor = build::json::with_descriptor(&package, |descriptor| {
                build::descriptor_json(descriptor, limits.control_bytes)
            })?;
            let runtime = encode(
                &json!({"compiled_package_sha256":package.sha256(),
                "runtime_custody":"not_independently_qualified","isolation":"trusted_in_process"}),
                limits,
            )?;
            Ok(Self {
                package,
                baseline_descriptor,
                runtime,
            })
        }

        pub(crate) fn render(
            &self,
            args: &Args,
            inputs: &mut Inputs<'_>,
            limits: &Limits,
            cancellation: &dyn regen_core::Cancellation,
        ) -> std::result::Result<Rendered, build::EvaluationFailure> {
            let baseline_identity = ExecutionIdentity {
                adapter_id: "regen-build",
                version: env!("CARGO_PKG_VERSION"),
                package: &self.package,
                descriptor: &self.baseline_descriptor,
                runtime_closure: &self.runtime,
            };
            let mut diagnostics = build::ProviderDiagnostics::default();
            let result = with_descriptor(Profile::Tera, &self.package, limits, |tera_descriptor| {
                with_descriptor(Profile::Html, &self.package, limits, |html_descriptor| {
                    let tera_bytes = build::descriptor_json(tera_descriptor, limits.control_bytes)?;
                    let html_bytes = build::descriptor_json(html_descriptor, limits.control_bytes)?;
                    let tera_identity = ExecutionIdentity {
                        adapter_id: "regen-render-tera",
                        version: env!("CARGO_PKG_VERSION"),
                        package: &self.package,
                        descriptor: &tera_bytes,
                        runtime_closure: &self.runtime,
                    };
                    let html_identity = ExecutionIdentity {
                        adapter_id: "regen-render-html",
                        version: env!("CARGO_PKG_VERSION"),
                        package: &self.package,
                        descriptor: &html_bytes,
                        runtime_closure: &self.runtime,
                    };
                    let (plan_bytes, configuration) = prepare(
                        &mut inputs.controls,
                        &inputs.input,
                        &inputs.template,
                        &[
                            implementation(&baseline_identity),
                            implementation(&tera_identity),
                            implementation(&html_identity),
                        ],
                        limits,
                    )?;
                    let request = args.values.get("--request").cloned().unwrap_or_else(|| {
                        format!(
                            "render-{}",
                            sha256(
                                format!("regen.render-cli-request/1\n{}", sha256(&plan_bytes))
                                    .as_bytes()
                            )
                        )
                    });
                    let reader = inputs.controls.reader()?;
                    let tera = RenderProvider::new(tera_descriptor, Profile::Tera)?;
                    let html = RenderProvider::new(html_descriptor, Profile::Html)?;
                    let document = Document::parse(&plan_bytes, limits)?;
                    build::wire::with_plan(&document, |plan| {
                        build::json::with_registry(
                            plan,
                            &baseline_identity,
                            &reader,
                            &[
                                build::json::CompiledRegistration {
                                    node: None,
                                    provider: &tera,
                                    identity: &tera_identity,
                                },
                                build::json::CompiledRegistration {
                                    node: None,
                                    provider: &html,
                                    identity: &html_identity,
                                },
                            ],
                            |registry, _, _| {
                                // The products are held under the capacity of this run: a
                                // registry's own store admits a share of the bounded memory.
                                if limits.memory_bytes > Limits::bounded().memory_bytes {
                                    registry.set_payload_store(build::PayloadStore::memory_shared(
                                        limits,
                                        regen_core::ByteLedger::new(limits.spool_bytes),
                                    ));
                                }
                                let evaluation = build::evaluate(
                                    plan, &request, &reader, registry, cancellation,
                                ).map_err(|mut error| {
                                    diagnostics = registry.take_provider_diagnostics();
                                    if error.disposition == Disposition::DependencyIncomplete {
                                        error.message.push_str("; declare template prerequisites with --source NAME=FILE (logical template name and root-relative file); no include/import files are discovered automatically");
                                    }
                                    error
                                })?;
                                Ok(Rendered {
                                    evaluation,
                                    configuration,
                                    request,
                                })
                            },
                        )
                    })
                })
            });
            result.map_err(|mut error| {
                if error.code == "original_format_validity"
                    && let Ok(validation) = serde_json::from_str::<
                        build::assurance::metadata::ValidationFailure,
                    >(&error.message)
                    && let Some(source) = inputs.sources.iter().find(|source| {
                        source.pointer("/artifact/id").and_then(Value::as_str)
                            == Some(validation.artifact.id())
                    })
                    && let Some(path) = source.get("file").and_then(Value::as_str)
                {
                    error
                        .message
                        .insert_str(0, &format!("check render source {path:?}: "));
                }
                build::EvaluationFailure {
                    error,
                    provider_diagnostics: diagnostics,
                }
            })
        }
    }

    pub(super) fn run(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
        validate_sources(args)?;
        let root_path = args.values.get("--root").map_or(".", String::as_str);
        let root = HostRoot::authorize(Path::new(root_path))?;
        let mut inputs = capture(args, limits, |path, maximum| {
            root.capture(path, maximum).map(Cow::Owned)
        })?;
        let renderer = Renderer::new(limits)?;
        let rendered = match renderer.render(args, &mut inputs, limits, &NeverCancel) {
            Ok(rendered) => rendered,
            Err(failure) => {
                return provider_failure_result(
                    failure.error,
                    &failure.provider_diagnostics,
                    limits.report_bytes.min(limits.memory_bytes / 8),
                    args.json,
                );
            }
        };
        let evaluation = rendered.evaluation;
        // Complete every fallible inspection read before host effects.
        let mut report = parse_json(&evaluation.report_json()?)?;
        let observations = evaluation
            .generation
            .get("observations")
            .ok_or_else(|| Error::missing("accepted render observations"))?
            .read_bytes(limits.report_bytes, &NeverCancel)?;
        report["render"] = parse_json(&observations)?;
        report["destinations"] = json!(
            evaluation
                .destinations
                .iter()
                .map(|(id, path)| json!({"artifact_id":id,"relative_path":path}))
                .collect::<Vec<_>>()
        );
        report["capture_limitations"] = json!(build::host::CAPTURE_LIMITATION);
        report["convenience"] = json!({"command":"render","request_id":rendered.request,
            "configuration":rendered.configuration,"sources":inputs.sources,"root":root_path,
            "output":args.get("--output")?,"entry":"index.html",
            "generated":{"configuration":true,"request":!args.values.contains_key("--request")},
            "capacity":regen_core::capacity::SiteCapacity::of(limits).map(|capacity| capacity.id()),
            "qualification":"not_claimed"});
        admit_report(&report, limits)?;
        let output = args.get("--output")?;
        let initial = installation(root.install(
            &evaluation.generation,
            &evaluation.destinations,
            output,
            limits,
        ));
        let code = report_installation(&mut report, &root, output, initial, limits, true);
        Ok((report, code))
    }
}
