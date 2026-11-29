// SPDX-License-Identifier: Apache-2.0
//! Registry and assurance consumer; does not test grammar conformance.
#[path = "ordinary_host/scenario.rs"]
mod scenario;
use regen_build::{ExecutionIdentity, ProviderRegistry, descriptor_json};
use regen_core::{BindingStorage, Error, Result, contracts::*, sha256};
use regen_render::provider::{self, Profile, RenderProvider};
use serde_json::{Value, json};
use std::{io::Read, path::Path};

fn read(path: &Path, maximum: u64) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path).map_err(io_error)?;
    let mut bytes = Vec::new();
    file.take(maximum + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > maximum {
        return Err(Error::limit("consumer identity bytes"));
    }
    Ok(bytes)
}
fn file_digest(path: &Path, maximum: u64) -> Result<String> {
    let mut file = std::fs::File::open(path).map_err(io_error)?;
    let mut hasher = regen_core::StreamHasher::default();
    let mut buffer = [0u8; 65_536];
    let mut total = 0u64;
    loop {
        let count = file.read(&mut buffer).map_err(io_error)?;
        if count == 0 {
            return Ok(hasher.finish());
        }
        total = total
            .checked_add(count as u64)
            .ok_or_else(|| Error::limit("toolchain bytes"))?;
        if total > maximum {
            return Err(Error::limit("toolchain bytes"));
        }
        hasher.update(&buffer[..count]);
    }
}
fn io_error(error: std::io::Error) -> Error {
    Error::invalid("consumer_io", error.to_string())
}
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_error)?;
    file.write_all(bytes).map_err(io_error)
}
fn json_bytes(value: &impl serde::Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(value).map_err(|e| Error::invalid("consumer_json", e.to_string()))
}
fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
    BindingStorage::new(id, "1.0.0", sha256(bytes))
}

