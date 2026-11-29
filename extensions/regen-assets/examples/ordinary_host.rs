// SPDX-License-Identifier: Apache-2.0
//! Ordinary registry + assurance consumer. Native execution is caller-selected;
//! this example is not a grammar/runtime qualifier or an isolation authority.
#[path = "ordinary_host/scenario.rs"]
mod scenario;
use regen_assets::{AssetProvider, Language, native::NativeEngine};
use regen_build::{ExecutionIdentity, PackageIdentity, ProviderRegistry, descriptor_json};
use regen_core::{BindingStorage, Error, NeverCancel, Result, contracts::*, sha256};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::Path,
};

fn io_error(error: std::io::Error) -> Error {
    Error::invalid("consumer_io", error.to_string())
}
fn json_bytes(value: &impl serde::Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(value).map_err(|e| Error::invalid("consumer_json", e.to_string()))
}
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_error)?
        .write_all(bytes)
        .map_err(io_error)
}
fn read(path: &Path, maximum: u64) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path).map_err(io_error)?;
    let mut bytes = Vec::new();
    file.take(maximum + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > maximum {
        return Err(Error::limit("consumer file"));
    }
    Ok(bytes)
}
fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
    BindingStorage::new(id, "1.0.0", sha256(bytes))
}
fn observe(path: &Path, maximum: u64) -> Result<PackageIdentity> {
    let mut file = std::fs::File::open(path).map_err(io_error)?;
    let bytes = file.metadata().map_err(io_error)?.len();
    PackageIdentity::from_reader(&mut file, bytes, maximum, &NeverCancel)
}
struct Tee {
    input: std::fs::File,
    evidence: std::fs::File,
}
impl Read for Tee {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        let n = self.input.read(bytes)?;
        self.evidence.write_all(&bytes[..n])?;
        Ok(n)
    }
}

