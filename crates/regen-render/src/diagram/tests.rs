// SPDX-License-Identifier: Apache-2.0
//! Public consumer regressions: admission, closure, inert presentation and exact captures.
use super::*;
use crate::html::{DomNode, NodeValue, ParsePolicy};
use regen_core::{NeverCancel, contracts::Disposition};
use serde_json::{Value, json};
use std::cell::Cell;

fn view(id: &str, children: &[(&str, Option<&str>)]) -> Value {
    json!({
        "id": id, "title": id, "description": format!("Authored {id} snapshot."),
        "size": "fit", "layout": {"kind": "architecture"},
        "nodes": children.iter().map(|(id, child)| {
            let mut node = json!({"id": id, "label": id, "data": {"kind": "component", "role": "backend"}});
            if let Some(child) = child { node["child"] = json!(child); }
            node
        }).collect::<Vec<_>>()
    })
}

fn book(views: Vec<Value>) -> Value {
    json!({
        "format": "regen.diagram/1", "id": "consumer-fixture", "title": "Authored diagram",
        "description": "Supplied presentation data, not observed execution.",
        "root": views[0]["id"], "views": views
    })
}

fn source() -> Vec<u8> {
    serde_json::to_vec(&book(vec![view("root", &[("component", None)])])).unwrap()
}

fn config() -> Vec<u8> {
    serde_json::to_vec(&json!({"format": "regen.diagram-config/1", "theme": "critx-ai-2026"}))
        .unwrap()
}

fn captures(source: &[u8], config: &[u8]) -> (ArtifactStorage, ArtifactStorage) {
    let configuration = ArtifactStorage::capture(
        "consumer-config",
        "configuration",
        "application/json",
        BindingStorage::new(CONFIG_ID, "1.0.0", regen_core::sha256(CONFIG_SCHEMA)).unwrap(),
        config,
    )
    .unwrap();
    let source = ArtifactStorage::capture(
        "consumer-source",
        "source",
        "application/json",
        data_profile().unwrap(),
        source,
    )
    .unwrap();
    (configuration, source)
}

fn attribute<'a>(node: &'a DomNode, name: &str) -> Option<&'a str> {
    let NodeValue::Element { attributes, .. } = &node.value else {
        return None;
    };
    attributes
        .iter()
        .find(|(_, candidate, _)| candidate == name)
        .map(|(_, _, value)| value.as_str())
}

fn visit(node: &DomNode, action: &mut impl FnMut(&DomNode)) {
    action(node);
    for child in &node.children {
        visit(child, action);
    }
    if let Some(template) = &node.template {
        visit(template, action);
    }
}

fn all_text(node: &DomNode) -> String {
    let mut result = String::new();
    visit(node, &mut |node| {
        if let NodeValue::Text { text } = &node.value {
            result.push_str(text);
        }
    });
    result
}

#[test]
fn public_admission_refuses_duplicate_keys_and_unknown_fields_at_each_boundary() {
    let limits = Limits::bounded();
    let valid = String::from_utf8(source()).unwrap();
    let duplicate = format!("{{\"\\u0066ormat\":\"regen.diagram/1\",{}", &valid[1..]);
    assert!(decode(duplicate.as_bytes(), &limits, &NeverCancel).is_err());
    for location in ["book", "view", "node", "typed-data", "layout"] {
        let mut value: Value = serde_json::from_str(&valid).unwrap();
        let target = match location {
            "book" => &mut value,
            "view" => &mut value["views"][0],
            "node" => &mut value["views"][0]["nodes"][0],
            "typed-data" => &mut value["views"][0]["nodes"][0]["data"],
            "layout" => &mut value["views"][0]["layout"],
            _ => unreachable!(),
        };
        target["unrepresented"] = json!(true);
        assert!(
            decode(&serde_json::to_vec(&value).unwrap(), &limits, &NeverCancel).is_err(),
            "{location}"
        );
    }
    let data = source();
    let mut selected = limits;
    selected.control_bytes = data.len() as u64 - 1;
    assert!(decode(&data, &selected, &NeverCancel).is_err());
}

#[test]
fn child_closure_refuses_missing_cycles_and_seventh_level_but_accepts_six() {
    let limits = Limits::bounded();
    let missing = book(vec![view("root", &[("node", Some("absent"))])]);
    assert!(
        decode(
            &serde_json::to_vec(&missing).unwrap(),
            &limits,
            &NeverCancel
        )
        .is_err()
    );
    // Even a disconnected authored view must not hide a child cycle.
    let cycle = book(vec![
        view("root", &[("node", None)]),
        view("cycle-a", &[("node", Some("cycle-b"))]),
        view("cycle-b", &[("node", Some("cycle-a"))]),
    ]);
    assert!(decode(&serde_json::to_vec(&cycle).unwrap(), &limits, &NeverCancel).is_err());
    for length in [6, 7] {
        let ids: Vec<_> = (0..length).map(|index| format!("level-{index}")).collect();
        let views = (0..length)
            .map(|index| {
                view(
                    &ids[index],
                    &[("node", ids.get(index + 1).map(String::as_str))],
                )
            })
            .collect();
        let result = decode(
            &serde_json::to_vec(&book(views)).unwrap(),
            &limits,
            &NeverCancel,
        );
        assert_eq!(result.is_ok(), length == 6);
    }
}

fn shared_record_book() -> Value {
    let mut root = view(
        "root",
        &[("left-link", Some("left")), ("right-link", Some("right"))],
    );
    root["edges"] = json!([{
        "id": "relationship", "from": "left-link", "to": "right-link", "relation": "reference",
        "label": "RELATED", "description": "Exact relationship record sentinel."
    }]);
    let mut class_view = view("shared", &[("class", Some("records"))]);
    class_view["layout"] = json!({"kind": "uml_class"});
    class_view["nodes"][0]["data"] = json!({
        "kind": "class",
        "attributes": (0..6).map(|index| format!("+ field_{index}: String")).collect::<Vec<_>>(),
        "operations": (0..6).map(|index| format!("+ operation_{index}(): Result")).collect::<Vec<_>>()
    });
    class_view["notes"] = json!(["Authored note sentinel: retain this outside SVG."]);
    let mut records = view("records", &[("table", None)]);
    records["layout"] = json!({"kind": "database_schema"});
    records["nodes"][0]["data"] = json!({
        "kind": "table", "schema": "public",
        "columns": (0..9).map(|index| json!({"name": format!("column_{index}"), "sql_type": "text"})).collect::<Vec<_>>(),
        "visible": ["column_0", "column_1"], "indexes": ["retained_index_sentinel"]
    });
    book(vec![
        root,
        view("left", &[("shared-link", Some("shared"))]),
        view("right", &[("shared-link", Some("shared"))]),
        class_view,
        records,
    ])
}

