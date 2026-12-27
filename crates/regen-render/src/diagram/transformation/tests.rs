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