struct DescriptorSpec<'a> {
    id: &'a str,
    operations: &'a [Operation],
    data: &'a BindingStorage,
    media: &'a str,
    config: &'a BindingStorage,
    results: &'a BindingStorage,
}
fn with_descriptor<T>(
    spec: &DescriptorSpec<'_>,
    package: &[u8],
    limits: &Limits,
    use_descriptor: impl FnOnce(&AdapterDescriptor<'_>) -> Result<T>,
) -> Result<T> {
    spec.data.with_view(|data| {
        spec.config.with_view(|config| {
            spec.results.with_view(|results| {
                let common = binding(
                    "urn:regen:contract:common:1",
                    regen_core::COMMON_SCHEMA_BYTES,
                )?;
                let html = binding("html-pinned-tree-construction", regen_core::PROFILES_BYTES)?;
                let json_profile = binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES)?;
                common.with_view(|common| {
                    html.with_view(|html| {
                        json_profile.with_view(|json_profile| {
                            let input = MediaProfile {
                                media_type: spec.media,
                                profile: data,
                            };
                            let template_profile = Binding {
                                id: &Id("tera-pinned-renderer"),
                                version: html.version,
                                sha256: html.sha256,
                            };
                            let template_input = MediaProfile {
                                media_type: "text/x-tera",
                                profile: &template_profile,
                            };
                            let report = MediaProfile {
                                media_type: "application/json",
                                profile: common,
                            };
                            // Parse reports have their own actual result profile. A parser
                            // must not accidentally inherit F's common-profile report streams.
                            let parser_report = MediaProfile {
                                media_type: "application/json",
                                profile: results,
                            };
                            let document = MediaProfile {
                                media_type: "text/html",
                                profile: html,
                            };
                            let json_result = MediaProfile {
                                media_type: "application/json",
                                profile: json_profile,
                            };
                            let inputs = [&input];
                            // Rendering consumes JSON context and declared Tera resources;
                            // RenderConfig binds their distinct primary/resource roles.
                            let render_inputs = [&input, &template_input];
                            let render_outputs = [&report, &document];
                            let report_outputs = [&report];
                            let comparison_outputs = [&report, &json_result];
                            let parser_outputs = [&parser_report];
                            let streaming = Bool(false);
                            let operations: Vec<_> = spec
                                .operations
                                .iter()
                                .map(|operation| OperationDescriptor {
                                    operation,
                                    inputs: if *operation == Operation::Render {
                                        &render_inputs
                                    } else {
                                        &inputs
                                    },
                                    outputs: match operation {
                                        Operation::Parse => &parser_outputs,
                                        Operation::Render => &render_outputs,
                                        Operation::Compare => &comparison_outputs,
                                        _ => &report_outputs,
                                    },
                                    config_schema: config,
                                    result_schema: results,
                                    determinism: OperationDescriptorDeterminism::PureDeterministic,
                                    inverse_relations: &[],
                                    limits,
                                    required_capabilities: &[],
                                    streaming: &streaming,
                                })
                                .collect();
                            let operation_refs: Vec<_> = operations.iter().collect();
                            let id = Id(spec.id);
                            let version = Version(env!("CARGO_PKG_VERSION"));
                            let digest = sha256(package);
                            let package_sha256 = Digest(&digest);
                            let target = Id("compiled-pure");
                            use_descriptor(&AdapterDescriptor {
                                format: AdapterDescriptorFormat,
                                id: &id,
                                version: &version,
                                package_sha256: &package_sha256,
                                contract_major: AdapterDescriptorContractMajor,
                                minor_min: AdapterDescriptorMinorMin,
                                minor_max: AdapterDescriptorMinorMax,
                                operations: &operation_refs,
                                license_expression: "Apache-2.0",
                                notices: &[],
                                dependencies: &[],
                                targets: &[&target],
                            })
                        })
                    })
                })
            })
        })
    })
}
fn implementation(identity: &ExecutionIdentity<'_>) -> Value {
    json!({"adapter_id":identity.adapter_id,"version":identity.version,
        "package_sha256":identity.package.sha256(),"descriptor_sha256":sha256(identity.descriptor),
        "runtime_closure":{"sha256":sha256(identity.runtime_closure),"bytes":identity.runtime_closure.len()}})
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 {
        return Err(Error::invalid(
            "usage",
            "ordinary_host NEW_EVIDENCE_DIRECTORY RUSTC_EXECUTABLE RUSTC_VERSION",
        ));
    }
    let output = Path::new(&args[0]);
    let parent = output
        .parent()
        .ok_or_else(|| Error::invalid("output", "absolute output directory required"))?
        .canonicalize()
        .map_err(io_error)?;
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .map_err(io_error)?;
    if !output.is_absolute() || parent.starts_with(&source) {
        return Err(Error::invalid(
            "output",
            "evidence must be outside the source tree",
        ));
    }
    std::fs::create_dir(output).map_err(io_error)?;
    let limits = Limits::bounded();
    let package = read(
        &std::env::current_exe().map_err(io_error)?,
        limits.stream_bytes,
    )?;
    let observed_package = regen_build::PackageIdentity::from_bytes(
        &package,
        limits.stream_bytes,
        &regen_core::NeverCancel,
    )?;
    let compiler_digest = file_digest(Path::new(&args[1]), limits.stream_bytes)?;
    let version = args[2]
        .to_str()
        .ok_or_else(|| Error::invalid("toolchain", "UTF-8 version required"))?;
    let toolchain = BindingStorage::new("rustc", version, compiler_digest)?;
    // Exact embedded source/contract receipts and the actual running executable,
    // not an identity synthesized from a crate version or a test fixture string.
    let sources: &[(&str, &[u8])] = &[
        ("renderer-provider", include_bytes!("../src/provider.rs")),
        ("renderer-evidence", include_bytes!("../src/evidence.rs")),
        ("renderer-template", include_bytes!("../src/template.rs")),
        ("renderer-html", include_bytes!("../src/html.rs")),
        (
            "formats-provider",
            include_bytes!("../../regen-formats/src/provider.rs"),
        ),
        (
            "formats-source",
            include_bytes!("../../regen-formats/src/source.rs"),
        ),
        (
            "render-source-provenance",
            include_bytes!("../source-provenance/manifest.json"),
        ),
        ("consumer", include_bytes!("ordinary_host.rs")),
        (
            "consumer-scenario",
            include_bytes!("ordinary_host/scenario.rs"),
        ),
    ];
    let runtime = json_bytes(&json!({"format":"regen.ordinary-render-consumer.runtime/1",
        "compiled_package_sha256":sha256(&package),"toolchain":toolchain,
        "source_bindings":sources.iter().map(|(id,bytes)|json!({"id":id,"sha256":sha256(bytes),"bytes":bytes.len()})).collect::<Vec<_>>(),
        "custody":"compiled executable and embedded source receipts; dynamic loader/system closure not independently qualified",
        "isolation":"trusted_in_process"}))?;
    write(&output.join("runtime.json"), &runtime)?;
    write(&output.join("package.bin"), &package)?;
    write(&output.join("toolchain.json"), &json_bytes(&toolchain)?)?;
    for (id, bytes) in sources {
        write(&output.join(format!("{id}.source")), bytes)?;
    }
    let tera = binding("tera-pinned-renderer", regen_core::PROFILES_BYTES)?;
    let html = binding("html-pinned-tree-construction", regen_core::PROFILES_BYTES)?;
    let json_profile = binding("json-rfc8259-unique-utf8", regen_core::PROFILES_BYTES)?;
    let render_config = binding("urn:regen:render:config:1", provider::CONFIG_SCHEMA)?;
    let render_results = binding("urn:regen:render:results:1", provider::RESULT_SCHEMA)?;
    let format_config = binding(
        "urn:regen:formats:config:1",
        regen_formats::CONFIG_SCHEMA_BYTES,
    )?;
    let format_results = binding(
        "urn:regen:formats:results:1",
        regen_formats::RESULT_SCHEMA_BYTES,
    )?;
    let forward_spec = DescriptorSpec {
        id: "regen-render-forward",
        operations: &[Operation::Render],
        data: &json_profile,
        media: "application/json",
        config: &render_config,
        results: &render_results,
    };
    let tera_spec = DescriptorSpec {
        id: "regen-render-tera-extractor",
        operations: &[Operation::Parse, Operation::Index],
        data: &tera,
        media: "text/x-tera",
        config: &render_config,
        results: &render_results,
    };
    let html_spec = DescriptorSpec {
        id: "regen-render-html-observer",
        operations: &[Operation::Parse, Operation::Index, Operation::Compare],
        data: &html,
        media: "text/html",
        config: &render_config,
        results: &render_results,
    };
    let json_spec = DescriptorSpec {
        id: "regen-formats-json-observer",
        operations: &[Operation::Parse, Operation::Index, Operation::Compare],
        data: &json_profile,
        media: "application/json",
        config: &format_config,
        results: &format_results,
    };
    with_descriptor(&forward_spec, &package, &limits, |forward_descriptor| {
        with_descriptor(&tera_spec, &package, &limits, |tera_descriptor| {
            with_descriptor(&html_spec, &package, &limits, |html_descriptor| {
                with_descriptor(&json_spec, &package, &limits, |json_descriptor| {
                    let descriptors = [
                        forward_descriptor,
                        tera_descriptor,
                        html_descriptor,
                        json_descriptor,
                    ];
                    let descriptor_bytes = descriptors
                        .iter()
                        .map(|d| descriptor_json(d, limits.control_bytes))
                        .collect::<Result<Vec<_>>>()?;
                    let identities: Vec<_> = descriptors
                        .iter()
                        .zip(&descriptor_bytes)
                        .map(|(descriptor, bytes)| ExecutionIdentity {
                            adapter_id: descriptor.id.0,
                            version: descriptor.version.0,
                            package: &observed_package,
                            descriptor: bytes,
                            runtime_closure: &runtime,
                        })
                        .collect();
                    let forward = RenderProvider::new(forward_descriptor, Profile::Tera)?;
                    let extractor = RenderProvider::new(tera_descriptor, Profile::Tera)?;
                    let html_provider = RenderProvider::new(html_descriptor, Profile::Html)?;
                    let json_provider = regen_formats::provider::FormatProvider::new(
                        json_descriptor,
                        regen_formats::Profile::Json,
                    )?;
                    let providers: [&dyn regen_core::OperationProvider; 4] =
                        [&forward, &extractor, &html_provider, &json_provider];
                    for (descriptor, bytes) in descriptors.iter().zip(&descriptor_bytes) {
                        write(
                            &output.join(format!("{}.descriptor.json", descriptor.id.0)),
                            bytes,
                        )?;
                    }
                    let implementations: Vec<_> = identities.iter().map(implementation).collect();
                    let mut observations = Vec::new();
                    for case in scenario::CASES {
                        let mut registry = ProviderRegistry::default();
                        let mut comparison_registry = ProviderRegistry::default();
                        for (provider, identity) in providers.iter().zip(&identities) {
                            registry.register(None, *provider, identity, &limits)?;
                            comparison_registry.register(None, *provider, identity, &limits)?;
                        }
                        let inputs = scenario::ConsumerInputs {
                            implementations: &implementations,
                            runtime: &runtime,
                            toolchain: &toolchain,
                            limits: &limits,
                        };
                        observations.push(scenario::run(
                            case,
                            output,
                            &inputs,
                            &mut registry,
                            &mut comparison_registry,
                        )?);
                    }
                    write(
                        &output.join("consumer-results.json"),
                        &json_bytes(&json!({
            "cases":observations,"inverse":"absent; never identity or original substitution",
            "qualification":"not_claimed","domain_acceptance":"not_recorded",
            "external_action":"not_authorized"}))?,
                    )
                })
            })
        })
    })
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{}: {}", error.code, error.message);
        std::process::exit(1);
    }
}