#[test]
fn shared_child_fragment_keeps_all_static_views_parent_links_and_complete_records() {
    let limits = Limits::bounded();
    let data = serde_json::to_vec(&shared_record_book()).unwrap();
    let admitted = decode(&data, &limits, &NeverCancel).unwrap();
    let fragment = render_fragment(
        &data,
        "consumer-scope",
        Some("shared"),
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let parsed = crate::html::parse(
        &fragment,
        "consumer-fragment",
        &ParsePolicy::document_recovery(),
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let mut rendered_views = BTreeSet::new();
    let mut shared_parents = BTreeSet::new();
    let mut full_records = Vec::new();
    visit(parsed.tree(), &mut |node| {
        if let Some(id) = attribute(node, "data-rgd-view") {
            assert!(
                attribute(node, "hidden").is_none(),
                "static views must remain reachable without script"
            );
            rendered_views.insert(id.to_owned());
            if id == "shared" {
                visit(node, &mut |descendant| {
                    if attribute(descendant, "class").is_some_and(|class| {
                        class.split_whitespace().any(|class| class == "rgd-parents")
                    }) {
                        visit(descendant, &mut |link| {
                            if let Some(target) = attribute(link, "href") {
                                shared_parents.insert(target.to_owned());
                            }
                        });
                    }
                });
            }
        }
        if matches!(&node.value, NodeValue::Element { local, .. } if local == "pre")
            && let Ok(record) = serde_json::from_str::<Value>(&all_text(node))
        {
            full_records.push(record);
        }
    });
    assert_eq!(
        rendered_views,
        admitted.views.iter().map(|view| view.id.clone()).collect()
    );
    assert_eq!(
        shared_parents,
        BTreeSet::from([
            "#consumer-scope-view-left".into(),
            "#consumer-scope-view-right".into()
        ])
    );
    for view in &admitted.views {
        for node in &view.nodes {
            assert!(full_records.contains(&serde_json::to_value(node).unwrap()));
        }
        for edge in &view.edges {
            assert!(full_records.contains(&serde_json::to_value(edge).unwrap()));
        }
        for note in &view.notes {
            assert!(all_text(parsed.tree()).contains(note));
        }
    }
    assert!(
        !fragment
            .windows(b"data:font".len())
            .any(|window| window == b"data:font")
    );
    assert!(
        render_fragment(
            &data,
            "another-scope",
            Some("absent"),
            &limits,
            &NeverCancel
        )
        .is_err()
    );
    assert!(render_fragment(&data, "\" onload=\"x", None, &limits, &NeverCancel).is_err());
}

#[test]
fn supplied_text_survives_as_text_not_executable_html_or_svg() {
    let limits = Limits::bounded();
    let payload = "</script><img src=x onerror=alert(1)> & \" '";
    let mut data = book(vec![view("root", &[("node", None)])]);
    data["title"] = json!(payload);
    data["description"] = json!(payload);
    data["views"][0]["nodes"][0]["label"] = json!(payload);
    data["views"][0]["nodes"][0]["description"] = json!(payload);
    data["views"][0]["nodes"][0]["technical"] = json!("javascript:alert(1)");
    let data = serde_json::to_vec(&data).unwrap();
    let configuration = config();
    let (config_capture, source_capture) = captures(&data, &configuration);
    let fragment = render_fragment(&data, "inert-scope", None, &limits, &NeverCancel).unwrap();
    let standalone = render(
        &config_capture,
        &configuration,
        &source_capture,
        &data,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let document = &standalone
        .products
        .iter()
        .find(|product| product.destination == "index.html")
        .unwrap()
        .bytes;
    for (bytes, expected_scripts) in [(&fragment, 0), (document, 1)] {
        let parsed = crate::html::parse(
            bytes,
            "inert-output",
            &ParsePolicy::document_recovery(),
            &limits,
            &NeverCancel,
        )
        .unwrap();
        let mut scripts = 0;
        visit(parsed.tree(), &mut |node| {
            if let NodeValue::Element {
                local, attributes, ..
            } = &node.value
            {
                assert!(!matches!(
                    local.as_str(),
                    "img" | "image" | "iframe" | "object" | "embed" | "foreignObject"
                ));
                if local == "script" {
                    scripts += 1;
                    assert_eq!(
                        all_text(node),
                        format!("{}{}", crate::viewport::COMPONENT_JS, COMPONENT_JS)
                    );
                }
                for (_, name, value) in attributes {
                    assert!(!name.to_ascii_lowercase().starts_with("on"));
                    if matches!(name.as_str(), "href" | "src" | "xlink:href") {
                        assert!(
                            !value
                                .trim_start()
                                .to_ascii_lowercase()
                                .starts_with("javascript:")
                        );
                    }
                }
            }
        });
        assert_eq!(scripts, expected_scripts);
        assert!(all_text(parsed.tree()).contains(payload));
        assert!(all_text(parsed.tree()).contains("javascript:alert(1)"));
    }
}

#[test]
fn rendering_binds_exact_captures_preserves_source_bytes_and_refuses_wrong_profiles() {
    let limits = Limits::bounded();
    let mut data = serde_json::to_vec_pretty(&book(vec![view("root", &[("node", None)])])).unwrap();
    data.extend_from_slice(b"\n \n");
    let configuration = config();
    let (config_capture, source_capture) = captures(&data, &configuration);
    let rendered = render(
        &config_capture,
        &configuration,
        &source_capture,
        &data,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(rendered.products.len(), 3);
    for product in &rendered.products {
        product.artifact.verify(&product.bytes).unwrap();
    }
    let exact = rendered
        .products
        .iter()
        .find(|product| product.destination == "diagram-data.json")
        .unwrap();
    assert_eq!(exact.bytes, data);
    assert_eq!(exact.artifact.profile(), &data_profile().unwrap());
    let report = rendered
        .products
        .iter()
        .find(|product| product.report)
        .unwrap();
    let report_value: Value = serde_json::from_slice(&report.bytes).unwrap();
    assert_eq!(
        report_value["configuration"],
        serde_json::to_value(&config_capture).unwrap()
    );
    assert_eq!(
        report_value["source"],
        serde_json::to_value(&source_capture).unwrap()
    );
    for payload in report_value["payloads"].as_array().unwrap() {
        let product = rendered
            .products
            .iter()
            .find(|product| product.destination == payload["destination"].as_str().unwrap())
            .unwrap();
        assert_eq!(
            payload["artifact"],
            serde_json::to_value(&product.artifact).unwrap()
        );
    }
    let wrong_config = ArtifactStorage::capture(
        "wrong-config",
        "configuration",
        "application/json",
        profile().unwrap(),
        &configuration,
    )
    .unwrap();
    assert!(
        render(
            &wrong_config,
            &configuration,
            &source_capture,
            &data,
            &limits,
            &NeverCancel
        )
        .is_err()
    );
    let wrong_source = ArtifactStorage::capture(
        "wrong-source",
        "source",
        "application/json",
        html_profile().unwrap(),
        &data,
    )
    .unwrap();
    assert!(
        render(
            &config_capture,
            &configuration,
            &wrong_source,
            &data,
            &limits,
            &NeverCancel
        )
        .is_err()
    );
    let mut modified = data.clone();
    modified.push(b' ');
    assert!(
        render(
            &config_capture,
            &configuration,
            &source_capture,
            &modified,
            &limits,
            &NeverCancel
        )
        .is_err()
    );
    let configuration_text = std::str::from_utf8(&configuration).unwrap();
    let duplicate_config = format!(
        "{{\"format\":\"regen.diagram-config/1\",{}",
        &configuration_text[1..]
    )
    .into_bytes();
    let (duplicate_capture, _) = captures(&data, &duplicate_config);
    assert!(
        render(
            &duplicate_capture,
            &duplicate_config,
            &source_capture,
            &data,
            &limits,
            &NeverCancel
        )
        .is_err()
    );
    let mut bad_config: Value = serde_json::from_slice(&configuration).unwrap();
    bad_config["unrepresented"] = json!(true);
    let bad_config = serde_json::to_vec(&bad_config).unwrap();
    let (bad_capture, _) = captures(&data, &bad_config);
    assert!(
        render(
            &bad_capture,
            &bad_config,
            &source_capture,
            &data,
            &limits,
            &NeverCancel
        )
        .is_err()
    );
}

#[test]
fn output_limits_refuse_partial_fragment_or_incomplete_product_inventory() {
    let data = source();
    let configuration = config();
    let (config_capture, source_capture) = captures(&data, &configuration);
    let mut limits = Limits::bounded();
    let fragment = render_fragment(&data, "bounded-scope", None, &limits, &NeverCancel).unwrap();
    limits.output_bytes = fragment.len() as u64;
    assert_eq!(
        render_fragment(&data, "bounded-scope", None, &limits, &NeverCancel).unwrap(),
        fragment
    );
    limits.output_bytes -= 1;
    assert!(render_fragment(&data, "bounded-scope", None, &limits, &NeverCancel).is_err());
    let mut limits = Limits::bounded();
    limits.outputs = 2;
    assert!(
        render(
            &config_capture,
            &configuration,
            &source_capture,
            &data,
            &limits,
            &NeverCancel
        )
        .is_err()
    );
    let mut limits = Limits::bounded();
    limits.report_bytes = 128;
    assert!(
        render(
            &config_capture,
            &configuration,
            &source_capture,
            &data,
            &limits,
            &NeverCancel
        )
        .is_err()
    );
}

struct CancelAfter {
    polls: Cell<usize>,
    allowed: usize,
}
impl Cancellation for CancelAfter {
    fn is_cancelled(&self) -> bool {
        let polls = self.polls.get();
        self.polls.set(polls + 1);
        polls >= self.allowed
    }
}
fn assert_cancelled<T>(result: Result<T>) {
    let error = result
        .err()
        .expect("cancelled consumer must not return a partial success");
    assert_eq!(error.disposition, Disposition::Cancelled);
}

#[test]
fn cancellation_propagates_through_each_public_consumer_and_after_admission() {
    let limits = Limits::bounded();
    let data = source();
    let configuration = config();
    let (config_capture, source_capture) = captures(&data, &configuration);
    let cancelled = CancelAfter {
        polls: Cell::new(0),
        allowed: 0,
    };
    assert_cancelled(decode(&data, &limits, &cancelled));
    assert_cancelled(render_fragment(
        &data,
        "cancelled-scope",
        None,
        &limits,
        &cancelled,
    ));
    assert_cancelled(render(
        &config_capture,
        &configuration,
        &source_capture,
        &data,
        &limits,
        &cancelled,
    ));
    let later = CancelAfter {
        polls: Cell::new(0),
        allowed: 2,
    };
    assert_cancelled(render(
        &config_capture,
        &configuration,
        &source_capture,
        &data,
        &limits,
        &later,
    ));
    assert!(later.polls.get() > later.allowed);
    // Measure the actual public fragment's checkpoints, then cancel at its final
    // checkpoint: cancellation cannot be handled only by the admission guard.
    let counter = CancelAfter {
        polls: Cell::new(0),
        allowed: usize::MAX,
    };
    render_fragment(&data, "late-cancel-scope", None, &limits, &counter).unwrap();
    assert!(counter.polls.get() > 2);
    let late_fragment = CancelAfter {
        polls: Cell::new(0),
        allowed: counter.polls.get() - 1,
    };
    assert_cancelled(render_fragment(
        &data,
        "late-cancel-scope",
        None,
        &limits,
        &late_fragment,
    ));
}

#[test]
fn large_books_refuse_before_product_delivery_when_complete_html_exceeds_its_admission() {
    let limits = Limits::bounded();
    let views = (0..32)
        .map(|index| {
            let mut value = view(&format!("view-{index}"), &[("component", None)]);
            value["nodes"][0]["description"] = json!("Detail retained for readers. ".repeat(140));
            value
        })
        .collect();
    let data = serde_json::to_vec(&book(views)).unwrap();
    let admitted = decode(&data, &limits, &NeverCancel).unwrap();
    assert_eq!(admitted.views.len(), 32);
    let configuration = config();
    let (config_capture, source_capture) = captures(&data, &configuration);
    let draw = |limits: &Limits| {
        render(
            &config_capture,
            &configuration,
            &source_capture,
            &data,
            limits,
            &NeverCancel,
        )
    };
    // The single factor of 512 bytes a page byte refused this page under the
    // bounded capacity; the validator's derived admission holds it.
    let rendered = draw(&limits).unwrap();
    let page = rendered
        .products
        .iter()
        .find(|product| product.destination == "index.html")
        .unwrap()
        .bytes
        .len() as u64;
    assert!(512 * page + 4096 > limits.memory_bytes, "{page}");
    // Limits that cannot hold the complete page refuse it before any product.
    let mut narrow = limits;
    narrow.memory_bytes = 16 * page;
    let error = draw(&narrow).err().unwrap();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
}

#[test]
fn palette_override_preserves_exact_source_and_static_preview_has_no_active_content()
-> Result<(), Box<dyn std::error::Error>> {
    let limits = Limits::bounded();
    let data = include_bytes!("../../../../examples/diagrams/palette-mappings.json");
    let mut configuration: Config = serde_json::from_slice(&config()).unwrap();
    let mut selected = default_palette().clone();
    selected.id = "explicit-configuration".into();
    selected.design = palette::Design::Literal {
        colors: vec!["#385f86".into()],
    };
    let book = decode(data, &limits, &NeverCancel)?;
    let inline = render_inline_preview(&book, &selected, &limits, &NeverCancel)?;
    let inline = std::str::from_utf8(&inline)?;
    assert!(inline.contains(r#"<g class="rgd-node"#));
    assert!(inline.contains(r#":root[data-theme="dark"]"#));
    assert!(inline.contains("#385F86"));
    for standalone in ["<a ", "data:font/", " data-rgd-appearance="] {
        assert!(!inline.contains(standalone), "{standalone}");
    }
    configuration.palette = Some(selected);
    let bytes = serde_json::to_vec(&configuration).unwrap();
    let (captured_config, captured_source) = captures(data, &bytes);
    let rendered = render(
        &captured_config,
        &bytes,
        &captured_source,
        data,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        rendered
            .products
            .iter()
            .find(|p| p.destination == "diagram-data.json")
            .unwrap()
            .bytes,
        data
    );
    let receipt: Value =
        serde_json::from_slice(&rendered.products.iter().find(|p| p.report).unwrap().bytes)
            .unwrap();
    assert_eq!(receipt["palette"]["source"], "configuration");
    assert_eq!(
        receipt["palette"]["compiler"]["palette_id"],
        "explicit-configuration"
    );
    for appearance in [Appearance::Light, Appearance::Dark] {
        let context = PreviewContext {
            format: "regen.diagram-view/1".into(),
            view: "overview".into(),
            selection: Some(palette::Selection::Edge {
                id: "state-owner".into(),
            }),
            appearance,
            presentation: None,
        };
        let preview =
            render_view_preview(data, &configuration, &context, &limits, &NeverCancel).unwrap();
        assert_eq!(preview.mapping["selection"]["id"], "state-owner");
        assert_eq!(preview.mapping["swatches"][0]["color"], "#385F86");
        // A static preview stands alone: it keeps its caption, with the boundary of what it states.
        assert!(std::str::from_utf8(&preview.html).unwrap().contains("<figcaption>Static view with explicit reader selection. Complete authored component and relationship records are below. Supplied source is not execution evidence or permission.</figcaption>"));
        let parsed = crate::html::parse(
            &preview.html,
            "static-preview",
            &ParsePolicy::document_recovery(),
            &limits,
            &NeverCancel,
        )
        .unwrap();
        let mut nodes = 0;
        let mut edges = 0;
        let mut labels = 0;
        visit(parsed.tree(), &mut |node| {
            if let NodeValue::Element {
                local, attributes, ..
            } = &node.value
            {
                assert!(!matches!(
                    local.as_str(),
                    "script" | "a" | "form" | "iframe" | "object" | "embed"
                ));
                assert!(attributes.iter().all(|(_, name, _)| !name.starts_with("on")
                    && !matches!(name.as_str(), "href" | "src" | "action")));
                if attribute(node, "data-node").is_some() {
                    nodes += 1;
                    assert!(attribute(node, "data-rgd-paint").is_some());
                }
                if attribute(node, "data-edge").is_some() {
                    edges += 1;
                    assert!(attribute(node, "data-rgd-paint").is_some());
                }
                if attribute(node, "data-edge-label").is_some() {
                    labels += 1;
                    assert!(attribute(node, "data-rgd-paint").is_some());
                }
            }
        });
        assert_eq!(nodes, 6);
        assert_eq!(edges, 5);
        assert_eq!(labels, 5);
    }
    let mut invalid = PreviewContext {
        format: "regen.diagram-view/1".into(),
        view: "overview".into(),
        selection: None,
        appearance: Appearance::System,
        presentation: None,
    };
    assert!(render_view_preview(data, &configuration, &invalid, &limits, &NeverCancel).is_err());
    invalid.appearance = Appearance::Light;
    invalid.selection = Some(palette::Selection::Node {
        id: "missing".into(),
    });
    assert!(render_view_preview(data, &configuration, &invalid, &limits, &NeverCancel).is_err());
    Ok(())
}

#[test]
fn tagged_empty_variants_refuse_unrepresented_fields() {
    for kind in ["start", "end", "step", "decision", "merge"] {
        assert!(serde_json::from_value::<NodeData>(json!({"kind":kind,"ignored":true})).is_err());
    }
    for kind in ["dependency_graph", "uml_class", "database_schema"] {
        assert!(serde_json::from_value::<Layout>(json!({"kind":kind,"ignored":true})).is_err());
    }
    assert!(
        serde_json::from_value::<palette::Design>(json!({"kind":"brand","ignored":true})).is_err()
    );
}

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn fixture_object<'a>(
    data: &'a mut Value,
    path: &str,
) -> TestResult<&'a mut serde_json::Map<String, Value>> {
    data.pointer_mut(path)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| format!("missing fixture object at {path}").into())
}

#[test]
fn shallow_embeds_keep_bookmarks_and_only_mount_on_request_or_detail() -> TestResult {
    let limits = Limits::bounded();
    let mut data = book(vec![view("root", &[("src", None), ("dest", None)])]);
    fixture_object(&mut data, "/views/0/nodes/0")?
        .insert("technical".into(), json!("critx.inventory/1"));
    fixture_object(&mut data, "/views/0")?.insert(
        "edges".into(),
        json!([{"id":"send","from":"src","to":"dest"}]),
    );
    let render = |data: &Value| -> TestResult<String> {
        let bytes = serde_json::to_vec(data)?;
        Ok(String::from_utf8(render_fragment(
            &bytes,
            "doc-diagram-1",
            None,
            &limits,
            &NeverCancel,
        )?)?)
    };
    let html = render(&data)?;
    for marker in [
        r#"<figure class="rgd-static" id="doc-diagram-1">"#,
        r#"id="doc-diagram-1-view-root""#,
        r#"id="doc-diagram-1-view-root-node-src""#,
        r#"id="doc-diagram-1-view-root-edge-send""#,
        "critx.inventory/1",
        "<figcaption>",
        "<svg ",
    ] {
        assert!(html.contains(marker), "missing {marker}");
    }
    for control in ["rgd-book", "data-rgv-context", "<a ", "<button", "<details"] {
        assert!(!html.contains(control), "unexpected {control}");
    }
    for elements in ["nodes", "edges"] {
        let mut annotated = data.clone();
        fixture_object(&mut annotated, &format!("/views/0/{elements}/0"))?
            .insert("notes".into(), json!(["Check `--from` before importing."]));
        let html = render(&annotated)?;
        assert!(html.contains(r#"class="rgd-book""#));
        assert!(html.contains("Check <code>--from</code> before importing."));
    }
    fixture_object(&mut data, "")?.insert("interactive".into(), json!(true));
    assert!(render(&data)?.contains(r#"class="rgd-book""#));
    fixture_object(&mut data, "")?.remove("interactive");
    fixture_object(&mut data, "/views/0/nodes/0")?
        .insert("description".into(), json!("The original source."));
    fixture_object(&mut data, "/views/0/edges/0")?
        .insert("description".into(), json!("A verified handoff."));
    let html = render(&data)?;
    assert!(html.contains(r#"class="rgd-static""#));
    assert!(html.contains("The original source.") && html.contains("A verified handoff."));
    fixture_object(&mut data, "/views/0/edges/0")?
        .insert("notes".into(), json!(["Check the handoff."]));
    assert!(render(&data)?.contains(r#"class="rgd-book""#));
    fixture_object(&mut data, "")?.insert("interactive".into(), json!(false));
    assert!(render(&data)?.contains(r#"class="rgd-static""#));
    fixture_object(&mut data, "")?.insert("interactive".into(), Value::Null);
    assert!(decode(&serde_json::to_vec(&data)?, &limits, &NeverCancel).is_err());
    Ok(())
}

#[test]
fn bubble_fields_round_trip_and_refuse_invalid_weights() -> Result<(), Box<dyn std::error::Error>> {
    let schema: Value = serde_json::from_slice(DATA_SCHEMA)?;
    for weight in [
        json!(null),
        json!(0.5),
        json!(200),
        json!(-1),
        json!(0),
        json!("NaN"),
    ] {
        let data = book(vec![json!({
            "id":"root", "title":"Files", "description":"Files by size.",
            "layout":{"kind":"bubble_graph","metric":"bytes"},
            "nodes":[{"id":"a","label":"A","weight":weight},{"id":"b","label":"B"}]
        })]);
        let valid = weight.is_null() || weight.as_f64().is_some_and(|n| n > 0.0);
        assert_eq!(conforms(&schema, &schema, &data, "bubble").is_ok(), valid);
        let decoded = decode(
            &serde_json::to_vec(&data)?,
            &Limits::bounded(),
            &NeverCancel,
        );
        assert_eq!(decoded.is_ok(), valid);
        if valid {
            let book = decoded?;
            assert!(book.is_interactive());
            let round_trip = serde_json::to_value(&book)?;
            assert_eq!(
                round_trip
                    .pointer("/views/0/layout/metric")
                    .and_then(Value::as_str),
                Some("bytes")
            );
            assert!(round_trip.pointer("/views/0/nodes/1/weight").is_none());
        }
    }
    Ok(())
}

#[test]
fn a_page_figure_repeats_nothing_and_explains_line_styles_once_in_words() -> TestResult {
    let limits = Limits::bounded();
    let render = |book: &Value| {
        String::from_utf8(
            render_fragment(
                &serde_json::to_vec(book).unwrap(),
                "said",
                None,
                &limits,
                &NeverCancel,
            )
            .unwrap(),
        )
        .unwrap()
    };
    let mut plain = book(vec![view("root", &[("first", None), ("second", None)])]);
    fixture_object(&mut plain, "")?.insert("interactive".into(), json!(true));
    plain["views"][0]["edges"] =
        json!([{"id":"hand","from":"first","to":"second","label":"HANDS OVER"}]);
    for (parent, title, details) in [(1, "h2", "h3"), (3, "h4", "h5"), (6, "h6", "h6")] {
        let bytes = serde_json::to_vec(&plain).unwrap();
        let embedded = render_fragment_at(
            &bytes,
            "placed",
            None,
            &Default::default(),
            parent,
            &limits,
            &NeverCancel,
        )
        .unwrap();
        let html = std::str::from_utf8(&embedded).unwrap();
        assert!(
            html.contains(&format!("root</{title}>"))
                && html.contains(&format!("<{details}>Components and details</{details}>"))
        );
    }
    let html = render(&plain);
    assert!(html.contains("aria-describedby=\"said-description\""));
    assert!(html.contains(
        "<p class=\"rgd-description\" id=\"said-description\">Supplied presentation data, not observed execution.</p>"
    ));
    assert!(html.contains("</h3><p>Authored root snapshot.</p>"));
    assert!(
        !html.contains("<figcaption>")
            && !html.contains("Select a component")
            && html.matches("rgd-boundary-note").count() == 1
    );
    // A drawing whose relations are all plain arrows carries no key, on the canvas or beside it.
    assert!(
        !html.contains("rgd-line-key")
            && !html.contains("Declared relationship")
            && !html.contains("class=\"rgd-rule\"")
    );
    // The book keeps its accessible description even when it repeats a title.
    let mut echo = plain.clone();
    echo["description"] = json!("Authored  diagram.");
    echo["views"][0]["title"] = json!("Root view");
    echo["views"][0]["description"] = json!("root view");
    let html = render(&echo);
    assert!(
        html.contains("id=\"said-description\">Authored  diagram.</p>")
            && html.contains(">Root view</h3><figure>")
            && html.contains(" aria-label=\"Authored diagram\"")
    );
    echo["description"] = json!("One job, start to finish.");
    echo["views"][0]["description"] = json!("One job, start to finish");
    let html = render(&echo);
    assert!(
        html.contains("id=\"said-description\">One job, start to finish.</p>")
            && html.contains(">Root view</h3><figure>")
    );
    // A line style other than the plain arrow is explained once, in words, after the figure.
    let mut styled = plain.clone();
    styled["views"][0]["edges"] = json!([{"id":"hand","from":"first","to":"second","label":"HANDS OVER"},{"id":"look","from":"second","to":"first","label":"READS","relation":"read"}]);
    let html = render(&styled);
    assert_eq!(html.matches("<ul class=\"rgd-line-key\" aria-label=\"Line styles\"><li>A lighter dashed line reads or refers to its target; nothing is handed over.</li></ul>").count(), 1);
    assert!(
        html.contains("</figure><ul class=\"rgd-line-key\"")
            && html.contains("stroke-dasharray=\"5 4\"")
            && !html.contains("Read / reference")
    );
    styled["views"][0]["edges"][1]["relation"] = json!("trigger");
    assert!(render(&styled).contains("<li>A dashed line triggers its target.</li></ul>"));
    Ok(())
}

#[test]
fn physical_embedding_preserves_native_geometry_and_explicit_context() -> TestResult {
    let mut data: Value = serde_json::from_slice(&source())?;
    fixture_object(&mut data, "")?.insert("interactive".into(), json!(true));
    let bytes = serde_json::to_vec(&data)?;
    let original = bytes.clone();
    let context: crate::viewport::Context = serde_json::from_str(r#"{"defaults":{"labels":"compact","minimap":false},"views":{"root":{"minimap":true,"expanded":true}}}"#).unwrap();
    let fragment = render_fragment_with_context(
        &bytes,
        "embedding",
        None,
        &context,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(bytes, original);
    let parsed = crate::html::parse(
        &fragment,
        "context",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let mut saw_svg = false;
    let mut saw_options = false;
    visit(parsed.tree(), &mut |node| {
        if attribute(node, "class") == Some("rgd-svg") {
            saw_svg = true;
            assert!(attribute(node, "style").is_none());
            let width = attribute(node, "width").unwrap();
            let height = attribute(node, "height").unwrap();
            assert_eq!(
                attribute(node, "viewBox")
                    .or_else(|| attribute(node, "viewbox"))
                    .unwrap(),
                format!("0 0 {width} {height}")
            );
        }
        if let Some(value) = attribute(node, "data-rgv-options") {
            let options: Value = serde_json::from_str(value).unwrap();
            assert_eq!(options["labels"], "compact");
            assert_eq!(options["minimap"], true);
            assert_eq!(options["expanded"], true);
            saw_options = true;
        }
    });
    assert!(saw_svg && saw_options);
    Ok(())
}

#[test]
fn every_family_keeps_full_world_geometry_in_a_responsive_embedding() -> TestResult {
    let sources: [&[u8]; 15] = [
        include_bytes!("../../../../examples/diagrams/graph/architecture.json"),
        include_bytes!("../../../../examples/diagrams/graph/flowchart.json"),
        include_bytes!("../../../../examples/diagrams/graph/state-machine.json"),
        include_bytes!("../../../../examples/diagrams/graph/tree.json"),
        include_bytes!("../../../../examples/diagrams/graph/high-level.json"),
        include_bytes!("../../../../examples/diagrams/graph/data-flow.json"),
        include_bytes!("../../../../examples/diagrams/graph/dependency-graph.json"),
        include_bytes!("../../../../examples/diagrams/graph/assurance-case.json"),
        include_bytes!("../../../../examples/diagrams/structured/kanban.json"),
        include_bytes!("../../../../examples/diagrams/structured/deployment.json"),
        include_bytes!("../../../../examples/diagrams/structured/uml-class.json"),
        include_bytes!("../../../../examples/diagrams/structured/database-schema.json"),
        include_bytes!("../../../../examples/diagrams/spatial/architecture-delta.json"),
        include_bytes!("../../../../examples/diagrams/spatial/loop.json"),
        include_bytes!("../../../../examples/diagrams/spatial/exploded-axonometric.json"),
    ];
    for source in sources
        .into_iter()
        .chain(ENGINEERING.iter().map(|(_, data)| *data))
    {
        let admitted = decode(source, &Limits::bounded(), &NeverCancel)?;
        check_family_embedding(source, &admitted)?;
        check_family_previews(source, &admitted)?;
    }
    Ok(())
}

fn check_family_embedding(source: &[u8], admitted: &Book) -> TestResult {
    let fragment = render_fragment(source, "family", None, &Limits::bounded(), &NeverCancel)?;
    let parsed = crate::html::parse(
        &fragment,
        "family",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )?;
    let mut canvases = 0;
    let mut components = 0;
    let mut relations = 0;
    visit(parsed.tree(), &mut |node| {
        if attribute(node, "class") == Some("rgd-svg") {
            assert!(attribute(node, "style").is_none());
            assert!(attribute(node, "width").is_some() && attribute(node, "height").is_some());
            // Every view has exactly one widest arrangement; narrower ones may follow it.
            if attribute(node, "data-rgd-arrangement") == Some("0") {
                canvases += 1;
            }
        }
        if attribute(node, "data-detail-node").is_some() {
            components += 1;
        }
        if attribute(node, "data-detail-edge").is_some() {
            relations += 1;
        }
    });
    assert_eq!(canvases, admitted.views.len());
    assert_eq!(
        components,
        admitted
            .views
            .iter()
            .map(|view| view.nodes.len())
            .sum::<usize>()
    );
    assert_eq!(
        relations,
        admitted
            .views
            .iter()
            .map(|view| view.edges.len())
            .sum::<usize>()
    );
    Ok(())
}

fn check_family_previews(source: &[u8], admitted: &Book) -> TestResult {
    let config: Config = serde_json::from_slice(br#"{"format":"regen.diagram-config/1","theme":"critx-ai-2026","appearance":"light","view":null}"#)?;
    for view in &admitted.views {
        let context = PreviewContext {
            format: "regen.diagram-view/1".into(),
            view: view.id.clone(),
            selection: view.nodes.first().map(|node| palette::Selection::Node {
                id: node.id.clone(),
            }),
            appearance: Appearance::Light,
            presentation: Some(serde_json::from_value(
                json!({"labels":"compact","relations":false,"minimap":true,"inspector":true,"framing":"focus","expanded":true}),
            )?),
        };
        let preview =
            render_view_preview(source, &config, &context, &Limits::bounded(), &NeverCancel)?;
        let viewport = preview.mapping.get("viewport").ok_or("missing viewport")?;
        let width = viewport
            .get("width")
            .and_then(Value::as_u64)
            .ok_or("missing width")?;
        let height = viewport
            .get("height")
            .and_then(Value::as_u64)
            .ok_or("missing height")?;
        assert!((160..=8192).contains(&width) && (160..=8192).contains(&height));
        assert_eq!(
            viewport.get("box_unit").and_then(Value::as_str),
            Some("hundredth_px")
        );
        assert_eq!(
            viewport
                .get("targets")
                .and_then(Value::as_array)
                .ok_or("missing targets")?
                .len(),
            view.nodes.len()
        );
        viewport
            .get("selection_boxes")
            .and_then(Value::as_array)
            .and_then(|boxes| boxes.first())
            .ok_or("missing selection box")?;
        let image = std::str::from_utf8(&preview.svg)?;
        assert!(image.contains(&format!("viewBox=\"0 0 {width} {height}\"")));
        assert!(
            image.contains("data-rgv-labels=\"compact\"")
                && image.contains("data-rgv-relations=\"false\"")
        );
        assert!(
            !image.contains("<script")
                && !image.contains("<a ")
                && !image.contains("<foreignObject")
        );
        let html = std::str::from_utf8(&preview.html)?;
        assert!(!html.contains("<template") && html.contains("script-src 'none'"));
    }
    Ok(())
}

const CASE: &[u8] =
    include_bytes!("../../../../examples/diagrams/graph/assurance-case-complete.json");

/// Every `const` value under a schema node, for checking the closed vocabularies.
fn constants(schema: &Value, out: &mut Vec<String>) {
    match schema {
        Value::Object(map) => {
            if let Some(Value::String(value)) = map.get("const") {
                out.push(value.clone());
            }
            if let Some(Value::Array(values)) = map.get("enum") {
                out.extend(values.iter().filter_map(Value::as_str).map(str::to_owned));
            }
            map.values().for_each(|value| constants(value, out));
        }
        Value::Array(values) => values.iter().for_each(|value| constants(value, out)),
        _ => {}
    }
}

/// The published contracts a diagram book names by `$id`.
fn contract(id: &str) -> Option<Value> {
    let bytes: &[u8] = match id {
        "urn:regen:diagram:data:1" => DATA_SCHEMA,
        "urn:regen:contract:common:1" => regen_core::COMMON_SCHEMA_BYTES,
        "urn:regen:diagram:palette:1" => PALETTE_SCHEMA,
        "urn:regen:diagram:metadata:1" => METADATA_SCHEMA,
        _ => return None,
    };
    serde_json::from_slice(bytes).ok()
}

/// The patterns the diagram contracts use, each with the native rule it states;
/// a pattern not listed here fails the check instead of passing unread.
fn pattern_holds(pattern: &str, text: &str) -> Result<bool, String> {
    let plain = |text: &str| {
        !text.trim().is_empty()
            && !text
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
    };
    Ok(match pattern {
        r"^[0-9a-f]{64}$" => {
            text.len() == 64
                && text
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        }
        r"^(?=[\s\S]*\S)[^\x00-\x08\x0B-\x1F\x7F-\x9F]*$" => plain(text),
        r"^(?!(?:.*/)?\.{1,2}(?:/|$))[A-Za-z0-9._@+-]+(?:/[A-Za-z0-9._@+-]+)*$" => {
            regen_core::portable_path(text)
        }
        r"^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$" => {
            text.len() <= 128
                && text
                    .bytes()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric())
                && text
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._:/-".contains(&c))
        }
        r"^(?=[0-9.]*[1-9])[0-9]{1,9}(\.[0-9]{1,3})?$"
        | r"^(?=[+0-9.]*[1-9])\+?([0-9]+(\.[0-9]*)?|\.[0-9]+)([eE][+-]?[0-9]+)?$" => {
            // The regex crate has no lookahead. Check the nonzero
            // significand separately from the decimal grammar.
            let (_, body) = pattern.split_once(')').ok_or("missing decimal grammar")?;
            text.split(['e', 'E'])
                .next()
                .is_some_and(|s| s.bytes().any(|b| matches!(b, b'1'..=b'9')))
                && regex::Regex::new(&format!("^{body}"))
                    .map_err(|e| e.to_string())?
                    .is_match(text)
        }
        other => return Err(format!("pattern {other} has no native rule in this check")),
    })
}

/// The part of JSON Schema 2020-12 the diagram contracts use, as the
/// explorer's `conforms` applies it, with the combinators, conditionals and
/// cross-contract references these contracts add. A keyword outside that part
/// fails the check, so a value that passes has met every stated rule.
fn conforms(schema: &Value, root: &Value, value: &Value, at: &str) -> Result<(), String> {
    let fail = |why: &str| Err(format!("{at}: {why}"));
    let Some(node) = schema.as_object() else {
        return fail("schema is not an object");
    };
    for key in node.keys() {
        if ![
            "$schema",
            "$id",
            "$comment",
            "$defs",
            "title",
            "description",
            "$ref",
            "type",
            "properties",
            "required",
            "additionalProperties",
            "items",
            "minItems",
            "maxItems",
            "maxProperties",
            "minLength",
            "maxLength",
            "minimum",
            "exclusiveMinimum",
            "maximum",
            "const",
            "enum",
            "pattern",
            "oneOf",
            "if",
            "then",
            "else",
        ]
        .contains(&key.as_str())
        {
            return fail(&format!("unsupported keyword {key}"));
        }
    }
    if let Some(target) = node.get("$ref").and_then(Value::as_str) {
        let (base, pointer) = target.split_once('#').unwrap_or((target, ""));
        let other;
        let base_root = if base.is_empty() {
            root
        } else {
            other = contract(base).ok_or(format!("{at}: unresolved {target}"))?;
            &other
        };
        conforms(
            base_root
                .pointer(pointer)
                .ok_or(format!("{at}: unresolved {target}"))?,
            base_root,
            value,
            at,
        )?;
    }
    if let Some(fixed) = node.get("const")
        && fixed != value
    {
        return fail("const");
    }
    if let Some(choices) = node.get("enum").and_then(Value::as_array)
        && !choices.contains(value)
    {
        return fail("enum");
    }
    if let Some(branches) = node.get("oneOf").and_then(Value::as_array) {
        let held = branches
            .iter()
            .filter(|branch| conforms(branch, root, value, at).is_ok())
            .count();
        if held != 1 {
            return fail(&format!("oneOf holds {held} branches"));
        }
    }
    if let Some(condition) = node.get("if") {
        let next = if conforms(condition, root, value, at).is_ok() {
            node.get("then")
        } else {
            node.get("else")
        };
        if let Some(next) = next {
            conforms(next, root, value, at)?;
        }
    }
    if let Some(kind) = node.get("type") {
        let kinds: Vec<&str> = match kind {
            Value::String(one) => vec![one.as_str()],
            Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        let held = kinds.iter().any(|kind| match *kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            "number" => value.is_number(),
            "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
            _ => false,
        });
        if !held {
            return fail("type");
        }
    }
    match value {
        Value::Object(object) => {
            if node
                .get("maxProperties")
                .and_then(Value::as_u64)
                .is_some_and(|max| object.len() as u64 > max)
            {
                return fail("property count");
            }
            let properties = node.get("properties").and_then(Value::as_object);
            for name in node
                .get("required")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if !object.contains_key(name) {
                    return fail(&format!("missing {name}"));
                }
            }
            for (name, member) in object {
                match properties.and_then(|properties| properties.get(name)) {
                    Some(member_schema) => {
                        conforms(member_schema, root, member, &format!("{at}/{name}"))?
                    }
                    None if node.get("additionalProperties") == Some(&json!(false)) => {
                        return fail(&format!("unknown member {name}"));
                    }
                    None => {
                        if let Some(schema) =
                            node.get("additionalProperties").filter(|v| v.is_object())
                        {
                            conforms(schema, root, member, &format!("{at}/{name}"))?;
                        }
                    }
                }
            }
        }
        Value::Array(items) => {
            let count = items.len() as u64;
            if node
                .get("minItems")
                .and_then(Value::as_u64)
                .is_some_and(|least| count < least)
                || node
                    .get("maxItems")
                    .and_then(Value::as_u64)
                    .is_some_and(|most| count > most)
            {
                return fail("item count");
            }
            if let Some(each) = node.get("items") {
                for (index, item) in items.iter().enumerate() {
                    conforms(each, root, item, &format!("{at}/{index}"))?;
                }
            }
        }
        Value::String(text) => {
            let length = text.chars().count() as u64;
            if node
                .get("minLength")
                .and_then(Value::as_u64)
                .is_some_and(|least| length < least)
                || node
                    .get("maxLength")
                    .and_then(Value::as_u64)
                    .is_some_and(|most| length > most)
            {
                return fail("length");
            }
            if let Some(pattern) = node.get("pattern").and_then(Value::as_str)
                && !pattern_holds(pattern, text).map_err(|why| format!("{at}: {why}"))?
            {
                return fail("pattern");
            }
        }
        Value::Number(number) => {
            let number = number.as_f64().unwrap_or(f64::NAN);
            if node
                .get("minimum")
                .and_then(Value::as_f64)
                .is_some_and(|least| number < least)
                || node
                    .get("exclusiveMinimum")
                    .and_then(Value::as_f64)
                    .is_some_and(|least| number <= least)
                || node
                    .get("maximum")
                    .and_then(Value::as_f64)
                    .is_some_and(|most| number > most)
            {
                return fail("range");
            }
        }
        _ => {}
    }
    Ok(())
}

/// The `regen-diagram` fences of a Markdown page.
fn fences(page: &str) -> Vec<&str> {
    page.split("```regen-diagram\n")
        .skip(1)
        .filter_map(|rest| rest.split_once("\n```").map(|(body, _)| body))
        .collect()
}

#[test]
fn the_shipped_case_and_the_guide_fences_conform_to_the_published_schema() {
    let schema: Value = serde_json::from_slice(DATA_SCHEMA).unwrap();
    let case: Value = serde_json::from_slice(CASE).unwrap();
    conforms(&schema, &schema, &case, "").unwrap();
    let mut cases = 0;
    for (page, books) in [
        (
            "docs/diagrams.md",
            fences(include_str!("../../../../docs/diagrams.md")),
        ),
        (
            "docs/assurance-cases.md",
            fences(include_str!("../../../../docs/assurance-cases.md")),
        ),
        (
            "docs/data/diagram-data.json",
            vec![include_str!("../../../../docs/data/diagram-data.json")],
        ),
    ] {
        for (index, fence) in books.into_iter().enumerate() {
            let book: Value = serde_json::from_str(fence).unwrap();
            conforms(&schema, &schema, &book, &format!("{page} fence {index}")).unwrap();
            cases += usize::from(
                book["views"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|view| view["layout"]["kind"] == "assurance_case"),
            );
        }
    }
    assert!(
        cases >= 2,
        "the GSN tutorial and qualification page each embed an assurance case"
    );
    // The schema refuses what native admission refuses: a trailing slash, a
    // dot segment, whitespace-only or control-character text.
    for (pointer, bad) in [
        ("/views/0/nodes/9/data/evidence/path", json!("records/")),
        (
            "/views/0/nodes/9/data/evidence/path",
            json!("records/../x.json"),
        ),
        ("/views/0/nodes/9/data/statement", json!("   ")),
        ("/views/0/nodes/9/data/statement", json!("bell\u{7}")),
        ("/views/0/nodes/9/data/evidence/kind", json!("\t")),
        ("/views/0/nodes/10/data/module", json!("Pack\u{1b}aging")),
    ] {
        let mut wrong = case.clone();
        *wrong.pointer_mut(pointer).unwrap() = bad;
        assert!(
            conforms(&schema, &schema, &wrong, "").is_err(),
            "schema admits {pointer}"
        );
        assert!(
            decode(
                &serde_json::to_vec(&wrong).unwrap(),
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err(),
            "native admits {pointer}"
        );
    }
}

#[test]
fn assurance_case_schema_and_admission_cover_every_gsn_element_and_a_shared_solution() {
    // The published contract names the layout, the eight element kinds, both
    // relations, the six statuses and the per-layout budget.
    let schema: Value = serde_json::from_slice(DATA_SCHEMA).unwrap();
    let mut words = Vec::new();
    constants(&schema, &mut words);
    for word in [
        "assurance_case",
        "goal",
        "strategy",
        "solution",
        "context",
        "assumption",
        "justification",
        "away_goal",
        "module",
        "supported_by",
        "in_context_of",
        "challenges",
        "planned",
        "in_progress",
        "supported",
        "challenged",
        "unknown",
        "not_run",
    ] {
        assert!(
            words.iter().any(|candidate| candidate == word),
            "schema lacks {word}"
        );
    }
    // The Defeated decorator on every element kind and on relations; an Away Goal's own identifier.
    for branch in schema["$defs"]["node_data"]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|branch| {
            branch["properties"]["kind"]["const"]
                .as_str()
                .is_some_and(|kind| {
                    [
                        "goal",
                        "strategy",
                        "solution",
                        "context",
                        "assumption",
                        "justification",
                        "away_goal",
                        "module",
                    ]
                    .contains(&kind)
                })
        })
    {
        assert_eq!(
            branch["properties"]["defeated"]["type"], "boolean",
            "{}",
            branch["properties"]["kind"]
        );
        assert!(
            branch["properties"].get("undeveloped").is_some()
                == ["goal", "strategy"]
                    .contains(&branch["properties"]["kind"]["const"].as_str().unwrap()),
            "undeveloped only on goals and strategies"
        );
    }
    assert_eq!(
        schema["$defs"]["edge"]["properties"]["defeated"]["type"],
        "boolean"
    );
    let mut budgets = schema
        .pointer("/$defs/view/oneOf")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let cases = budgets.clone().find(|b| {
        b.pointer("/properties/layout/properties/kind/const")
            .and_then(Value::as_str)
            == Some("assurance_case")
    });
    let ordinary = budgets.find(|b| {
        b.pointer("/properties/layout/properties/kind/enum")
            .is_some_and(Value::is_array)
    });
    for (budget, nodes, edges) in [(cases, 12, 16), (ordinary, 9, 12)] {
        assert_eq!(
            budget.and_then(|b| b.pointer("/properties/nodes/maxItems")),
            Some(&json!(nodes))
        );
        assert_eq!(
            budget.and_then(|b| b.pointer("/properties/edges/maxItems")),
            Some(&json!(edges))
        );
    }
    assert_eq!(
        schema["$defs"]["evidence"]["required"],
        json!(["path", "sha256", "kind"])
    );

    // The native admission accepts the shipped case: all eight kinds, one
    // Solution supported by two Goals.
    let book = decode(CASE, &Limits::bounded(), &NeverCancel).unwrap();
    let case = &book.views[0];
    let kinds: BTreeSet<CaseKind> = case
        .nodes
        .iter()
        .filter_map(|node| node.data.case())
        .map(|element| element.kind)
        .collect();
    assert_eq!(kinds.len(), 8);
    let shared: Vec<&Edge> = case
        .edges
        .iter()
        .filter(|edge| edge.to == "Sn1" && edge.relation == Relation::SupportedBy)
        .collect();
    assert_eq!(shared.len(), 2);
    let solution = case
        .nodes
        .iter()
        .find(|node| node.id == "Sn1")
        .unwrap()
        .data
        .case()
        .unwrap();
    assert_eq!(solution.evidence.unwrap().kind, "test");

    // Each structural rule refuses on its own.
    let refused = |change: &dyn Fn(&mut Value)| {
        let mut value: Value = serde_json::from_slice(CASE).unwrap();
        change(&mut value);
        decode(
            &serde_json::to_vec(&value).unwrap(),
            &Limits::bounded(),
            &NeverCancel,
        )
        .is_err()
    };
    fn edges(value: &mut Value) -> &mut Vec<Value> {
        value["views"][0]["edges"].as_array_mut().unwrap()
    }
    assert!(
        refused(&|v| edges(v)
            .push(json!({"id":"s1-sn1","from":"S1","to":"Sn1","relation":"supported_by"}))),
        "a Strategy is supported by Goals, not Solutions"
    );
    assert!(
        refused(&|v| edges(v)
            .push(json!({"id":"sn1-g1","from":"Sn1","to":"G1","relation":"supported_by"}))),
        "a Solution supports nothing"
    );
    assert!(
        refused(&|v| edges(v)
            .push(json!({"id":"g2-g1","from":"G2","to":"G1","relation":"supported_by"}))),
        "a supported-by cycle"
    );
    assert!(
        refused(&|v| edges(v)
            .push(json!({"id":"g4-sn1","from":"G4","to":"Sn1","relation":"supported_by"}))),
        "an undeveloped Goal has no support"
    );
    assert!(
        refused(&|v| edges(v)
            .push(json!({"id":"g1-g2","from":"G1","to":"G2","relation":"in_context_of"}))),
        "in-context-of reaches a contextual element"
    );
    assert!(
        refused(&|v| edges(v).retain(|edge| edge["id"] != "g2-a1")),
        "an Assumption needs the element it qualifies"
    );
    assert!(
        refused(&|v| edges(v)[1]["label"] = json!("because")),
        "GSN relations carry no label"
    );
    assert!(
        refused(&|v| edges(v)[1]["relation"] = json!("flow")),
        "only GSN relations"
    );
    assert!(
        refused(&|v| v["views"][0]["nodes"][9]["data"]["evidence"]["sha256"] = json!("ABC")),
        "evidence digests are lowercase SHA-256"
    );
    assert!(
        refused(
            &|v| v["views"][0]["nodes"][9]["data"]["evidence"]["path"] = json!("../outside.json")
        ),
        "evidence paths stay relative"
    );
    assert!(
        refused(&|v| v["views"][0]["nodes"][1]["data"]["kind"] = json!("goal")),
        "a Goal cannot stand in context"
    );
    assert!(
        refused(&|v| {
            v["views"][0]["nodes"][10]["data"]
                .as_object_mut()
                .unwrap()
                .remove("module");
        }),
        "an Away Goal names its module"
    );
    assert!(
        refused(&|v| v["views"][0]["nodes"][0]["data"]["status"] = json!("done")),
        "statuses are closed"
    );
    assert!(
        refused(&|v| v["views"][1]["layout"] = json!({"kind":"architecture"})),
        "GSN elements belong to the assurance_case layout"
    );
    assert!(
        refused(&|v| {
            let nodes = v["views"][0]["nodes"].as_array_mut().unwrap();
            for index in 0..2 {
                nodes.push(json!({"id":format!("X{index}"),"label":"Extra","data":{"kind":"goal","statement":"Extra goal.","undeveloped":true}}));
            }
        }),
        "twelve elements per view"
    );
    // Twelve elements are admitted where other layouts stop at nine.
    let mut twelve: Value = serde_json::from_slice(CASE).unwrap();
    twelve["views"][0]["nodes"].as_array_mut().unwrap().push(json!({"id":"G6","label":"Another top goal","data":{"kind":"goal","statement":"A second top goal.","undeveloped":true}}));
    assert!(
        decode(
            &serde_json::to_vec(&twelve).unwrap(),
            &Limits::bounded(),
            &NeverCancel
        )
        .is_ok()
    );
}

#[test]
fn assurance_case_draws_a_shared_solution_once_with_both_supports_and_a_complete_inspector() {
    let limits = Limits::bounded();
    let book = decode(CASE, &limits, &NeverCancel).unwrap();
    let view = &book.views[0];
    let drawing = draw(
        view,
        "case",
        &limits,
        &NeverCancel,
        canvas::DrawMode::INTERACTIVE,
    )
    .unwrap();
    let svg = std::str::from_utf8(&drawing.svg).unwrap();
    // One element, two supported-by relations, both ending in a filled arrowhead on its outline.
    assert_eq!(svg.matches("data-node=\"Sn1\"").count(), 1);
    let nodes = drawing.geometry["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), view.nodes.len());
    let bounds = |id: &str| {
        let record = nodes.iter().find(|node| node["id"] == id).unwrap();
        let n = |key: &str| record["bounds"][key].as_f64().unwrap() / 100.0;
        (n("x"), n("y"), n("width"), n("height"))
    };
    let paths = drawing.geometry["paths"].as_array().unwrap();
    assert_eq!(paths.len(), view.edges.len());
    let points = |id: &str| -> Vec<(f64, f64)> {
        paths.iter().find(|path| path["id"] == id).unwrap()["data"]["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap()))
            .collect()
    };
    let solution = bounds("Sn1");
    let (cx, cy, r) = (
        solution.0 + solution.2 / 2.0,
        solution.1 + solution.3 / 2.0,
        solution.2.min(solution.3) / 2.0,
    );
    for id in ["g2-sn1", "g3-sn1"] {
        let route = points(id);
        let end = route[route.len() - 1];
        // The arrow ends on the circle, not on the box around it.
        let distance = ((end.0 - cx).powi(2) + (end.1 - cy).powi(2)).sqrt();
        assert!(
            (distance - r).abs() < 1.0,
            "{id} ends {distance} from the centre of a circle of radius {r}"
        );
        assert!(
            route
                .windows(2)
                .all(|pair| (pair[0].0 - pair[1].0).abs() < 0.01
                    || (pair[0].1 - pair[1].1).abs() < 0.01),
            "{id} has a slanted leg"
        );
        assert!(svg.contains(&format!("data-edge=\"{id}\"")));
    }
    assert!(
        svg.contains("-arrow)\"") && svg.contains("-triangle)\""),
        "filled and hollow arrowheads"
    );
    // Support reads downward and a Context stands beside its Goal, joined by a straight line.
    let (goal, context, strategy) = (bounds("G1"), bounds("C1"), bounds("S1"));
    assert!(goal.1 + goal.3 < strategy.1 && strategy.1 + strategy.3 < solution.1);
    assert_eq!(goal.1, context.1);
    let beside = points("g1-c1");
    assert_eq!(beside.len(), 2);
    assert!((beside[0].1 - beside[1].1).abs() < 0.01);
    // Accessible names say kind, identifier, name, status and marks.
    assert!(svg.contains("<title>Solution Sn1: Layout test record. Status: Supported</title>"));
    assert!(svg.contains(
        "<title>Goal G4: Screen readers name every element. Status: Planned. Undeveloped</title>"
    ));
    assert!(svg.contains(
        "<title>Away Goal AG1: Fonts are licensed. Module Packaging. Status: Not run</title>"
    ));
    assert!(svg.contains("class=\"rgd-gsn-mark\""));

    // The page carries the statement, status and evidence binding the inspector opens.
    let html =
        String::from_utf8(render_fragment(CASE, "case", None, &limits, &NeverCancel).unwrap())
            .unwrap();
    let detail = html
        .split("data-detail-node=\"Sn1\"")
        .nth(1)
        .unwrap()
        .split("</details></details>")
        .next()
        .unwrap();
    assert!(detail.starts_with(" data-rgd-type=\"Solution\">"));
    assert!(
        detail.contains(
            "<p data-rgd-statement>Record of the guarded regen-render layout test run.</p>"
        )
    );
    assert!(
        detail
            .contains("<p data-rgd-case-marks data-rgd-status=\"supported\">Status: Supported</p>")
    );
    assert!(detail.contains("<dt>Evidence</dt><dd><code>records/regen-render-tests.json</code></dd><dt>SHA-256</dt><dd><code>0f8b0f8a2c6b3a3f0c1d7e0e5b9a1c2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f7a8b</code></dd><dt>Kind</dt><dd>test</dd>"));
    assert!(
        html.contains("A line with a filled arrowhead is supported by")
            && html.contains("A hollow diamond under an element marks it undeveloped.")
    );
    // The module drills down into its own view.
    assert!(
        html.contains("data-rgd-child") && html.contains("Open \u{201c}Signing argument\u{201d}")
    );
    // The inspector reads these exact hooks.
    for hook in [
        "[data-rgd-statement]",
        "[data-rgd-case-marks]",
        "[data-rgd-evidence]",
        "in_context_of: 'in context of'",
    ] {
        assert!(COMPONENT_JS.contains(hook), "{hook}");
    }
}

#[test]
fn assurance_case_embeds_through_the_documentation_fence() -> Result<(), Box<dyn std::error::Error>>
{
    // The regen-diagram fence of the human guide renders as a scoped component,
    // as the documentation build renders every fence of a page.
    let guide = include_str!("../../../../docs/assurance-cases.md");
    let fence = guide
        .split("```regen-diagram\n")
        .skip(1)
        .filter_map(|part| part.split_once("\n```").map(|(source, _)| source))
        .find(|source| source.contains("\"assurance_case\""))
        .ok_or("the guide embeds an assurance case")?;
    let html = String::from_utf8(render_fragment(
        fence.as_bytes(),
        "doc-diagram-1",
        None,
        &Limits::bounded(),
        &NeverCancel,
    )?)?;
    assert!(html.contains("data-diagram=\"assurance_case\""));
    assert!(html.contains("id=\"doc-diagram-1-view-"));
    let book = decode(fence.as_bytes(), &Limits::bounded(), &NeverCancel)?;
    let view = book.views.first().ok_or("missing case view")?;
    let shared = view
        .nodes
        .iter()
        .filter(|node| {
            view.edges
                .iter()
                .filter(|edge| edge.to == node.id && edge.relation == Relation::SupportedBy)
                .count()
                > 1
        })
        .count();
    assert_eq!(shared, 1, "the guide's case shows a shared Solution");
    Ok(())
}

#[test]
fn notes_render_backtick_spans_as_escaped_inline_code() {
    let limits = Limits::bounded();
    let mut book = shared_record_book();
    let views = book["views"].as_array_mut().unwrap();
    let view = views
        .iter_mut()
        .find(|view| view["id"] == "shared")
        .unwrap();
    view["notes"] = json!(["Run `regen <check>` on `a&b`; a lone ` stays."]);
    let data = serde_json::to_vec(&book).unwrap();
    let fragment = String::from_utf8(
        render_fragment(&data, "notes-scope", Some("shared"), &limits, &NeverCancel).unwrap(),
    )
    .unwrap();
    assert!(
        fragment.contains(
            "<li>Run <code>regen &lt;check&gt;</code> on <code>a&amp;b</code>; a lone ` stays.</li>"
        ),
        "{fragment}"
    );
    // An empty pair stays text and later pairs still become code.
    let views = book["views"].as_array_mut().unwrap();
    let view = views
        .iter_mut()
        .find(|view| view["id"] == "shared")
        .unwrap();
    view["notes"] = json!(["An empty `` pair, then `x`."]);
    let data = serde_json::to_vec(&book).unwrap();
    let fragment = String::from_utf8(
        render_fragment(&data, "notes-scope", Some("shared"), &limits, &NeverCancel).unwrap(),
    )
    .unwrap();
    assert!(
        fragment.contains("<li>An empty `` pair, then <code>x</code>.</li>"),
        "{fragment}"
    );
}

/// One assurance-case book holding `nodes` and `edges` in a single fitted view.
fn case_book(nodes: Value, edges: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "format": "regen.diagram/1", "id": "gsn-fixture", "title": "GSN fixture",
        "description": "Authored GSN fixture.", "root": "case",
        "views": [{"id": "case", "title": "Case", "description": "Authored case.", "size": "fit",
            "layout": {"kind": "assurance_case"}, "nodes": nodes, "edges": edges}]
    }))
    .unwrap()
}

/// A node of `kind` with the members its kind requires.
fn gsn(id: &str, kind: &str) -> Value {
    let mut data = json!({"kind": kind, "statement": format!("Statement of {id}.")});
    if kind == "away_goal" {
        data["module"] = json!("Elsewhere");
    }
    json!({"id": id, "label": id, "data": data})
}

const GSN_KINDS: [&str; 8] = [
    "goal",
    "strategy",
    "solution",
    "context",
    "assumption",
    "justification",
    "away_goal",
    "module",
];

/// GSN Community Standard v3, Table 1:2-2 with the modular connections of 1:4.2
/// (Away Goal and Module, outside contract modules): the only admitted pairs.
fn permitted(relation: &str, from: &str, to: &str) -> bool {
    match relation {
        "supported_by" => match from {
            "goal" => matches!(
                to,
                "goal" | "strategy" | "solution" | "away_goal" | "module"
            ),
            "strategy" => matches!(to, "goal" | "away_goal"),
            _ => false,
        },
        "in_context_of" => {
            matches!(from, "goal" | "strategy")
                && matches!(
                    to,
                    "context" | "assumption" | "justification" | "away_goal" | "module"
                )
        }
        _ => false,
    }
}

#[test]
fn assurance_case_admits_exactly_the_permitted_supported_by_and_in_context_of_pairs() {
    let contextual = |kind: &str| matches!(kind, "context" | "assumption" | "justification");
    let mut admitted = 0;
    for relation in ["supported_by", "in_context_of"] {
        for from in GSN_KINDS {
            for to in GSN_KINDS {
                let mut nodes = vec![gsn("X", from), gsn("Y", to), gsn("H", "goal")];
                let mut edges =
                    vec![json!({"id": "x-y", "from": "X", "to": "Y", "relation": relation})];
                // A contextual element needs the element it qualifies; H qualifies
                // whichever end the tested relation does not.
                if contextual(from) {
                    edges.push(
                        json!({"id": "h-x", "from": "H", "to": "X", "relation": "in_context_of"}),
                    );
                }
                if contextual(to) && relation != "in_context_of" {
                    edges.push(
                        json!({"id": "h-y", "from": "H", "to": "Y", "relation": "in_context_of"}),
                    );
                }
                nodes[2]["data"]["undeveloped"] = json!(true);
                let result = decode(
                    &case_book(json!(nodes), json!(edges)),
                    &Limits::bounded(),
                    &NeverCancel,
                );
                assert_eq!(
                    result.is_ok(),
                    permitted(relation, from, to),
                    "{relation} from {from} to {to}: {:?}",
                    result.err().map(|e| e.to_string())
                );
                admitted += usize::from(result.is_ok());
            }
        }
    }
    // Five supported-by pairs for a Goal, two for a Strategy; five in-context-of targets for each of the two.
    assert_eq!(admitted, 17);
}

#[test]
fn assurance_case_challenges_come_from_goals_and_solutions_and_reach_elements_and_relationships() {
    for source in GSN_KINDS {
        let nodes = json!([
            gsn("G1", "goal"),
            gsn("Sn1", "solution"),
            gsn("X", source),
            gsn("H", "goal")
        ]);
        let mut edges = vec![
            json!({"id": "g1-sn1", "from": "G1", "to": "Sn1", "relation": "supported_by"}),
            json!({"id": "x-g1", "from": "X", "to": "G1", "relation": "challenges"}),
        ];
        if matches!(source, "context" | "assumption" | "justification") {
            edges.push(json!({"id": "h-x", "from": "H", "to": "X", "relation": "in_context_of"}));
        }
        let element = decode(
            &case_book(nodes.clone(), json!(edges)),
            &Limits::bounded(),
            &NeverCancel,
        );
        edges[1]["to"] = json!("g1-sn1");
        let relationship = decode(
            &case_book(nodes, json!(edges)),
            &Limits::bounded(),
            &NeverCancel,
        );
        let allowed = matches!(source, "goal" | "away_goal" | "solution");
        assert_eq!(
            element.is_ok(),
            allowed,
            "challenge from {source} to an element"
        );
        assert_eq!(
            relationship.is_ok(),
            allowed,
            "challenge from {source} to a relationship"
        );
    }
    // A challenge to a challenge (GSN 1:6.3.13) is admitted.
    let nodes = json!([
        gsn("G1", "goal"),
        gsn("Sn1", "solution"),
        gsn("CSn1", "solution"),
        gsn("CCSn1", "solution")
    ]);
    let edges = json!([
        {"id": "g1-sn1", "from": "G1", "to": "Sn1", "relation": "supported_by"},
        {"id": "c1", "from": "CSn1", "to": "G1", "relation": "challenges"},
        {"id": "c2", "from": "CCSn1", "to": "c1", "relation": "challenges"},
    ]);
    assert!(decode(&case_book(nodes, edges), &Limits::bounded(), &NeverCancel).is_ok());
}

#[test]
fn assurance_case_marks_undeveloped_only_goals_and_strategies() {
    for kind in GSN_KINDS {
        let mut node = gsn("X", kind);
        node["data"]["undeveloped"] = json!(true);
        let mut nodes = vec![node];
        let mut edges = Vec::new();
        if matches!(kind, "context" | "assumption" | "justification") {
            nodes.push(gsn("H", "goal"));
            nodes[1]["data"]["undeveloped"] = json!(true);
            edges.push(json!({"id": "h-x", "from": "H", "to": "X", "relation": "in_context_of"}));
        }
        let result = decode(
            &case_book(json!(nodes), json!(edges)),
            &Limits::bounded(),
            &NeverCancel,
        );
        assert_eq!(
            result.is_ok(),
            matches!(kind, "goal" | "strategy"),
            "undeveloped {kind}"
        );
    }
}

#[test]
fn assurance_case_challenges_a_multi_goal_inference_only_through_its_strategy() {
    let nodes = json!([
        gsn("G1", "goal"),
        gsn("G2", "goal"),
        gsn("G3", "goal"),
        gsn("Sn1", "solution"),
        gsn("Sn2", "solution"),
        gsn("CSn1", "solution")
    ]);
    let edges = |target: &str| {
        json!([
            {"id": "g1-g2", "from": "G1", "to": "G2", "relation": "supported_by"},
            {"id": "g1-g3", "from": "G1", "to": "G3", "relation": "supported_by"},
            {"id": "g2-sn1", "from": "G2", "to": "Sn1", "relation": "supported_by"},
            {"id": "g3-sn2", "from": "G3", "to": "Sn2", "relation": "supported_by"},
            {"id": "csn1", "from": "CSn1", "to": target, "relation": "challenges"},
        ])
    };
    // GSN 1:6.3.12: one of several SupportedBy relationships to goals is not challenged alone.
    let refused = decode(
        &case_book(nodes.clone(), edges("g1-g2")),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap_err();
    assert!(refused.to_string().contains("1:6.3.12"), "{refused}");
    // A unitary evidential relationship and an element may be challenged directly.
    assert!(
        decode(
            &case_book(nodes.clone(), edges("g2-sn1")),
            &Limits::bounded(),
            &NeverCancel
        )
        .is_ok()
    );
    assert!(
        decode(
            &case_book(nodes, edges("G2")),
            &Limits::bounded(),
            &NeverCancel
        )
        .is_ok()
    );
    // Through an inserted Strategy the inference is challenged as one.
    let nodes = json!([
        gsn("G1", "goal"),
        gsn("S1", "strategy"),
        gsn("G2", "goal"),
        gsn("G3", "goal"),
        gsn("Sn1", "solution"),
        gsn("Sn2", "solution"),
        gsn("CSn1", "solution")
    ]);
    let edges = |target: &str| {
        json!([
            {"id": "g1-s1", "from": "G1", "to": "S1", "relation": "supported_by"},
            {"id": "s1-g2", "from": "S1", "to": "G2", "relation": "supported_by"},
            {"id": "s1-g3", "from": "S1", "to": "G3", "relation": "supported_by"},
            {"id": "g2-sn1", "from": "G2", "to": "Sn1", "relation": "supported_by"},
            {"id": "g3-sn2", "from": "G3", "to": "Sn2", "relation": "supported_by"},
            {"id": "csn1", "from": "CSn1", "to": target, "relation": "challenges"},
        ])
    };
    assert!(
        decode(
            &case_book(nodes.clone(), edges("S1")),
            &Limits::bounded(),
            &NeverCancel
        )
        .is_ok()
    );
    assert!(
        decode(
            &case_book(nodes, edges("s1-g2")),
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err(),
        "one leg of a Strategy's inference"
    );
}

/// A dialectic view: a counter-solution defeating a SupportedBy relationship,
/// a counter-goal whose challenge is itself defeated by a counter-solution,
/// a defeated Solution, and an Away Goal shown by its goal's identifier.
fn dialectic() -> Vec<u8> {
    let mut sn2 = gsn("Sn2", "solution");
    sn2["data"]["defeated"] = json!(true);
    let mut ag1 = gsn("AG1", "away_goal");
    ag1["data"]["goal"] = json!("G7");
    let mut cg1 = gsn("CG1", "goal");
    cg1["data"]["undeveloped"] = json!(true);
    case_book(
        json!([
            gsn("G1", "goal"),
            gsn("C1", "context"),
            gsn("S1", "strategy"),
            gsn("G2", "goal"),
            gsn("G3", "goal"),
            ag1,
            gsn("Sn1", "solution"),
            gsn("CSn1", "solution"),
            sn2,
            gsn("CSn2", "solution"),
            cg1,
            gsn("CCSn1", "solution")
        ]),
        json!([
            {"id": "g1-c1", "from": "G1", "to": "C1", "relation": "in_context_of"},
            {"id": "g1-s1", "from": "G1", "to": "S1", "relation": "supported_by"},
            {"id": "s1-g2", "from": "S1", "to": "G2", "relation": "supported_by"},
            {"id": "s1-g3", "from": "S1", "to": "G3", "relation": "supported_by"},
            {"id": "s1-ag1", "from": "S1", "to": "AG1", "relation": "supported_by"},
            {"id": "g2-sn1", "from": "G2", "to": "Sn1", "relation": "supported_by", "defeated": true},
            {"id": "g3-sn2", "from": "G3", "to": "Sn2", "relation": "supported_by"},
            {"id": "csn1-x", "from": "CSn1", "to": "g2-sn1", "relation": "challenges"},
            {"id": "csn2-x", "from": "CSn2", "to": "Sn2", "relation": "challenges"},
            {"id": "cg1-x", "from": "CG1", "to": "G3", "relation": "challenges", "defeated": true},
            {"id": "ccsn1-x", "from": "CCSn1", "to": "cg1-x", "relation": "challenges"},
        ]),
    )
}

/// The SVG of one element or relationship: from its anchor to the anchor's end.
fn part<'a>(svg: &'a str, marker: &str) -> &'a str {
    svg.split(marker)
        .nth(1)
        .unwrap_or_else(|| panic!("{marker} absent"))
        .split("</a>")
        .next()
        .unwrap()
}

#[test]
fn assurance_case_draws_challenges_dashed_with_open_arrowheads_and_the_defeated_cross() {
    let limits = Limits::bounded();
    let bytes = dialectic();
    let book = decode(&bytes, &limits, &NeverCancel).unwrap();
    let view = &book.views[0];
    let drawing = draw(
        view,
        "dialectic",
        &limits,
        &NeverCancel,
        canvas::DrawMode::INTERACTIVE,
    )
    .unwrap();
    let svg = std::str::from_utf8(&drawing.svg).unwrap();
    // Challenges: a dashed line with an open arrowhead (Table 1:6-2).
    for id in ["csn1-x", "csn2-x", "cg1-x", "ccsn1-x"] {
        let line = part(svg, &format!("data-edge=\"{id}\""));
        assert!(
            line.contains("stroke-dasharray=\"5 4\"") && line.contains("-open)\""),
            "{id}: {line}"
        );
    }
    for id in ["g1-s1", "g2-sn1"] {
        let line = part(svg, &format!("data-edge=\"{id}\""));
        assert!(
            !line.contains("stroke-dasharray") && line.contains("-arrow)\""),
            "{id} stays a solid supported-by line"
        );
    }
    // The Defeated decorator: on a relationship, on an element, and nowhere else.
    for id in ["g2-sn1", "cg1-x"] {
        assert!(
            part(svg, &format!("data-rgd-select-id=\"{id}\"")).contains("data-rgd-defeated"),
            "relationship {id} is crossed"
        );
    }
    assert!(
        part(svg, "data-node=\"Sn2\"").contains("data-rgd-defeated"),
        "Solution Sn2 is crossed"
    );
    for id in ["G1", "G2", "G3", "CSn1", "CG1"] {
        assert!(
            !part(svg, &format!("data-node=\"{id}\"")).contains("data-rgd-defeated"),
            "{id} is not crossed"
        );
    }
    assert_eq!(svg.matches("data-rgd-defeated").count(), 3);
    assert!(svg.contains("<title>Solution Sn2: Sn2. Defeated</title>"));
    // Identifiers stand above each statement; an Away Goal shows its goal's identifier (1:4.2).
    for (node, shown) in [
        ("G1", "G1"),
        ("C1", "C1"),
        ("S1", "S1"),
        ("CSn1", "CSn1"),
        ("CG1", "CG1"),
        ("CCSn1", "CCSn1"),
        ("AG1", "G7"),
    ] {
        let element = part(svg, &format!("data-node=\"{node}\""));
        let first = element.split("<text").nth(1).unwrap_or_default();
        assert!(
            first.contains("class=\"rgd-label\"") && first.contains(&format!(">{shown}</text>")),
            "identifier {shown} drawn first in {node}: {first}"
        );
    }
    assert!(svg.contains("<title>Away Goal G7: AG1. Module Elsewhere</title>"));
    // A challenge to a relationship ends square on that relationship's mark.
    let paths = drawing.geometry["paths"].as_array().unwrap();
    let points = |id: &str| -> Vec<canvas::Point> {
        paths.iter().find(|path| path["id"] == id).unwrap()["data"]["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| canvas::Point {
                x: p["x"].as_f64().unwrap(),
                y: p["y"].as_f64().unwrap(),
            })
            .collect()
    };
    for (challenge, target) in [("csn1-x", "g2-sn1"), ("ccsn1-x", "cg1-x")] {
        let mark = routing::mark_point(&points(target));
        let route = points(challenge);
        let end = route[route.len() - 1];
        assert!(
            (end.x - mark.x).abs() < 0.5 && (end.y - mark.y).abs() < 0.5,
            "{challenge} ends on {target}"
        );
        // The cross of the defeated relation stands beside the arrowhead, not on it.
        let cross = routing::cross_point(&points(target));
        assert!(
            (cross.x - end.x).abs() + (cross.y - end.y).abs() >= 8.0,
            "{challenge}'s arrowhead is not under {target}'s cross"
        );
        assert!(
            route
                .windows(2)
                .all(|pair| (pair[0].x - pair[1].x).abs() < 0.01
                    || (pair[0].y - pair[1].y).abs() < 0.01),
            "{challenge} is orthogonal"
        );
    }
    // The line key names both, and the inspector carries what is challenged and what is defeated.
    let html = String::from_utf8(
        render_fragment(&bytes, "dialectic", None, &limits, &NeverCancel).unwrap(),
    )
    .unwrap();
    assert!(html.contains(
        "A dashed line with an open arrowhead challenges the element or relationship it points to."
    ));
    assert!(html.contains("A cross over an element or a relationship marks it defeated."));
    assert!(html.contains("<p data-rgd-case-marks>Challenges relationship g2-sn1</p>"));
    assert!(
        html.contains("<p data-rgd-case-marks>Challenges relationship cg1-x, Defeated</p>")
            || html.contains("<p data-rgd-case-marks>Challenges element G3, Defeated</p>")
    );
    assert!(
        html.contains("<p data-rgd-case-marks>Defeated</p>"),
        "the defeated supported-by relationship"
    );
    let detail = html
        .split("data-detail-node=\"Sn2\"")
        .nth(1)
        .unwrap()
        .split("</details></details>")
        .next()
        .unwrap();
    assert!(detail.contains("<p data-rgd-case-marks>Defeated</p>"));
    for hook in [
        "challenges: 'challenges'",
        "edge.relation === 'challenges' && edge.to === selection.id",
    ] {
        assert!(COMPONENT_JS.contains(hook), "{hook}");
    }
}

#[test]
fn assurance_case_draws_each_core_and_modular_element_in_its_standard_shape() {
    let limits = Limits::bounded();
    let book = decode(CASE, &limits, &NeverCancel).unwrap();
    let drawing = draw(
        &book.views[0],
        "shapes",
        &limits,
        &NeverCancel,
        canvas::DrawMode::INTERACTIVE,
    )
    .unwrap();
    let svg = std::str::from_utf8(&drawing.svg).unwrap();
    let attribute = |text: &str, name: &str| -> f64 {
        text.split(&format!(" {name}=\""))
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    // Table 1:2-1: Goal a rectangle, Strategy a parallelogram, Solution a circle,
    // Context a rounded rectangle, Assumption and Justification ovals marked A and J.
    let goal = part(svg, "data-node=\"G1\"");
    assert!(
        goal.contains("<rect") && attribute(goal.split("<rect").nth(1).unwrap(), "rx") <= 2.0,
        "Goal is a rectangle"
    );
    let strategy = part(svg, "data-node=\"S1\"");
    let corners = strategy
        .split(" d=\"M")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .matches(" L")
        .count();
    assert!(
        strategy.contains("<path data-role=\"bounds\"") && corners == 3,
        "Strategy is a four-cornered slanted outline"
    );
    let solution = part(svg, "data-node=\"Sn1\"");
    assert!(
        solution.contains("<ellipse") && attribute(solution, "rx") == attribute(solution, "ry"),
        "Solution is a circle"
    );
    let context = part(svg, "data-node=\"C1\"");
    assert!(
        attribute(context.split("<rect").nth(1).unwrap(), "rx") >= 10.0,
        "Context is a rounded rectangle"
    );
    for (id, letter) in [("A1", "A"), ("J1", "J")] {
        let oval = part(svg, &format!("data-node=\"{id}\""));
        assert!(
            oval.contains("<ellipse") && attribute(oval, "rx") != attribute(oval, "ry"),
            "{id} is an oval"
        );
        assert!(
            oval.contains(&format!(">{letter}</text>")),
            "{id} is marked {letter}"
        );
    }
    // The undeveloped decorator: a hollow diamond at the bottom centre of a Goal.
    let undeveloped = part(svg, "data-node=\"G4\"");
    assert!(undeveloped.contains("class=\"rgd-gsn-mark\""));
    assert!(!part(svg, "data-node=\"Sn1\"").contains("rgd-gsn-mark"));
    // 1:4.2: an Away Goal is a rectangle bisected in its lower half, with a shaded
    // module symbol and the module identifier; a Module a rectangle with a tab at its top left.
    let away = part(svg, "data-node=\"AG1\"");
    assert!(
        away.contains("<rect") && away.contains("<line") && away.contains("class=\"rgd-gsn-band\""),
        "Away Goal is bisected"
    );
    assert!(
        away.contains("class=\"rgd-gsn-module\"") && away.contains(">Packaging</text>"),
        "Away Goal names its module"
    );
    assert!(
        COMPONENT_CSS.contains(".rgd-svg .rgd-gsn-module {fill:var("),
        "the module symbol is shaded"
    );
    let module = part(svg, "data-node=\"M1\"");
    let tab = module
        .split(" d=\"M")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert!(
        module.contains("<path data-role=\"bounds\"") && tab.matches(" L").count() == 5,
        "Module is a tabbed rectangle"
    );
}

#[test]
fn the_defeated_cross_stops_at_the_end_of_a_short_segment() -> std::result::Result<(), &'static str>
{
    for points in [
        vec![
            canvas::Point { x: 40.0, y: 20.0 },
            canvas::Point { x: 40.0, y: 30.0 },
        ],
        vec![
            canvas::Point { x: 40.0, y: 20.0 },
            canvas::Point { x: 30.0, y: 20.0 },
        ],
        vec![
            canvas::Point { x: 0.0, y: 0.0 },
            canvas::Point { x: 0.0, y: 200.0 },
            canvas::Point { x: 4.0, y: 200.0 },
        ],
    ] {
        let (mark, cross) = (routing::mark_point(&points), routing::cross_point(&points));
        let apart = (mark.x - cross.x).abs() + (mark.y - cross.y).abs();
        let [a, b] = points.first_chunk().ok_or("missing first segment")?;
        assert!((a.x.min(b.x)..=a.x.max(b.x)).contains(&cross.x));
        assert!((a.y.min(b.y)..=a.y.max(b.y)).contains(&cross.y));
        let half = f64::midpoint((a.x - b.x).abs(), (a.y - b.y).abs());
        assert!((apart - half.min(routing::CROSS_OFFSET)).abs() < 1e-9);
    }
    Ok(())
}

#[test]
fn a_redrawn_book_mounts_and_unmounts_without_leaving_window_listeners()
-> std::result::Result<(), &'static str> {
    // A live page replaces a book in place: it mounts the new book through the public
    // API and unmounts the old one, whose window and document listeners end with it.
    assert!(
        COMPONENT_JS.contains("window.RegenDiagram = Object.freeze({ mount: guarded, unmount });")
    );
    assert!(COMPONENT_JS.contains(
        "function unmount(book) { lifetimes.get(book)?.abort(); lifetimes.delete(book); }"
    ));
    assert!(COMPONENT_JS.contains("const lifetime = new AbortController(), signal = lifetime.signal; lifetimes.set(book, lifetime);"));
    // Read through the callback (including nested calls) to the options argument.
    // Abort handlers belong to the controller itself. Only startup predates a book.
    for (i, name) in COMPONENT_JS.match_indices("addEventListener(") {
        let tail = &COMPONENT_JS[i + name.len()..];
        let mut depth = 1;
        let end = tail
            .find(|c| {
                match c {
                    '(' | '{' | '[' => depth += 1,
                    ')' | '}' | ']' => depth -= 1,
                    _ => {}
                }
                depth == 0
            })
            .ok_or("incomplete listener call")?;
        let call = &tail[..end];
        if call.starts_with("'DOMContentLoaded'") || call.starts_with("'abort'") {
            continue;
        }
        let (_, options) = call.rsplit_once('{').ok_or("missing listener options")?;
        assert!(
            options
                .trim_end_matches('}')
                .split(',')
                .any(|key| key.trim() == "signal"),
            "listener without the book's lifetime: {call}"
        );
    }
    Ok(())
}

/// Claim points (GSN 1:5): on the SupportedBy relationship from a Goal to its
/// Strategy, on an InContextOf relationship, on a Solution and on a Context.
fn claim_points() -> Vec<u8> {
    let mut sn1 = gsn("Sn1", "solution");
    sn1["data"]["claim_point"] = json!("CP3");
    sn1["data"]["evidence"] = json!({"path": "tests/check.rs", "sha256": "a".repeat(64), "kind": "observed", "class": "technical_check"});
    let mut c1 = gsn("C1", "context");
    c1["data"]["claim_point"] = json!("CP4[Confidence]");
    case_book(
        json!([
            gsn("G1", "goal"),
            c1,
            gsn("C2", "context"),
            gsn("S1", "strategy"),
            gsn("G2", "goal"),
            gsn("G3", "goal"),
            sn1,
            gsn("Sn2", "solution")
        ]),
        json!([
            {"id": "g1-c1", "from": "G1", "to": "C1", "relation": "in_context_of"},
            {"id": "g1-c2", "from": "G1", "to": "C2", "relation": "in_context_of", "claim_point": "CP2"},
            {"id": "g1-s1", "from": "G1", "to": "S1", "relation": "supported_by", "claim_point": "CP1"},
            {"id": "s1-g2", "from": "S1", "to": "G2", "relation": "supported_by"},
            {"id": "s1-g3", "from": "S1", "to": "G3", "relation": "supported_by"},
            {"id": "g2-sn1", "from": "G2", "to": "Sn1", "relation": "supported_by"},
            {"id": "g3-sn2", "from": "G3", "to": "Sn2", "relation": "supported_by"},
        ]),
    )
}

#[test]
fn assurance_case_draws_each_claim_point_as_a_solid_square_with_its_identifier() {
    let limits = Limits::bounded();
    let bytes = claim_points();
    let book = decode(&bytes, &limits, &NeverCancel).unwrap();
    let drawing = draw(
        &book.views[0],
        "claims",
        &limits,
        &NeverCancel,
        canvas::DrawMode::INTERACTIVE,
    )
    .unwrap();
    let svg = std::str::from_utf8(&drawing.svg).unwrap();
    let square = |part: &str, identifier: &str| {
        part.contains(&format!("data-rgd-claim-point=\"{identifier}\""))
            && part.contains("class=\"rgd-gsn-claim-square\"")
            && part.contains(&format!("<title>Claim point {identifier}</title>"))
            && part.contains(&format!(">{identifier}</text>"))
    };
    // On relationships: inside the relation's own group, with its identifier.
    for (edge, identifier) in [("g1-s1", "CP1"), ("g1-c2", "CP2")] {
        assert!(
            square(
                part(svg, &format!("data-rgd-select-id=\"{edge}\"")),
                identifier
            ),
            "{edge} carries {identifier}"
        );
    }
    // On elements that reference an artefact, under the outline, named in the element's title.
    for (node, identifier) in [("Sn1", "CP3"), ("C1", "CP4[Confidence]")] {
        assert!(
            square(part(svg, &format!("data-node=\"{node}\"")), identifier),
            "{node} carries {identifier}"
        );
    }
    assert!(svg.contains("<title>Solution Sn1: Sn1. Claim point CP3</title>"));
    for id in ["G1", "S1", "G2", "G3", "Sn2", "C2"] {
        assert!(
            !part(svg, &format!("data-node=\"{id}\"")).contains("data-rgd-claim-point"),
            "{id} has no claim point"
        );
    }
    assert_eq!(svg.matches("class=\"rgd-gsn-claim-square\"").count(), 4);
    // The square on a relationship stands on its route, clear of the mark a challenge would reach.
    let paths = drawing.geometry["paths"].as_array().unwrap();
    let points: Vec<canvas::Point> =
        paths.iter().find(|path| path["id"] == "g1-s1").unwrap()["data"]["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| canvas::Point {
                x: p["x"].as_f64().unwrap(),
                y: p["y"].as_f64().unwrap(),
            })
            .collect();
    let (at, mark) = (
        routing::claim_point_point(&points),
        routing::mark_point(&points),
    );
    assert!(
        (at.x - mark.x).abs() + (at.y - mark.y).abs() >= 8.0,
        "the square leaves the mark free"
    );
    assert!(
        points.windows(2).any(|pair| {
            let (low_x, high_x, low_y, high_y) = (
                pair[0].x.min(pair[1].x),
                pair[0].x.max(pair[1].x),
                pair[0].y.min(pair[1].y),
                pair[0].y.max(pair[1].y),
            );
            at.x >= low_x - 0.01
                && at.x <= high_x + 0.01
                && at.y >= low_y - 0.01
                && at.y <= high_y + 0.01
        }),
        "the square stands on the relationship"
    );
    // The key and the inspector name the claim points and the evidence class.
    let html =
        String::from_utf8(render_fragment(&bytes, "claims", None, &limits, &NeverCancel).unwrap())
            .unwrap();
    assert!(html.contains("A solid square on a relationship or under an element is a claim point; the identifier beside it names its confidence argument."));
    assert!(html.contains("<p data-rgd-case-marks>Claim point CP1</p>"));
    assert!(html.contains("Claim point CP3"));
    assert!(html.contains("<dt>Class</dt><dd>technical check</dd>"));
}

#[test]
fn assurance_case_refuses_a_claim_point_off_the_relations_and_elements_gsn_admits() {
    let limits = Limits::bounded();
    let base = || serde_json::from_slice::<Value>(&claim_points()).unwrap();
    // 1:5.3.3: one leg below a Strategy is ambiguous.
    let mut leg = base();
    leg["views"][0]["edges"][3]["claim_point"] = json!("CP9");
    let refused = decode(&serde_json::to_vec(&leg).unwrap(), &limits, &NeverCancel).unwrap_err();
    assert!(refused.to_string().contains("1:5.3.3"), "{refused}");
    // A challenge carries no claim point.
    let mut challenge = base();
    challenge["views"][0]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(gsn("CSn1", "solution"));
    challenge["views"][0]["edges"].as_array_mut().unwrap().push(json!({"id": "csn1-x", "from": "CSn1", "to": "G2", "relation": "challenges", "claim_point": "CP9"}));
    assert!(
        decode(
            &serde_json::to_vec(&challenge).unwrap(),
            &limits,
            &NeverCancel
        )
        .is_err(),
        "a claim point on a challenge"
    );
    // Only a Solution or Context carries one among the elements.
    let mut goal = base();
    goal["views"][0]["nodes"][0]["data"]["claim_point"] = json!("CP9");
    assert!(
        decode(&serde_json::to_vec(&goal).unwrap(), &limits, &NeverCancel).is_err(),
        "a claim point on a Goal"
    );
    // An empty or control-character identifier.
    for bad in [json!(""), json!("CP\u{7}")] {
        let mut wrong = base();
        wrong["views"][0]["edges"][2]["claim_point"] = bad.clone();
        assert!(
            decode(&serde_json::to_vec(&wrong).unwrap(), &limits, &NeverCancel).is_err(),
            "identifier {bad}"
        );
    }
    // A claim point belongs to the assurance_case layout.
    let mut other = book(vec![view("root", &[("a", None), ("b", None)])]);
    other["views"][0]["edges"] =
        json!([{"id": "a-b", "from": "a", "to": "b", "claim_point": "CP1"}]);
    assert!(
        decode(&serde_json::to_vec(&other).unwrap(), &limits, &NeverCancel).is_err(),
        "outside an assurance case"
    );
    // The published schema admits what admission admits.
    let schema: Value = serde_json::from_slice(DATA_SCHEMA).unwrap();
    conforms(&schema, &schema, &base(), "claim points").unwrap();
    assert_eq!(
        schema["$defs"]["edge"]["properties"]["claim_point"]["oneOf"][1]["maxLength"],
        80
    );
}

#[test]
fn a_defeat_cross_stays_on_a_vertical_or_horizontal_segment() {
    let at = |x: f64, y: f64| canvas::Point { x, y };
    for (points, mark) in [
        ([at(100.0, 0.0), at(100.0, 200.0)], at(100.0, 100.0)),
        ([at(0.0, 50.0), at(300.0, 50.0)], at(150.0, 50.0)),
        ([at(40.0, 300.0), at(40.0, 20.0)], at(40.0, 160.0)),
    ] {
        assert_eq!(routing::mark_point(&points), mark);
        let cross = routing::cross_point(&points);
        let [a, b] = points;
        // Each segment is axis-aligned, so one interval contains a single coordinate.
        assert!(
            (a.x.min(b.x)..=a.x.max(b.x)).contains(&cross.x)
                && (a.y.min(b.y)..=a.y.max(b.y)).contains(&cross.y),
            "the cross {cross:?} stands on the segment {points:?}"
        );
        assert!(
            ((cross.x - mark.x).abs() + (cross.y - mark.y).abs() - 14.0).abs() < 1e-9,
            "the cross stands 14 px along the segment from its mark"
        );
    }
}

#[test]
fn a_claim_point_spanning_several_supported_by_legs_is_drawn_once_on_their_trunk() {
    // GSN 1:5.3.5 and Figure 1:5-3: one claim point over all the support of a Goal.
    let limits = Limits::bounded();
    let bytes = case_book(
        json!([
            gsn("G1", "goal"),
            gsn("Sn1", "solution"),
            gsn("Sn2", "solution")
        ]),
        json!([
            {"id": "g1-sn1", "from": "G1", "to": "Sn1", "relation": "supported_by", "claim_point": "CP5"},
            {"id": "g1-sn2", "from": "G1", "to": "Sn2", "relation": "supported_by", "claim_point": "CP5"},
        ]),
    );
    let book = decode(&bytes, &limits, &NeverCancel).unwrap();
    let drawing = draw(
        &book.views[0],
        "span",
        &limits,
        &NeverCancel,
        canvas::DrawMode::INTERACTIVE,
    )
    .unwrap();
    let svg = std::str::from_utf8(&drawing.svg).unwrap();
    assert_eq!(
        svg.matches("data-rgd-claim-point=\"CP5\"").count(),
        1,
        "one square for the spanned legs"
    );
    let paths = drawing.geometry["paths"].as_array().unwrap();
    let points = |id: &str| -> Vec<canvas::Point> {
        paths.iter().find(|path| path["id"] == id).unwrap()["data"]["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| canvas::Point {
                x: p["x"].as_f64().unwrap(),
                y: p["y"].as_f64().unwrap(),
            })
            .collect()
    };
    let (one, two) = (points("g1-sn1"), points("g1-sn2"));
    let at = routing::shared_claim_point(&[one.as_slice(), two.as_slice()]);
    let on = |route: &[canvas::Point]| {
        route.windows(2).any(|pair| {
            at.x >= pair[0].x.min(pair[1].x) - 0.01
                && at.x <= pair[0].x.max(pair[1].x) + 0.01
                && at.y >= pair[0].y.min(pair[1].y) - 0.01
                && at.y <= pair[0].y.max(pair[1].y) + 0.01
        })
    };
    assert!(on(&one), "the square stands on the first leg");
    if (one[0].x - two[0].x).abs() < 0.5 && (one[0].y - two[0].y).abs() < 0.5 {
        assert!(on(&two), "where the legs share a trunk, on both");
    }
    // A single relation still carries its own square; two claim points on one element's legs are two squares.
    let separate = case_book(
        json!([
            gsn("G1", "goal"),
            gsn("Sn1", "solution"),
            gsn("Sn2", "solution")
        ]),
        json!([
            {"id": "g1-sn1", "from": "G1", "to": "Sn1", "relation": "supported_by", "claim_point": "CP5"},
            {"id": "g1-sn2", "from": "G1", "to": "Sn2", "relation": "supported_by", "claim_point": "CP6"},
        ]),
    );
    let book = decode(&separate, &limits, &NeverCancel).unwrap();
    let svg = String::from_utf8(
        draw(
            &book.views[0],
            "span",
            &limits,
            &NeverCancel,
            canvas::DrawMode::INTERACTIVE,
        )
        .unwrap()
        .svg,
    )
    .unwrap();
    assert_eq!(svg.matches("class=\"rgd-gsn-claim-square\"").count(), 2);
}

#[test]
fn generated_sources_obey_reduced_caller_limits() {
    let input = br#"{"format":"critx.repo-graph/1","nodes":[{"id":"pkg:p","kind":"package"}]}"#;
    let size = u64::try_from(input.len()).unwrap();
    let render = |limits: &Limits| {
        transformation::from_repo_graph(
            input,
            transformation::TransformationDepth::Summary,
            limits,
            &NeverCancel,
        )
    };
    for bound in [size - 1, size, size + 1] {
        for limits in [
            Limits {
                control_bytes: bound,
                ..Limits::bounded()
            },
            Limits {
                stream_bytes: bound,
                ..Limits::bounded()
            },
            Limits {
                input_resource_bytes: bound,
                ..Limits::bounded()
            },
            Limits {
                report_bytes: bound,
                ..Limits::bounded()
            },
        ] {
            if bound < size {
                let error = render(&limits).unwrap_err();
                let charge = error.refusal.unwrap();
                assert_eq!(
                    (charge.budget, charge.observed, charge.ceiling),
                    ("diagram_input_bytes", size, bound)
                );
                assert!(error.message.contains("--capacity large"));
            } else {
                render(&limits).unwrap();
            }
        }
    }
}

pub(super) const ENGINEERING: [(&str, &[u8]); 9] = [
    (
        "sequence",
        include_bytes!("../../../../examples/diagrams/graph/sequence.json"),
    ),
    (
        "steps",
        include_bytes!("../../../../examples/diagrams/structured/steps.json"),
    ),
    (
        "layer_stack",
        include_bytes!("../../../../examples/diagrams/structured/layer-stack.json"),
    ),
    (
        "packet_structure",
        include_bytes!("../../../../examples/diagrams/structured/packet-structure.json"),
    ),
    (
        "requirement_traceability",
        include_bytes!("../../../../examples/diagrams/structured/requirement-traceability.json"),
    ),
    (
        "schedule_network",
        include_bytes!("../../../../examples/diagrams/spatial/schedule-network.json"),
    ),
    (
        "sankey",
        include_bytes!("../../../../examples/diagrams/spatial/sankey.json"),
    ),
    (
        "timing_diagram",
        include_bytes!("../../../../examples/diagrams/spatial/timing-diagram.json"),
    ),
    (
        "fault_tree",
        include_bytes!("../../../../examples/diagrams/graph/fault-tree.json"),
    ),
];

fn example(kind: &str) -> TestResult<Value> {
    let (_, source) = ENGINEERING
        .iter()
        .find(|(k, _)| *k == kind)
        .ok_or("missing example")?;
    Ok(serde_json::from_slice(source)?)
}

fn check_ribbon(path: &Value) -> TestResult {
    assert_eq!(path.get("kind").and_then(Value::as_str), Some("ribbon"));
    let thickness = path
        .pointer("/data/thickness")
        .and_then(Value::as_f64)
        .ok_or("missing thickness")?;
    assert!(thickness >= 4.);
    let d = path
        .pointer("/data/d")
        .and_then(Value::as_str)
        .ok_or("missing ribbon path")?;
    let coords = d
        .split_ascii_whitespace()
        .map(|s| s.trim_start_matches(['M', 'C', 'L']))
        .filter(|s| *s != "Z")
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(coords.len(), 16);
    for &[x, y, cx, cy, dx, dy, end_x, end_y] in coords.as_chunks().0 {
        let mid = x.midpoint(end_x);
        assert_eq!((cx, cy), (mid, y));
        assert_eq!((dx, dy), (mid, end_y));
    }
    Ok(())
}

#[test]
fn engineering_views_keep_closed_records_and_selectable_geometry() -> TestResult {
    let limits = Limits::bounded();
    let schema: Value = serde_json::from_slice(DATA_SCHEMA)?;
    for (kind, source) in ENGINEERING {
        let book = decode(source, &limits, &NeverCancel)?;
        let raw: Value = serde_json::from_slice(source)?;
        conforms(&schema, &schema, &raw, kind)?;
        let bytes = serde_json::to_vec(&book)?;
        conforms(&schema, &schema, &serde_json::from_slice(&bytes)?, kind)?;
        let view = book.views.first().ok_or("missing example view")?;
        assert_eq!(view.layout.kind(), kind);
        let drawing = draw(
            view,
            "sample",
            &limits,
            &NeverCancel,
            canvas::DrawMode::INTERACTIVE,
        )?;
        let svg = std::str::from_utf8(&drawing.svg)?;
        let geometry = &drawing.geometry;
        let nodes = geometry
            .get("nodes")
            .and_then(Value::as_array)
            .ok_or("missing nodes")?;
        let paths = geometry
            .get("paths")
            .and_then(Value::as_array)
            .ok_or("missing paths")?;
        assert_eq!(nodes.len(), view.nodes.len());
        assert_eq!(paths.len(), view.edges.len());
        for node in &view.nodes {
            let item = nodes
                .iter()
                .find(|n| n.get("id").and_then(Value::as_str) == Some(&node.id))
                .ok_or("missing node")?;
            let bounds = item.get("bounds").ok_or("missing bounds")?;
            for key in ["x", "y", "width", "height"] {
                let value = bounds
                    .get(key)
                    .and_then(Value::as_u64)
                    .ok_or("missing bound")?;
                assert_eq!(value % 400, 0, "{kind} {} {key}", node.id);
            }
            let start = format!("data-node=\"{}\"", node.id);
            let (_, rest) = svg.split_once(&start).ok_or("missing node link")?;
            let (group, _) = rest.split_once("</a>").ok_or("unclosed node link")?;
            assert!(group.contains("class=\"rgd-name\""));
        }
        for edge in &view.edges {
            assert!(svg.contains(&format!("data-edge=\"{}\"", edge.id)));
            let path = paths
                .iter()
                .find(|p| p.get("id").and_then(Value::as_str) == Some(&edge.id))
                .ok_or("missing edge path")?;
            if kind == "sankey" {
                check_ribbon(path)?;
            } else {
                let points = path
                    .pointer("/data/points")
                    .and_then(Value::as_array)
                    .ok_or("missing path points")?;
                assert!(points.len() >= 2);
                for [a, b] in points.array_windows() {
                    assert!(a.get("x") == b.get("x") || a.get("y") == b.get("y"));
                }
            }
        }
        let html = String::from_utf8(render_fragment(
            &bytes,
            "sample",
            None,
            &limits,
            &NeverCancel,
        )?)?;
        for word in match kind {
            "sequence" => vec!["ALT [cache valid]", "Asynchronous message", "-open)"],
            "steps" => vec!["Step 03 of 4"],
            "layer_stack" => vec!["Abstraction", "Layer L3"],
            "packet_structure" => vec!["Bits 32–32 / 1b", "64–95 / 32b"],
            "requirement_traceability" => vec!["No verification", "No linked element"],
            "schedule_network" => vec![
                "PROJECT FINISH 1.875 h",
                "DUR 0.875, ES 0.125, EF 1, LS 0.75, LF 1.625, TF 0.625, FLOAT",
                "Critical dependency",
            ],
            "sankey" => vec![
                "in 80 records, out 72 records",
                "in 120 records, out 0 records",
            ],
            "timing_diagram" => vec!["200–500 us Blocked (Wait for bus)", "DEADLINE"],
            "fault_tree" => vec!["Voting gate, at least 2 of 3", "AND gate", "OR gate"],
            _ => unreachable!(),
        } {
            assert!(html.contains(word), "{kind} lacks {word}");
        }
    }
    Ok(())
}

#[test]
fn engineering_admission_refuses_gaps_wrong_graphs_and_irrelevant_fields() -> TestResult {
    for (kind, at, value) in [
        (
            "sequence",
            "/layout/fragments/0/regions/1/end_message",
            json!(8),
        ),
        (
            "sequence",
            "/layout/fragments/0/regions/1/start_message",
            json!(3),
        ),
        ("sequence", "/edges/0/deactivate", json!(true)),
        ("sequence", "/edges/0/quantity", json!("1")),
        ("steps", "/nodes/1/data/number", json!("01")),
        (
            "steps",
            "/edges",
            json!([{"id":"skip","from":"zero","to":"fit"}]),
        ),
        (
            "layer_stack",
            "/edges",
            json!([{"id":"jump","from":"band-1","to":"band-3"}]),
        ),
        ("packet_structure", "/nodes/1/data/bit_offset", json!(3)),
        ("packet_structure", "/nodes/1/data/bit_offset", json!(5)),
        ("packet_structure", "/nodes/3/data/bit_width", json!(17)),
        ("packet_structure", "/nodes/9/data/bit_width", json!(31)),
        ("packet_structure", "/nodes/0/data/bit_width", json!(0)),
        (
            "requirement_traceability",
            "/nodes/1/data/verified_by_label",
            json!("No ID"),
        ),
        ("schedule_network", "/edges/0/from", json!("D")),
        (
            "schedule_network",
            "/nodes/1/data/duration",
            json!("0.0001"),
        ),
        ("schedule_network", "/nodes/1/data/duration", json!("000")),
        ("schedule_network", "/edges/0/message_kind", json!("sync")),
        ("sankey", "/edges/0/quantity", json!("1e9999")),
        ("sankey", "/edges/0/quantity", json!("0")),
        ("sankey", "/edges/1/quantity", Value::Null),
        ("sankey", "/edges/1/to", json!("frames")),
        ("sankey", "/nodes/0/stage", json!("missing")),
        (
            "timing_diagram",
            "/nodes/0/data/segments/1/until",
            json!(100),
        ),
        (
            "timing_diagram",
            "/nodes/0/data/segments/2/until",
            json!(999),
        ),
        ("timing_diagram", "/layout/markers/0/at", json!(1001)),
        ("fault_tree", "/layout/top_event", json!("vote")),
        ("fault_tree", "/nodes/3/data/gate", json!({"kind":"and"})),
        ("fault_tree", "/nodes/1/data/gate/of", json!(2)),
        ("fault_tree", "/edges/1/to", json!("miss")),
    ] {
        let mut book = example(kind)?;
        let (prefix, key) = at.rsplit_once('/').ok_or("bad example path")?;
        fixture_object(&mut book, &format!("/views/0{prefix}"))?.insert(key.into(), value);
        let err = decode(
            &serde_json::to_vec(&book)?,
            &Limits::bounded(),
            &NeverCancel,
        )
        .err()
        .ok_or_else(|| format!("{kind} admitted {at}"))?;
        assert_eq!(err.disposition, Disposition::InvalidInput, "{kind} {at}");
    }
    Ok(())
}

#[test]
fn step_numbers_have_their_own_box_and_a_sixteen_pixel_gutter() -> TestResult {
    for direction in ["right", "down"] {
        let mut data = example("steps")?;
        fixture_object(&mut data, "/views/0/layout")?.insert("direction".into(), json!(direction));
        let html = render_fragment(
            &serde_json::to_vec(&data)?,
            "procedure",
            None,
            &Limits::bounded(),
            &NeverCancel,
        )?;
        let dom = crate::html::parse(
            &html,
            "steps",
            &ParsePolicy::document_recovery(),
            &Limits::bounded(),
            &NeverCancel,
        )?;
        let mut boxes = Vec::new();
        visit(dom.tree(), &mut |node| {
            if attribute(node, "data-role") == Some("bounds") {
                boxes.push(
                    ["x", "y", "width", "height"]
                        .map(|key| attribute(node, key)?.parse::<u32>().ok()),
                );
            }
        });
        assert_eq!(boxes.len(), 8);
        let first = boxes.first().ok_or("missing steps")?;
        for [number, body] in boxes.as_chunks().0 {
            let [Some(x), Some(y), Some(w), Some(h)] = *number else {
                return Err("invalid number bounds".into());
            };
            assert_eq!(w, 56);
            let [Some(left), Some(top), Some(_), Some(height)] = *body else {
                return Err("invalid body bounds".into());
            };
            assert_eq!((left, top, height), (x + w + 16, y, h));
            if direction == "down" {
                assert_eq!(Some(x), first[0]);
            } else {
                assert_eq!(Some(y), first[1]);
            }
        }
    }
    Ok(())
}

#[test]
fn vertical_steps_keep_the_return_loop_and_packet_limits_are_layout_specific() -> TestResult {
    let mut steps = example("steps")?;
    fixture_object(&mut steps, "/views/0/layout")?.insert("direction".into(), json!("down"));
    fixture_object(&mut steps, "/views/0")?.insert(
        "edges".into(),
        json!([
            {"id":"a","from":"zero","to":"sample"},
            {"id":"b","from":"sample","to":"fit"},
            {"id":"c","from":"fit","to":"check"},
            {"id":"again","from":"check","to":"zero"}
        ]),
    );
    let html = String::from_utf8(render_fragment(
        &serde_json::to_vec(&steps)?,
        "steps",
        None,
        &Limits::bounded(),
        &NeverCancel,
    )?)?;
    assert!(html.contains("width=\"56\""));
    assert!(html.contains("data-edge=\"again\""));
    let mut packet = example("packet_structure")?;
    fixture_object(&mut packet, "/views/0/layout")?.insert("bits_per_row".into(), json!(64));
    let fields = (0..16)
        .rev()
        .map(|i| {
            json!({
                "id":format!("f{i}"),"label":"Flag",
                "data":{"kind":"bit_field","bit_offset":i*4,"bit_width":4}
            })
        })
        .collect();
    fixture_object(&mut packet, "/views/0")?.insert("nodes".into(), Value::Array(fields));
    let schema: Value = serde_json::from_slice(DATA_SCHEMA)?;
    conforms(&schema, &schema, &packet, "packet")?;
    let bytes = serde_json::to_vec(&packet)?;
    let html = String::from_utf8(render_fragment(
        &bytes,
        "bits",
        None,
        &Limits::bounded(),
        &NeverCancel,
    )?)?;
    assert!(html.contains("60–63 / 4b"));
    fixture_object(&mut packet, "/views/0")?.insert("size".into(), json!("doc_inline"));
    fixture_object(&mut packet, "/views/0/nodes/0")?.insert(
        "label".into(),
        json!("Long field name that needs a wider grid"),
    );
    assert!(
        decode(
            &serde_json::to_vec(&packet)?,
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
    Ok(())
}
