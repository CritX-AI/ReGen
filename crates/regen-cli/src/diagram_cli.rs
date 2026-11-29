// SPDX-License-Identifier: Apache-2.0
//! CLI-owned controls; presentation admission and installation use ordinary native seams.
use super::*;

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(serde_json::Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--input",
            "--output",
            "--config",
            "--view",
            "--request",
            "--capacity",
        ],
        false,
    )?;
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
    enabled::run(args, limits)
}

#[cfg(feature = "diagram")]
mod enabled {
    use super::*;
    use regen_core::{ArtifactStorage, BindingStorage, BorrowedReader, BoundedBytes};
    use regen_render::diagram::{self, provider::DiagramProvider};
    use serde_json::{Value, json};
    use std::borrow::Cow;

    fn encode(value: &Value, limits: &Limits) -> Result<Vec<u8>> {
        let mut bytes = BoundedBytes::new(limits.control_bytes.min(limits.memory_bytes / 8));
        serde_json::to_writer(&mut bytes, value)
            .map_err(|_| Error::limit("diagram CLI control bytes"))?;
        Ok(bytes.into_bytes())
    }
    fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
        BindingStorage::new(id, "1.0.0", sha256(bytes))
    }
    struct Captured {
        artifact: ArtifactStorage,
        bytes: Cow<'static, [u8]>,
    }
    #[derive(Default)]
    struct Controls(Vec<Captured>);
    impl Controls {
        fn add(
            &mut self,
            id: &str,
            role: &str,
            profile: BindingStorage,
            bytes: impl Into<Cow<'static, [u8]>>,
        ) -> Result<Value> {
            let bytes = bytes.into();
            let artifact = ArtifactStorage::capture(id, role, "application/json", profile, &bytes)?;
            let value = serde_json::to_value(&artifact)
                .map_err(|e| Error::invalid("diagram_controls", e.to_string()))?;
            self.0.push(Captured { artifact, bytes });
            Ok(value)
        }
        fn reader(&self) -> Result<BorrowedReader<'_>> {
            let mut reader = BorrowedReader::default();
            for captured in &self.0 {
                reader.insert(&captured.artifact, &captured.bytes)?;
            }
            Ok(reader)
        }
    }
    fn resource(id: &str, artifact: Value, kind: &str) -> Value {
        json!({"logical_id":id,"artifact":artifact,"kind":kind,"base":null})
    }
    fn operation(
        implementation: &Value,
        name: &str,
        profile: &BindingStorage,
        config: &Value,
        schema: &BindingStorage,
    ) -> Value {
        json!({"implementation":implementation,"operation":name,"profile":profile,
            "config":{"artifact":config,"schema":schema}})
    }
    // Each resource is a real byte-bound ordinary evaluator input, not hidden
    // renderer state. The input diagram itself is never serialized through Value.
    fn prepare(
        controls: &mut Controls,
        input: Vec<u8>,
        config: Vec<u8>,
        implementation: &Value,
        limits: &Limits,
    ) -> Result<Vec<u8>> {
        let common = binding(
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        )?;
        let config_profile = binding(diagram::CONFIG_ID, diagram::CONFIG_SCHEMA)?;
        let source = controls.add(
            "diagram-source",
            "diagram-source",
            diagram::data_profile()?,
            input,
        )?;
        let config = controls.add(
            "diagram-config",
            "configuration",
            config_profile.clone(),
            config,
        )?;
        let mut resources = Vec::new();
        for (index, (id, bytes)) in [
            (
                "urn:regen:contract:common:1",
                regen_core::COMMON_SCHEMA_BYTES,
            ),
            ("regen.profiles/1", regen_core::PROFILES_BYTES),
            (diagram::DATA_ID, diagram::DATA_SCHEMA),
            (diagram::CONFIG_ID, diagram::CONFIG_SCHEMA),
            (diagram::RESULT_ID, diagram::RESULT_SCHEMA),
            ("urn:regen:diagram:palette:1", diagram::PALETTE_SCHEMA),
            ("urn:regen:diagram:metadata:1", diagram::METADATA_SCHEMA),
            (
                "urn:regen:diagram:view-context:1",
                diagram::VIEW_CONTEXT_SCHEMA,
            ),
            (
                "urn:regen:diagram:colors:1",
                diagram::palette::COLORS_SCHEMA,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("schema-{index}");
            let artifact = controls.add(&name, "schema", binding(id, bytes)?, bytes)?;
            resources.push(resource(&name, artifact, "schema"));
        }
        for (id, bytes) in [
            ("diagram-palette-numeric", diagram::PALETTE_NUMERIC),
            ("diagram-palette-default", diagram::DEFAULT_PALETTE),
            ("diagram-preview-policy", diagram::PREVIEW_POLICY),
        ] {
            let artifact = controls.add(id, "presentation-policy", binding(id, bytes)?, bytes)?;
            resources.push(resource(id, artifact, "data"));
        }
        let mut parsers = Vec::new();
        for (index, profile) in [diagram::data_profile()?, diagram::html_profile()?]
            .into_iter()
            .enumerate()
        {
            let name = format!("parse-{index}");
            let bytes = encode(
                &json!({"format":"regen.diagram-parse/1","profile":profile}),
                limits,
            )?;
            let artifact = controls.add(&name, "configuration", config_profile.clone(), bytes)?;
            resources.push(resource(&name, artifact.clone(), "data"));
            let parser = operation(
                implementation,
                "parse",
                &profile,
                &artifact,
                &config_profile,
            );
            let name = format!("validator-{index}");
            let artifact = controls.add(
                &name,
                "format-validator",
                common.clone(),
                encode(&parser, limits)?,
            )?;
            resources.push(resource(&name, artifact, "data"));
            parsers.push(parser);
        }
        let policy = json!({
            "dimensions":["format_validity"],
            "equivalence":{"id":{"id":"diagram-exact-payload","version":"1.0.0","sha256":sha256(diagram::DATA_SCHEMA)},
                "object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"unsupported",
                "unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved",
                "trivia":"significant","datetime":"typed_components","allowed_losses":[]},
            "inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":parsers[0],
            "expected_relation":null,"isolation":"trusted_in_process","payload_disclosure_required":false
        });
        let artifact = controls.add(
            "evaluation-policy",
            "evaluation-policy",
            common.clone(),
            encode(&policy, limits)?,
        )?;
        resources.push(resource("policy.json", artifact, "data"));
        let mut expected = Vec::new();
        let mut destinations = Vec::new();
        for output in diagram::plan_outputs()? {
            let kind = if output.report {
                "report"
            } else {
                "primary_required"
            };
            let declaration = json!({"id":output.id,"role":output.id,"media_type":output.media_type,
                "profile":output.profile,"kind":kind,"maximum_bytes":limits.report_bytes});
            let name = format!("declaration-{}", expected.len());
            let artifact = controls.add(
                &name,
                "output-declaration",
                common.clone(),
                encode(&declaration, limits)?,
            )?;
            resources.push(resource(&name, artifact, "data"));
            expected.push(json!({"role":output.id,"kind":kind,"minimum":1,"maximum":1,
                "media_profiles":[{"media_type":output.media_type,"profile":output.profile}]}));
            destinations.push(json!({"artifact_id":output.id,"relative_path":output.destination}));
        }
        let mut plan = json!({"format":"regen.build-plan/1","inputs":[source],"nodes":[{
            "id":"diagram","kind":"adapter","operation":operation(implementation, "render", &diagram::profile()?, &config, &config_profile),
            "inputs":[{"role":"diagram-source","artifact_id":"diagram-source"}],
            "resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},
            "outputs":expected,"depends_on":[]}],"destinations":destinations,"limits":limits});
        let provisional = encode(&plan, limits)?;
        let document = Document::parse(&provisional, limits)?;
        build::wire::with_plan(&document, |typed| {
            plan["nodes"][0]["resources"]["closure_sha256"] =
                json!(build::resource_closure_sha256(typed.nodes[0].resources)?);
            Ok(())
        })?;
        encode(&plan, limits)
    }

    pub(super) fn run(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
        let root_path = args.values.get("--root").map_or(".", String::as_str);
        let root = HostRoot::authorize(Path::new(root_path))?;
        let input = root.capture(args.get("--input")?, limits.control_bytes)?;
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
        // Check config keys before observing its values. The provider's native
        // JSON/diagram admission checks the raw input without reserializing it.
        Document::parse(&config, limits)?;
        let observed_config = parse_json(&config)?;
        let package = build::host::observe_running_package(limits.stream_bytes)?;
        let baseline_descriptor = build::json::with_descriptor(&package, |descriptor| {
            build::descriptor_json(descriptor, limits.control_bytes)
        })?;
        let runtime = encode(
            &json!({"compiled_package_sha256":package.sha256(),
            "runtime_custody":"not_independently_qualified","isolation":"trusted_in_process"}),
            limits,
        )?;
        let baseline_identity = ExecutionIdentity {
            adapter_id: "regen-build",
            version: env!("CARGO_PKG_VERSION"),
            package: &package,
            descriptor: &baseline_descriptor,
            runtime_closure: &runtime,
        };
        diagram::provider::with_descriptor_for(limits, package.sha256(), |descriptor| {
            let descriptor_bytes = build::descriptor_json(descriptor, limits.control_bytes)?;
            let identity = ExecutionIdentity {
                adapter_id: "regen-diagram-render",
                version: env!("CARGO_PKG_VERSION"),
                package: &package,
                descriptor: &descriptor_bytes,
                runtime_closure: &runtime,
            };
            let implementation = json!({"adapter_id":identity.adapter_id,"version":identity.version,
                "package_sha256":package.sha256(),"descriptor_sha256":sha256(&descriptor_bytes),
                "runtime_closure":{"sha256":sha256(&runtime),"bytes":runtime.len()}});
            let mut controls = Controls::default();
            let plan_bytes = prepare(&mut controls, input, config, &implementation, limits)?;
            // The frozen plan binds actual source/config/schema/parser/policy/
            // declaration/implementation bytes and selected limits, not paths.
            let generated_request;
            let request = if let Some(request) = args.values.get("--request") {
                request.as_str()
            } else {
                generated_request = format!(
                    "diagram-{}",
                    sha256(
                        format!("regen.diagram-cli-request/1\n{}", sha256(&plan_bytes)).as_bytes()
                    )
                );
                &generated_request
            };
            let reader = controls.reader()?;
            let provider = DiagramProvider::new(descriptor)?;
            let document = Document::parse(&plan_bytes, limits)?;
            build::wire::with_plan(&document, |plan| {
                build::json::with_registry(
                    plan,
                    &baseline_identity,
                    &reader,
                    &[build::json::CompiledRegistration {
                        node: None,
                        provider: &provider,
                        identity: &identity,
                    }],
                    |registry, _, _| {
                        // The products are held under the capacity of this run: a
                        // registry's own store admits a share of the bounded memory.
                        if limits.memory_bytes > Limits::bounded().memory_bytes {
                            registry.set_payload_store(build::PayloadStore::memory_shared(
                                limits,
                                regen_core::ByteLedger::new(limits.spool_bytes),
                            ));
                        }
                        let evaluation =
                            match build::evaluate(plan, request, &reader, registry, &NeverCancel) {
                                Ok(evaluation) => evaluation,
                                Err(error) => {
                                    return provider_failure_result(
                                        error,
                                        &registry.take_provider_diagnostics(),
                                        limits.report_bytes.min(limits.memory_bytes / 8),
                                        args.json,
                                    );
                                }
                            };
                        // All fallible report serialization/reads precede install.
                        let mut report = parse_json(&evaluation.report_json()?)?;
                        let diagram_report = evaluation
                            .generation
                            .get("diagram-report")
                            .ok_or_else(|| Error::missing("accepted diagram report"))?
                            .read_bytes(limits.report_bytes, &NeverCancel)?;
                        report["diagram"] = parse_json(&diagram_report)?;
                        report["destinations"] = json!(
                            evaluation
                                .destinations
                                .iter()
                                .map(|(id, path)| json!({"artifact_id":id,"relative_path":path}))
                                .collect::<Vec<_>>()
                        );
                        report["capture_limitations"] = json!(build::host::CAPTURE_LIMITATION);
                        report["convenience"] = json!({"request_id":request,"configuration":observed_config,
                            "input":args.get("--input")?,"config_file":args.values.get("--config"),
                            "root":root_path,"output":args.get("--output")?,
                            "generated":{"configuration":!args.values.contains_key("--config"),"request":!args.values.contains_key("--request")},
                            "capacity":regen_core::capacity::SiteCapacity::of(limits).map(|capacity| capacity.id()),
                            "evidence_status":"presentation-not-evidence"});
                        let output = args.get("--output")?;
                        let initial = installation(root.install(
                            &evaluation.generation,
                            &evaluation.destinations,
                            output,
                            limits,
                        ));
                        let code =
                            report_installation(&mut report, &root, output, initial, limits, true);
                        Ok((report, code))
                    },
                )
            })
        })?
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
