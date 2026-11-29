// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "graph")]
mod graph_support;
use graph_support as fixture;
use regen_build::{self as build, ExecutionIdentity, PackageIdentity, json::CompiledRegistration};
use regen_core::{
    ArtifactStorage, NeverCancel,
    contracts::Limits,
    graph::{Finding, Layer, Path, Subject},
};
use regen_formats::json::Document;
use regen_render::graph::{self, provider::GraphProvider};
use serde_json::{Value, json};
fn value(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}
#[test]
fn public_renderer_preserves_occurrences_hidden_prerequisites_exact_evidence_and_inventory() {
    let graph = fixture::fixture().unwrap();
    let result = fixture::direct(&graph, &fixture::config()).unwrap();
    assert_eq!(result.products.len(), 5);
    let report = value(&result.products.iter().find(|p| p.report).unwrap().bytes);
    assert_eq!(report["filtered"]["nodes"].as_array().unwrap().len(), 3);
    assert_eq!(report["filtered"]["hidden_nodes"], 1);
    assert_eq!(report["filtered"]["hidden_edges"], 1);
    assert_eq!(report["filtered"]["nodes"][0]["id"], "A");
    assert_eq!(report["filtered"]["nodes"][0]["boundary"], true);
    assert_eq!(report["filtered"]["nodes"][0]["hidden_incoming"], 1);
    assert_eq!(report["path"]["unavailable"][0]["occurrence"], "seed");
    assert_eq!(report["path"]["chain_edges"], json!(["A-C"]));
    assert_eq!(
        report["path"]["required_edges"],
        json!(["A-C", "B-C", "seed-A"])
    );
    assert_eq!(
        report["path"]["required_occurrences"],
        json!(["A", "B", "C", "seed"])
    );
    assert_eq!(
        report["path"]["prerequisites"],
        json!([{"edge":"A-C","occurrence":"B","target":"C"},{"edge":"B-C","occurrence":"A","target":"C"}])
    );
    assert_eq!(report["path"]["closure_scope"], "artifact_ancestors");
    assert!(report["path"].get("edges").is_none());
    assert_eq!(
        result
            .products
            .iter()
            .find(|p| p.report)
            .unwrap()
            .artifact
            .profile(),
        &graph::profile().unwrap()
    );
    assert_eq!(
        report["graph"]["nodes"][1]["subject"]["artifact"]["sha256"],
        report["graph"]["nodes"][2]["subject"]["artifact"]["sha256"]
    );
    assert_eq!(
        report["graph"]["edges"][1]["evidence"][0]["finding"],
        "unknown"
    );
    assert_eq!(
        report["graph"]["edges"][2]["evidence"][0]["finding"],
        "failed"
    );
    for product in result.products.iter().filter(|p| !p.report) {
        product.artifact.verify(&product.bytes).unwrap();
        let rows = report["payloads"].as_array().unwrap();
        let matching: Vec<_> = rows
            .iter()
            .filter(|r| r["destination"] == product.destination)
            .collect();
        assert_eq!(matching.len(), 1);
        let metadata: ArtifactStorage =
            serde_json::from_value(matching[0]["artifact"].clone()).unwrap();
        metadata.verify(&product.bytes).unwrap();
    }
}
#[test]
fn evidence_cannot_move_between_operations_profiles_resources_or_equal_content_occurrences() {
    let baseline = fixture::fixture().unwrap();
    let limits = Limits::bounded();
    let bounds = regen_core::graph::Bounds::selected(&limits);
    let mut cases = Vec::new();
    let mut graph = baseline.clone();
    graph.edges[1].evidence[0].operation = fixture::binding("other-operation", b"other").unwrap();
    cases.push(graph);
    let mut graph = baseline.clone();
    graph.edges[1].evidence[0].profile = fixture::binding("other-profile", b"other").unwrap();
    cases.push(graph);
    let mut graph = baseline.clone();
    graph.edges[1].evidence[0].resources.clear();
    cases.push(graph);
    let mut graph = baseline.clone();
    graph.edges[1].evidence[0].inputs[1].occurrence = "A".into();
    cases.push(graph);
    let mut graph = baseline.clone();
    graph.edges[1].evidence[0].outputs[0].occurrence = "A".into();
    cases.push(graph);
    let mut graph = baseline.clone();
    graph.edges[1].evidence[0].inputs[0].artifact = ArtifactStorage::capture(
        "same-content",
        "operand",
        "text/plain",
        baseline.edges[1].evidence[0].inputs[0]
            .artifact
            .profile()
            .clone(),
        b"changed bytes",
    )
    .unwrap();
    cases.push(graph);
    let mut graph = baseline.clone();
    graph.layer = Layer::Planned;
    graph.edges[1].evidence[0].finding = Finding::Supported;
    cases.push(graph);
    let mut graph = baseline.clone();
    graph.edges[1].evidence[0].transformation = "another-execution-occurrence".into();
    cases.push(graph);
    let mut graph = baseline.clone();
    graph.edges[1].to_port = "different-input-role".into();
    cases.push(graph);
    let mut graph = baseline.clone();
    graph.edges[1].evidence[0].edge = "B-C".into();
    cases.push(graph);
    for graph in cases {
        assert!(graph.validate(&bounds, &limits, &NeverCancel).is_err());
        assert!(fixture::direct(&graph, &fixture::config()).is_err());
    }
}
#[test]
fn labels_and_native_ids_are_text_not_markup_or_active_uris() {
    let mut source = fixture::fixture().unwrap();
    source.title = "<script>alert('x')</script> & graph".into();
    source.nodes[1].label = "<img src=x onerror=alert(1)> javascript:alert(1)".into();
    let result = fixture::direct(&source, &fixture::config()).unwrap();
    for product in result
        .products
        .iter()
        .filter(|p| p.destination.ends_with("html") || p.destination.ends_with("svg"))
    {
        fn inspect(
            node: &regen_render::html::DomNode,
            title: &str,
            label: &str,
            found: &mut [bool; 2],
        ) {
            match &node.value {
                regen_render::html::NodeValue::Element {
                    local, attributes, ..
                } => {
                    if local == "script" {
                        assert!(attributes.is_empty());
                        assert!(
                            matches!(node.children.as_slice(), [child] if matches!(&child.value,
                            regen_render::html::NodeValue::Text{text} if text == include_str!("../src/graph/reader.js")))
                        );
                    }
                    assert!(!matches!(local.as_str(), "img" | "image" | "foreignObject"));
                    for (_, name, value) in attributes {
                        assert!(
                            !name
                                .get(..2)
                                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("on"))
                        );
                        if name == "href" {
                            assert!(!value.trim_start().split(':').next().is_some_and(|scheme|scheme.eq_ignore_ascii_case("javascript")));
                        }
                    }
                }
                regen_render::html::NodeValue::Text { text } => {
                    found[0] |= text.contains(title);
                    found[1] |= text.contains(label);
                }
                _ => (),
            }
            for child in &node.children {
                inspect(child, title, label, found);
            }
            if let Some(template) = &node.template {
                inspect(template, title, label, found);
            }
        }
        let parsed = regen_render::html::parse(
            &product.bytes,
            product.artifact.id(),
            &regen_render::html::ParsePolicy::document_recovery(),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
        let mut found = [false; 2];
        inspect(
            parsed.tree(),
            &source.title,
            &source.nodes[1].label,
            &mut found,
        );
        assert_eq!(found, [true, true]);
    }
}
#[test]
fn closed_json_duplicate_keys_and_required_nullable_fields_are_rejected() {
    let limits = Limits::bounded();
    assert!(
        graph::decode(
            br#"{"format":"regen.graph/1","format":"regen.graph/1"}"#,
            &limits,
            &NeverCancel
        )
        .is_err()
    );
    let graph = fixture::fixture().unwrap();
    let mut config = serde_json::to_value(fixture::config()).unwrap();
    config.as_object_mut().unwrap().remove("path");
    assert!(serde_json::from_value::<graph::Config>(config).is_err());
    let mut config = fixture::config();
    config.selected = vec!["missing".into()];
    assert!(fixture::direct(&graph, &config).is_err());
    let mut config = fixture::config();
    config.bounds.steps = 1;
    assert!(fixture::direct(&graph, &config).is_err());
}
#[test]
fn actual_ordinary_composition_admits_all_payloads_and_complete_report_without_another_registry() {
    let limits = Limits::bounded();
    let executable = std::env::current_exe().unwrap();
    let mut file = std::fs::File::open(executable).unwrap();
    let length = file.metadata().unwrap().len();
    let package =
        PackageIdentity::from_reader(&mut file, length, limits.stream_bytes, &NeverCancel).unwrap();
    let runtime=fixture::bytes(&json!({"format":"regen.graph-test-runtime/1","package_sha256":package.sha256(),"isolation":"trusted_in_process","qualification":"not_claimed"})).unwrap();
    graph::provider::with_descriptor(package.sha256(),|descriptor|{
        let descriptor_bytes=build::descriptor_json(descriptor,limits.control_bytes).unwrap();let identity=ExecutionIdentity{adapter_id:"regen-graph-render",version:env!("CARGO_PKG_VERSION"),package:&package,descriptor:&descriptor_bytes,runtime_closure:&runtime};
        let implementation=json!({"adapter_id":identity.adapter_id,"version":identity.version,"package_sha256":package.sha256(),"descriptor_sha256":regen_core::sha256(&descriptor_bytes),"runtime_closure":{"sha256":regen_core::sha256(&runtime),"bytes":runtime.len()}});
        let prepared=fixture::prepare(&fixture::fixture().unwrap(),&fixture::config(),&implementation).unwrap();let reader=prepared.reader().unwrap();let document=Document::parse(&prepared.plan,&limits).unwrap();
        let provider=GraphProvider::new(descriptor).unwrap();
        let baseline=build::json::with_descriptor(&package,|d|build::descriptor_json(d,limits.control_bytes)).unwrap();
        let baseline_identity=ExecutionIdentity{adapter_id:"regen-build",version:env!("CARGO_PKG_VERSION"),package:&package,descriptor:&baseline,runtime_closure:&runtime};
        build::wire::with_plan(&document,|plan|build::json::with_registry(plan,&baseline_identity,&reader,&[CompiledRegistration{node:None,provider:&provider,identity:&identity}],|registry,_,_|{
            registry.set_payload_store(build::PayloadStore::memory());
            let evaluated=build::evaluate(plan,"graph-test",&reader,registry,&NeverCancel)?;
            assert_eq!(evaluated.generation.outputs().len(),5);
            let report=evaluated.generation.get("graph-report").unwrap().read_bytes(limits.report_bytes,&NeverCancel)?;let report=value(&report);
            assert_eq!(report["path"]["chain_edges"],json!(["A-C"]));assert_eq!(report["path"]["required_edges"],json!(["A-C","B-C","seed-A"]));
            assert_eq!(report["path"]["required_occurrences"],json!(["A","B","C","seed"]));assert_eq!(report["path"]["admissibility"],"not_evaluated");
            for row in report["payloads"].as_array().unwrap(){let id=row["artifact"]["id"].as_str().unwrap();let accepted=evaluated.generation.get(id).unwrap();let bytes=accepted.read_bytes(limits.report_bytes,&NeverCancel)?;assert_eq!(row["artifact"]["sha256"],regen_core::sha256(&bytes));
                let mut first=[0u8;8];let count=accepted.read_at(0,&mut first).unwrap();assert_eq!(&first[..count],&bytes[..count]);}
            build::verify_inventory_json(&evaluated.generation.inventory_json()?,&evaluated.generation,&limits)?;Ok(())
        })).unwrap();
    }).unwrap();
}
#[test]
fn cycles_and_path_boundaries_are_real_source_cases_not_render_shortcuts() {
    let mut source = fixture::fixture().unwrap();
    let mut edge = source.edges[0].clone();
    edge.id = "cycle".into();
    edge.from = "C".into();
    edge.to = "seed".into();
    source.edges.push(edge);
    assert!(fixture::direct(&source, &fixture::config()).is_err());
    let source = fixture::fixture().unwrap();
    let valid = source
        .validate(
            &regen_core::graph::Bounds::selected(&Limits::bounded()),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap();
    assert!(matches!(
        valid.path("A", "C", 0, &NeverCancel).unwrap(),
        Path::HopBound
    ));
    assert!(matches!(
        valid.path("C", "A", 4, &NeverCancel).unwrap(),
        Path::Unreachable
    ));
    let Subject::Artifact { artifact: a } = &source.nodes[1].subject else {
        panic!()
    };
    let Subject::Artifact { artifact: b } = &source.nodes[2].subject else {
        panic!()
    };
    assert_eq!(a.id(), b.id());
    assert_ne!(source.nodes[1].id, source.nodes[2].id);
}
#[test]
fn sample_preserves_actual_evidence_and_counterexample_payload_bytes() {
    let sample = fixture::sample().unwrap();
    for blob in &sample.payloads {
        blob.artifact.verify(&blob.bytes).unwrap();
    }
    for edge in &sample.graph.edges {
        for evidence in &edge.evidence {
            let payload = sample
                .payloads
                .iter()
                .find(|blob| regen_core::graph::same_artifact(&blob.artifact, &evidence.reference))
                .unwrap();
            if evidence.finding == Finding::Failed {
                assert_eq!(value(&payload.bytes)["equal"], false);
                assert_eq!(
                    evidence.dimension,
                    regen_core::graph::Dimension::RoundTripBytes
                );
            }
        }
    }
}

fn page(rendered: &graph::Rendered) -> &[u8] {
    &rendered
        .products
        .iter()
        .find(|p| p.destination == "index.html")
        .unwrap()
        .bytes
}
#[test]
fn a_packet_sized_graph_draws_as_one_page_under_the_default_capacity() {
    // About the size of a 576-occurrence packet lineage: a page above 2 MB.
    let limits = Limits::bounded();
    let rendered = fixture::direct_with(
        &fixture::engine(576, 674, 200).unwrap(),
        &fixture::whole(&limits),
        &limits,
    )
    .unwrap();
    let page = page(&rendered);
    assert!(page.len() > 2_000_000, "{}", page.len());
    // The format validator's verdict on that page fits the same capacity.
    let strict = regen_render::html::ParsePolicy {
        recovery: regen_render::html::Recovery::Strict,
        fragment: None,
        scripting: false,
    };
    let validity =
        regen_render::html::validate(page, "graph-full", &strict, &limits, &NeverCancel).unwrap();
    assert!(validity.accounted_bytes() <= limits.memory_bytes);
}
#[test]
fn a_drawing_beyond_the_selected_capacity_is_refused_before_any_product_naming_the_capacity()
-> regen_core::Result<()> {
    use regen_core::capacity::SiteCapacity;
    let (bounded, large) = (Limits::bounded(), SiteCapacity::LargeV1.limits());
    let lineage = fixture::engine(1350, 1550, 55)?;
    let drawn = fixture::direct_with(&lineage, &fixture::whole(&large), &large).unwrap();
    let bytes = page(&drawn).len() as u64;
    assert!(
        bytes > graph::product_maximum(&bounded) && bytes <= graph::product_maximum(&large),
        "{bytes}"
    );
    let Err(error) = fixture::direct_with(&lineage, &fixture::whole(&bounded), &bounded) else {
        panic!("drawn beyond the bounded capacity")
    };
    assert_eq!(
        error.disposition,
        regen_core::contracts::Disposition::LimitExceeded
    );
    assert!(
        error
            .message
            .contains(&format!("index.html would be {bytes} bytes")),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("--capacity large"),
        "{}",
        error.message
    );
    // Within the graph format's bounds, prerequisites buy hundreds of drawn
    // bytes a text byte: no named capacity holds one page of this graph.
    let fan = fixture::fan(1000, 40, 900).unwrap();
    fan.validate(
        &regen_core::graph::Bounds::selected(&large),
        &large,
        &NeverCancel,
    )
    .unwrap();
    let Err(error) = fixture::direct_with(&fan, &fixture::whole(&large), &large) else {
        panic!("drawn beyond the large capacity")
    };
    assert!(
        error.message.contains("no named capacity admits it"),
        "{}",
        error.message
    );
    Ok(())
}
