// SPDX-License-Identifier: Apache-2.0
//! Incremental evaluation through an explicit memo: unchanged rebuilds reuse
//! every node and rewrite no installed file; each declared input class
//! recreates exactly its dependents; a node without a host declaration is
//! never reused, while a declaration that omits an input reuses a stale
//! output (the documented limit: declarations are the host's assertion); an
//! unusable entry or key recreates the node; and every incremental result
//! equals a cold build byte for byte.
use regen_build::{
    COMMON_SCHEMA_SHA256, ExecutionIdentity, PROFILES_SHA256, evaluate,
    host::{HostRoot, InstallOutcome},
    json::CompiledRegistration,
    memo::{InputDeclaration, Memo, MemoContext, MemoStore, NodeOutcome, Outcome},
    wire::with_plan,
};
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, InvocationContext, NeverCancel,
    OperationProvider, OutputSink, contracts::*, sha256,
};
use regen_formats::json::Document;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "regen-memo-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Reads an undeclared input (a host value the plan never names) and writes it.
struct Echo<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    value: &'a Cell<u32>,
    calls: &'a Cell<u32>,
}
impl OperationProvider for Echo<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        self.calls.set(self.calls.get() + 1);
        let declaration = context
            .invocation
            .resources
            .resources
            .iter()
            .find(|r| r.artifact.role.0 == "output-declaration")
            .unwrap()
            .artifact;
        let mut bytes = vec![0; declaration.bytes as usize];
        context.reader.read_at(declaration, 0, &mut bytes).unwrap();
        let declaration = regen_build::DeclarationStorage::from_json(&bytes).unwrap();
        let stream = declaration.with_view(|d| sink.begin(d)).unwrap();
        sink.write(stream, format!("[{}]", self.value.get()).as_bytes())
            .unwrap();
        sink.end(stream).unwrap();
        Disposition::Completed
    }
}
fn with_echo_descriptor<T>(
    fixture: &Fixture,
    use_descriptor: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> T {
    let profile_id = Id("json-rfc8259-unique-utf8");
    let version = Version("1.0.0");
    let profile_digest = Digest(PROFILES_SHA256);
    let profile = Binding {
        id: &profile_id,
        version: &version,
        sha256: &profile_digest,
    };
    let common_id = Id("urn:regen:contract:common:1");
    let common_digest = Digest(COMMON_SCHEMA_SHA256);
    let common = Binding {
        id: &common_id,
        version: &version,
        sha256: &common_digest,
    };
    let media = MediaProfile {
        media_type: "application/json",
        profile: &profile,
    };
    // Both profiles use the same schema. The operation can select either without
    // changing the input artifact, output declaration or provider descriptor.
    let alternate = Binding {
        id: &Id("echo-json"),
        ..profile
    };
    let other = MediaProfile {
        profile: &alternate,
        ..media
    };
    let media_refs = [&media, &other];
    let limits = Limits::bounded();
    let streaming = Bool(false);
    let transform = OperationDescriptor {
        operation: &Operation::Transform,
        inputs: &media_refs,
        outputs: &media_refs,
        config_schema: &common,
        result_schema: &profile,
        determinism: OperationDescriptorDeterminism::PureDeterministic,
        inverse_relations: &[],
        limits: &limits,
        required_capabilities: &[],
        streaming: &streaming,
    };
    let operations = [&transform];
    let id = Id(fixture.echo_id);
    let adapter_version = Version(fixture.echo_version);
    let digest = Digest(fixture.echo_package.sha256());
    let target = Id("compiled-pure");
    let targets = [&target];
    use_descriptor(&AdapterDescriptor {
        format: AdapterDescriptorFormat,
        id: &id,
        version: &adapter_version,
        package_sha256: &digest,
        contract_major: AdapterDescriptorContractMajor,
        minor_min: AdapterDescriptorMinorMin,
        minor_max: AdapterDescriptorMinorMax,
        operations: &operations,
        license_expression: "Apache-2.0",
        notices: &[],
        dependencies: &[],
        targets: &targets,
    })
}

#[derive(Clone)]
struct Inputs {
    input: Vec<u8>,
    other: Vec<u8>,
    b_config: Vec<u8>,
    limits: Limits,
    echo: bool,
}
impl Default for Inputs {
    fn default() -> Self {
        Self {
            input: br#"{"keep":false,"n":9007199254740993,"drop":7}"#.to_vec(),
            other: br#"{"name":"other","size":3}"#.to_vec(),
            b_config: select(&[json!([{"kind":"index","index":1}])]),
            limits: Limits::bounded(),
            echo: false,
        }
    }
}
#[derive(Clone)]
struct Host {
    request: &'static str,
    executable: String,
    features: Vec<String>,
    toolchain: Option<String>,
    variable: Option<String>,
    declare_echo: bool,
}
impl Default for Host {
    fn default() -> Self {
        Self {
            request: "memo-regression",
            executable: "1".repeat(64),
            features: vec!["json".into()],
            toolchain: Some("rustc 1.100.0\ncargo 1.100.0\nrustdoc 1.100.0\n".into()),
            variable: Some("one".into()),
            declare_echo: false,
        }
    }
}
fn select(paths: &[Value]) -> Vec<u8> {
    serde_json::to_vec(&json!({"format":"regen.select-config/1","paths":paths,"missing":"reject"}))
        .unwrap()
}
struct Built {
    outputs: BTreeMap<String, Vec<u8>>,
    outcomes: BTreeMap<String, NodeOutcome>,
    evaluation: regen_build::Evaluation,
}

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

impl Built {
    fn installed(&self) -> TestResult<BTreeMap<PathBuf, Vec<u8>>> {
        fn tree(root: &Path) -> std::io::Result<BTreeMap<PathBuf, Vec<u8>>> {
            let mut files = BTreeMap::new();
            for entry in fs::read_dir(root)? {
                let entry = entry?;
                let name = PathBuf::from(entry.file_name());
                if entry.file_type()?.is_dir() {
                    files.extend(
                        tree(&entry.path())?
                            .into_iter()
                            .map(|(p, b)| (name.join(p), b)),
                    );
                } else {
                    files.insert(name, fs::read(entry.path())?);
                }
            }
            Ok(files)
        }
        let directory = Directory::new();
        let host = HostRoot::authorize(&directory.0)?;
        let installed = host.install(
            &self.evaluation.generation,
            &self.evaluation.destinations,
            "out",
            &Limits::bounded(),
        )?;
        assert_eq!(installed.outcome, InstallOutcome::New);
        let files = tree(&directory.0.join("out"))?;
        assert_eq!(files.len(), self.evaluation.destinations.len());
        Ok(files)
    }
}

type Plan = (Value, Vec<(ArtifactStorage, Vec<u8>)>);

#[derive(Clone)]
struct Fixture {
    package: regen_build::PackageIdentity,
    descriptor: Vec<u8>,
    echo_id: &'static str,
    echo_version: &'static str,
    echo_package: regen_build::PackageIdentity,
    echo_runtime: Vec<u8>,
    echo_profile: &'static str,
    echo_resource: &'static str,
    echo_max_outputs: u64,
    echo_policy_suffix: &'static [u8],
    runtime: Vec<u8>,
}
impl Fixture {
    fn new() -> Self {
        let executable = std::env::current_exe().unwrap();
        let package = HostRoot::authorize(executable.parent().unwrap())
            .unwrap()
            .observe_package(
                executable.file_name().unwrap().to_str().unwrap(),
                Limits::bounded().stream_bytes,
                &NeverCancel,
            )
            .unwrap();
        let descriptor = regen_build::json::with_descriptor(&package, |d| {
            regen_build::descriptor_json(d, Limits::bounded().control_bytes)
        })
        .unwrap();
        let runtime =
            serde_json::to_vec(&json!({"compiled_test_executable_sha256":package.sha256()}))
                .unwrap();
        Self {
            echo_id: "undeclared-echo",
            echo_version: "1.0.0",
            echo_package: package.clone(),
            echo_runtime: runtime.clone(),
            echo_profile: "json-rfc8259-unique-utf8",
            echo_resource: "outputs/output.json",
            echo_max_outputs: 1,
            echo_policy_suffix: b"",
            package,
            descriptor,
            runtime,
        }
    }
    fn implementation(identity: &ExecutionIdentity<'_>) -> Value {
        json!({"adapter_id":identity.adapter_id,"version":identity.version,
            "package_sha256":identity.package.sha256(),"descriptor_sha256":sha256(identity.descriptor),
            "runtime_closure":{"sha256":sha256(identity.runtime_closure),"bytes":identity.runtime_closure.len()}})
    }
    /// Nodes a (input → a-out), b (a-out → b-out, after a) and c (other → c-out),
    /// optionally d (an echo of an undeclared host value).
    fn plan(
        &self,
        inputs: &Inputs,
        identity: &ExecutionIdentity<'_>,
        echo: &ExecutionIdentity<'_>,
    ) -> regen_core::Result<Plan> {
        let profile =
            BindingStorage::new("json-rfc8259-unique-utf8", "1.0.0", PROFILES_SHA256).unwrap();
        let common =
            BindingStorage::new("urn:regen:contract:common:1", "1.0.0", COMMON_SCHEMA_SHA256)
                .unwrap();
        let mut artifacts = Vec::new();
        let mut add = |id: &str, role: &str, binding: &BindingStorage, bytes: Vec<u8>| {
            artifacts.push((
                ArtifactStorage::capture(id, role, "application/json", binding.clone(), &bytes)
                    .unwrap(),
                bytes,
            ));
        };
        add("input", "input", &profile, inputs.input.clone());
        add("other", "input", &profile, inputs.other.clone());
        add(
            "common",
            "schema",
            &profile,
            regen_core::COMMON_SCHEMA_BYTES.to_vec(),
        );
        add(
            "profiles",
            "schema",
            &profile,
            regen_core::PROFILES_BYTES.to_vec(),
        );
        add("parser-config", "parser-configuration", &common, serde_json::to_vec(&json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"})).unwrap());
        add(
            "a-config",
            "config",
            &common,
            select(&[
                json!([{"kind":"key","key":"keep"}]),
                json!([{"kind":"key","key":"n"}]),
            ]),
        );
        add("b-config", "config", &common, inputs.b_config.clone());
        add(
            "c-config",
            "config",
            &common,
            select(&[json!([{"kind":"key","key":"size"}])]),
        );
        add(
            "d-config",
            "config",
            &common,
            br#"{"format":"echo/1"}"#.to_vec(),
        );
        let names = ["a", "b", "c", "d"];
        for name in names {
            add(&format!("{name}-declaration"), "output-declaration", &common, serde_json::to_vec(&json!({"id":format!("{name}-out"),"role":"primary","media_type":"application/json","profile":profile,"kind":"primary_required","maximum_bytes":4096})).unwrap());
        }
        let metadata = |artifacts: &[(ArtifactStorage, Vec<u8>)], id: &str| {
            serde_json::to_value(&artifacts.iter().find(|(m, _)| m.id() == id).unwrap().0).unwrap()
        };
        let json_implementation = Self::implementation(identity);
        let node = |name: &str,
                    kind: &str,
                    implementation: &Value,
                    input: &str,
                    depends: &[&str]| {
            json!({"id":name,"kind":kind,"operation":{"implementation":implementation,"operation":"transform","profile":profile,
                "config":{"artifact":metadata(&artifacts, &format!("{name}-config")),"schema":common}},
                "inputs":[{"artifact_id":input,"role":"input"}],
                "resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":[
                    {"logical_id":"schema/common.json","artifact":metadata(&artifacts, "common"),"kind":"schema","base":null},
                    {"logical_id":"schema/profiles.json","artifact":metadata(&artifacts, "profiles"),"kind":"schema","base":null},
                    {"logical_id":if name == "d" { self.echo_resource } else { "outputs/output.json" },"artifact":metadata(&artifacts, &format!("{name}-declaration")),"kind":"data","base":null},
                    {"logical_id":"config/parser.json","artifact":metadata(&artifacts, "parser-config"),"kind":"data","base":null}],
                    "closure_sha256":"0".repeat(64)},
                "outputs":[{"role":"primary","kind":"primary_required","minimum":1,"maximum":1,"media_profiles":[{"media_type":"application/json","profile":profile}]}],
                "depends_on":depends})
        };
        let mut nodes = vec![
            node("a", "select", &json_implementation, "input", &[]),
            node("b", "select", &json_implementation, "a-out", &["a"]),
            node("c", "select", &json_implementation, "other", &[]),
        ];
        let mut destinations = vec![
            json!({"artifact_id":"a-out","relative_path":"a.json"}),
            json!({"artifact_id":"b-out","relative_path":"nested/b.json"}),
            json!({"artifact_id":"c-out","relative_path":"c.json"}),
        ];
        if inputs.echo {
            let mut d = node("d", "adapter", &Self::implementation(echo), "other", &[]);
            *d.pointer_mut("/operation/profile/id")
                .ok_or_else(|| regen_core::Error::invalid("fixture", "missing echo profile"))? =
                self.echo_profile.into();
            *d.pointer_mut("/outputs/0/maximum").ok_or_else(|| {
                regen_core::Error::invalid("fixture", "missing echo output maximum")
            })? = self.echo_max_outputs.into();
            nodes.push(d);
            destinations.push(json!({"artifact_id":"d-out","relative_path":"d.json"}));
        }
        let mut plan = json!({"format":"regen.build-plan/1","inputs":[metadata(&artifacts, "input"), metadata(&artifacts, "other")],
            "nodes":nodes,"destinations":destinations,"limits":inputs.limits});
        // Policies and validators from the actual JSON composition; the echo
        // node is checked by the same registered JSON parser as node a.
        let bytes = serde_json::to_vec(&plan).unwrap();
        let document = Document::parse(&bytes, &Limits::bounded()).unwrap();
        let (policy, validator) = with_plan(&document, |plan| {
            regen_build::json::with_policy(plan.nodes[0], |policy| {
                Ok((
                    regen_build::policy_json(policy, plan.limits.control_bytes)?,
                    regen_build::operation_json(policy.extractor, plan.limits.control_bytes)?,
                ))
            })
        })
        .unwrap();
        for node in plan["nodes"].as_array_mut().unwrap() {
            let name = node["id"].as_str().unwrap().to_owned();
            let mut policy = policy.clone();
            if name == "d" {
                policy.extend_from_slice(self.echo_policy_suffix);
            }
            for (id, role, path, bytes) in [
                (
                    format!("{name}-policy"),
                    "evaluation-policy",
                    "evaluation/policy.json",
                    &policy,
                ),
                (
                    format!("{name}-validator"),
                    "format-validator",
                    "evaluation/validator.json",
                    &validator,
                ),
            ] {
                let stored =
                    ArtifactStorage::capture(&id, role, "application/json", common.clone(), bytes)
                        .unwrap();
                node["resources"]["resources"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"logical_id":path,"artifact":stored,"kind":"data","base":null}));
                artifacts.push((stored, bytes.clone()));
            }
        }
        let bytes = serde_json::to_vec(&plan).unwrap();
        let document = Document::parse(&bytes, &Limits::bounded()).unwrap();
        let closures = with_plan(&document, |plan| {
            plan.nodes
                .iter()
                .map(|n| regen_build::resource_closure_sha256(n.resources))
                .collect::<regen_core::Result<Vec<_>>>()
        })
        .unwrap();
        for (node, closure) in plan["nodes"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(closures)
        {
            node["resources"]["closure_sha256"] = closure.into();
        }
        Ok((plan, artifacts))
    }
    fn build(
        &self,
        inputs: &Inputs,
        memo: Option<&Path>,
        host: &Host,
        value: &Cell<u32>,
        calls: &Cell<u32>,
    ) -> Built {
        let identity = ExecutionIdentity {
            adapter_id: "regen-build",
            version: env!("CARGO_PKG_VERSION"),
            package: &self.package,
            descriptor: &self.descriptor,
            runtime_closure: &self.runtime,
        };
        let evaluation = with_echo_descriptor(self, |descriptor| {
            let echo_descriptor =
                regen_build::descriptor_json(descriptor, Limits::bounded().control_bytes)?;
            let echo_identity = ExecutionIdentity {
                adapter_id: self.echo_id,
                version: self.echo_version,
                package: &self.echo_package,
                descriptor: &echo_descriptor,
                runtime_closure: &self.echo_runtime,
            };
            let (plan, artifacts) = self.plan(inputs, &identity, &echo_identity)?;
            let bytes = serde_json::to_vec(&plan).unwrap();
            let document = Document::parse(&bytes, &Limits::bounded()).unwrap();
            let mut reader = BorrowedReader::default();
            for (m, b) in &artifacts {
                reader.insert(m, b).unwrap();
            }
            let echo = Echo {
                descriptor,
                value,
                calls,
            };
            let additional = [CompiledRegistration {
                node: None,
                provider: &echo,
                identity: &echo_identity,
            }];
            with_plan(&document, |plan| {
                regen_build::json::with_registry(
                    plan,
                    &identity,
                    &reader,
                    &additional,
                    |registry, providers, _text| {
                        if let Some(directory) = memo {
                            let mut selected = Memo::new(
                                MemoStore::open(directory)?,
                                MemoContext {
                                    executable_sha256: host.executable.clone(),
                                    features: host.features.clone(),
                                    toolchain: host.toolchain.clone(),
                                },
                            );
                            selected.declare("a", InputDeclaration::pure());
                            // Node b declares a variable and the toolchain it reads.
                            selected.declare(
                                "b",
                                InputDeclaration {
                                    environment: BTreeMap::from([(
                                        "REGEN_MEMO_TEST_VARIABLE".into(),
                                        host.variable.clone(),
                                    )]),
                                    toolchain: true,
                                },
                            );
                            selected.declare("c", InputDeclaration::pure());
                            if host.declare_echo {
                                selected.declare("d", InputDeclaration::pure());
                            }
                            registry.set_memo(selected);
                        }
                        let mut evaluation =
                            evaluate(plan, host.request, &reader, registry, &NeverCancel)?;
                        for provider in providers {
                            for observation in &mut evaluation.nodes {
                                if observation.node_id == provider.node_id() {
                                    provider.record_selection(observation)?;
                                }
                            }
                        }
                        Ok(evaluation)
                    },
                )
            })
        })
        .unwrap();
        let outputs = evaluation
            .generation
            .outputs()
            .iter()
            .map(|a| {
                (
                    a.metadata.id().to_owned(),
                    a.read_bytes(1 << 20, &NeverCancel).unwrap().into_owned(),
                )
            })
            .collect();
        let outcomes = evaluation
            .nodes
            .iter()
            .filter_map(|n| n.memo.clone().map(|m| (n.node_id.clone(), m)))
            .collect();
        Built {
            outputs,
            outcomes,
            evaluation,
        }
    }
}
fn recreated(built: &Built) -> BTreeSet<&str> {
    built
        .outcomes
        .iter()
        .filter(|(_, o)| o.outcome == Outcome::Recreated)
        .map(|(n, _)| n.as_str())
        .collect()
}
fn reused(built: &Built) -> BTreeSet<&str> {
    built
        .outcomes
        .iter()
        .filter(|(_, o)| o.outcome == Outcome::Reused)
        .map(|(n, _)| n.as_str())
        .collect()
}
fn set(names: &[&'static str]) -> BTreeSet<&'static str> {
    names.iter().copied().collect()
}
#[cfg(unix)]
fn stamps(root: &Path) -> BTreeMap<String, (u64, i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let mut result = BTreeMap::new();
    for name in ["a.json", "nested/b.json", "c.json", "d.json"] {
        if let Ok(m) = fs::metadata(root.join(name)) {
            result.insert(name.to_owned(), (m.ino(), m.mtime(), m.mtime_nsec()));
        }
    }
    result
}

#[cfg(unix)]
#[test]
fn unchanged_rebuild_reuses_every_node_and_rewrites_no_installed_file() {
    let fixture = Fixture::new();
    let directory = Directory::new();
    let store = directory.0.join("memo");
    let (value, calls) = (Cell::new(0), Cell::new(0));
    let first = fixture.build(
        &Inputs::default(),
        Some(&store),
        &Host::default(),
        &value,
        &calls,
    );
    assert_eq!(recreated(&first), set(&["a", "b", "c"]));
    assert!(
        first
            .outcomes
            .values()
            .all(|o| o.reason == "no_entry" && o.stored && o.key_sha256.is_some())
    );
    let root = HostRoot::authorize(&directory.0).unwrap();
    let installed = root
        .install(
            &first.evaluation.generation,
            &first.evaluation.destinations,
            "out",
            &Limits::bounded(),
        )
        .unwrap();
    assert_eq!(installed.outcome, InstallOutcome::New);
    let cleaned = root
        .recover(
            "out",
            regen_build::host::RecoveryAction::Cleanup,
            &Limits::bounded(),
        )
        .unwrap();
    assert_eq!(cleaned.outcome, InstallOutcome::New);
    let before = stamps(&directory.0.join("out"));
    std::thread::sleep(std::time::Duration::from_millis(20));

    let second = fixture.build(
        &Inputs::default(),
        Some(&store),
        &Host::default(),
        &value,
        &calls,
    );
    assert_eq!(reused(&second), set(&["a", "b", "c"]));
    assert!(
        second
            .outcomes
            .values()
            .all(|o| o.reason == "verified_entry" && !o.stored)
    );
    assert_eq!(second.outputs, first.outputs);
    let report: Value = serde_json::from_slice(&second.evaluation.report_json().unwrap()).unwrap();
    assert_eq!(report["nodes"][0]["memo"]["outcome"], "reused");
    assert_eq!(
        report["nodes"][0]["provenance"],
        "memo_reused_selection_not_observed"
    );
    let unchanged = root
        .install(
            &second.evaluation.generation,
            &second.evaluation.destinations,
            "out",
            &Limits::bounded(),
        )
        .unwrap();
    assert_eq!(unchanged.outcome, InstallOutcome::Unchanged);
    assert!(unchanged.synchronized && !unchanged.cleanup_pending && unchanged.recovery.is_none());
    assert!(
        !directory.0.join(".regen-recovery-out.json").exists()
            && !directory.0.join(".regen-stage-out").exists()
    );
    assert_eq!(
        stamps(&directory.0.join("out")),
        before,
        "no installed file was rewritten or replaced"
    );

    // A cold build without a memo, and one into a fresh store, give the same bytes.
    let cold = fixture.build(&Inputs::default(), None, &Host::default(), &value, &calls);
    assert!(cold.outcomes.is_empty());
    assert!(cold.evaluation.nodes.iter().all(|n| n.memo.is_none()));
    assert_eq!(cold.outputs, second.outputs);
    let fresh = Directory::new();
    let fresh_build = fixture.build(
        &Inputs::default(),
        Some(&fresh.0.join("memo")),
        &Host::default(),
        &value,
        &calls,
    );
    assert_eq!(fresh_build.outputs, second.outputs);
    assert_eq!(recreated(&fresh_build), set(&["a", "b", "c"]));
}

#[test]
fn each_declared_input_class_recreates_exactly_its_dependents() -> TestResult {
    let fixture = Fixture::new();
    let (value, calls) = (Cell::new(0), Cell::new(0));
    let changed_input = Inputs {
        input: br#"{"keep":true,"n":1,"drop":7}"#.to_vec(),
        ..Inputs::default()
    };
    let changed_config = Inputs {
        b_config: select(&[json!([{"kind":"index","index":0}])]),
        ..Inputs::default()
    };
    let mut limits = Limits::bounded();
    limits.report_bytes -= 1;
    let changed_limits = Inputs {
        limits,
        ..Inputs::default()
    };
    let cases: [(&str, Inputs, Host, &[&'static str], &str); 9] = [
        (
            "request",
            Inputs::default(),
            Host {
                request: "new-request",
                ..Host::default()
            },
            &["a", "b", "c"],
            "request_id",
        ),
        (
            "other input",
            Inputs {
                other: br#"{"name":"other","size":4}"#.to_vec(),
                ..Inputs::default()
            },
            Host::default(),
            &["c"],
            "inputs",
        ),
        (
            "input bytes",
            changed_input,
            Host::default(),
            &["a", "b"],
            "inputs",
        ),
        (
            "configuration",
            changed_config,
            Host::default(),
            &["b"],
            "configuration",
        ),
        (
            "limits",
            changed_limits,
            Host::default(),
            &["a", "b", "c"],
            "limits",
        ),
        (
            "feature selection",
            Inputs::default(),
            Host {
                features: vec!["json".into(), "site".into()],
                ..Host::default()
            },
            &["a", "b", "c"],
            "features",
        ),
        (
            "executable identity",
            Inputs::default(),
            Host {
                executable: "2".repeat(64),
                ..Host::default()
            },
            &["a", "b", "c"],
            "executable_sha256",
        ),
        (
            "toolchain identity",
            Inputs::default(),
            Host {
                toolchain: Some("rustc 1.100.1\n".into()),
                ..Host::default()
            },
            &["b"],
            "toolchain",
        ),
        (
            "read environment variable",
            Inputs::default(),
            Host {
                variable: Some("two".into()),
                ..Host::default()
            },
            &["b"],
            "environment",
        ),
    ];
    for (class, inputs, host, expected, field) in cases {
        let directory = Directory::new();
        let store = directory.0.join("memo");
        let warm = fixture.build(
            &Inputs::default(),
            Some(&store),
            &Host::default(),
            &value,
            &calls,
        );
        assert_eq!(recreated(&warm), set(&["a", "b", "c"]), "{class}");
        let changed = fixture.build(&inputs, Some(&store), &host, &value, &calls);
        assert_eq!(
            recreated(&changed),
            set(expected),
            "{class}: exactly the dependents are recreated"
        );
        let all = set(&["a", "b", "c"]);
        assert_eq!(
            reused(&changed),
            all.difference(&set(expected)).copied().collect(),
            "{class}"
        );
        for node in expected {
            let outcome = &changed.outcomes[*node];
            assert_eq!(outcome.reason, "no_entry", "{class}");
            assert!(
                outcome.changed.iter().any(|name| name == field),
                "{class}: {:?}",
                outcome.changed
            );
        }
        // Byte-identical to a cold build of the same inputs in a fresh store.
        let fresh = Directory::new();
        let cold = fixture.build(&inputs, Some(&fresh.0.join("memo")), &host, &value, &calls);
        assert_eq!(recreated(&cold), all, "{class}");
        assert_eq!(changed.outputs, cold.outputs, "{class}");
        let plain = fixture.build(&inputs, None, &host, &value, &calls);
        let installed = changed.installed()?;
        assert_eq!(installed, cold.installed()?, "{class}");
        assert_eq!(installed, plain.installed()?, "{class}");
        // Repeating the changed build now reuses everything.
        let again = fixture.build(&inputs, Some(&store), &host, &value, &calls);
        assert_eq!(reused(&again), all, "{class}");
        assert_eq!(again.outputs, cold.outputs, "{class}");
    }
    Ok(())
}

#[test]
fn each_changed_adapter_binding_reexecutes_only_its_provider_and_installs_the_cold_tree()
-> TestResult {
    type Change<'a> = &'a dyn Fn(&mut Fixture);
    let fixture = Fixture::new();
    let inputs = Inputs {
        echo: true,
        ..Inputs::default()
    };
    let host = Host {
        declare_echo: true,
        ..Host::default()
    };
    let other_package =
        regen_build::PackageIdentity::from_bytes(b"other package", 64, &NeverCancel)?;
    let cases: [(&str, &str, Change<'_>); 8] = [
        ("policy bytes", "policy_sha256", &|f| {
            f.echo_policy_suffix = b"\n";
        }),
        ("adapter", "implementation", &|f| f.echo_id = "another-echo"),
        ("version", "implementation", &|f| f.echo_version = "1.0.1"),
        ("package", "implementation", &|f| {
            f.echo_package = other_package.clone();
        }),
        ("runtime", "implementation", &|f| f.echo_runtime.push(b' ')),
        ("profile", "operation", &|f| f.echo_profile = "echo-json"),
        ("resource", "resources_sha256", &|f| {
            f.echo_resource = "outputs/other.json";
        }),
        ("output cardinality", "expected_outputs", &|f| {
            f.echo_max_outputs = 2;
        }),
    ];
    for (class, field, change) in cases {
        let directory = Directory::new();
        let store = directory.0.join("memo");
        let (value, calls) = (Cell::new(0), Cell::new(0));
        let build =
            |f: &Fixture, store: Option<&Path>| f.build(&inputs, store, &host, &value, &calls);
        build(&fixture, Some(&store));
        let warm = build(&fixture, Some(&store));
        assert_eq!(reused(&warm), set(&["a", "b", "c", "d"]), "{class}");
        assert_eq!(calls.get(), 1, "{class}");

        let mut changed = fixture.clone();
        change(&mut changed);
        let rebuilt = build(&changed, Some(&store));
        assert_eq!(recreated(&rebuilt), set(&["d"]), "{class}");
        assert_eq!(reused(&rebuilt), set(&["a", "b", "c"]), "{class}");
        assert_eq!(calls.get(), 2, "{class}");
        let miss = rebuilt.outcomes.get("d").ok_or("missing echo outcome")?;
        assert_eq!(miss.reason, "no_entry", "{class}");
        assert!(
            miss.changed.iter().any(|name| name == field),
            "{class}: {miss:?}"
        );
        let installed = rebuilt.installed()?;
        assert_eq!(installed, build(&changed, None).installed()?, "{class}");
        assert_eq!(
            installed,
            build(&changed, Some(&directory.0.join("fresh"))).installed()?,
            "{class}"
        );
    }
    Ok(())
}

#[test]
fn a_node_without_a_host_declaration_is_never_reused() {
    let fixture = Fixture::new();
    let directory = Directory::new();
    let store = directory.0.join("memo");
    let inputs = Inputs {
        echo: true,
        ..Inputs::default()
    };
    let (value, calls) = (Cell::new(1), Cell::new(0));
    let first = fixture.build(&inputs, Some(&store), &Host::default(), &value, &calls);
    assert_eq!(calls.get(), 1);
    assert_eq!(first.outcomes["d"].reason, "inputs_undeclared");
    assert!(first.outcomes["d"].key_sha256.is_none() && !first.outcomes["d"].stored);
    let second = fixture.build(&inputs, Some(&store), &Host::default(), &value, &calls);
    assert_eq!(recreated(&second), set(&["d"]));
    assert_eq!(reused(&second), set(&["a", "b", "c"]));
    assert_eq!(calls.get(), 2, "the undeclared node ran again");
    value.set(2);
    let changed = fixture.build(&inputs, Some(&store), &Host::default(), &value, &calls);
    assert_eq!(recreated(&changed), set(&["d"]));
    assert_eq!(
        changed.outputs["d-out"], b"[2]",
        "the new undeclared value is observed, not a stale output"
    );
    assert_eq!(calls.get(), 3);
    let cold = fixture.build(&inputs, None, &Host::default(), &value, &calls);
    assert_eq!(cold.outputs, changed.outputs);
}

/// Documents the limit of the guarantee: a compiled provider's declaration is
/// the host's assertion, never checked against what the provider reads. A
/// declared node that reads an undeclared input is reused with a stale output.
#[test]
fn a_declaration_omitting_an_input_reuses_a_stale_output_documented_limit() {
    let fixture = Fixture::new();
    let directory = Directory::new();
    let store = directory.0.join("memo");
    let inputs = Inputs {
        echo: true,
        ..Inputs::default()
    };
    let (value, calls) = (Cell::new(2), Cell::new(0));
    let declared = Host {
        declare_echo: true,
        ..Host::default()
    };
    fixture.build(&inputs, Some(&store), &declared, &value, &calls);
    value.set(3);
    let stale = fixture.build(&inputs, Some(&store), &declared, &value, &calls);
    assert_eq!(stale.outcomes["d"].outcome, Outcome::Reused);
    assert_eq!(
        stale.outputs["d-out"], b"[2]",
        "stale: the provider would now write [3]"
    );
    assert_eq!(
        calls.get(),
        1,
        "the provider was not invoked for the reused node"
    );
}

#[test]
fn an_oversized_key_or_an_unreadable_entry_recreates_the_node() {
    let fixture = Fixture::new();
    let directory = Directory::new();
    let store = directory.0.join("memo");
    let (value, calls) = (Cell::new(0), Cell::new(0));
    let first = fixture.build(
        &Inputs::default(),
        Some(&store),
        &Host::default(),
        &value,
        &calls,
    );
    assert_eq!(recreated(&first), set(&["a", "b", "c"]));

    // Node b keys a declared variable; a value over the control bound makes
    // its key record unavailable. The build completes and b is recreated.
    let huge = Host {
        variable: Some("x".repeat(Limits::bounded().control_bytes as usize + 1)),
        ..Host::default()
    };
    let oversized = fixture.build(&Inputs::default(), Some(&store), &huge, &value, &calls);
    assert_eq!(recreated(&oversized), set(&["b"]));
    assert_eq!(reused(&oversized), set(&["a", "c"]));
    let outcome = &oversized.outcomes["b"];
    assert_eq!(
        (
            outcome.reason,
            outcome.key_sha256.as_deref(),
            outcome.stored
        ),
        ("key_unavailable", None, false)
    );
    assert_eq!(oversized.outputs, first.outputs);

    // An entry the store cannot read is not usable: c is recreated and its
    // entry rewritten, and the next build reuses every node.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let entry = store.join("entries").join(format!(
            "{}.json",
            first.outcomes["c"].key_sha256.as_ref().unwrap()
        ));
        fs::set_permissions(&entry, fs::Permissions::from_mode(0o000)).unwrap();
        // A privileged user reads it anyway; the case is then not observable.
        if fs::read(&entry).is_err() {
            let unreadable = fixture.build(
                &Inputs::default(),
                Some(&store),
                &Host::default(),
                &value,
                &calls,
            );
            assert_eq!(recreated(&unreadable), set(&["c"]));
            assert_eq!(
                (
                    unreadable.outcomes["c"].reason,
                    unreadable.outcomes["c"].stored
                ),
                ("entry_unverified", true)
            );
            assert_eq!(unreadable.outputs, first.outputs);
        }
        let _ = fs::set_permissions(&entry, fs::Permissions::from_mode(0o644));
    }
    let again = fixture.build(
        &Inputs::default(),
        Some(&store),
        &Host::default(),
        &value,
        &calls,
    );
    assert_eq!(reused(&again), set(&["a", "b", "c"]));
}

#[test]
fn a_corrupt_entry_is_recreated_and_repaired_never_replayed() {
    let fixture = Fixture::new();
    let directory = Directory::new();
    let store = directory.0.join("memo");
    let (value, calls) = (Cell::new(0), Cell::new(0));
    let first = fixture.build(
        &Inputs::default(),
        Some(&store),
        &Host::default(),
        &value,
        &calls,
    );
    let digest = regen_core::sha256(&first.outputs["c-out"]);
    fs::write(store.join("objects").join(&digest), b"[4]").unwrap();
    let second = fixture.build(
        &Inputs::default(),
        Some(&store),
        &Host::default(),
        &value,
        &calls,
    );
    assert_eq!(recreated(&second), set(&["c"]));
    assert_eq!(second.outcomes["c"].reason, "entry_unverified");
    assert!(second.outcomes["c"].stored);
    assert_eq!(second.outputs, first.outputs);
    assert_eq!(
        fs::read(store.join("objects").join(&digest)).unwrap(),
        first.outputs["c-out"]
    );
    let third = fixture.build(
        &Inputs::default(),
        Some(&store),
        &Host::default(),
        &value,
        &calls,
    );
    assert_eq!(reused(&third), set(&["a", "b", "c"]));
}

#[test]
fn memo_store_refuses_a_symlink_and_keeps_key_bytes_exact() {
    let directory = Directory::new();
    let store = MemoStore::open(&directory.0.join("store")).unwrap();
    let key = regen_build::memo::Key::of(&json!({"format":"fixture/1","value":1}), 4096).unwrap();
    assert!(matches!(
        store.lookup(&key, &NeverCancel).unwrap(),
        regen_build::memo::Lookup::Miss
    ));
    let output = regen_build::memo::StoredOutput {
        id: "x".into(),
        sha256: sha256(b"bytes"),
        bytes: 5,
        metadata: Value::Null,
    };
    store
        .store_bytes(&key, &[(output.clone(), b"bytes")], &NeverCancel)
        .unwrap();
    match store.lookup(&key, &NeverCancel).unwrap() {
        regen_build::memo::Lookup::Hit(outputs) => assert_eq!(outputs, vec![output.clone()]),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        store.read_object_bytes(&output, 16, &NeverCancel).unwrap(),
        b"bytes"
    );
    let entry = store
        .path()
        .join("entries")
        .join(format!("{}.json", key.sha256));
    let text = fs::read_to_string(&entry)
        .unwrap()
        .replace("\"value\":1", "\"value\":2");
    fs::write(&entry, text).unwrap();
    assert!(matches!(
        store.lookup(&key, &NeverCancel).unwrap(),
        regen_build::memo::Lookup::Unverified
    ));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(directory.0.join("store"), directory.0.join("link")).unwrap();
        assert!(MemoStore::open(&directory.0.join("link")).is_err());
    }
}
