// SPDX-License-Identifier: Apache-2.0
use crate::diagram::{self, exchange, render_book_fragment_at, render_fragment, transformation};
use crate::html::{DomNode, NodeValue, ParsePolicy};
use regen_core::{ArtifactStorage, BindingStorage, NeverCancel, contracts::Limits};
use serde_json::json;
use std::collections::BTreeSet;

fn svg_labels(node: &DomNode, in_text: bool, labels: &mut String) {
    let in_text =
        in_text || matches!(&node.value, NodeValue::Element { local, .. } if local == "text");
    if in_text && let NodeValue::Text { text } = &node.value {
        labels.push_str(text.trim());
        labels.push(' ');
    }
    for child in &node.children {
        svg_labels(child, in_text, labels);
    }
}

#[test]
fn blocked_stack_counts_and_names_needs_on_every_route() -> Result<(), Box<dyn std::error::Error>> {
    use transformation::TransformationDepth::{Full, Steps, Structure, Summary};
    let needs = [
        ("configBinding", "key-update-and-delivery"),
        ("credentials", "binding-and-authorization"),
        ("launchPolicy", "controller-reconciliation"),
        ("placement", "host-spread"),
        ("readiness", "probe-history"),
        ("replicas", "controller-count"),
        ("rollout", "surge-and-availability"),
        ("service", "routing-and-membership"),
    ]
    .map(|(need, basis)| json!({"need":need,"basis":basis}));
    let routes = ["nixos", "quadlet"].map(|target| {
        json!({
            "target":target,"status":"BLOCKED","unresolved":needs
        })
    });
    let mut receipt = json!({"format":"critx.stack-verdict/1","status":"BLOCKED","routes":routes});
    let limits = Limits::bounded();
    for depth in [Summary, Steps, Structure, Full] {
        let generated = transformation::from_workload(
            &serde_json::to_vec(&receipt)?,
            None,
            depth,
            &limits,
            &NeverCancel,
        )?;
        let book = &generated.book;
        let root = book.views.first().ok_or("stack overview")?;
        for target in ["nixos", "quadlet"] {
            let route = root
                .nodes
                .iter()
                .find(|node| node.label.starts_with(target))
                .ok_or("route")?;
            assert!(route.label.contains("BLOCKED 8 unresolved"));
            assert!(
                route
                    .description
                    .contains("configBinding (key-update-and-delivery)")
            );
            if matches!(depth, Steps | Full) {
                let detail = book
                    .views
                    .iter()
                    .find(|v| Some(&v.id) == route.child.as_ref())
                    .ok_or("route detail")?;
                assert_eq!(detail.edges.len(), 8);
                assert!(
                    detail
                        .description
                        .contains("service (routing-and-membership)")
                );
            }
        }
        let html = render_fragment(
            &serde_json::to_vec(book)?,
            "stack",
            None,
            &limits,
            &NeverCancel,
        )?;
        let parsed = crate::html::parse(
            &html,
            "stack",
            &ParsePolicy::document_recovery(),
            &limits,
            &NeverCancel,
        )?;
        let mut visible = String::new();
        svg_labels(parsed.tree(), false, &mut visible);
        assert!(visible.contains("8 unresolved"), "{visible}");
        assert!(!std::str::from_utf8(&html)?.contains("0 unresolved"));
    }
    *receipt
        .pointer_mut("/routes/1/unresolved")
        .ok_or("second route")? = json!(["storage"]);
    let mixed = transformation::from_workload(
        &serde_json::to_vec(&receipt)?,
        None,
        Summary,
        &limits,
        &NeverCancel,
    )?;
    let overview = mixed.book.views.first().ok_or("overview")?;
    assert!(
        overview
            .notes
            .iter()
            .any(|note| note.contains("quadlet BLOCKED 1 unresolved. storage"))
    );
    Ok(())
}

fn standalone_html(data: &[u8], limits: &Limits) -> Result<(), Box<dyn std::error::Error>> {
    let config = br#"{"format":"regen.diagram-config/1","theme":"critx-ai-2026"}"#;
    let binding = BindingStorage::new(
        diagram::CONFIG_ID,
        "1.0.0",
        regen_core::sha256(diagram::CONFIG_SCHEMA),
    )?;
    let configuration = ArtifactStorage::capture(
        "config",
        "configuration",
        "application/json",
        binding,
        config,
    )?;
    let source = ArtifactStorage::capture(
        "diagram",
        "source",
        "application/json",
        diagram::data_profile()?,
        data,
    )?;
    let output = diagram::render(&configuration, config, &source, data, limits, &NeverCancel)?;
    assert!(
        output
            .products
            .iter()
            .any(|product| product.destination == "index.html" && !product.bytes.is_empty())
    );
    Ok(())
}