const LANGUAGES: [Language; 5] = [
    Language::Copy,
    Language::Css,
    Language::Javascript,
    Language::Scss,
    Language::Sass,
];
const IDS: [&str; 6] = [
    "assets-opaque",
    "assets-css",
    "assets-javascript",
    "assets-scss",
    "assets-sass",
    "assets-sass-css",
];
fn media(language: Language) -> &'static str {
    match language {
        Language::Copy => "application/octet-stream",
        Language::Css => "text/css",
        Language::Javascript => "text/javascript",
        Language::Scss => "text/x-scss",
        Language::Sass => "text/x-sass",
    }
}
fn with_descriptor<T>(
    index: usize,
    package: &PackageIdentity,
    limits: &Limits,
    action: impl FnOnce(&AdapterDescriptor<'_>) -> Result<T>,
) -> Result<T> {
    let language = if index == 5 {
        Language::Css
    } else {
        LANGUAGES[index]
    };
    let data = binding(language.profile(), regen_core::PROFILES_BYTES)?;
    let output = binding(
        if matches!(language, Language::Sass | Language::Scss) {
            Language::Css.profile()
        } else {
            data.id()
        },
        regen_core::PROFILES_BYTES,
    )?;
    let common = binding(
        "urn:regen:contract:common:1",
        regen_core::COMMON_SCHEMA_BYTES,
    )?;
    let config = binding(
        "regen.assets-config/1",
        include_bytes!("../contracts/config.schema.json"),
    )?;
    let results = binding(
        "regen.assets-result/1",
        include_bytes!("../contracts/result.schema.json"),
    )?;
    data.with_view(|data| {
        output.with_view(|output| {
            common.with_view(|common| {
                config.with_view(|config| {
                    results.with_view(|results| {
                        let input = MediaProfile {
                            media_type: media(language),
                            profile: data,
                        };
                        let product = MediaProfile {
                            media_type: if matches!(language, Language::Scss | Language::Sass) {
                                "text/css"
                            } else {
                                media(language)
                            },
                            profile: output,
                        };
                        let report = MediaProfile {
                            media_type: "application/json",
                            profile: results,
                        };
                        let inputs = [&input];
                        let outputs = [&product, &report];
                        let reports = [&report];
                        let streaming = Bool(false);
                        let kinds = [
                            Operation::Transform,
                            Operation::Parse,
                            Operation::Index,
                            Operation::Compare,
                        ];
                        let operations: [OperationDescriptor<'_>; 4] =
                            std::array::from_fn(|i| OperationDescriptor {
                                operation: &kinds[i],
                                inputs: &inputs,
                                outputs: if i == 0 { &outputs } else { &reports },
                                config_schema: if i == 0 { config } else { common },
                                result_schema: results,
                                determinism: OperationDescriptorDeterminism::PureDeterministic,
                                inverse_relations: &[],
                                limits,
                                required_capabilities: &[],
                                streaming: &streaming,
                            });
                        let all: [&OperationDescriptor<'_>; 4] =
                            std::array::from_fn(|i| &operations[i]);
                        action(&AdapterDescriptor {
                            format: AdapterDescriptorFormat,
                            id: &Id(IDS[index]),
                            version: &Version(env!("CARGO_PKG_VERSION")),
                            package_sha256: &Digest(package.sha256()),
                            contract_major: AdapterDescriptorContractMajor,
                            minor_min: AdapterDescriptorMinorMin,
                            minor_max: AdapterDescriptorMinorMax,
                            operations: &all,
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
}
fn implementation(identity: &ExecutionIdentity<'_>) -> Value {
    json!({"adapter_id":identity.adapter_id,"version":identity.version,"package_sha256":identity.package.sha256(),
        "descriptor_sha256":sha256(identity.descriptor),"runtime_closure":{"sha256":sha256(identity.runtime_closure),"bytes":identity.runtime_closure.len()}})
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 8 {
        return Err(Error::invalid(
            "usage",
            "assets_ordinary_host NEW_EXTERNAL_EVIDENCE_DIRECTORY PACKAGE_EXECUTABLE RUSTC_EXECUTABLE RUSTC_VERSION ESBUILD_REGISTRATION SASS_REGISTRATION EXPECTED_DIRECTORY CASE_OR_ALL",
        ));
    }
    let output = Path::new(&args[0]);
    let parent = output
        .parent()
        .ok_or_else(|| Error::invalid("output", "absolute evidence directory required"))?
        .canonicalize()
        .map_err(io_error)?;
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .map_err(io_error)?;
    if !output.is_absolute() || parent.starts_with(&source) {
        return Err(Error::invalid(
            "output",
            "evidence must be external to the source tree",
        ));
    }
    let expected_root = Path::new(&args[6]).canonicalize().map_err(io_error)?;
    if expected_root.starts_with(&source) {
        return Err(Error::invalid(
            "expected",
            "precommitted expected artifacts must be external",
        ));
    }
    let selection = args[7]
        .to_str()
        .ok_or_else(|| Error::invalid("case", "UTF-8 case name required"))?;
    if selection != "all" && !scenario::CASES.iter().any(|case| case.name == selection) {
        return Err(Error::invalid("case", "unknown case"));
    }
    std::fs::create_dir(output).map_err(io_error)?;
    let limits = Limits::bounded();
    let input = std::fs::File::open(&args[1]).map_err(io_error)?;
    let length = input.metadata().map_err(io_error)?.len();
    let evidence = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output.join("package.bin"))
        .map_err(io_error)?;
    let package = PackageIdentity::from_reader(
        &mut Tee { input, evidence },
        length,
        limits.stream_bytes,
        &NeverCancel,
    )?;
    let running = observe(
        &std::env::current_exe().map_err(io_error)?,
        limits.stream_bytes,
    )?;
    scenario::require(
        package.sha256() == running.sha256() && package.len() == running.len(),
        "explicit package must be the running consumer executable",
    )?;
    let compiler = observe(Path::new(&args[2]), limits.stream_bytes)?;
    let version = args[3]
        .to_str()
        .ok_or_else(|| Error::invalid("toolchain", "UTF-8 rustc version required"))?;
    let toolchain = BindingStorage::new("rustc", version, compiler.sha256())?;
    write(&output.join("toolchain.json"), &json_bytes(&toolchain)?)?;
    let esbuild_bytes = read(Path::new(&args[4]), limits.control_bytes)?;
    let sass_bytes = read(Path::new(&args[5]), limits.control_bytes)?;
    let decode = |bytes: &[u8]| regen_build::executable::Registration::from_json(bytes, &limits);
    // The engine and ordinary implementation identity bind the exact same
    // ordered serialized Registration array, not the original JSON whitespace.
    let esbuild_registrations = vec![decode(&esbuild_bytes)?];
    let sass_registrations = vec![decode(&sass_bytes)?, decode(&esbuild_bytes)?];
    let esbuild_runtime = serde_json::to_vec(&esbuild_registrations)
        .map_err(|e| Error::invalid("registration", e.to_string()))?;
    let sass_runtime = serde_json::to_vec(&sass_registrations)
        .map_err(|e| Error::invalid("registration", e.to_string()))?;
    let esbuild = NativeEngine::new(
        Language::Css,
        esbuild_registrations,
        &sha256(&esbuild_runtime),
    )?;
    let sass = NativeEngine::new(Language::Scss, sass_registrations, &sha256(&sass_runtime))?;
    write(&output.join("esbuild.registration.json"), &esbuild_bytes)?;
    write(&output.join("sass.registration.json"), &sass_bytes)?;
    write(&output.join("esbuild.runtime.json"), &esbuild_runtime)?;
    write(&output.join("sass.runtime.json"), &sass_runtime)?;
    let sources: &[(&str, &[u8])] = &[
        ("consumer", include_bytes!("ordinary_host.rs")),
        (
            "consumer-scenario",
            include_bytes!("ordinary_host/scenario.rs"),
        ),
        ("asset-provider", include_bytes!("../src/provider.rs")),
        ("asset-config", include_bytes!("../src/provider/config.rs")),
        ("asset-empty", include_bytes!("../src/provider/empty.rs")),
        ("asset-inventory", include_bytes!("../src/inventory.rs")),
        (
            "asset-obligations",
            include_bytes!("../src/provider/obligations.rs"),
        ),
        ("asset-io", include_bytes!("../src/provider/io.rs")),
        ("asset-verify", include_bytes!("../src/provider/verify.rs")),
        ("asset-native", include_bytes!("../src/native.rs")),
        (
            "asset-native-memory",
            include_bytes!("../src/native/memory.rs"),
        ),
        ("asset-native-wire", include_bytes!("../src/native/wire.rs")),
        ("asset-lib", include_bytes!("../src/lib.rs")),
        (
            "asset-results",
            include_bytes!("../contracts/result.schema.json"),
        ),
        (
            "asset-config-schema",
            include_bytes!("../contracts/config.schema.json"),
        ),
        (
            "source-loss",
            include_bytes!("../contracts/source-loss.json"),
        ),
    ];
    let runtime = json_bytes(
        &json!({"format":"regen.ordinary-assets-consumer.runtime/1","package_sha256":package.sha256(),
        "toolchain":toolchain,"esbuild_runtime_sha256":sha256(&esbuild_runtime),"sass_runtime_sha256":sha256(&sass_runtime),
        "sources":sources.iter().map(|(id,bytes)| json!({"id":id,"sha256":sha256(bytes),"bytes":bytes.len()})).collect::<Vec<_>>(),
        "isolation":"trusted_in_process","custody":"observed executable and source receipts; loaded wrapper/system closure not independently qualified"}),
    )?;
    write(&output.join("wrapper.runtime.json"), &runtime)?;
    for (id, bytes) in sources {
        write(&output.join(format!("{id}.source")), bytes)?;
    }
    with_descriptor(0, &package, &limits, |copy_d| {
        with_descriptor(1, &package, &limits, |css_d| {
            with_descriptor(2, &package, &limits, |js_d| {
                with_descriptor(3, &package, &limits, |scss_d| {
                    with_descriptor(4, &package, &limits, |sass_d| {
                        with_descriptor(5, &package, &limits, |sass_css_d| {
                            let descriptors = [copy_d, css_d, js_d, scss_d, sass_d, sass_css_d];
                            let descriptor_bytes = descriptors
                                .iter()
                                .map(|d| descriptor_json(d, limits.control_bytes))
                                .collect::<Result<Vec<_>>>()?;
                            let runtimes = [
                                &runtime[..],
                                &esbuild_runtime[..],
                                &esbuild_runtime[..],
                                &sass_runtime[..],
                                &sass_runtime[..],
                                &sass_runtime[..],
                            ];
                            let identities: Vec<_> = descriptors
                                .iter()
                                .zip(&descriptor_bytes)
                                .zip(runtimes)
                                .map(|((descriptor, bytes), runtime)| ExecutionIdentity {
                                    adapter_id: descriptor.id.0,
                                    version: descriptor.version.0,
                                    package: &package,
                                    descriptor: bytes,
                                    runtime_closure: runtime,
                                })
                                .collect();
                            let copy = AssetProvider::new(copy_d, Language::Copy, None)?;
                            let css = AssetProvider::new(css_d, Language::Css, Some(&esbuild))?;
                            let js =
                                AssetProvider::new(js_d, Language::Javascript, Some(&esbuild))?;
                            let scss = AssetProvider::new(scss_d, Language::Scss, Some(&sass))?;
                            let indented = AssetProvider::new(sass_d, Language::Sass, Some(&sass))?;
                            let sass_css =
                                AssetProvider::new(sass_css_d, Language::Css, Some(&sass))?;
                            let providers: [&dyn regen_core::OperationProvider; 6] =
                                [&copy, &css, &js, &scss, &indented, &sass_css];
                            let implementations: Vec<_> =
                                identities.iter().map(implementation).collect();
                            for (descriptor, bytes) in descriptors.iter().zip(&descriptor_bytes) {
                                write(
                                    &output.join(format!("{}.descriptor.json", descriptor.id.0)),
                                    bytes,
                                )?;
                            }
                            let mut observations = Vec::new();
                            for case in scenario::CASES
                                .iter()
                                .filter(|case| selection == "all" || case.name == selection)
                            {
                                let mut registry = ProviderRegistry::default();
                                let mut comparison_registry = ProviderRegistry::default();
                                for (provider, identity) in providers.iter().zip(&identities) {
                                    registry.register(None, *provider, identity, &limits)?;
                                    comparison_registry
                                        .register(None, *provider, identity, &limits)?;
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
                                    &expected_root,
                                    &inputs,
                                    &mut registry,
                                    &mut comparison_registry,
                                )?);
                            }
                            write(
                                &output.join("consumer-results.json"),
                                &json_bytes(
                                    &json!({"cases":observations,"qualification":"not_claimed",
            "inverse":"absent; no original/identity substitution","domain_acceptance":"not_recorded","external_action":"not_authorized"}),
                                )?,
                            )
                        })
                    })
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
