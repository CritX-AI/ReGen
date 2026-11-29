// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::html::{DomNode, NodeValue, ParsePolicy};
use regen_core::{NeverCancel, contracts::Disposition};
use serde_json::{Value, json};
use std::cell::Cell;
fn example() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../../examples/exploration/reading.json"
    ))
    .unwrap()
}
fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}
fn node(id: &str, kind: &str, next: &[&str]) -> Value {
    json!({"id":id,"title":id,"kind":kind,"narrative":"Authored narrative","consequence":"Authored consequence","gap":"Not established","mitigation":"Proposed only","risk":{"hazard":"H","exposure":"X","barrier":"B","evidence":"E"},"options":next.iter().enumerate().map(|(i,next)| json!({"id":format!("choice-{i}"),"label":format!("Visit {next}"),"next":next,"kind":"recover"})).collect::<Vec<_>>()})
}
fn graph() -> Value {
    let mut value = example();
    value["investigation"] = json!({"title":"Investigation","intro":"Teaching only","start":"start","nodes":[node("debrief","debrief",&["start"]),node("start","decision",&["retry","debrief"]),node("retry","gap",&["start"])]});
    value
}
fn with_scene(svg: &str) -> Value {
    let mut value = example();
    value["scene"] = json!({"label":"Synthetic geometry, not measurement","width":100,"height":60,"svg":svg,"source":{"path":"illustrations/scene.svg","bytes":svg.len(),"sha256":regen_core::sha256(svg.as_bytes())},"phases":[{"id":"normal","label":"Normal"},{"id":"changed","label":"Changed"}],"anchors":[{"id":"part","label":"Part","point":[50,30],"crop":[20,10,60,40],"states":[{"phase":"normal","title":"Normal record","body":"Illustrative","observation":"Reported normal","uncertainty":"No physical measurement"},{"phase":"changed","title":"Changed record","body":"Illustrative","observation":"Reported change","uncertainty":"Cause unknown"}]}]});
    value["moments"][0]["phase"] = json!("normal");
    value["moments"][0]["anchor"] = json!("part");
    value
}
const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60"><defs><g id="shape"><rect width="10" height="10" fill="#123456"/></g></defs><g data-phase="normal"><use href="#shape" x="50" y="30"/></g><g data-phase="changed" style="display:none"><circle cx="50" cy="30" r="5"/></g></svg>"##;
fn refuse(value: &Value) {
    assert!(decode(&bytes(value), &Limits::bounded(), &NeverCancel).is_err());
}
fn technical(value: &mut Value, href: &str) -> bool {
    match value
        .pointer_mut("/moments/0")
        .and_then(Value::as_object_mut)
    {
        Some(moment) => moment
            .insert("technical".into(), json!({"label":"Technical","href":href}))
            .is_none(),
        None => false,
    }
}
fn attribute<'a>(node: &'a DomNode, name: &str) -> Option<&'a str> {
    if let NodeValue::Element { attributes, .. } = &node.value {
        attributes
            .iter()
            .find(|(_, n, _)| n == name)
            .map(|(_, _, v)| v.as_str())
    } else {
        None
    }
}
fn visit(node: &DomNode, action: &mut impl FnMut(&DomNode)) {
    action(node);
    for child in &node.children {
        visit(child, action);
    }
}
#[test]
fn cyclic_investigation_preserves_every_node_and_choice_and_declared_start() {
    let value = graph();
    let limits = Limits::bounded();
    let rendered = render_fragment(&bytes(&value), "scope", &limits, &NeverCancel).unwrap();
    let document = crate::html::parse(
        &rendered,
        "fragment",
        &ParsePolicy::document_recovery(),
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let mut nodes = BTreeSet::new();
    let mut choices = 0;
    let mut starts = 0;
    visit(document.tree(), &mut |node| {
        if attribute(node, "data-rge-node").is_some() {
            assert!(
                nodes.insert(attribute(node, "id").unwrap().to_owned()),
                "each investigation node must occur exactly once"
            );
        }
        if attribute(node, "data-rge-go") == Some("node") {
            choices += 1;
        }
        if attribute(node, "data-rge-start") == Some("scope-node-start") {
            starts += 1;
        }
    });
    assert_eq!(
        nodes,
        BTreeSet::from([
            "scope-node-start".into(),
            "scope-node-retry".into(),
            "scope-node-debrief".into()
        ])
    );
    assert_eq!(choices, 5);
    assert_eq!(starts, 1);
}
#[test]
fn rejects_unreachable_nodes_and_closed_cycles_without_debrief_exit() {
    let mut value = graph();
    value["investigation"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(node("orphan", "debrief", &[]));
    refuse(&value);
    let mut value = graph();
    value["investigation"]["nodes"][1]["options"] =
        json!([{"id":"loop","label":"Loop","next":"retry","kind":"recover"}]);
    refuse(&value);
    let mut value = graph();
    value["investigation"]["nodes"][0]["kind"] = json!("checkpoint");
    refuse(&value);
    let mut value = graph();
    value["investigation"]["start"] = json!("missing");
    refuse(&value);
}
#[test]
fn refuses_unknown_keys_duplicate_keys_null_and_invalid_population_references() {
    let mut value = example();
    value["extra"] = json!(true);
    refuse(&value);
    let mut value = example();
    value["scene"] = Value::Null;
    refuse(&value);
    let mut value = example();
    value["moments"][0]["exercise"] = json!("missing");
    refuse(&value);
    let mut value = example();
    let duplicate = value["moments"][0].clone();
    value["moments"].as_array_mut().unwrap().push(duplicate);
    refuse(&value);
    let source = String::from_utf8(bytes(&example())).unwrap().replacen(
        "\"id\":",
        "\"id\":\"duplicate\",\"id\":",
        1,
    );
    assert!(decode(source.as_bytes(), &Limits::bounded(), &NeverCancel).is_err());
}
#[test]
fn links_are_closed_and_authored_text_stays_text() {
    for href in [
        "javascript:alert(1)",
        "data:text/html,x",
        "//example.org/x",
        "https://user:password@example.org/",
        "https://example.org/\nscript",
        "\\evil.test/x",
        "blob:https://example.org/reference",
    ] {
        let mut value = example();
        assert!(technical(&mut value, href));
        refuse(&value);
    }
    for (href, message) in [
        (
            format!("{}https://example.org/reference", "blob:".repeat(400)),
            "only same-site relative/fragment and https links are allowed",
        ),
        (
            format!("{}https://example.org/reference", "blob:".repeat(404)),
            "unsafe technical link",
        ),
    ] {
        let mut value = example();
        assert!(technical(&mut value, &href));
        assert_eq!(
            decode(&bytes(&value), &Limits::bounded(), &NeverCancel)
                .err()
                .map(|error| (error.code, error.disposition, error.message)),
            Some(("exploration", Disposition::InvalidInput, message.to_owned()))
        );
    }
    for href in [
        "#detail",
        "../system/index.html",
        "system/index.html",
        "/guide/index.html",
        "https://example.org/reference",
        "https://regen.invalid/guide/reference",
    ] {
        let mut value = example();
        assert!(technical(&mut value, href));
        assert!(decode(&bytes(&value), &Limits::bounded(), &NeverCancel).is_ok());
    }
    let mut value = example();
    value["moments"][0]["brief"] = json!("<script>not executable</script>");
    let rendered =
        render_fragment(&bytes(&value), "scope", &Limits::bounded(), &NeverCancel).unwrap();
    let document = crate::html::parse(
        &rendered,
        "fragment",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    visit(document.tree(), &mut |node| {
        if let NodeValue::Element { local, .. } = &node.value {
            assert_ne!(local, "script");
        }
    });
}
#[test]
fn static_scene_is_byte_bound_passive_and_phase_complete() {
    let value = with_scene(SVG);
    let limits = Limits::bounded();
    let rendered = render_fragment(&bytes(&value), "scope", &limits, &NeverCancel).unwrap();
    let document = crate::html::parse(
        &rendered,
        "fragment",
        &ParsePolicy::document_recovery(),
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let mut images = 0;
    let mut states = 0;
    visit(document.tree(), &mut |node| {
        if let NodeValue::Element { local, .. } = &node.value {
            assert!(!matches!(
                local.as_str(),
                "svg" | "script" | "style" | "object" | "iframe"
            ));
            if local == "img" {
                images += 1;
                image_uri(attribute(node, "src").unwrap(), &limits, &NeverCancel).unwrap();
            }
            if attribute(node, "data-rge-state").is_some() {
                states += 1;
            }
        }
    });
    assert_eq!(images, 3);
    assert_eq!(states, 2);
    let mut bad = value.clone();
    bad["scene"]["source"]["sha256"] = json!("0".repeat(64));
    refuse(&bad);
    let mut bad = value.clone();
    bad["scene"]["width"] = json!(101);
    refuse(&bad);
    let mut bad = value.clone();
    bad["scene"]["anchors"][0]["crop"] = json!([80, 10, 60, 40]);
    refuse(&bad);
    let mut bad = value.clone();
    bad["scene"]["anchors"][0]["states"]
        .as_array_mut()
        .unwrap()
        .pop();
    refuse(&bad);
    let mut bad = value;
    bad["scene"]["source"]["path"] = json!("../escape.svg");
    refuse(&bad);
}
#[test]
fn rejects_active_external_and_expanding_svg_even_with_matching_digests() {
    for svg in [
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60"><script>alert(1)</script></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60" onload="alert(1)"></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60"><use href="https://example.org/x.svg#x"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60"><style>@import 'https://example.org/x.css';</style></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60"><rect fill="url(https://example.org/x)"/></svg>"#,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60"><g id="loop"><use href="#loop"/></g></svg>"##,
    ] {
        refuse(&with_scene(svg));
    }
}
struct Countdown(Cell<usize>);
impl Cancellation for Countdown {
    fn is_cancelled(&self) -> bool {
        let value = self.0.get();
        self.0.set(value.saturating_sub(1));
        value == 0
    }
}
struct Counter(Cell<usize>);
impl Cancellation for Counter {
    fn is_cancelled(&self) -> bool {
        self.0.set(self.0.get() + 1);
        false
    }
}
#[test]
fn cancellation_and_limits_never_return_partial_fragments() {
    let source = bytes(&with_scene(SVG));
    for remaining in [0, 10, 100] {
        let error = render_fragment(
            &source,
            "scope",
            &Limits::bounded(),
            &Countdown(Cell::new(remaining)),
        )
        .unwrap_err();
        assert_eq!(error.disposition, Disposition::Cancelled);
    }
    let counter = Counter(Cell::new(0));
    decode(&source, &Limits::bounded(), &counter).unwrap();
    let late = Countdown(Cell::new(counter.0.get() + 10));
    assert_eq!(
        render_fragment(&source, "scope", &Limits::bounded(), &late)
            .unwrap_err()
            .disposition,
        Disposition::Cancelled
    );
    let mut limits = Limits::bounded();
    limits.output_bytes = 64;
    assert_eq!(
        render_fragment(&source, "scope", &limits, &NeverCancel)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    let mut limits = Limits::bounded();
    limits.control_bytes = 64;
    assert_eq!(
        render_fragment(&source, "scope", &limits, &NeverCancel)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    let mut value = graph();
    value["investigation"]["nodes"][1]["options"] = json!(
        (0..5)
            .map(|i| json!({"id":format!("x-{i}"),"label":"Go","next":"debrief","kind":"recover"}))
            .collect::<Vec<_>>()
    );
    refuse(&value);
}
#[test]
fn role_scenes_need_no_invented_phase_or_crop_and_feedback_is_complete() {
    let mut value = with_scene(SVG);
    value["scene"]["phases"] = json!([]);
    value["scene"]["anchors"] = json!([]);
    value["moments"][0].as_object_mut().unwrap().remove("phase");
    value["moments"][0]
        .as_object_mut()
        .unwrap()
        .remove("anchor");
    let rendered =
        render_fragment(&bytes(&value), "role", &Limits::bounded(), &NeverCancel).unwrap();
    let document = crate::html::parse(
        &rendered,
        "fragment",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let mut answers = 0;
    visit(document.tree(), &mut |node| {
        if attribute(node, "class") == Some("rge-answer") {
            answers += 1;
        }
    });
    assert_eq!(answers, 2);
}

#[test]
fn authored_points_and_qualitative_layers_are_native_and_reference_closed() {
    let svg = SVG.replace("</svg>", "<g data-risk-layer=\"risk\" style=\"display:none\"><rect width=\"20\" height=\"10\"/></g></svg>");
    let mut value = with_scene(&svg);
    value["scene"]["layers"] = json!([{"id":"risk","label":"Qualitative risk pathway"}]);
    value["moments"][0]["layer"] = json!("risk");
    value["investigation"] = graph()["investigation"].clone();
    value["investigation"]["nodes"][1]["layer"] = json!("risk");
    let limits = Limits::bounded();
    let rendered = render_fragment(&bytes(&value), "scope", &limits, &NeverCancel).unwrap();
    let document = crate::html::parse(
        &rendered,
        "fragment",
        &ParsePolicy::document_recovery(),
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let mut points = 0;
    let mut layers = 0;
    visit(document.tree(), &mut |node| {
        if let Some(point) = attribute(node, "data-rge-point") {
            points += 1;
            assert_eq!(point, "50 30");
            assert_eq!(attribute(node, "href"), Some("#scope-anchor-part"));
            assert_eq!(attribute(node, "style"), Some("left:50%;top:50%"));
        }
        if attribute(node, "data-rge-layer") == Some("risk") {
            layers += 1;
        }
        if let NodeValue::Element { local, .. } = &node.value
            && local == "img"
        {
            image_uri(attribute(node, "src").unwrap(), &limits, &NeverCancel).unwrap();
        }
    });
    assert_eq!(points, 1);
    assert_eq!(layers, 1);
    let mut bad = value.clone();
    bad["moments"][0]["layer"] = json!("missing");
    refuse(&bad);
    let mut bad = value.clone();
    bad["investigation"]["nodes"][1]["layer"] = json!("missing");
    refuse(&bad);
    let mut bad = value;
    bad["scene"]["layers"] = json!(
        (0..17)
            .map(|i| json!({"id":format!("layer-{i}"),"label":"Layer"}))
            .collect::<Vec<_>>()
    );
    refuse(&bad);
}

#[test]
fn embedded_image_resource_gate_rejects_other_encodings_and_active_svg() {
    for uri in [
        "data:text/html,%3Cscript%3E",
        "data:image/svg+xml;base64,PHN2Zz4=",
        "data:image/svg+xml,%",
        "data:image/svg+xml,<svg/>",
    ] {
        assert!(image_uri(uri, &Limits::bounded(), &NeverCancel).is_err());
    }
    let active = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60"><script>alert(1)</script></svg>"#;
    let uri = format!(
        "data:image/svg+xml,{}",
        active
            .bytes()
            .map(|byte| format!("%{byte:02X}"))
            .collect::<String>()
    );
    assert!(image_uri(&uri, &Limits::bounded(), &NeverCancel).is_err());
}

#[test]
fn original_svg_must_be_xml_with_exact_namespaces_spelling_and_structure() {
    for svg in [
        SVG.replacen("http://www.w3.org/2000/svg", "urn:not-svg", 1),
        SVG.replace("xmlns=\"http://www.w3.org/2000/svg\"", ""),
        SVG.replace("viewBox=\"0 0 100 60\"", "viewBox=0"),
        SVG.replace("viewBox=", "VIEWBOX="),
        SVG.replace(
            "<rect width=\"10\" height=\"10\" fill=\"#123456\"/>",
            "<rect></circle>",
        ),
        SVG.replace("</svg>", "<text>&nbsp;</text></svg>"),
        SVG.replace("</svg>", "<text>&#x0;</text></svg>"),
        SVG.replace("</svg>", "<text>&#+65;</text></svg>"),
        SVG.replace("</svg>", "<text>unescaped & text</text></svg>"),
        SVG.replace("</svg>", "<g xmlns=\"urn:foreign\"/></svg>"),
        SVG.replace("href=\"#shape\"", "xlink:href=\"#shape\""),
        SVG.replace("</svg>", "</svg><g/>"),
    ] {
        refuse(&with_scene(&svg));
    }
    let svg = SVG.replace(
        "<defs>",
        "<style>.café{fill:#123456}</style><text>&amp;&#65;&#x41;&apos;</text><defs>",
    );
    decode(&bytes(&with_scene(&svg)), &Limits::bounded(), &NeverCancel).unwrap();
}

#[test]
fn href_namespace_precedence_cannot_bypass_expansion_admission() {
    let xlink = SVG
        .replacen(
            "<svg ",
            "<svg xmlns:xlink=\"http://www.w3.org/1999/xlink\" ",
            1,
        )
        .replace("<defs>", "<defs><g id=\"other\"><circle r=\"1\"/></g>");
    let single = xlink.replace("href=\"#shape\"", "xlink:href=\"#shape\"");
    decode(
        &bytes(&with_scene(&single)),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    for attributes in [
        "xlink:href=\"#shape\" href=\"#other\"",
        "href=\"#other\" xlink:href=\"#shape\"",
        "href=\"#shape\" xlink:href=\"#shape\"",
    ] {
        let dual = xlink.replace("href=\"#shape\"", attributes);
        refuse(&with_scene(&dual));
    }
}

#[test]
fn source_display_priority_cannot_override_phase_or_layer_selection() {
    for declaration in [
        "display:none!important",
        "/* note */ display : none ! important",
        "DISPLAY: inline !/**/IMPORTANT",
    ] {
        let svg = SVG.replace("display:none", declaration);
        refuse(&with_scene(&svg));
        let svg = SVG.replace(
            "</svg>",
            &format!("<style>g{{{declaration}}}</style></svg>"),
        );
        refuse(&with_scene(&svg));
    }
    let rendered = render_fragment(
        &bytes(&with_scene(SVG)),
        "scope",
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let document = crate::html::parse(
        &rendered,
        "fragment",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    visit(document.tree(), &mut |node| {
        if let Some(uri) = attribute(node, "src") {
            image_uri(uri, &Limits::bounded(), &NeverCancel).unwrap();
        }
    });
}

#[test]
fn comma_viewbox_and_square_intrinsic_canvas_keep_authored_shallow_crop() {
    let value: Value = serde_json::from_slice(include_bytes!(
        "../../../../examples/exploration/viewport.json"
    ))
    .unwrap();
    let fragment =
        render_fragment(&bytes(&value), "scope", &Limits::bounded(), &NeverCancel).unwrap();
    let document = crate::html::parse(
        &fragment,
        "fragment",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let mut crops = 0;
    visit(document.tree(), &mut |node| {
        if let Some(crop) = attribute(node, "data-rge-crop") {
            assert_eq!(crop, "0 0 100 25");
            crops += 1;
        }
        if let Some(point) = attribute(node, "data-rge-point") {
            assert_eq!(point, "25 0");
        }
    });
    assert_eq!(crops, 1);
}

#[test]
fn reader_context_keeps_scene_image_boundary_and_exact_source_identity() {
    let source = bytes(&with_scene(SVG));
    let context: crate::viewport::Context = serde_json::from_str(r#"{"defaults":{"labels":"compact","inspector":false},"views":{"scene":{"minimap":true,"expanded":true}}}"#).unwrap();
    let fragment = render_fragment_with_context(
        &source,
        "reader",
        &context,
        2,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let document = crate::html::parse(
        &fragment,
        "fragment",
        &ParsePolicy::document_recovery(),
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap();
    let mut images = 0;
    let mut options = 0;
    let mut headings = BTreeSet::new();
    visit(document.tree(), &mut |node| {
        if let NodeValue::Element { local, .. } = &node.value {
            assert_ne!(local, "svg");
            if attribute(node, "data-rge-heading").is_some() {
                headings.insert(local.strip_prefix('h').unwrap().parse::<u8>().unwrap());
            }
        }
        if let Some(uri) = attribute(node, "src") {
            image_uri(uri, &Limits::bounded(), &NeverCancel).unwrap();
            images += 1;
        }
        if let Some(value) = attribute(node, "data-rgv-options") {
            let value: Value = serde_json::from_str(value).unwrap();
            assert_eq!(value["labels"], "compact");
            assert_eq!(value["expanded"], true);
            assert_eq!(value["inspector"], false);
            options += 1;
        }
    });
    assert!(images > 0);
    assert_eq!(options, 1);
    assert_eq!(headings, BTreeSet::from([2u8, 3, 4]));
    for level in [0, 5, u8::MAX] {
        assert!(
            render_fragment_with_context(
                &source,
                "reader",
                &context,
                level,
                &Limits::bounded(),
                &NeverCancel
            )
            .is_err()
        );
    }
    assert!(
        String::from_utf8(fragment)
            .unwrap()
            .contains(&regen_core::sha256(SVG.as_bytes()))
    );
    let invalid: crate::viewport::Context =
        serde_json::from_str(r#"{"views":{"absent":{}}}"#).unwrap();
    assert!(
        render_fragment_with_context(
            &source,
            "reader",
            &invalid,
            2,
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
}