#[test]
fn strict_and_parallel_rollouts_render_and_reach_every_wave()
-> Result<(), Box<dyn std::error::Error>> {
    use exchange::Notation::{Mermaid, PlantUml};
    use transformation::TransformationDepth::{Full, Summary};
    let limits = Limits::bounded();
    let key = |n: u32| json!(["plan", 0, 1, n]);
    for strict in [true, false] {
        let slots = (0..12)
            .map(|i| json!({"key":key(i),"wave":if strict {i} else {0}}))
            .collect::<Vec<_>>();
        let dependencies = (1..12)
            .filter(|_| strict)
            .map(|i| {
                json!({
                    "provider":key(i-1),"consumer":key(i),"mode":"order"
                })
            })
            .collect::<Vec<_>>();
        let input = serde_json::to_vec(
            &json!({"format":"critx.rollout-review/1","status":"proposal",
            "slots":slots,"strict_dependencies":dependencies}),
        )?;
        let summary = transformation::from_rollout(&input, Summary, &limits, &NeverCancel)?.book;
        for notation in [Mermaid, PlantUml] {
            let text = String::from_utf8(
                exchange::write_topology(notation, &summary, None, &limits, &NeverCancel)?
                    .written
                    .bytes,
            )?;
            if strict {
                assert!(
                    text.contains("Waves 0 to 5, 6 jobs") && text.contains("Waves 6 to 11, 6 jobs")
                );
                assert!(text.contains("precedes"));
            } else {
                assert!(text.contains("Wave 0, 12 jobs"));
            }
        }
        let book = transformation::from_rollout(&input, Full, &limits, &NeverCancel)?.book;
        let mut todo = vec![book.root.as_str()];
        let mut reached = BTreeSet::new();
        while let Some(id) = todo.pop() {
            if reached.insert(id) {
                let view = book
                    .views
                    .iter()
                    .find(|view| view.id == id)
                    .ok_or("missing child")?;
                todo.extend(view.nodes.iter().filter_map(|node| node.child.as_deref()));
            }
        }
        assert_eq!(reached.len(), book.views.len());
        for i in 0..if strict { 12 } else { 1 } {
            assert!(reached.contains(format!("wave-{i}").as_str()));
        }
        if strict {
            for id in ["waves-0-5", "waves-6-11"] {
                let group = book.views.iter().find(|v| v.id == id).ok_or("wave group")?;
                assert_eq!(group.edges.len(), 5);
                assert!(group.nodes.iter().all(|n| n.child.is_some()));
            }
        }
        let direct = render_book_fragment_at(
            &book,
            "waves",
            None,
            &crate::viewport::Context::default(),
            2,
            &limits,
            &NeverCancel,
        )?;
        let data = serde_json::to_vec(&book)?;
        assert_ne!(direct.len(), 0);
        standalone_html(&data, &limits)?;
    }
    Ok(())
}

#[test]
fn full_trace_prioritizes_scalar_spans_below_root_and_row_groups()
-> Result<(), Box<dyn std::error::Error>> {
    use transformation::TransformationDepth::Full;
    // Listings for {"enabled":true,"limit":450} and its canonical TOML projection.
    let layer = |id: &str, start: u64| {
        json!({"id":id,"artifact":{"profile":id},
        "groups":[{"label":"document","parent":null,"element":0,"elements":5},
                  {"label":"root","parent":0,"element":1,"elements":4}],
        "elements":[{"label":"document","role":"document"},{"label":"root","role":"value","group":0},
            {"label":"enabled","role":"name","group":1,"text":"enabled"},
            {"label":"enabled","role":"value","group":1,"text":"true"},
            {"label":"limit","role":"name","group":1,"text":"limit"},
            {"label":"limit","role":"value","group":1,"text":"450","span":{"start":start,"end":start+3}}]})
    };
    let trace = serde_json::to_vec(&json!({"format":"regen.element-trace/2",
        "layers":[layer("json",24),layer("toml",27)],
        "steps":[{"id":"convert","sources":["json"],"target":"toml","rules":[{"label":"Carry"}],
            "links":(0..6).map(|i|json!({"from":i,"to":i,"rule":0})).collect::<Vec<_>>()}]}))?;
    let limits = Limits::bounded();
    let book = transformation::from_trace(&trace, Full, &limits, &NeverCancel)?.book;
    let overview = book.views.first().ok_or("trace overview")?;
    let target = overview
        .nodes
        .iter()
        .find(|node| node.label == "toml")
        .ok_or("TOML target")?;
    assert_eq!(target.group.as_deref(), Some("targets"));
    let map = book
        .views
        .iter()
        .find(|v| v.id.starts_with("map-"))
        .ok_or("JSON to TOML map")?;
    let scalar = map
        .nodes
        .iter()
        .find(|node| node.id == "src-1")
        .ok_or("scalar")?;
    assert_eq!(scalar.label, "limit");
    assert!(scalar.technical.contains("450"));
    assert!(map.notes.iter().any(|n| n.contains("[24,27) -> [27,30)")));
    assert!(
        map.notes
            .iter()
            .any(|n| n.contains("3 displayed, 3 undisplayed (6 total)"))
    );

    let csv = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/transformations/showcases/csv/showcase-trace.json"),
    )?;
    let book = transformation::from_trace(&csv, Full, &limits, &NeverCancel)?.book;
    let html = render_fragment(
        &serde_json::to_vec(&book)?,
        "trace",
        None,
        &limits,
        &NeverCancel,
    )?;
    assert!(std::str::from_utf8(&html)?.contains("007"));
    for spans in ["[15,18) -> [6,11)", "[6,11) -> [15,18)"] {
        let map = book
            .views
            .iter()
            .find(|v| v.id.starts_with("map-") && v.notes.iter().any(|n| n.contains(spans)))
            .ok_or("CSV and JSONL map")?;
        assert!(
            map.nodes
                .iter()
                .any(|node| node.id == "src-0" && node.technical.contains("007"))
        );
        assert!(
            map.notes
                .iter()
                .any(|n| n.contains("3 displayed, 6 undisplayed (9 total)"))
        );
    }
    Ok(())
}

fn foundation_record(profile: &str) -> Option<&'static [u8]> {
    include_str!("../../../../regen-formats/tests/fixtures/foundation.jsonl")
        .lines()
        .find(|line| line.contains(&format!("\"format\":\"{profile}\"")))
        .map(str::as_bytes)
}

