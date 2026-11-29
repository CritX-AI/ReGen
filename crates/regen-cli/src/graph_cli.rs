// SPDX-License-Identifier: Apache-2.0
//! CLI-owned controls; graph admission, evaluation and installation use the ordinary seams.
use super::*;

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(serde_json::Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--input",
            "--output",
            "--config",
            "--select",
            "--from",
            "--to",
            "--max-hops",
            "--request",
            "--capacity",
        ],
        false,
    )?;
    args.get("--input")?;
    let output = args.get("--output")?;
    let generated_flags = ["--from", "--to", "--max-hops"];
    if args.values.contains_key("--config")
        && (!args.selected.is_empty()
            || generated_flags
                .iter()
                .any(|flag| args.values.contains_key(*flag)))
    {
        return Err(Error::invalid(
            "usage",
            "--config cannot be mixed with --select or path flags",
        ));
    }
    let path_count = ["--from", "--to", "--max-hops"]
        .iter()
        .filter(|flag| args.values.contains_key(**flag))
        .count();
    if path_count != 0 && path_count != 3 {
        return Err(Error::invalid(
            "usage",
            "path selection requires --from, --to and --max-hops together",
        ));
    }
    if args.selected.iter().any(|id| !regen_core::valid_id(id)) {
        return Err(Error::invalid("usage", "--select requires a valid ID"));
    }
    for flag in ["--from", "--to", "--request"] {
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
    let max_hops = args
        .values
        .get("--max-hops")
        .map(|value| {
            if value.is_empty()
                || !value.bytes().all(|byte| byte.is_ascii_digit())
                || (value.len() > 1 && value.starts_with('0'))
            {
                return Err(Error::invalid(
                    "usage",
                    "--max-hops requires an unsigned decimal without leading zeros",
                ));
            }
            let hops = value
                .parse::<usize>()
                .map_err(|_| Error::limit("graph path hop bound"))?;
            if hops as u64 > limits.dag_nodes {
                return Err(Error::limit("graph path hop bound"));
            }
            Ok(hops)
        })
        .transpose()?;
    args.protect_inputs(output, Some(args.root_path()))?;
    #[cfg(not(feature = "graph"))]
    {
        let _ = max_hops;
        Err(Error::new(
            Disposition::Unsupported,
            "graph_unavailable",
            "graph requires an explicitly graph-enabled regen binary; rebuild regen-cli with --features graph",
        ))
    }
    #[cfg(feature = "graph")]
    enabled::run(args, limits, max_hops)
}

#[cfg(feature = "graph")]
mod enabled {
    use super::*;
    use regen_core::{ArtifactStorage, BindingStorage, BorrowedReader, BoundedBytes};
    use regen_render::graph::{self, provider::GraphProvider};
    use serde_json::{Value, json};
    use std::borrow::Cow;

    fn encode(value: &Value, limits: &Limits) -> Result<Vec<u8>> {
        let mut bytes = BoundedBytes::new(limits.control_bytes.min(limits.memory_bytes / 8));
        serde_json::to_writer(&mut bytes, value)
            .map_err(|_| Error::limit("graph CLI control bytes"))?;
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
                .map_err(|e| Error::invalid("graph_controls", e.to_string()))?;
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
    // renderer state. The input graph itself is never serialized through Value.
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
        let config_profile = binding(graph::CONFIG_ID, graph::CONFIG_SCHEMA)?;
        let source = controls.add(
            "graph-source",
            "graph-source",
            graph::data_profile()?,
            input,
        )?;
        let config = controls.add(
            "graph-config",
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
            (graph::DATA_ID, graph::DATA_SCHEMA),
            (graph::CONFIG_ID, graph::CONFIG_SCHEMA),
            (graph::RESULT_ID, graph::RESULT_SCHEMA),
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("schema-{index}");
            let artifact = controls.add(&name, "schema", binding(id, bytes)?, bytes)?;
            resources.push(resource(&name, artifact, "schema"));
        }
        let mut parsers = Vec::new();
        for (index, profile) in [
            graph::data_profile()?,
            graph::html_profile()?,
            graph::svg_profile()?,
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("parse-{index}");
            let bytes = encode(
                &json!({"format":"regen.graph-parse/1","profile":profile}),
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
            "equivalence":{"id":{"id":"graph-exact-payload","version":"1.0.0","sha256":sha256(graph::DATA_SCHEMA)},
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
        for output in graph::plan_outputs()? {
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
            "id":"graph","kind":"adapter","operation":operation(implementation, "render", &graph::profile()?, &config, &config_profile),
            "inputs":[{"role":"graph-source","artifact_id":"graph-source"}],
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

    pub(super) fn run(
        args: &Args,
        limits: &Limits,
        max_hops: Option<usize>,
    ) -> Result<(Value, u8)> {
        let root_path = args.values.get("--root").map_or(".", String::as_str);
        let root = HostRoot::authorize(Path::new(root_path))?;
        // The source is copied byte for byte into graph-data.json: capture it
        // under the product bound of the selected capacity.
        let maximum = graph::product_maximum(limits);
        let input = root.capture(args.get("--input")?, maximum).map_err(|error| {
            if error.disposition != Disposition::LimitExceeded {
                return error;
            }
            let larger = regen_core::capacity::SiteCapacity::ALL
                .into_iter()
                .map(|capacity| (capacity, graph::product_maximum(&capacity.limits())))
                .find(|(_, bytes)| *bytes > maximum);
            Error::limit(format!(
                "graph input above {maximum} bytes, the product bound of these limits (graph-data.json is its exact copy); {}",
                larger.map_or_else(
                    || "no named capacity admits more".to_owned(),
                    |(capacity, bytes)| format!(
                        "the {} capacity admits up to {bytes} bytes (--capacity {})",
                        capacity.name(),
                        capacity.name()
                    )
                )
            ))
        })?;
        let config = if let Some(path) = args.values.get("--config") {
            root.capture(path, limits.control_bytes)?
        } else {
            let value = json!({
                "format": "regen.graph-config/1",
                "bounds": regen_core::graph::Bounds::selected(limits),
                "selected": &args.selected,
                "path": max_hops.map(|max_hops| json!({
                    "from": &args.values["--from"],
                    "to": &args.values["--to"],
                    "max_hops": max_hops,
                })),
            });
            encode(&value, limits)?
        };
        // Check config keys before observing its values. The provider's native
        // JSON/graph admission checks the raw input without reserializing it.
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
        graph::provider::with_descriptor_for(limits, package.sha256(), |descriptor| {
            let descriptor_bytes = build::descriptor_json(descriptor, limits.control_bytes)?;
            let identity = ExecutionIdentity {
                adapter_id: "regen-graph-render",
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
                    "graph-{}",
                    sha256(
                        format!("regen.graph-cli-request/1\n{}", sha256(&plan_bytes)).as_bytes()
                    )
                );
                &generated_request
            };
            let reader = controls.reader()?;
            let provider = GraphProvider::new(descriptor)?;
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
                        let graph_report = evaluation
                            .generation
                            .get("graph-report")
                            .ok_or_else(|| Error::missing("accepted graph report"))?
                            .read_bytes(limits.report_bytes, &NeverCancel)?;
                        report["graph"] = parse_json(&graph_report)?;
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
                            "evidence_status":"supplied_findings_not_independently_verified"});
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
