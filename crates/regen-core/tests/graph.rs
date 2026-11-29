// SPDX-License-Identifier: Apache-2.0
use regen_core::{
    ArtifactStorage, BindingStorage, Cancellation, NeverCancel,
    contracts::{Disposition, Limits},
    graph::*,
};
fn binding() -> BindingStorage {
    BindingStorage::new("test-profile", "1.0.0", regen_core::sha256(b"test profile")).unwrap()
}
fn graph(layer: Layer) -> Graph {
    let artifact = ArtifactStorage::capture(
        "shared-content",
        "operand",
        "text/plain",
        binding(),
        b"same",
    )
    .unwrap();
    let subject = match layer {
        Layer::Capability => Subject::Capability { profile: binding() },
        Layer::Planned | Layer::Observed => Subject::Artifact {
            artifact: artifact.clone(),
        },
        Layer::Domain => Subject::Domain {
            model: binding(),
            state: "same".into(),
        },
        Layer::Engine => Subject::Engine {
            owner: binding(),
            observation: artifact,
            native_id: "native-observation".into(),
        },
    };
    let unknown = Constraint {
        availability: Availability::Unknown,
        binding: None,
        detail: "No qualification supplied".into(),
    };
    let transformation = Transformation {
        id: "operation-occurrence".into(),
        operation: binding(),
        profile: binding(),
        resources: vec![],
        declared_losses: vec![],
        inverse: unknown.clone(),
        comparator: unknown.clone(),
        qualification: unknown,
    };
    Graph {
        format: "regen.graph/1".into(),
        id: "test".into(),
        title: "Graph test".into(),
        layer,
        nodes: ["A", "B", "C", "seed"]
            .map(|id| Node {
                id: id.into(),
                label: id.into(),
                availability: if id == "seed" {
                    Availability::Unavailable
                } else {
                    Availability::Available
                },
                subject: subject.clone(),
            })
            .to_vec(),
        edges: vec![
            Edge {
                id: "a-c".into(),
                relation: Relation::Derivation,
                from: "A".into(),
                from_port: "output".into(),
                to: "C".into(),
                to_port: "left".into(),
                prerequisites: vec!["B".into()],
                transformation: transformation.clone(),
                evidence: vec![],
            },
            Edge {
                id: "b-c".into(),
                relation: Relation::Derivation,
                from: "B".into(),
                from_port: "output".into(),
                to: "C".into(),
                to_port: "right".into(),
                prerequisites: vec!["A".into()],
                transformation: transformation.clone(),
                evidence: vec![],
            },
            Edge {
                id: "seed-a".into(),
                relation: Relation::Derivation,
                from: "seed".into(),
                from_port: "output".into(),
                to: "A".into(),
                to_port: "input".into(),
                prerequisites: vec![],
                transformation,
                evidence: vec![],
            },
        ],
    }
}
fn validated(graph: &Graph) -> Validated<'_> {
    graph
        .validate(
            &Bounds::selected(&Limits::bounded()),
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap()
}
#[test]
fn identical_content_keeps_exact_occurrences_ports_and_hidden_prerequisites() {
    let graph = graph(Layer::Observed);
    let valid = validated(&graph);
    let full = valid.project(&[], &NeverCancel).unwrap();
    assert_eq!(full.nodes.len(), 4);
    let filtered = valid.project(&["C".into()], &NeverCancel).unwrap();
    assert_eq!(
        filtered
            .nodes
            .iter()
            .map(|n| (n.id, n.boundary, n.hidden_incoming))
            .collect::<Vec<_>>(),
        vec![("A", true, 1), ("B", true, 0), ("C", false, 0)]
    );
    assert_eq!(filtered.edges, vec!["a-c", "b-c"]);
    assert_eq!(filtered.hidden_nodes, 1);
    assert_eq!(filtered.hidden_edges, 1);
    assert_eq!(filtered.prerequisites.len(), 2);
    assert_eq!(graph.nodes.len(), 4);
    assert_eq!(graph.edges[0].to_port, "left");
    assert_eq!(graph.edges[1].to_port, "right");
    let Subject::Artifact { artifact: a } = &graph.nodes[0].subject else {
        panic!()
    };
    let Subject::Artifact { artifact: b } = &graph.nodes[1].subject else {
        panic!()
    };
    assert_eq!(a.digest(), b.digest());
}
#[test]
fn deterministic_shortest_chain_and_complete_artifact_closure_are_separate() {
    for layer in [Layer::Planned, Layer::Observed] {
        let mut source = graph(layer);
        for reverse in [false, true] {
            if reverse {
                source.edges.reverse();
                source.nodes.reverse();
            }
            let Path::Selected {
                chain_edges,
                required_edges,
                required_occurrences,
                prerequisites,
                closure_scope,
                unavailable,
                constraints,
                admissibility,
            } = validated(&source).path("A", "C", 2, &NeverCancel).unwrap()
            else {
                panic!()
            };
            assert_eq!(admissibility, "not_evaluated");
            assert_eq!(constraints.len(), 3);
            assert_eq!(closure_scope, ClosureScope::ArtifactAncestors);
            assert_eq!(chain_edges, vec!["a-c"]);
            assert_eq!(required_edges, vec!["a-c", "b-c", "seed-a"]);
            assert_eq!(required_occurrences, vec!["A", "B", "C", "seed"]);
            assert_eq!(
                prerequisites
                    .iter()
                    .map(|p| (p.edge, p.occurrence, p.target))
                    .collect::<Vec<_>>(),
                vec![("a-c", "B", "C"), ("b-c", "A", "C")]
            );
            assert_eq!(
                unavailable
                    .iter()
                    .map(|p| (p.occurrence, p.availability))
                    .collect::<Vec<_>>(),
                vec![("seed", Availability::Unavailable)]
            );
            assert!(
                constraints
                    .iter()
                    .all(|gap| gap.availability == Availability::Unknown)
            );
            assert!(matches!(
                validated(&source).path("A", "C", 0, &NeverCancel).unwrap(),
                Path::HopBound
            ));
            assert!(matches!(
                validated(&source)
                    .path("C", "seed", 4, &NeverCancel)
                    .unwrap(),
                Path::Unreachable
            ));
        }
    }
}
#[test]
fn artifact_cycles_include_declared_prerequisites_but_domain_and_engine_cycles_terminate() {
    for layer in [
        Layer::Planned,
        Layer::Observed,
        Layer::Domain,
        Layer::Engine,
    ] {
        let mut graph = graph(layer);
        let mut edge = graph.edges[0].clone();
        edge.id = "cycle".into();
        edge.from = "C".into();
        edge.to = "seed".into();
        edge.prerequisites.clear();
        graph.edges.push(edge);
        let result = graph.validate(
            &Bounds::selected(&Limits::bounded()),
            &Limits::bounded(),
            &NeverCancel,
        );
        if matches!(layer, Layer::Planned | Layer::Observed) {
            assert_eq!(result.err().unwrap().code, "graph");
        } else {
            let valid = result.unwrap();
            let Path::Selected {
                chain_edges,
                required_edges,
                required_occurrences,
                closure_scope,
                ..
            } = valid.path("C", "A", 4, &NeverCancel).unwrap()
            else {
                panic!()
            };
            assert_eq!(closure_scope, ClosureScope::PathObligations);
            assert_eq!(chain_edges, vec!["cycle", "seed-a"]);
            assert_eq!(required_edges, vec!["cycle", "seed-a"]);
            assert_eq!(required_occurrences, vec!["A", "C", "seed"]);
        }
    }
    let mut graph = graph(Layer::Planned);
    graph.edges[0].prerequisites.push("C".into());
    assert!(
        graph
            .validate(
                &Bounds::selected(&Limits::bounded()),
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
    );
}
#[test]
fn graph_lanes_endpoint_closure_occurrences_and_edge_identities_fail_closed() {
    let baseline = graph(Layer::Observed);
    let mut cases = Vec::new();
    let mut g = baseline.clone();
    g.layer = Layer::Capability;
    cases.push(g);
    let mut g = baseline.clone();
    g.nodes[1].id = "A".into();
    cases.push(g);
    let mut g = baseline.clone();
    g.edges[0].to = "absent".into();
    cases.push(g);
    let mut g = baseline.clone();
    g.edges[0].prerequisites.push("absent".into());
    cases.push(g);
    let mut g = baseline.clone();
    g.edges[1].id = g.edges[0].id.clone();
    cases.push(g);
    let mut g = baseline.clone();
    g.edges[0].from_port = String::new();
    cases.push(g);
    let mut g = baseline.clone();
    g.edges[0].prerequisites.push("A".into());
    cases.push(g);
    for graph in cases {
        assert!(
            graph
                .validate(
                    &Bounds::selected(&Limits::bounded()),
                    &Limits::bounded(),
                    &NeverCancel
                )
                .is_err()
        );
    }
    assert!(
        validated(&baseline)
            .project(&["absent".into()], &NeverCancel)
            .is_err()
    );
}
struct Cancel;
impl Cancellation for Cancel {
    fn is_cancelled(&self) -> bool {
        true
    }
}
#[test]
fn bounded_work_text_populations_and_cancellation_are_observable_errors() {
    let graph = graph(Layer::Domain);
    let limits = Limits::bounded();
    let mut bounds = Bounds::selected(&limits);
    assert_eq!(
        graph
            .validate(&bounds, &limits, &Cancel)
            .err()
            .unwrap()
            .disposition,
        Disposition::Cancelled
    );
    bounds.steps = 2;
    assert_eq!(
        graph
            .validate(&bounds, &limits, &NeverCancel)
            .err()
            .unwrap()
            .disposition,
        Disposition::LimitExceeded
    );
    bounds = Bounds::selected(&limits);
    bounds.text_bytes = 4;
    assert!(graph.validate(&bounds, &limits, &NeverCancel).is_err());
    bounds = Bounds::selected(&limits);
    bounds.nodes = 2;
    assert!(graph.validate(&bounds, &limits, &NeverCancel).is_err());
    let valid = validated(&graph);
    assert_eq!(
        valid.project(&[], &Cancel).unwrap_err().disposition,
        Disposition::Cancelled
    );
    assert_eq!(
        valid.path("A", "C", 2, &Cancel).unwrap_err().disposition,
        Disposition::Cancelled
    );
    assert!(valid.path("A", "C", 5000, &NeverCancel).is_err());
}
#[test]
fn every_supported_layer_has_its_own_typed_subjects() {
    for layer in [
        Layer::Capability,
        Layer::Planned,
        Layer::Observed,
        Layer::Domain,
        Layer::Engine,
    ] {
        let graph = graph(layer);
        assert_eq!(validated(&graph).source().layer, layer);
    }
}
#[test]
fn reference_cycles_are_not_derivation_cycles_or_admissible_paths() {
    let mut graph = graph(Layer::Observed);
    let mut edge = graph.edges[0].clone();
    edge.id = "reference-back".into();
    edge.relation = Relation::Reference;
    edge.from = "C".into();
    edge.to = "seed".into();
    edge.prerequisites.clear();
    graph.edges.push(edge);
    let valid = validated(&graph);
    assert!(matches!(
        valid.path("C", "A", 4, &NeverCancel).unwrap(),
        Path::Unreachable
    ));
    let Path::Selected { required_edges, .. } = valid.path("A", "C", 4, &NeverCancel).unwrap()
    else {
        panic!()
    };
    assert_eq!(required_edges, vec!["a-c", "b-c", "seed-a"]);
    assert_eq!(valid.project(&[], &NeverCancel).unwrap().edges.len(), 4);
}
#[test]
fn transformation_occurrences_and_qualification_bindings_cannot_be_implicitly_reused() {
    let mut source = graph(Layer::Capability);
    source.edges[1]
        .transformation
        .declared_losses
        .push("changed".into());
    assert!(
        source
            .validate(
                &Bounds::selected(&Limits::bounded()),
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
    );
    let mut source = graph(Layer::Capability);
    source.edges[0].transformation.id = "A".into();
    assert!(
        source
            .validate(
                &Bounds::selected(&Limits::bounded()),
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
    );
    let mut source = graph(Layer::Capability);
    source.edges[0].transformation.qualification.availability = Availability::Available;
    assert!(
        source
            .validate(
                &Bounds::selected(&Limits::bounded()),
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
    );
}
#[test]
fn alternative_domain_and_capability_transitions_are_not_build_prerequisites() {
    for layer in [Layer::Domain, Layer::Capability, Layer::Engine] {
        let source = graph(layer);
        let Path::Selected {
            chain_edges,
            required_edges,
            required_occurrences,
            prerequisites,
            closure_scope,
            unavailable,
            ..
        } = validated(&source).path("A", "C", 3, &NeverCancel).unwrap()
        else {
            panic!()
        };
        assert_eq!(closure_scope, ClosureScope::PathObligations);
        assert_eq!(chain_edges, vec!["a-c"]);
        assert_eq!(required_edges, vec!["a-c"]);
        assert_eq!(required_occurrences, vec!["A", "B", "C"]);
        assert_eq!(
            prerequisites
                .iter()
                .map(|p| (p.edge, p.occurrence))
                .collect::<Vec<_>>(),
            vec![("a-c", "B")]
        );
        assert!(
            unavailable.is_empty(),
            "an unrelated incoming alternative became a prerequisite"
        );
    }
}
#[test]
fn off_chain_prerequisite_ancestors_and_same_endpoint_paths_have_explicit_inventories() {
    for layer in [Layer::Planned, Layer::Observed] {
        let mut source = graph(layer);
        let mut node = source.nodes[3].clone();
        node.id = "branch-source".into();
        node.availability = Availability::Unknown;
        source.nodes.push(node);
        let mut edge = source.edges[2].clone();
        edge.id = "branch-b".into();
        edge.from = "branch-source".into();
        edge.to = "B".into();
        source.edges.push(edge);
        let valid = validated(&source);
        let Path::Selected {
            chain_edges,
            required_edges,
            required_occurrences,
            unavailable,
            ..
        } = valid.path("A", "C", 1, &NeverCancel).unwrap()
        else {
            panic!()
        };
        assert_eq!(chain_edges, vec!["a-c"]);
        assert_eq!(required_edges, vec!["a-c", "b-c", "branch-b", "seed-a"]);
        assert_eq!(
            required_occurrences,
            vec!["A", "B", "C", "branch-source", "seed"]
        );
        assert_eq!(
            unavailable
                .iter()
                .map(|p| (p.occurrence, p.availability))
                .collect::<Vec<_>>(),
            vec![
                ("branch-source", Availability::Unknown),
                ("seed", Availability::Unavailable)
            ]
        );
        let Path::Selected {
            chain_edges,
            required_edges,
            required_occurrences,
            ..
        } = valid.path("A", "A", 0, &NeverCancel).unwrap()
        else {
            panic!()
        };
        assert!(chain_edges.is_empty());
        assert_eq!(required_edges, vec!["seed-a"]);
        assert_eq!(required_occurrences, vec!["A", "seed"]);
    }
}
struct CancelAfter(std::sync::atomic::AtomicUsize);
impl Cancellation for CancelAfter {
    fn is_cancelled(&self) -> bool {
        self.0
            .try_update(
                std::sync::atomic::Ordering::Relaxed,
                std::sync::atomic::Ordering::Relaxed,
                |n| n.checked_sub(1),
            )
            .is_err()
    }
}
#[test]
fn cancellation_during_required_closure_never_returns_a_partial_selected_path() {
    let source = graph(Layer::Observed);
    let valid = validated(&source);
    let cancel = CancelAfter(std::sync::atomic::AtomicUsize::new(10));
    assert_eq!(
        valid.path("A", "C", 1, &cancel).unwrap_err().disposition,
        Disposition::Cancelled
    );
}