#[test]
fn requirement_pages_keep_gaps_links_domains_and_aggregate_counts()
-> Result<(), Box<dyn std::error::Error>> {
    use diagram::{Layout, NodeData};
    use transformation::TransformationDepth::{Full, Summary};
    let mut set: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../examples/specification/entries-set.json"
    ))?;
    let rows = set
        .get_mut("requirements")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("requirements")?;
    for n in 4..=9 {
        rows.push(json!({"id":format!("REQ-SET-{n}"),"shall":"Retain a field.","acceptance":"Field kept.","strength":"V2",
            "domain":"entries","satisfied_by":"serializer","verified_by":{"id":"test-save","label":"Save"}}));
    }
    let bytes = serde_json::to_vec(&set)?;
    let limits = Limits::bounded();
    for depth in [Summary, Full] {
        let generated = transformation::from_requirements(&bytes, depth, &limits, &NeverCancel)?;
        let pages: Vec<_> = generated
            .book
            .views
            .iter()
            .filter(|v| matches!(v.layout, Layout::RequirementTraceability {}))
            .collect();
        assert_eq!(
            pages.iter().map(|p| p.nodes.len()).collect::<Vec<_>>(),
            [8, 1]
        );
        let page = pages.first().ok_or("page")?;
        assert!(
            page.nodes
                .iter()
                .any(|n| n.child.as_deref() == Some("requirements-2"))
        );
        let first = page.nodes.first().ok_or("first requirement")?;
        assert_eq!(first.id, "REQ-SET-1");
        assert!(
            matches!(&first.data,NodeData::TraceRow {source_label,satisfied_by_id:None,verified_by_id:None,..} if source_label=="entries.md")
        );
        assert!(
            matches!(&page.nodes.get(3).ok_or("linked requirement")?.data,NodeData::TraceRow {satisfied_by_id:Some(id),verified_by_id:Some(test),..} if id=="serializer" && test=="test-save")
        );
        assert_eq!(
            generated
                .book
                .views
                .iter()
                .any(|v| Some(&v.id) == first.child.as_ref()
                    && matches!(v.layout, Layout::Tree { .. })),
            depth == Full
        );
    }
    let bundle = foundation_record("critx.add-bundle/1").ok_or("bundle")?;
    let generated = transformation::from_requirements(bundle, Full, &limits, &NeverCancel)?;
    let summary = generated
        .book
        .views
        .first()
        .and_then(|v| v.nodes.first())
        .ok_or("trace summary")?;
    assert!(
        matches!(&summary.data,NodeData::TraceRow{verified_by_label,..} if verified_by_label=="0 verified")
    );
    Ok(())
}

fn check_metric_units(limits: &Limits) -> Result<(), Box<dyn std::error::Error>> {
    for (universe, expected_unit) in [
        ("source_bytes", "bytes"),
        ("lexical_trivia", "trivia"),
        ("domain_obligations", "obligations"),
        ("program_branches", "branches"),
    ] {
        let record = json!({
            "format": "regen.metrics/1",
            "measured": { "universe": universe },
            "kinds": [{
                "universe": universe,
                "kind": "item",
                "total": 5,
                "mapped": 4,
                "passthrough": 0,
                "consumed": 0,
                "excluded": 0,
                "failed": 0,
                "unknown": 0
            }]
        });
        let generated = transformation::from_metrics(
            &serde_json::to_vec(&record)?,
            transformation::TransformationDepth::Summary,
            limits,
            &NeverCancel,
        )?;
        assert!(matches!(
            &generated.book.views.first().ok_or("missing metric view")?.layout,
            diagram::Layout::Sankey { unit, .. } if unit == expected_unit
        ));
    }
    Ok(())
}

