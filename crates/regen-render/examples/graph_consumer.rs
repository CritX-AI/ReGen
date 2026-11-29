// SPDX-License-Identifier: Apache-2.0
//! Graph provider and consumer that retains and installs the output bytes.
//! Usage: graph_consumer NEW_DIRECTORY. Existing directories are never replaced.
#[path = "../tests/graph_support/mod.rs"]
mod fixture;
use regen_build::{
    self as build, ExecutionIdentity, PackageIdentity,
    host::{HostRoot, InstallOutcome},
    json::CompiledRegistration,
};
use regen_core::{
    Error, NeverCancel, Result,
    contracts::Limits,
    graph::{Bounds, Path},
};
use regen_formats::json::Document;
use regen_render::graph::{self, provider::GraphProvider};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path as FsPath, PathBuf},
};
fn io(error: std::io::Error) -> Error {
    Error::invalid("graph_consumer_io", error.to_string())
}
fn write(path: &FsPath, bytes: &[u8]) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io)?;
    file.write_all(bytes).map_err(io)
}
fn require(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::invalid("graph_consumer", message))
    }
}
fn value(bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice(bytes).map_err(|e| Error::invalid("graph_consumer_json", e.to_string()))
}
fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let directory = args
        .next()
        .ok_or_else(|| Error::invalid("usage", "graph_consumer NEW_DIRECTORY"))?;
    if args.next().is_some() {
        return Err(Error::invalid("usage", "graph_consumer NEW_DIRECTORY"));
    }
    let root = PathBuf::from(directory);
    fs::create_dir(&root).map_err(io)?;
    let root = fs::canonicalize(root).map_err(io)?;
    let limits = Limits::bounded();
    let host = HostRoot::authorize(&root)?;
    let mut executable = fs::File::open(std::env::current_exe().map_err(io)?).map_err(io)?;
    let length = executable.metadata().map_err(io)?.len();
    let package =
        PackageIdentity::from_reader(&mut executable, length, limits.stream_bytes, &NeverCancel)?;
    let runtime = fixture::bytes(
        &json!({"format":"regen.graph-consumer-runtime/1","package_sha256":package.sha256(),
        "sources":[{"name":"graph-core","sha256":regen_core::sha256(include_bytes!("../../regen-core/src/graph.rs"))},
            {"name":"graph-renderer","sha256":regen_core::sha256(include_bytes!("../src/graph.rs"))},
            {"name":"graph-reader","sha256":regen_core::sha256(include_bytes!("../src/graph/reader.js"))},
            {"name":"graph-provider","sha256":regen_core::sha256(include_bytes!("../src/graph/provider.rs"))},
            {"name":"graph-fixture","sha256":regen_core::sha256(include_bytes!("../tests/graph_support/mod.rs"))}],
        "isolation":"trusted_in_process","runtime_custody":"not_independently_qualified","qualification":"not_claimed"}),
    )?;
    let sample = fixture::sample()?;
    let source = sample.graph;
    let config = fixture::config();
    fs::create_dir(root.join("observations")).map_err(io)?;
    let mut observations = Vec::new();
    for (index, blob) in sample.payloads.iter().enumerate() {
        blob.artifact.verify(&blob.bytes)?;
        let path = format!("observations/payload-{index}.bin");
        write(&root.join(&path), &blob.bytes)?;
        observations.push(json!({"artifact":blob.artifact,"path":path}));
    }
    write(
        &root.join("observation-inventory.json"),
        &fixture::bytes(
            &json!({"format":"regen.graph-observations/1","payloads":observations,
        "unavailable":["seed"],"basis":"local_example_byte_operations_not_independent_assurance"}),
        )?,
    )?;
    graph::provider::with_descriptor(package.sha256(), |descriptor| -> Result<()> {
        let graph_descriptor = build::descriptor_json(descriptor, limits.control_bytes)?;
        let identity = ExecutionIdentity {
            adapter_id: "regen-graph-render",
            version: env!("CARGO_PKG_VERSION"),
            package: &package,
            descriptor: &graph_descriptor,
            runtime_closure: &runtime,
        };
        let implementation = json!({"adapter_id":identity.adapter_id,"version":identity.version,"package_sha256":package.sha256(),"descriptor_sha256":regen_core::sha256(&graph_descriptor),
            "runtime_closure":{"sha256":regen_core::sha256(&runtime),"bytes":runtime.len()}});
        let prepared = fixture::prepare(&source, &config, &implementation)?;
        write(&root.join("plan.json"), &prepared.plan)?;
        write(&root.join("graph-descriptor.json"), &graph_descriptor)?;
        write(&root.join("runtime.json"), &runtime)?;
        let mut locations = BTreeMap::new();
        let mut source_inventory = Vec::new();
        for (index, blob) in prepared.blobs.iter().enumerate() {
            let path = format!("input-{index}.json");
            write(&root.join(&path), &blob.bytes)?;
            locations.insert(blob.artifact.id().to_owned(), path.clone());
            source_inventory.push(json!({"artifact":blob.artifact,"path":path}));
        }
        write(
            &root.join("source-inventory.json"),
            &fixture::bytes(&source_inventory)?,
        )?;
        let metadata: Vec<_> = prepared.blobs.iter().map(|blob| &blob.artifact).collect();
        // Hold actual explicit physical source handles; the evaluator snapshots
        // them once into this caller-authorized, named PayloadStore.
        let reader = regen_core::with_artifact_views(&metadata, |views| {
            host.open_artifacts(&views.iter().collect::<Vec<_>>(), &locations, &limits)
        })?;
        let store = host.payload_store("payload-spool", &limits)?;
        let provider = GraphProvider::new(descriptor)?;
        let baseline = build::json::with_descriptor(&package, |d| {
            build::descriptor_json(d, limits.control_bytes)
        })?;
        write(&root.join("baseline-descriptor.json"), &baseline)?;
        let baseline_identity = ExecutionIdentity {
            adapter_id: "regen-build",
            version: env!("CARGO_PKG_VERSION"),
            package: &package,
            descriptor: &baseline,
            runtime_closure: &runtime,
        };
        let document = Document::parse(&prepared.plan, &limits)?;
        let evaluated = build::wire::with_plan(&document, |plan| {
            build::json::with_registry(
                plan,
                &baseline_identity,
                &reader,
                &[CompiledRegistration {
                    node: None,
                    provider: &provider,
                    identity: &identity,
                }],
                |registry, _, _| {
                    registry.set_payload_store(store.clone());
                    build::evaluate(
                        plan,
                        "generic-graph-consumer",
                        &reader,
                        registry,
                        &NeverCancel,
                    )
                },
            )
        })?;
        require(
            evaluated.generation.outputs().len() == 5,
            "ordinary inventory must contain all four payloads and its report",
        )?;
        let report = evaluated
            .generation
            .get("graph-report")
            .ok_or_else(|| Error::missing("ordinary graph report"))?
            .read_bytes(limits.report_bytes, &NeverCancel)?;
        let report = value(&report)?;
        for row in report["payloads"]
            .as_array()
            .ok_or_else(|| Error::missing("complete graph payload receipts"))?
        {
            let id = row["artifact"]["id"]
                .as_str()
                .ok_or_else(|| Error::missing("graph payload occurrence ID"))?;
            let accepted = evaluated
                .generation
                .get(id)
                .ok_or_else(|| Error::missing("accepted graph payload"))?;
            let bytes = accepted.read_bytes(limits.report_bytes, &NeverCancel)?;
            let metadata: regen_core::ArtifactStorage =
                serde_json::from_value(row["artifact"].clone())
                    .map_err(|e| Error::invalid("graph_payload", e.to_string()))?;
            require(
                regen_core::graph::same_artifact(&metadata, &accepted.metadata),
                "report and host artifact identities differ",
            )?;
            metadata.verify(&bytes)?;
            let mut first = [0u8; 16];
            let count = accepted
                .read_at(0, &mut first)
                .map_err(|e| Error::invalid("graph_payload", format!("{e:?}")))?;
            require(
                first[..count] == bytes[..count],
                "held read_at and bounded read_bytes disagree",
            )?;
        }
        let installed = host.install(
            &evaluated.generation,
            &prepared.destinations,
            "graph",
            &limits,
        )?;
        require(
            installed.outcome == InstallOutcome::New && installed.synchronized,
            "new graph generation was not synchronized",
        )?;
        for output in evaluated.generation.outputs() {
            let path = prepared
                .destinations
                .iter()
                .find(|(id, _)| id == output.metadata.id())
                .ok_or_else(|| Error::missing("graph destination"))?;
            let installed = host.capture(&format!("graph/{}", path.1), limits.report_bytes)?;
            output.metadata.verify(&installed)?;
        }
        write(&root.join("evaluation.json"), &evaluated.report_json()?)?;
        write(
            &root.join("final-inventory.json"),
            &evaluated.generation.inventory_json()?,
        )?;
        require(
            report["filtered"]["nodes"]
                .as_array()
                .is_some_and(|nodes| nodes.len() == 3),
            "filter lost a repeated-content prerequisite occurrence",
        )?;
        require(
            report["path"]["unavailable"][0]["occurrence"] == "seed",
            "upstream unavailable prerequisite disappeared",
        )?;
        require(
            report["path"]["chain_edges"] == json!(["A-C"]),
            "shortest chain inventory changed",
        )?;
        require(
            report["path"]["required_edges"] == json!(["A-C", "B-C", "seed-A"]),
            "full required edge inventory lost an off-chain or upstream dependency",
        )?;
        require(
            report["path"]["required_occurrences"] == json!(["A", "B", "C", "seed"]),
            "full required occurrence inventory lost a repeated occurrence or hidden ancestor",
        )?;
        require(
            report["path"]["closure_scope"] == "artifact_ancestors"
                && report["path"]["admissibility"] == "not_evaluated",
            "path closure scope or non-admission marker changed",
        )?;
        Ok(())
    })??;
    // Preserve actual negative cases and their exact source bytes beside the
    // installed positive view; failures never become a fake rendered success.
    let mut cyclic = source.clone();
    let mut edge = cyclic.edges[0].clone();
    edge.id = "cycle-back".into();
    edge.from = "C".into();
    edge.to = "seed".into();
    edge.transformation.id = "cycle-occurrence".into();
    cyclic.edges.push(edge);
    let cycle_error = cyclic
        .validate(&Bounds::selected(&limits), &limits, &NeverCancel)
        .err()
        .ok_or_else(|| Error::invalid("graph_consumer", "artifact cycle was admitted"))?;
    write(
        &root.join("cycle-counterexample.json"),
        &fixture::bytes(&cyclic)?,
    )?;
    let mut wrong_evidence = source.clone();
    wrong_evidence.edges[1].evidence[0].inputs[1].occurrence = "A".into();
    let evidence_error = wrong_evidence
        .validate(&Bounds::selected(&limits), &limits, &NeverCancel)
        .err()
        .ok_or_else(|| {
            Error::invalid(
                "graph_consumer",
                "equal-content occurrence substitution was admitted",
            )
        })?;
    write(
        &root.join("evidence-counterexample.json"),
        &fixture::bytes(&wrong_evidence)?,
    )?;
    let valid = source.validate(&Bounds::selected(&limits), &limits, &NeverCancel)?;
    require(
        matches!(valid.path("A", "C", 0, &NeverCancel)?, Path::HopBound),
        "hop boundary was promoted to complete path",
    )?;
    require(
        matches!(valid.path("C", "A", 4, &NeverCancel)?, Path::Unreachable),
        "missing directed path was invented",
    )?;
    write(
        &root.join("consumer-result.json"),
        &fixture::bytes(
            &json!({"ordinary_graph":"completed","payloads":"exact_report_and_host_and_installed_bytes_compared",
        "cycle":{"code":cycle_error.code,"message":cycle_error.message},"wrong_evidence":{"code":evidence_error.code,"message":evidence_error.message},"hop_bound":"explicit","unreachable":"explicit",
        "browser_verification":"not_run","qualification":"not_claimed","domain_acceptance":"not_recorded","external_action":"not_authorized"}),
        )?,
    )
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{}: {}", error.code, error.message);
        std::process::exit(1);
    }
}