#[test]
fn metrics_preserve_one_population_and_open_members_by_id() -> Result<(), Box<dyn std::error::Error>>
{
    use transformation::TransformationDepth::{Steps, Summary};
    let limits = Limits::bounded();
    let record = include_bytes!(
        "../../../../regen-core/contracts/fixtures/measure/example.cases.metrics-set.json"
    );
    let book = transformation::from_metrics(record, Steps, &limits, &NeverCancel)?.book;
    let root = book.views.first().ok_or("metric overview")?;
    assert!(matches!(&root.layout,diagram::Layout::Sankey { stages,.. } if stages.len()==3));
    let amount = |id: &str| {
        root.edges
            .iter()
            .find(|e| e.to == id)
            .and_then(|e| e.quantity.as_deref())
    };
    assert_eq!(amount("transform"), Some("37"));
    assert_eq!(amount("carried"), Some("32"));
    assert_eq!(amount("refused"), Some("1"));
    assert_eq!(amount("unclassified"), Some("4"));
    for id in ["member-1", "member-2"] {
        assert!(
            book.views
                .iter()
                .flat_map(|v| &v.nodes)
                .any(|n| n.child.as_deref() == Some(id))
        );
    }
    let mermaid = exchange::write(
        exchange::Notation::Mermaid,
        &book,
        Some("overview"),
        &limits,
        &NeverCancel,
    )?;
    assert!(std::str::from_utf8(&mermaid.bytes)?.contains("Step Measure set,Carried,32"));
    let fixture: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../examples/transformations/expected/measure-json-to-toml.json"
    ))?;
    let metric = json!({"format":"regen.metrics/1","metrics":fixture});
    let single = transformation::from_metrics(
        &serde_json::to_vec(&metric)?,
        Summary,
        &limits,
        &NeverCancel,
    )?;
    assert_eq!(
        single
            .book
            .views
            .first()
            .and_then(|v| v.edges.first())
            .and_then(|e| e.quantity.as_deref()),
        Some("8")
    );
    check_metric_units(&limits)?;
    for invalid in [
        json!({"format":"regen.metrics/1","metrics":[{"id":"coverage.scalars","value":2,"of":1}]}),
        json!({"format":"regen.metrics/1","dispositions":{"carried":u64::MAX,"omitted":1}}),
        json!({"format":"regen.measure-set/1","members":[]}),
    ] {
        assert!(
            transformation::from_metrics(
                &serde_json::to_vec(&invalid)?,
                Summary,
                &limits,
                &NeverCancel
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn missing_cases_keep_their_own_units_and_do_not_shift_measurements()
-> Result<(), Box<dyn std::error::Error>> {
    let set = json!({
        "format":"regen.measure-set/1",
        "members":[{"id":"absent","disposition":"dependency_incomplete"},{"id":"read","disposition":"completed"}],
        "records":[{"id":"read","disposition":"completed","dispositions":{"total":9,"carried":5,"reconstructed":3,"excluded":1}}]
    });
    let book = transformation::from_metrics(
        &serde_json::to_vec(&set)?,
        transformation::TransformationDepth::Full,
        &Limits::bounded(),
        &NeverCancel,
    )?
    .book;
    for (view, sink, count) in [
        ("overview", "missing", "1"),
        ("member-1", "missing", "1"),
        ("member-2", "reconstructed", "3"),
    ] {
        assert_eq!(
            book.views
                .iter()
                .find(|v| v.id == view)
                .and_then(|v| v.edges.iter().find(|e| e.to == sink))
                .and_then(|e| e.quantity.as_deref()),
            Some(count)
        );
    }
    Ok(())
}

#[test]
fn measurement_axes_distinguish_deadlines_from_sample_counts()
-> Result<(), Box<dyn std::error::Error>> {
    use transformation::TransformationDepth::Full;
    let limits = Limits::bounded();
    for (profile, expected, unit, deadline) in [
        ("critx.instrumentation-equivalence/1", 15, "us", true),
        ("critx.target-measurement/1", 2, "samples", false),
    ] {
        let bytes = foundation_record(profile).ok_or("declaration")?;
        let generated = transformation::from_measurement(bytes, Full, &limits, &NeverCancel)?;
        let view = generated.book.views.first().ok_or("timing view")?;
        assert!(
            matches!(&view.layout,diagram::Layout::TimingDiagram{duration,unit:u,markers} if *duration==expected && u==unit
            && markers.first().is_some_and(|m|m.at==expected && m.deadline==deadline))
        );
        for node in &view.nodes {
            let diagram::NodeData::TimingTrack { segments } = &node.data else {
                return Err("timing track".into());
            };
            assert_eq!(segments.last().map(|s| s.until), Some(expected));
        }
        let mut invalid: serde_json::Value = serde_json::from_slice(bytes)?;
        let pointer = if deadline {
            "/timing_budget/deadline_us"
        } else {
            "/channels/0/min_samples"
        };
        *invalid.pointer_mut(pointer).ok_or("timing bound")? = json!(0);
        assert!(
            transformation::from_measurement(
                &serde_json::to_vec(&invalid)?,
                Full,
                &limits,
                &NeverCancel
            )
            .is_err()
        );
        assert!(
            matches!(exchange::write_topology(exchange::Notation::Mermaid,&generated.book,None,&limits,&NeverCancel),
            Err(e) if e.code=="diagram_exchange_unsupported")
        );
    }
    Ok(())
}

#[test]
fn rollout_uses_the_whole_dag_to_distinguish_slack_and_critical_services()
-> Result<(), Box<dyn std::error::Error>> {
    use transformation::TransformationDepth::{Steps, Structure};
    let limits = Limits::bounded();
    let key = |n: u32| json!(["compose", 0, 1, n]);
    let slots: Vec<_> = [0, 1, 1, 2]
        .into_iter()
        .zip(0..)
        .map(|(wave, i)| json!({"key":key(i),"wave":wave}))
        .collect();
    let edges: Vec<_> = [(0, 1), (0, 2), (1, 3)]
        .map(|(a, b)| json!({"provider":key(a),"consumer":key(b),"mode":"order"}))
        .into();
    let record = serde_json::to_vec(
        &json!({"format":"critx.rollout-review/1","slots":slots,"strict_dependencies":edges}),
    )?;
    for depth in [Steps, Structure] {
        let book = transformation::from_rollout(&record, depth, &limits, &NeverCancel)?.book;
        let view = book
            .views
            .iter()
            .find(|v| matches!(v.layout, diagram::Layout::ScheduleNetwork { .. }));
        assert_eq!(view.is_some(), depth == Steps);
        if let Some(view) = view {
            assert!(
                book.views
                    .iter()
                    .flat_map(|v| &v.nodes)
                    .any(|n| n.child.as_ref() == Some(&view.id))
            );
            assert_eq!(
                view.nodes
                    .iter()
                    .filter(|n| n.technical.contains("TF 0"))
                    .count(),
                3
            );
            assert!(
                view.nodes
                    .get(2)
                    .is_some_and(|n| n.technical.contains("TF 1"))
            );
            assert_eq!(view.edges.len(), 3);
            exchange::write_topology(
                exchange::Notation::PlantUml,
                &book,
                Some(&view.id),
                &limits,
                &NeverCancel,
            )?;
        }
    }
    let single_slot = serde_json::to_vec(&json!({
        "format": "critx.rollout-review/1",
        "slots": [{ "key": key(0), "wave": 0 }],
        "strict_dependencies": []
    }))?;
    let single_book = transformation::from_rollout(
        &single_slot,
        transformation::TransformationDepth::Full,
        &limits,
        &NeverCancel,
    )?
    .book;
    let single_schedule = single_book
        .views
        .iter()
        .find(|v| matches!(v.layout, diagram::Layout::ScheduleNetwork { .. }))
        .ok_or("single-service startup-schedule")?;
    assert_eq!(single_schedule.nodes.len(), 2);
    let [edge] = single_schedule.edges.as_slice() else {
        return Err("expected one startup dependency".into());
    };
    assert_eq!(edge.from, "task-1");
    assert_eq!(edge.to, "ready");
    Ok(())
}

fn bubbles(input: &serde_json::Value) -> Result<diagram::Book, Box<dyn std::error::Error>> {
    let output = transformation::repo_graph_to_bubble_book(
        &serde_json::to_vec(input)?,
        transformation::TransformationDepth::Full,
        &Limits::bounded(),
        &NeverCancel,
    )?;
    assert_eq!(output.detected_profile, "critx.repo-graph/1");
    assert!(
        output
            .book
            .views
            .iter()
            .all(|view| view.layout.kind() == "bubble_graph")
    );
    Ok(output.book)
}

#[test]
fn repository_bubbles_follow_directories_and_aggregate_only_at_the_divergence()
-> Result<(), Box<dyn std::error::Error>> {
    let graph = json!({
        "format":"critx.repo-graph/1", "include_roots":["engine"],
        "subsystems":[{"id":"core","members":["engine/crates/core/"]}],
        "nodes":[
            {"id":"main","kind":"module","path":"engine/crates/app/src/main.rs","byte_len":300},
            {"id":"api","kind":"module","path":"engine/crates/core/src/lib.rs","byte_len":100,"symbols":[{"name":"render"}]},
            {"id":"tests","kind":"file","path":"engine/crates/core/src/tests.rs","byte_len":20},
            {"id":"guide","kind":"file","path":"engine/docs/guide.md"}
        ],
        "edges":[
            {"from":"main","to":"api","kind":"imports"},
            {"from":"main","to":"tests","kind":"imports"},
            {"from":"guide","to":"main","kind":"depends_on"},
            {"from":"tests","to":"api","kind":"Imports"}
        ]
    });
    let book = bubbles(&graph)?;
    let root = book.views.first().ok_or("root")?;
    let [crates, docs] = root.nodes.as_slice() else {
        return Err("top-level directories".into());
    };
    assert_eq!(
        (crates.label.as_str(), docs.label.as_str()),
        ("crates", "docs")
    );
    assert_eq!(crates.weight, Some(420.0));
    assert_eq!(docs.weight, Some(1.0));
    assert_eq!(
        docs.metadata.attributes.get("bubble_type"),
        Some(&diagram::palette::Scalar::String("docs".into()))
    );
    assert!(
        matches!(root.edges.as_slice(), [edge] if edge.from == docs.id && edge.to == crates.id)
    );
    let child = book
        .views
        .iter()
        .find(|view| Some(&view.id) == crates.child.as_ref())
        .ok_or("crates")?;
    assert!(matches!(child.edges.as_slice(), [edge] if edge.description == "Imports: 2"));
    let core = child
        .nodes
        .iter()
        .find(|node| node.label == "core/src")
        .ok_or("collapsed path")?;
    let leaves = book
        .views
        .iter()
        .find(|view| Some(&view.id) == core.child.as_ref())
        .ok_or("core")?;
    assert_eq!(leaves.edges.len(), 1);
    assert!(leaves.nodes.iter().any(|node| node.label == "lib.rs"
        && node.child.is_none()
        && node.description.contains("in core")
        && node.technical == "100 B, 1 symbol"));
    Ok(())
}

#[test]
fn umbrella_bubbles_preserve_direction_and_render_the_same_book_in_every_input_order()
-> Result<(), Box<dyn std::error::Error>> {
    use diagram::publication::{self, Format, ImageFormat};
    let mut graph = json!({
        "format":"critx.repo-graph/1", "workspace_name":"Suite", "include_roots":["abc","ab"],
        "nodes":[
            {"id":"a","kind":"package","path":"ab/Cargo.toml","byte_len":1024},
            {"id":"b","kind":"module","path":"ab/src/lib.rs","byte_len":1024},
            {"id":"c","kind":"file","path":"abc/src/other.rs","byte_len":512},
            {"id":"s","kind":"gsn_solution","path":"abc/case.json"},
            {"id":"g","kind":"gsn_goal","path":"ab/case.json"}
        ],
        "edges":[
            {"from":"a","to":"c","kind":"DependsOn"},
            {"from":"b","to":"c","kind":"Imports"},
            {"from":"b","to":"c","kind":"forged_link"},
            {"from":"s","to":"g","kind":"evidences_goal"}
        ]
    });
    let book = bubbles(&graph)?;
    let root = book.views.first().ok_or("root")?;
    let [left, right] = root.nodes.as_slice() else {
        return Err("repositories".into());
    };
    assert_eq!(left.weight, Some(2048.0));
    assert_eq!(right.weight, Some(512.0));
    assert_eq!(left.technical, "2 KiB, 2 files");
    assert_eq!(right.technical, "512 B, 1 file");
    // Equal bytes and file counts give Rust priority over the manifest.
    assert_eq!(
        left.metadata.attributes.get("bubble_type"),
        Some(&diagram::palette::Scalar::String("rust".into()))
    );
    assert!(left.child.is_some() && right.child.is_some());
    assert_eq!(root.edges.len(), 2);
    assert!(root.edges.iter().any(|e| e.from == left.id
        && e.to == right.id
        && e.description == "DeclaredLink: 1, DependsOn: 1, Imports: 1"));
    assert!(
        root.edges
            .iter()
            .any(|e| e.from == right.id && e.to == left.id && e.label == "EvidencesGoal")
    );
    let original = serde_json::to_vec(&book)?;
    for key in ["nodes", "edges", "include_roots"] {
        graph
            .get_mut(key)
            .and_then(serde_json::Value::as_array_mut)
            .ok_or("array")?
            .reverse();
    }
    let reordered = serde_json::to_vec(&bubbles(&graph)?)?;
    assert_eq!(original, reordered);
    let limits = Limits::bounded();
    let html = |data| render_fragment(data, "suite", None, &limits, &NeverCancel);
    let fragment = html(&original)?;
    assert_eq!(fragment, html(&reordered)?);
    let markup = std::str::from_utf8(&fragment)?;
    assert!(markup.contains("data-rgd-child") && markup.contains("rgd-bubble-preview"));
    let config: diagram::Config = serde_json::from_value(json!({
        "format":"regen.diagram-config/1","theme":"critx-ai-2026","view":book.root
    }))?;
    let image =
        |data| publication::render_images(data, &config, ImageFormat::Svg, &limits, &NeverCancel);
    let output = image(&original)?;
    let svg = &output.first().ok_or("missing SVG")?.source;
    assert_eq!(
        svg,
        &image(&reordered)?.first().ok_or("missing SVG")?.source
    );
    let text = std::str::from_utf8(svg)?;
    assert_eq!(text.matches("<circle ").count(), 5);
    assert!(text.contains(" Q") && text.contains("marker-end="));
    for format in [Format::Tikz, Format::Cetz] {
        let figures = publication::render(&original, &config, format, &limits, &NeverCancel)?;
        assert_eq!(figures.len(), 1);
    }
    Ok(())
}

#[test]
fn repository_bubbles_keep_their_type_slots_and_badges_in_either_order()
-> Result<(), Box<dyn std::error::Error>> {
    use diagram::publication::{self, Format};

    // Palette order deliberately differs from repository order and byte weight.
    let cases = [
        ("ReGen", "src/lib.rs", 55_040_u64, "~53.8 MiB", "rust"),
        ("critx-foundation", "guide/a", 3200, "~3.1 MiB", "docs"),
        ("critx-cert", "proofs/case.rs", 2500, "~2.4 MiB", "proof"),
        ("critx-workflow", "fuzz/a.rs", 33_178, "~32.4 MiB", "test"),
        ("critx-guidelines", "goals.json", 1400, "~1.4 MiB", "schema"),
        ("critx-integrations", "ci.sh", 892, "892 KiB", "tooling"),
    ];
    let labels = [
        "Rust source",
        "Documentation & guides",
        "Formal proofs & assurance",
        "Tests & fuzzing",
        "Schemas & policy",
        "Tooling & CI",
    ];
    let graph = json!({
        "format":"critx.repo-graph/1",
        "include_roots": cases.map(|(repo, ..)| repo),
        "nodes": cases.map(|(repo, path, kib, ..)| json!({
            "id":repo, "kind":"file", "path":format!("{repo}/{path}"), "byte_len":kib * 1024
        }))
    });
    let mut book = bubbles(&graph)?;
    let limits = Limits::bounded();
    for _ in 0..2 {
        let compiled = diagram::compile(&book, diagram::default_palette(), &limits, &NeverCancel)?;
        let colors = compiled.views.first().ok_or("overview colors")?;
        let frame = colors.frames.first().ok_or("unselected frame")?;
        let root = book.views.first_mut().ok_or("overview")?;
        assert_eq!(root.nodes.len(), cases.len());
        assert_eq!(
            frame.paints.iter().collect::<BTreeSet<_>>().len(),
            cases.len()
        );
        for (slot, ((repo, _, _, size, kind), label)) in cases.into_iter().zip(labels).enumerate() {
            let (i, node) = root
                .nodes
                .iter()
                .enumerate()
                .find(|(_, n)| n.label == repo)
                .ok_or(repo)?;
            assert_eq!(node.technical, format!("{size}, 1 file"));
            assert_eq!(
                node.metadata.attributes.get("bubble_type"),
                Some(&diagram::palette::Scalar::String(kind.into()))
            );
            assert_eq!(colors.base_slots.get(i), Some(&Some(slot)));
            assert_eq!(frame.reasons.get(i), Some(&format!("{label}, slot {slot}")));
            assert!(frame.explanations.get(i).is_some_and(|s| s.contains(label)));
        }
        root.nodes.reverse();
    }
    let data = serde_json::to_vec(&book)?;
    let config = serde_json::from_value(json!({
        "format":"regen.diagram-config/1","theme":"critx-ai-2026","view":book.root
    }))?;
    for (format, second_line) in [
        (Format::Tikz, "{integrations};"),
        (Format::Cetz, r#""integrations"))"#),
    ] {
        let figures = publication::render(&data, &config, format, &limits, &NeverCancel)?;
        let source = std::str::from_utf8(&figures.first().ok_or("overview")?.source)?;
        assert!(source.contains(second_line), "{format:?}");
    }
    Ok(())
}

#[test]
fn umbrella_root_labels_use_trailing_segments_and_disambiguate_collisions()
-> Result<(), Box<dyn std::error::Error>> {
    let graph = json!({
        "format":"critx.repo-graph/1",
        "workspace_name":"White Rabbit",
        "include_roots":[
            "CritX/CritX-gh/critx-cert",
            "CritX/CritX-gh/critx-workflow",
            "CritX/CritX-gh/ReGen",
            "alpha/shared",
            "beta/shared"
        ],
        "nodes":[
            {"id":"f1","kind":"module","path":"CritX/CritX-gh/critx-cert/src/lib.rs","byte_len":200},
            {"id":"f2","kind":"module","path":"CritX/CritX-gh/critx-workflow/src/lib.rs","byte_len":300},
            {"id":"f3","kind":"module","path":"CritX/CritX-gh/ReGen/src/lib.rs","byte_len":400},
            {"id":"f4","kind":"file","path":"alpha/shared/README.md","byte_len":100},
            {"id":"f5","kind":"file","path":"beta/shared/README.md","byte_len":100},
            {"id":"s1","kind":"gsn_solution","path":"CritX/CritX-gh/critx-cert/case.json"},
            {"id":"g1","kind":"gsn_goal","path":"CritX/CritX-gh/critx-workflow/case.json"}
        ],
        "edges":[
            {"from":"s1","to":"g1","kind":"evidences_goal"},
            {"from":"f2","to":"f3","kind":"depends_on"}
        ]
    });
    let book = bubbles(&graph)?;
    let root = book.views.first().ok_or("root")?;
    let by_desc: std::collections::BTreeMap<&str, _> = root
        .nodes
        .iter()
        .map(|node| (node.description.as_str(), node))
        .collect();
    for (full, expected) in [
        ("CritX/CritX-gh/critx-cert", "critx-cert"),
        ("CritX/CritX-gh/critx-workflow", "critx-workflow"),
        ("CritX/CritX-gh/ReGen", "ReGen"),
        ("alpha/shared", "alpha/shared"),
        ("beta/shared", "beta/shared"),
    ] {
        let node = by_desc.get(full).ok_or(full)?;
        assert_eq!(node.label, expected);
        let child_id = node.child.as_deref().ok_or("child view")?;
        let child_view = book
            .views
            .iter()
            .find(|view| view.id == child_id)
            .ok_or("missing child view")?;
        assert_eq!(child_view.title, full);
    }
    let cert = by_desc
        .get("CritX/CritX-gh/critx-cert")
        .ok_or("missing cert")?;
    let workflow = by_desc
        .get("CritX/CritX-gh/critx-workflow")
        .ok_or("missing workflow")?;
    assert!(root.edges.iter().any(|edge| {
        edge.from == cert.id && edge.to == workflow.id && edge.label == "EvidencesGoal"
    }));
    Ok(())
}

#[test]
fn bubble_projection_refuses_ambiguous_or_malformed_repository_data() {
    let item = json!({"id":"a","kind":"module","path":"a/lib.rs"});
    for graph in [
        json!({"format":"regen.graph/1","nodes":[item]}),
        json!({"format":"critx.repo-graph/1","nodes":[item,item]}),
        json!({"format":"critx.repo-graph/1","include_roots":["ab","abc"],"nodes":[item]}),
        json!({"format":"critx.repo-graph/1","nodes":[{"id":"x","kind":"file","path":"../x"}]}),
        json!({"format":"critx.repo-graph/1","nodes":[{"id":"x","kind":"file","path":"x","byte_len":-1}]}),
        json!({"format":"critx.repo-graph/1","nodes":[item],"edges":[{"from":"a","kind":"Imports"}]}),
    ] {
        assert!(bubbles(&graph).is_err());
    }
}

const OBSERVED: &[u8] = include_bytes!("../../../../regen-formats/tests/fixtures/repo-graph.json");
const OVERLAY: &[u8] =
    include_bytes!("../../../../regen-formats/tests/fixtures/repo-graph-overlay.json");

#[test]
fn bundle_trace_distinguishes_overlay_bindings_and_refuses_mixed_versions()
-> Result<(), Box<dyn std::error::Error>> {
    use transformation::TransformationDepth::Full;
    let limits = Limits::bounded();
    let mut bundle: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../regen-formats/tests/fixtures/add-bundle.json"
    ))?;
    let binding = json!({"key":"overlay.json", "format":"critx.repo-graph-overlay/1", "byte_len":OVERLAY.len(), "sha256":regen_core::sha256(OVERLAY)});
    bundle
        .as_object_mut()
        .ok_or("bundle")?
        .insert("repo_graph_overlay".into(), binding.clone());
    *bundle
        .pointer_mut("/trace_summary/stale_overlay_notes")
        .ok_or("summary")? = json!(2);
    bundle
        .get_mut("gates")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("gates")?
        .truncate(1);
    let generate =
        |bytes: &[u8]| transformation::from_requirements(bytes, Full, &limits, &NeverCancel);
    let diagram = generate(&serde_json::to_vec(&bundle)?)?;
    assert_eq!(diagram.detected_profile, "critx.add-bundle/2");
    let [overview, tree] = diagram.book.views.as_slice() else {
        return Err("expected trace and bindings".into());
    };
    assert!(overview.nodes.iter().any(|n| {
        n.description
            .contains("2 stale architectural overlay notes")
    }));
    assert!(tree.nodes.iter().any(|n| n.label == "Architectural overlay"
        && n.description.contains(&regen_core::sha256(OVERLAY))));
    bundle
        .as_object_mut()
        .ok_or("bundle")?
        .insert("repo_graph_forge".into(), binding);
    assert!(generate(&serde_json::to_vec(&bundle)?).is_err());
    Ok(())
}

fn drill<'a>(book: &'a diagram::Book, view: &diagram::View, id: &str) -> Option<&'a diagram::View> {
    let child = view.nodes.iter().find(|n| n.id == id)?.child.as_ref()?;
    book.views.iter().find(|v| v.id == *child)
}

#[test]
fn semantic_views_join_bindings_and_preserve_distinct_arrows()
-> Result<(), Box<dyn std::error::Error>> {
    use transformation::TransformationDepth::Full;
    let limits = Limits::bounded();
    let mut graph: serde_json::Value = serde_json::from_slice(OBSERVED)?;
    let mut overlay: serde_json::Value = serde_json::from_slice(OVERLAY)?;
    *overlay
        .pointer_mut("/annotations/0/bound_sha256")
        .ok_or("pin")? = json!("0".repeat(64));
    graph
        .as_object_mut()
        .ok_or("graph")?
        .insert("overlay".into(), overlay);
    let bytes = serde_json::to_vec(&graph)?;
    for bubbles in [false, true] {
        let generate = if bubbles {
            transformation::repo_graph_to_bubble_book
        } else {
            transformation::from_repo_graph
        };
        let generated = generate(&bytes, Full, &limits, &NeverCancel)?;
        assert_eq!(generated.detected_profile, "critx.repo-graph/2");
        let book = &generated.book;
        let root = book.views.first().ok_or("root")?;
        assert!(root.edges.iter().any(|edge| edge.label == "DeclaredLink"));
        let group = drill(book, root, "group").ok_or("subsystem")?;
        let pkg = drill(book, group, "pkg").ok_or("package")?;
        let module = pkg
            .nodes
            .iter()
            .find(|n| n.id == "module")
            .ok_or("module")?;
        assert_eq!(module.weight, Some(17.));
        assert!(module.description.contains("src/lib.rs"));
        let detail = drill(book, pkg, "module").ok_or("module detail")?;
        if bubbles {
            assert_eq!(module.technical, "17 B, 1 symbol");
            assert_eq!(
                module.metadata.attributes.get("bubble_type"),
                Some(&diagram::palette::Scalar::String("rust".into()))
            );
            assert!(root.nodes.iter().any(|n| n.technical == "17 B, 1 module"));
            assert!(
                book.views
                    .iter()
                    .flat_map(|v| &v.nodes)
                    .all(|n| !n.technical.contains('·'))
            );
        } else {
            assert!(module.technical.starts_with("17 bytes · 1 symbol"));
            assert!(!module.metadata.attributes.contains_key("bubble_type"));
        }
        assert!(
            detail
                .nodes
                .iter()
                .any(|n| n.label == "read" && n.description.contains("src/lib.rs:1"))
        );
        assert!(
            detail
                .nodes
                .iter()
                .any(|n| n.id == "target" && n.description.contains("x86_64-unknown-linux-gnu"))
        );
        assert!(detail.nodes.iter().any(|n| n.label == "note"
            && n.description.contains("stale")
            && n.description.contains("current 1c182f")));
        for kind in ["ReadsInput", "DeclaredInput"] {
            assert!(
                detail
                    .edges
                    .iter()
                    .any(|e| e.from == "target" && e.to == "module" && e.label == kind)
            );
        }
        assert!(
            detail
                .edges
                .iter()
                .any(|e| e.from == "test" && e.to == "req" && e.label == "Verifies")
        );
        let html = String::from_utf8(render_fragment(
            &serde_json::to_vec(book)?,
            "repo",
            None,
            &limits,
            &NeverCancel,
        )?)?;
        if bubbles {
            for term in [
                "Line styles",
                "Solid arrows show observed",
                "Dashed arrows show declared",
                "Dotted arrows show implementation",
                "Dash-dot arrows show stale",
                r#"stroke-dasharray="8 5""#,
                r#"stroke-dasharray="2 4""#,
                r#"stroke-dasharray="9 3 2 3""#,
            ] {
                assert!(html.contains(term), "{term}");
            }
        }
    }
    Ok(())
}

#[test]
fn joined_repository_checks_workspace_freshness_and_authority()
-> Result<(), Box<dyn std::error::Error>> {
    use transformation::TransformationDepth::Full;
    let limits = Limits::bounded();
    let graph: serde_json::Value = serde_json::from_slice(OBSERVED)?;
    let overlay: serde_json::Value = serde_json::from_slice(OVERLAY)?;
    let mut joined = json!({"graph":graph, "overlay":overlay});
    let generate = |bytes: &[u8]| {
        transformation::repo_graph_to_bubble_book(bytes, Full, &limits, &NeverCancel)
    };
    let output = generate(&serde_json::to_vec(&joined)?)?;
    assert!(
        output
            .book
            .views
            .iter()
            .flat_map(|v| &v.nodes)
            .any(|n| n.description.contains("fresh"))
    );
    let hash = transformation::repository::digest(graph.pointer("/targets/0").ok_or("target")?)?;
    *joined
        .pointer_mut("/overlay/annotations/0/bound_sha256")
        .ok_or("pin")? = json!(hash);
    *joined
        .pointer_mut("/overlay/annotations/0/target_id")
        .ok_or("annotation")? = json!("target");
    let output = generate(&serde_json::to_vec(&joined)?)?;
    assert!(
        output
            .book
            .views
            .iter()
            .flat_map(|v| &v.nodes)
            .any(|n| n.id == "target" && n.description.contains("fresh"))
    );
    *joined
        .pointer_mut("/overlay/annotations/0/target_id")
        .ok_or("annotation")? = json!("gone");
    let output = generate(&serde_json::to_vec(&joined)?)?;
    assert!(
        output
            .book
            .views
            .iter()
            .flat_map(|v| &v.nodes)
            .any(|n| n.description.contains("target_missing"))
    );
    for (field, bad) in [
        ("/graph/authority_boundary/release_authorized", json!(true)),
        ("/overlay/authority_boundary/domain_acceptance", json!(true)),
        ("/overlay/workspace_id", json!("different")),
        ("/overlay/links/0/to", json!("missing")),
        ("/overlay/inputs/0/key", json!("missing")),
        ("/graph/format", json!("critx.repo-graph/1")),
    ] {
        let mut invalid = joined.clone();
        *invalid.pointer_mut(field).ok_or("bad field")? = bad;
        assert!(generate(&serde_json::to_vec(&invalid)?).is_err(), "{field}");
    }
    Ok(())
}

#[test]
fn repository_pages_count_overflow_and_bound_child_views() -> Result<(), Box<dyn std::error::Error>>
{
    use transformation::TransformationDepth::{Full, Summary};
    let mut graph: serde_json::Value = serde_json::from_slice(OBSERVED)?;
    let nodes = graph
        .get_mut("nodes")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("nodes")?;
    for i in 0..180 {
        nodes.push(json!({"id":format!("x{i:03}"),"kind":"package","label":format!("Package {i}"),"source":{"key":format!("x{i}/Cargo.toml"),"byte_len":0,"sha256":regen_core::sha256(b"")},"symbols":[]}));
    }
    let bytes = serde_json::to_vec(&graph)?;
    for depth in [Full, Summary] {
        let output = transformation::repo_graph_to_bubble_book(
            &bytes,
            depth,
            &Limits::bounded(),
            &NeverCancel,
        )?;
        let views = &output.book.views;
        assert!(
            views
                .iter()
                .all(|v| v.nodes.len() <= 32 && v.edges.len() <= 64)
        );
        let root = views.first().ok_or("root")?;
        if depth == Summary {
            assert!(root.description.contains("150 items omitted"));
        } else {
            assert_eq!(views.len(), 160);
            assert!(
                root.nodes
                    .iter()
                    .any(|n| n.label == "151 more items" && n.child.is_some())
            );
            assert!(
                views
                    .iter()
                    .flat_map(|v| &v.nodes)
                    .flat_map(|n| &n.notes)
                    .any(|s| s.contains("folded"))
            );
        }
    }
    Ok(())
}
