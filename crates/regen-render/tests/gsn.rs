// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "diagram")]
#![expect(
    clippy::indexing_slicing,
    reason = "J-TEST: select and mutate known fields of the fixed JSON cases and their expected projections"
)]
use regen_core::{NeverCancel, contracts::Limits, sha256};
use regen_render::diagram::gsn::{self, Projection};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Checked = Result<(), Box<dyn std::error::Error>>;
type Sources = BTreeMap<String, Vec<u8>>;
const SENSOR: &[u8] = include_bytes!("../../../examples/diagrams/gsn/sensor.json");

fn argument(id: &str, children: &[&str]) -> Value {
    let mut nodes = vec![
        json!({"id":"G1","kind":"goal","statement":"Same claim","claim_kind":"design_goal","status":if children.is_empty(){"not_run"}else{"supported"},"undeveloped":children.is_empty(),"uninstantiated":false}),
    ];
    let mut links = Vec::new();
    let mut modules = Vec::new();
    for child in children {
        modules.push(json!({"id":child,"title":child}));
        nodes.push(json!({"id":child,"kind":"module","statement":"Read the argument","away":{"module":child},"status":"supported","undeveloped":false,"uninstantiated":false}));
        links
            .push(json!({"id":format!("to-{child}"),"kind":"supported_by","from":"G1","to":child}));
    }
    json!({"format":"critx.assurance-case/2","case":{"id":id,"root_goal":"G1","revision":{"number":1,"predecessor_sha256":null},"modules":modules,"title":"Recorder","subject":"Temperature"},"nodes":nodes,"links":links,"authority_boundary":{"domain_acceptance":false,"external_authority":false}})
}
fn inputs(docs: &[Value]) -> (Value, Sources) {
    let mut members = Vec::new();
    let mut sources = Sources::new();
    for doc in docs {
        let bytes = doc.to_string().into_bytes();
        let id = &doc["case"]["id"];
        let key = format!("{}/case.json", id.as_str().unwrap_or_default());
        members.push(json!({"id":id,"key":key,"byte_len":bytes.len(),"sha256":sha256(&bytes)}));
        sources.insert(key, bytes);
    }
    (
        json!({"format":"critx.assurance-set/1","root":"top","cases":members}),
        sources,
    )
}
fn render((set, sources): &(Value, Sources)) -> regen_core::Result<Projection> {
    gsn::transform(
        set.to_string().as_bytes(),
        sources,
        &Limits::bounded(),
        &NeverCancel,
    )
}
fn refused(input: &(Value, Sources), code: &str) {
    let error = render(input).err();
    assert_eq!(error.as_ref().map(|e| e.code), Some(code), "{error:?}");
}
fn product(p: &Projection, path: &str) -> Result<Value, Box<dyn std::error::Error>> {
    Ok(serde_json::from_slice(
        &p.rendered
            .products
            .iter()
            .find(|f| f.destination == path)
            .ok_or("missing product")?
            .bytes,
    )?)
}

fn map(p: &Projection) -> Result<&str, Box<dyn std::error::Error>> {
    let html = p
        .rendered
        .products
        .iter()
        .find(|f| f.destination == "index.html")
        .ok_or("page")?;
    Ok(std::str::from_utf8(&html.bytes)?
        .split_once("id=\"argument-map\"")
        .ok_or("map")?
        .1
        .split_once("</section>")
        .ok_or("map end")?
        .0)
}

fn attribute<'a>(markup: &'a str, key: &str) -> Result<&'a str, Box<dyn std::error::Error>> {
    Ok(markup
        .split_once(key)
        .ok_or("attribute")?
        .1
        .split_once('"')
        .ok_or("quote")?
        .0)
}

fn clear_routes(page: &str) -> Checked {
    let coordinates = |s: &str| -> Result<Vec<f64>, Box<dyn std::error::Error>> {
        s.split_whitespace()
            .map(|number| {
                let number = number.trim_start_matches(['M', 'L']);
                let value: f64 = number.parse()?;
                assert!(
                    value.is_finite()
                        && number
                            .split_once('.')
                            .is_none_or(|(_, digits)| digits.len() <= 2),
                    "{number}"
                );
                Ok(value)
            })
            .collect()
    };
    let mut boxes = Vec::new();
    for node in page.split("id=\"argument-map-node-").skip(1) {
        let bounds = coordinates(attribute(node, "data-map-box=\"")?)?;
        let circle = node
            .split_once("</a>")
            .ok_or("symbol")?
            .0
            .contains("<ellipse")
            && (bounds[2] - bounds[3]).abs() <= 18.02;
        boxes.push((node.split_once('"').ok_or("id")?.0, bounds, circle));
    }
    assert!(boxes.len() >= 2, "route needs a source and target");
    let mut support = Vec::new();
    let mut other = Vec::new();
    for link in page.split("data-map-link=\"").skip(1) {
        let from = attribute(link, "data-from=\"")?;
        let to = attribute(link, "data-to=\"")?;
        let points = coordinates(attribute(link, "<path d=\"")?)?;
        for (i, p) in points.windows(4).step_by(2).enumerate() {
            assert!((p[0] - p[2]).abs() < 0.01 || (p[1] - p[3]).abs() < 0.01);
            let segment = [
                p[0].min(p[2]),
                p[1].min(p[3]),
                p[0].max(p[2]),
                p[1].max(p[3]),
            ];
            if link.starts_with("supported_by\"") {
                support.push(segment);
            } else {
                other.push(segment);
            }
            for (id, b, circle) in &boxes {
                let terminal = (*id == from && i == 0) || (*id == to && 2 * i + 4 == points.len());
                if *circle && terminal {
                    // A side port can project far inside a large circle's box.
                    // The nearest point on the leg must be on the circumference.
                    let radius = b[2] / 2.0;
                    let (x, y) = (b[0] + radius, b[1] + radius);
                    let distance = (x - x.clamp(segment[0], segment[2]))
                        .hypot(y - y.clamp(segment[1], segment[3]));
                    assert!((distance - radius).abs() < 0.03, "{id} {p:?}");
                    continue;
                }
                let inset = if terminal { 18.02 } else { 0.02 };
                assert!(
                    p[0].max(p[2]) <= b[0] + inset
                        || p[0].min(p[2]) >= b[0] + b[2] - inset
                        || p[1].max(p[3]) <= b[1] + inset
                        || p[1].min(p[3]) >= b[1] + b[3] - inset,
                    "{from} to {to} cuts {id} {b:?} at {p:?}"
                );
            }
        }
    }
    for a in support {
        for b in &other {
            for (axis, along) in [(0, 1), (1, 0)] {
                if (a[axis] - b[axis]).abs() < 0.01
                    && (a[axis + 2] - b[axis + 2]).abs() < 0.01
                    && (a[axis] - a[axis + 2]).abs() < 0.01
                {
                    assert!(
                        a[along + 2].min(b[along + 2]) <= a[along].max(b[along]) + 0.01,
                        "support {a:?} overpainted by {b:?}"
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_shared_open_leaf_remains_one_argument_with_two_incoming_routes() -> Checked {
    let docs = [
        argument("left", &["leaf"]),
        argument("top", &["left", "right"]),
        argument("right", &["leaf"]),
        argument("leaf", &[]),
    ];
    let projection = render(&inputs(&docs))?;
    let book = product(&projection, "diagram-data.json")?;
    let trace: Value = serde_json::from_slice(&projection.trace)?;
    assert_eq!(
        trace["totals"],
        json!({"cases":4,"nodes":8,"links":4,"cross_references":4,"views":4,"gaps":6,"omitted":0})
    );
    let views = book["views"].as_array().ok_or("views")?;
    let child = |id: &str| {
        views
            .iter()
            .find(|v| v["id"] == id)
            .map(|v| &v["nodes"][1]["child"])
    };
    assert_eq!(child("left-v1"), Some(&json!("leaf-v1")));
    assert_eq!(child("right-v1"), Some(&json!("leaf-v1")));
    assert_eq!(book["root"], "top-v1");
    let leaf = trace["cases"]
        .as_array()
        .ok_or("cases")?
        .iter()
        .find(|m| m["source"]["id"] == "leaf")
        .ok_or("leaf")?;
    assert_eq!(leaf["mapping"]["nodes"][0]["status"], "not_run");
    assert_eq!(leaf["mapping"]["gaps"][1]["reason"], "develop_support");
    let html = std::str::from_utf8(
        &projection
            .rendered
            .products
            .iter()
            .find(|f| f.destination == "index.html")
            .ok_or("page")?
            .bytes,
    )?;
    clear_routes(map(&projection)?)?;
    assert_eq!(html.matches("data-case-node=\"leaf:G1\"").count(), 1);
    assert_eq!(html.matches("id=\"argument-map-node-leaf:G1\"").count(), 1);
    let page = map(&projection)?;
    for (case, expected) in [
        ("top", "left right"),
        ("left", "leaf"),
        ("right", "leaf"),
        ("leaf", ""),
    ] {
        let heading = page
            .split_once(&format!("data-map-heading=\"{case}\""))
            .ok_or("heading")?
            .1;
        assert_eq!(
            attribute(heading, "href=\"")?,
            format!("#argument-map-case-{case}")
        );
        let zone = page
            .split_once(&format!("data-map-case=\"{case}\""))
            .ok_or("case")?
            .1;
        assert_eq!(attribute(zone, "data-map-children=\"")?.trim(), expected);
        let world = attribute(zone, "data-map-world=\"")?
            .split_whitespace()
            .map(str::parse::<f64>)
            .collect::<Result<Vec<_>, _>>()?;
        for node in page
            .split("id=\"argument-map-node-")
            .skip(1)
            .filter(|n| n.starts_with(&format!("{case}:")))
        {
            assert_eq!(attribute(node, "data-map-owner=\"")?, case);
            let area = attribute(node, "data-local-box=\"")?
                .split_whitespace()
                .map(str::parse::<f64>)
                .collect::<Result<Vec<_>, _>>()?;
            assert!(area[0] >= 0.0 && area[1] >= 0.0);
            assert!(area[0] + area[2] <= world[2] && area[1] + area[3] <= world[3]);
        }
    }
    for origin in ["left:leaf", "right:leaf"] {
        assert!(html.contains(&format!(
            "data-map-link=\"join\" data-from=\"{origin}\" data-to=\"leaf:G1\""
        )));
    }
    assert!(html.contains("See leaf:G1"));
    assert!(
        html.contains("data-case-node=\"left:G1\"") && html.contains("data-case-node=\"right:G1\"")
    );
    Ok(())
}

#[test]
fn stale_citations_are_retained_as_unchecked_and_a_nonroot_target_opens_its_goal() -> Checked {
    let mut sensor: Value = serde_json::from_slice(SENSOR)?;
    sensor["case"]["id"] = json!("top");
    sensor["nodes"][1]["evidence"]["sha256"] = json!(format!("sha256:{}", "0".repeat(64)));
    let singleton = render(&inputs(&[sensor.clone()]))?;
    let trace: Value = serde_json::from_slice(&singleton.trace)?;
    assert_eq!(trace["evidence"], "not_checked");
    assert_eq!(
        trace["cases"][0]["mapping"]["nodes"][1]["evidence"]["sha256"],
        format!("sha256:{}", "0".repeat(64))
    );
    assert_eq!(
        trace["cases"][0]["mapping"]["gaps"][1]["reason"],
        "check_cited_bytes"
    );
    sensor["case"]["id"] = json!("sensor");
    let mut top = argument("top", &["sensor"]);
    top["nodes"][1]["kind"] = json!("away_goal");
    top["nodes"][1]["away"]["goal"] = json!("G2");
    let projection = render(&inputs(&[top, sensor]))?;
    let book = product(&projection, "diagram-data.json")?;
    let html = std::str::from_utf8(
        &projection
            .rendered
            .products
            .iter()
            .find(|f| f.destination == "index.html")
            .ok_or("page")?
            .bytes,
    )?;
    for (kind, from, to) in [
        ("join", "top:sensor", "sensor:G2"),
        ("challenges", "sensor:G3", "sensor:L1"),
        ("confidence", "sensor:Sn1", "sensor:G2"),
    ] {
        assert!(html.contains(&format!(
            "data-map-link=\"{kind}\" data-from=\"{from}\" data-to=\"{to}\""
        )));
    }
    clear_routes(map(&projection)?)?;
    assert!(html.contains("id=\"argument-map-confidence-sensor:Sn1\""));
    assert_eq!(book["views"][0]["nodes"][1]["child"], "sensor-v2");
    assert_eq!(book["views"][2]["nodes"][0]["id"], "sensor:G2");
    Ok(())
}

fn branches(count: usize) -> Value {
    let mut doc = argument("top", &[]);
    let mut nodes = vec![doc["nodes"][0].clone()];
    nodes[0]["undeveloped"] = json!(false);
    let mut links = Vec::new();
    for i in 1..=count {
        nodes.push(json!({"id":format!("B{i}"),"kind":"goal","claim_kind":"design_goal","statement":"Branch","status":"planned","undeveloped":false,"uninstantiated":false}));
        nodes.push(json!({"id":format!("F{i}"),"kind":"goal","claim_kind":"design_goal","statement":"Leaf","status":"unknown","undeveloped":true,"uninstantiated":false}));
        links.push(
            json!({"id":format!("L{i}"),"kind":"supported_by","from":"G1","to":format!("B{i}")}),
        );
        links.push(json!({"id":format!("R{i}"),"kind":"supported_by","from":format!("B{i}"),"to":format!("F{i}")}));
    }
    doc["nodes"] = json!(nodes);
    doc["links"] = json!(links);
    doc
}

#[test]
fn away_goal_reaches_a_later_column_without_cutting_the_first() -> Checked {
    let mut top = argument("top", &["other"]);
    top["nodes"][1]["kind"] = json!("away_goal");
    top["nodes"][1]["away"]["goal"] = json!("B7");
    let mut other = branches(7);
    other["case"]["id"] = json!("other");
    let result = render(&inputs(&[top, other]))?;
    let page = map(&result)?;
    assert!(page.contains("data-from=\"top:other\" data-to=\"other:B7\""));
    clear_routes(page)
}

#[test]
fn developed_objection_uses_its_own_view_and_the_challenging_symbol() -> Checked {
    let mut doc = branches(2);
    // B1's development precedes B2's, where the objection is drawn.
    doc["links"][0] = json!({"id":"C","from":"B1","kind":"challenges","to":"B2"});
    let result = render(&inputs(&[doc]))?;
    let page = map(&result)?;
    let node = |id| {
        page.split_once(&format!("id=\"argument-map-node-{id}\""))
            .and_then(|(_, s)| s.split_once("</a>"))
            .map(|(s, _)| s)
            .ok_or("symbol")
    };
    let counter = node("B1")?;
    assert!(counter.contains("href=\"#argument-view-top-v2-node-B1\""));
    assert!(node("B2")?.contains("href=\"#argument-view-top-v3-node-B2\""));
    assert!(
        counter.contains(". Open challenge")
            && counter.contains("data-rgd-state=\"Open challenge\"")
    );
    assert_ne!(
        attribute(counter, "data-rgd-paint=\"")?,
        attribute(node("B2")?, "data-rgd-paint=\"")?
    );
    clear_routes(page)
}

#[test]
fn qualified_solution_keeps_its_circle_and_claim_strip() -> Checked {
    let case = "i".repeat(63);
    let id = "i".repeat(63);
    let mut sensor: Value = serde_json::from_slice(SENSOR)?;
    sensor["case"]["id"] = json!(case);
    sensor["nodes"][1]["id"] = json!(id);
    sensor["links"][0]["to"] = json!(id);
    for i in 0..3 {
        let mut counter = sensor["nodes"][1].clone();
        counter
            .as_object_mut()
            .ok_or("solution")?
            .remove("claim_point");
        counter["id"] = json!(format!("counter{i}"));
        sensor["links"].as_array_mut().ok_or("links")?.push(json!({
            "id":format!("attack{i}"),"kind":"challenges","from":counter["id"],"to":id
        }));
        sensor["nodes"].as_array_mut().ok_or("nodes")?.push(counter);
    }
    let mut top = argument("top", &[&case]);
    top["links"][0]["id"] = json!("join");
    let result = render(&inputs(&[top, sensor]))?;
    let page = map(&result)?;
    let node = page
        .split_once(&format!("id=\"argument-map-node-{case}:{id}\""))
        .ok_or("solution")?
        .1;
    let solution = bounds(page, &format!("{case}:{id}"))?;
    let radius: f64 = attribute(node, "rx=\"")?.parse()?;
    assert_eq!(attribute(node, "rx=\"")?, attribute(node, "ry=\"")?);
    assert!(
        (solution[2] - radius * 2.0).abs() < 0.02
            && (solution[3] - solution[2] - 18.0).abs() < 0.02
    );
    assert!(solution[2] > 127.0 * 7.2);
    let stacked = bounds(page, &format!("{case}:counter2"))?;
    assert!(stacked[0] + stacked[2] < solution[0] || stacked[0] > solution[0] + solution[2]);
    assert!((stacked[1] + stacked[3] / 2.0 - solution[1] - radius).abs() > radius / 2.0);
    clear_routes(page)
}

fn bounds(page: &str, id: &str) -> Result<Vec<f64>, Box<dyn std::error::Error>> {
    let node = page
        .split_once(&format!("id=\"argument-map-node-{id}\""))
        .ok_or("node")?
        .1;
    Ok(attribute(node, "data-map-box=\"")?
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()?)
}

#[test]
fn qualifiers_flank_the_claim_without_displacing_the_strategy() -> Checked {
    let mut doc = branches(1);
    doc["nodes"][1]["kind"] = json!("strategy");
    doc["nodes"][1]
        .as_object_mut()
        .ok_or("strategy")?
        .remove("claim_kind");
    for id in ["C1", "C2", "C3"] {
        doc["nodes"].as_array_mut().ok_or("nodes")?.push(json!({
            "id": id, "kind": "context", "statement": "Scope", "status": "unknown",
            "undeveloped": false, "uninstantiated": false
        }));
        doc["links"].as_array_mut().ok_or("links")?.push(json!({
            "id": format!("to-{id}"), "kind": "in_context_of", "from": "G1", "to": id
        }));
    }
    let result = render(&inputs(&[doc]))?;
    let page = map(&result)?;
    clear_routes(page)?;
    let goal = bounds(page, "G1")?;
    let strategy = bounds(page, "B1")?;
    let center = |b: &[f64]| b[0] + b[2] / 2.0;
    assert!((center(&goal) - center(&strategy)).abs() < 0.02);
    for id in ["C1", "C2", "C3"] {
        let c = bounds(page, id)?;
        assert!(c[0] + c[2] < goal[0] || c[0] > goal[0] + goal[2]);
        assert!(c[1] + c[3] < strategy[1]);
    }
    Ok(())
}

#[test]
fn a_challenged_assumption_and_link_confidence_stay_beside_the_strategy() -> Checked {
    let mut doc = branches(2);
    doc["links"][2]["from"] = json!("B1");
    doc["nodes"][1]["kind"] = json!("strategy");
    doc["nodes"][1]
        .as_object_mut()
        .ok_or("strategy")?
        .remove("claim_kind");
    doc["links"][0]["claim_point"] = json!({"id":"CP","confidence":"Confidence"});
    doc["nodes"].as_array_mut().ok_or("nodes")?.push(json!({
        "id":"A","kind":"assumption","statement":"Scope","status":"unknown",
        "undeveloped":false,"uninstantiated":false
    }));
    doc["links"].as_array_mut().ok_or("links")?.push(json!({
        "id":"Scope","kind":"in_context_of","from":"B1","to":"A"
    }));
    let mut confidence = doc["nodes"][2].clone();
    confidence["id"] = json!("Confidence");
    doc["nodes"].as_array_mut().ok_or("nodes")?.push(confidence);
    for (i, target) in ["A", "Scope", "B1", "B1", "B1", "B1", "B1", "B1", "B1"]
        .iter()
        .enumerate()
    {
        let mut counter = doc["nodes"][2].clone();
        counter["id"] = json!(format!("C{i}"));
        doc["links"].as_array_mut().ok_or("links")?.push(json!({
            "id":format!("attack{i}"),"kind":"challenges","from":counter["id"],"to":target
        }));
        doc["nodes"].as_array_mut().ok_or("nodes")?.push(counter);
    }
    let result = render(&inputs(&[doc]))?;
    let page = map(&result)?;
    clear_routes(page)?;
    let strategy = bounds(page, "B1")?;
    let premise = bounds(page, "F1")?;
    for id in ["A", "C0", "C1", "Confidence"] {
        let b = bounds(page, id)?;
        assert!(b[0] + b[2] < strategy[0] || b[0] > strategy[0] + strategy[2]);
        assert!(b[1] + b[3] < premise[1]);
    }
    assert!(page.contains("data-map-link=\"confidence\" data-from=\"L1\" data-to=\"Confidence\""));
    Ok(())
}

#[test]
fn a_counterclaim_that_also_supports_a_branch_stays_below_its_parent() -> Checked {
    let mut doc = branches(2);
    doc["links"].as_array_mut().ok_or("links")?.push(json!({
        "id": "objection", "kind": "challenges", "from": "F2", "to": "G1"
    }));
    let projection = render(&inputs(&[doc]))?;
    let page = map(&projection)?;
    clear_routes(page)?;
    let parent = bounds(page, "B2")?;
    assert!(bounds(page, "F2")?[1] > parent[1] + parent[3]);
    assert!(page.contains("data-map-link=\"challenges\" data-from=\"F2\" data-to=\"G1\""));
    Ok(())
}

#[test]
fn shared_premise_follows_both_developments_and_keeps_its_evidence() -> Checked {
    let mut doc = branches(3);
    doc["links"][4]["from"] = json!("F1");
    doc["nodes"][2]["undeveloped"] = json!(false);
    doc["links"]
        .as_array_mut()
        .ok_or("links")?
        .push(json!({"id":"shared","kind":"supported_by","from":"B2","to":"B3"}));
    let projection = render(&inputs(&[doc]))?;
    let page = map(&projection)?;
    clear_routes(page)?;
    let shared = bounds(page, "B3")?;
    for parent in ["F1", "B2"] {
        let p = bounds(page, parent)?;
        assert!(p[1] + p[3] < shared[1]);
    }
    assert!(bounds(page, "F3")?[1] > shared[1] + shared[3]);
    assert_eq!(page.matches("data-to=\"B3\"").count(), 2);
    assert_eq!(page.matches("id=\"argument-map-node-B3\"").count(), 1);
    Ok(())
}

#[test]
fn broad_cases_share_room_without_losing_goals_or_cases() -> Checked {
    let ids = ["alpha", "beta", "gamma", "delta", "omega", "theta"];
    let mut docs = vec![argument("top", &ids)];
    for id in ids {
        let mut doc = branches(12);
        doc["case"]["id"] = json!(id);
        docs.push(doc);
    }
    let result = render(&inputs(&docs))?;
    let page = map(&result)?;
    clear_routes(page)?;
    assert_eq!(page.matches("data-map-case=\"").count(), 7);
    assert_eq!(page.matches("data-map-box=\"").count(), 157);
    assert_eq!(page.matches("data-map-link=\"join\"").count(), 6);
    let mut bands = std::collections::BTreeSet::new();
    for id in ids {
        let root = bounds(page, &format!("{id}:G1"))?;
        bands.insert(root[1].to_string());
        let first = bounds(page, &format!("{id}:B1"))?;
        let next = bounds(page, &format!("{id}:B2"))?;
        assert!(first[0] + first[2] < next[0]);
        assert!(first[1] > root[1] + root[3]);
        let leaf = bounds(page, &format!("{id}:F1"))?;
        assert!(leaf[1] > first[1] + first[3]);
    }
    assert!(bands.len() > 1 && bands.len() < ids.len());
    let trace: Value = serde_json::from_slice(&result.trace)?;
    assert_eq!(trace["totals"]["omitted"], 0);
    Ok(())
}

#[test]
fn skipping_joins_bypass_both_sides_of_the_intermediate_frame() -> Checked {
    let result = render(&inputs(&[
        argument("top", &["left", "middle", "right"]),
        argument("middle", &["left", "right"]),
        argument("left", &[]),
        argument("right", &[]),
    ]))?;
    let page = map(&result)?;
    clear_routes(page)?;
    let frame = page
        .split_once("data-map-case=\"middle\"")
        .ok_or("frame")?
        .1;
    let x = attribute(frame, " x=\"")?.parse::<f64>()?;
    let right = x + attribute(frame, " width=\"")?.parse::<f64>()?;
    let y = attribute(frame, " y=\"")?.parse::<f64>()?;
    let bottom = y + attribute(frame, " height=\"")?.parse::<f64>()?;
    for id in ["left", "right"] {
        let link = page
            .split_once(&format!("data-map-link=\"join\" data-from=\"top:{id}\""))
            .ok_or("join")?
            .1;
        let points = attribute(link, "<path d=\"")?
            .split_whitespace()
            .map(|s| s.trim_start_matches(['M', 'L']).parse::<f64>())
            .collect::<Result<Vec<_>, _>>()?;
        let rail = points
            .windows(4)
            .step_by(2)
            .find(|p| p[1] < y && p[3] > bottom)
            .ok_or("bypass")?;
        assert!(if id == "left" {
            rail[0] < x - 2.0
        } else {
            rail[0] > right + 2.0
        });
    }
    Ok(())
}

#[test]
fn a_wide_fan_wraps_in_both_the_combined_and_isolated_maps() -> Checked {
    let mut leaf = branches(30);
    leaf["case"]["id"] = json!("leaf");
    for link in leaf["links"].as_array_mut().ok_or("links")? {
        link["from"] = json!("G1");
    }
    let nodes = leaf["nodes"].as_array_mut().ok_or("nodes")?;
    for node in nodes.iter_mut().skip(1) {
        node["undeveloped"] = json!(true);
        node["statement"] = json!("The recorded temperature is within the specified range.");
    }
    let result = render(&inputs(&[argument("top", &["leaf"]), leaf]))?;
    let page = map(&result)?;
    clear_routes(page)?;
    assert_eq!(page.matches("data-map-box=\"").count(), 63);
    assert_eq!(page.matches("data-map-link=\"supported_by\"").count(), 61);
    let zone = page.split_once("data-map-case=\"leaf\"").ok_or("leaf")?.1;
    let world = attribute(zone, "data-map-world=\"")?
        .split_whitespace()
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()?;
    assert!(world[2] > world[3] && world[2] < 3.0 * world[3]);
    let first = bounds(page, "leaf:B1")?;
    assert!(bounds(page, "leaf:F1")?[0] > first[0]);
    assert!(bounds(page, "leaf:F30")?[1] > first[1]);
    Ok(())
}

#[test]
fn broad_subtrees_wrap_but_a_true_chain_keeps_its_depth() -> Checked {
    let result = render(&inputs(&[branches(84)]))?;
    let page = map(&result)?;
    clear_routes(page)?;
    assert_eq!(page.matches("data-map-box=\"").count(), 169);
    let mut chain = branches(8);
    for i in 1..8 {
        chain["links"][2 * i]["from"] = json!(format!("F{i}"));
        chain["nodes"][2 * i]["undeveloped"] = json!(false);
    }
    let result = render(&inputs(&[chain]))?;
    let page = map(&result)?;
    clear_routes(page)?;
    let root = bounds(page, "G1")?;
    let mut bottom = root[1] + root[3];
    for i in 1..=8 {
        for id in [format!("B{i}"), format!("F{i}")] {
            let b = bounds(page, &id)?;
            assert!(b[1] > bottom);
            assert!((b[0] + b[2] / 2.0 - root[0] - root[2] / 2.0).abs() < 0.02);
            bottom = b[1] + b[3];
        }
    }
    Ok(())
}

#[test]
fn oversized_maps_refuse_before_serialization() -> Checked {
    let mut tall = Vec::new();
    let mut parent = "top".to_string();
    for i in 1..32 {
        let child = format!("case{i}");
        let mut doc = argument(&parent, &[&child]);
        for node in doc["nodes"].as_array_mut().ok_or("nodes")? {
            node["statement"] =
                json!("Several long clauses in this claim need three lines of space to display.");
        }
        tall.push(doc);
        parent = child;
    }
    tall.push(argument(&parent, &[]));
    // Large qualified solutions need square bodies. Spread them across
    // cases so each continuation chain fits the native view depth.
    let mut broad = argument("leaf", &[]);
    broad["nodes"][0]["undeveloped"] = json!(false);
    let sensor: Value = serde_json::from_slice(SENSOR)?;
    for i in 0..60 {
        let id = format!("Sn{i:061}");
        let mut solution = sensor["nodes"][1].clone();
        solution["id"] = json!(id);
        solution
            .as_object_mut()
            .ok_or("solution")?
            .remove("claim_point");
        broad["nodes"].as_array_mut().ok_or("nodes")?.push(solution);
        broad["links"]
            .as_array_mut()
            .ok_or("links")?
            .push(json!({"id":format!("L{i}"),"kind":"supported_by","from":"G1","to":id}));
    }
    let names = ["a", "b", "c", "d", "e", "f"].map(|s| s.repeat(61));
    let mut wide = vec![argument("top", &names.each_ref().map(String::as_str))];
    for name in names {
        broad["case"]["id"] = json!(name);
        wide.push(broad.clone());
    }
    for set in [wide, tall] {
        let error = render(&inputs(&set))
            .err()
            .ok_or("oversized drawing accepted")?;
        assert_eq!(error.code, "limit_exceeded", "{error:?}");
        assert!(error.message.contains("GSN map"), "{error:?}");
    }
    Ok(())
}

#[test]
fn wide_argument_reaches_all_branches_and_traces_each_link_once() -> Checked {
    let result = render(&inputs(&[branches(36)]))?;
    let trace: Value = serde_json::from_slice(&result.trace)?;
    let book = product(&result, "diagram-data.json")?;
    let views = book["views"].as_array().ok_or("views")?;
    let mut pending = vec![&book["root"]];
    let mut visited = std::collections::BTreeSet::new();
    let mut edges = std::collections::BTreeSet::new();
    while let Some(id) = pending.pop() {
        let view = views
            .iter()
            .find(|v| v["id"] == *id)
            .ok_or("broken child")?;
        assert!(visited.insert(id.as_str().ok_or("id")?));
        for n in view["nodes"].as_array().ok_or("nodes")? {
            if !n["child"].is_null() {
                pending.push(&n["child"]);
            }
        }
        for e in view["edges"].as_array().ok_or("edges")? {
            assert!(edges.insert(e["id"].as_str().ok_or("id")?));
        }
    }
    assert_eq!(visited.len(), views.len());
    assert_eq!(edges.len(), 72);
    assert_eq!(trace["totals"]["nodes"], 73);
    assert_eq!(trace["totals"]["links"], 72);
    Ok(())
}

#[test]
fn positional_records_are_not_objects() -> Checked {
    let doc = argument("top", &[]);
    let (set, sources) = inputs(std::slice::from_ref(&doc));
    let pin = &set["cases"][0];
    let mut positional = set.clone();
    positional["cases"][0] = json!([pin["id"], pin["key"], pin["byte_len"], pin["sha256"]]);
    refused(&(positional, sources.clone()), "gsn_structure");
    refused(
        &(json!([set["format"], set["root"], set["cases"]]), sources),
        "gsn_structure",
    );
    let mut node = doc.clone();
    node["nodes"][0] = json!([
        "G1",
        "goal",
        "Same claim",
        "not_run",
        true,
        false,
        false,
        null,
        "design_goal",
        null,
        null,
        null,
        null,
        null
    ]);
    refused(&inputs(&[node]), "gsn_structure");
    let mut header = doc.clone();
    let h = &doc["case"];
    header["case"] = json!([
        h["id"],
        h["title"],
        h["subject"],
        h["root_goal"],
        h["revision"],
        h["modules"]
    ]);
    refused(&inputs(&[header]), "gsn_structure");
    let bytes = serde_json::to_vec(&json!([
        doc["format"],
        h,
        doc["nodes"],
        doc["links"],
        doc["authority_boundary"]
    ]))?;
    let mut set = set;
    set["cases"][0]["byte_len"] = json!(bytes.len());
    set["cases"][0]["sha256"] = json!(sha256(&bytes));
    refused(
        &(set, Sources::from([("top/case.json".into(), bytes)])),
        "gsn_structure",
    );
    Ok(())
}

#[test]
fn clipping_preserves_the_original_property_and_resolved_path_boundary() -> Checked {
    let mut doc: Value = serde_json::from_slice(SENSOR)?;
    doc["case"]["id"] = json!("top");
    let evidence = &mut doc["nodes"][1]["evidence"];
    evidence["class"] = json!("technical_check");
    evidence["property"] = json!("x".repeat(4096));
    let input = inputs(&[doc]);
    for length in [1024, 1025] {
        let (mut set, mut sources) = input.clone();
        let key = format!("{}/case.json", "a".repeat(length - "/plan.txt".len()));
        set["cases"][0]["key"] = json!(key);
        let bytes = sources.remove("top/case.json").ok_or("original")?;
        let trial = (set, Sources::from([(key, bytes)]));
        if length > 1024 {
            refused(&trial, "gsn_structure");
            continue;
        }
        let projection = render(&trial)?;
        let book = product(&projection, "diagram-data.json")?;
        let node = &book["views"][0]["nodes"][1];
        assert_eq!(
            node["data"]["evidence"]["path"].as_str().map(str::len),
            Some(length)
        );
        let detail = node["description"].as_str().ok_or("detail")?;
        assert_eq!(detail.chars().count(), 4096);
        assert!(
            detail.starts_with("Confidence argument: G2. evidence_linked: ")
                && detail.ends_with('…')
        );
        let trace: Value = serde_json::from_slice(&projection.trace)?;
        assert_eq!(
            trace["cases"][0]["mapping"]["nodes"][1]["evidence"]["property"],
            "x".repeat(4096)
        );
        assert!(trace["losses"].as_array().ok_or("losses")?.contains(
            &json!({"view":"top-v1","node":"Sn1","field":"description","reason":"shortened"})
        ));
    }
    Ok(())
}

#[test]
fn link_confidence_opens_an_away_argument_in_the_outline() -> Checked {
    let mut doc: Value = serde_json::from_slice(SENSOR)?;
    doc["case"]["id"] = json!("top");
    doc["case"]["modules"] = json!([{"id":"leaf","title":"Calibration"}]);
    doc["nodes"][2] = json!({"id":"G2","kind":"away_goal","statement":"Check the reference","status":"unknown","undeveloped":false,"uninstantiated":false,"away":{"module":"leaf","goal":"G1"}});
    doc["links"][0]["claim_point"] = doc["nodes"][1]
        .as_object_mut()
        .ok_or("solution")?
        .remove("claim_point")
        .ok_or("point")?;
    let projection = render(&inputs(&[doc, argument("leaf", &[])]))?;
    let book = product(&projection, "diagram-data.json")?;
    let trace: Value = serde_json::from_slice(&projection.trace)?;
    assert_eq!(
        trace["cases"][0]["mapping"]["links"][0]["confidence_view"],
        "top-v2"
    );
    assert_eq!(book["views"][1]["nodes"][0]["child"], "leaf-v1");
    let html = std::str::from_utf8(
        &projection
            .rendered
            .products
            .iter()
            .find(|f| f.destination == "index.html")
            .ok_or("html")?
            .bytes,
    )?;
    clear_routes(map(&projection)?)?;
    assert!(html.contains("id=\"argument-map-confidence-top:L1\""));
    assert!(html.contains("data-map-link=\"confidence\" data-from=\"top:L1\" data-to=\"top:G2\""));
    assert!(html.contains("data-map-link=\"join\" data-from=\"top:G2\" data-to=\"leaf:G1\""));
    let branch = html
        .split_once("data-case-node=\"top:G1\"")
        .ok_or("root")?
        .1
        .split_once("</ul>")
        .ok_or("children")?
        .0;
    assert!(
        branch.contains("Confidence for top:L1")
            && branch.contains("data-case-node=\"top:G2\"")
            && branch.contains("data-case-node=\"leaf:G1\"")
    );
    Ok(())
}

#[test]
fn fans_split_at_the_rank_limit_without_moving_objections_off_their_targets() -> Checked {
    for (contexts, counts, anchor, developed) in [
        (false, [1, 1, 1, 0], 0, false),
        (false, [2, 2, 2, 2], 0, false),
        (true, [0; 4], 2, false),
        (false, [0, 0, 4, 0], 0, true),
        (false, [0; 4], 7, false),
    ] {
        let mut doc = argument("top", &[]);
        let goal = doc["nodes"][0].clone();
        let mut nodes = vec![goal.clone()];
        nodes[0]["undeveloped"] = json!(contexts);
        let mut links = Vec::new();
        let mut objections = vec!["G1".to_string(); anchor];
        for (i, count) in counts.into_iter().enumerate() {
            let id = format!("B{i}");
            let mut child = if contexts {
                json!({"kind":"context","statement":"Operating context","status":"unknown","undeveloped":false,"uninstantiated":false})
            } else {
                goal.clone()
            };
            child["id"] = json!(id);
            if developed && i == 2 {
                child["undeveloped"] = json!(false);
                let mut leaf = goal.clone();
                leaf["id"] = json!("F");
                nodes.push(leaf);
                links.push(json!({"id":"S","from":id,"to":"F","kind":"supported_by"}));
            }
            nodes.push(child);
            links.push(json!({"id":format!("L{i}"),"from":"G1","to":id,"kind":if contexts {"in_context_of"} else {"supported_by"}}));
            objections.extend(std::iter::repeat_n(id, count));
        }
        for (i, target) in objections.iter().enumerate() {
            let mut counter = goal.clone();
            counter["id"] = json!(format!("C{i}"));
            links.push(
                json!({"id":format!("A{i}"),"from":counter["id"],"to":target,"kind":"challenges"}),
            );
            nodes.push(counter);
        }
        doc["nodes"] = json!(nodes);
        doc["links"] = json!(links);
        let result = render(&inputs(&[doc]))?;
        clear_routes(map(&result)?)?;
        let trace: Value = serde_json::from_slice(&result.trace)?;
        let book = product(&result, "diagram-data.json")?;
        let views = book["views"].as_array().ok_or("views")?;
        assert!(views.len() >= 2);
        let mut seen = std::collections::BTreeSet::new();
        for view in views {
            for edge in view["edges"].as_array().ok_or("edges")? {
                let id = edge["id"].as_str().ok_or("edge id")?;
                assert!(seen.insert(id));
                let source = links.iter().find(|l| l["id"] == id).ok_or("input edge")?;
                assert_eq!(
                    (&edge["from"], &edge["to"], &edge["relation"]),
                    (&source["from"], &source["to"], &source["kind"])
                );
                if developed && edge["relation"] == "challenges" {
                    assert_eq!(view["nodes"][0]["id"], "B2");
                }
            }
        }
        assert_eq!(seen.len(), links.len());
        assert_eq!(
            trace["cases"][0]["mapping"]["gaps"]
                .as_array()
                .ok_or("gaps")?
                .iter()
                .filter(|g| g["reason"] == "resolve_challenge")
                .count(),
            objections.len()
        );
    }
    Ok(())
}

#[test]
fn refuse_aggregate_work_and_escaping_or_duplicate_citations() -> Checked {
    let mut cases = Vec::new();
    for i in 0..17 {
        cases.push(argument(
            if i == 0 {
                "top".into()
            } else {
                format!("case{i}")
            }
            .as_str(),
            &[],
        ));
    }
    let mut set = inputs(&cases);
    for member in set.0["cases"].as_array_mut().ok_or("cases")? {
        member["byte_len"] = json!(1_048_576);
    }
    refused(&set, "limit_exceeded");
    for field in ["nodes", "links"] {
        let mut many = cases.get(..5).ok_or("five")?.to_vec();
        for case in &mut many {
            let item = if field == "nodes" {
                case["nodes"][0].clone()
            } else {
                json!({"id":"L","kind":"supported_by","from":"G1","to":"G2"})
            };
            case[field] = json!(vec![item; 1024]);
        }
        refused(&inputs(&many), "limit_exceeded");
    }
    let mut sensor: Value = serde_json::from_slice(SENSOR)?;
    sensor["case"]["id"] = json!("top");
    sensor["nodes"][1]["evidence"]["path"] = json!("../../escape");
    refused(&inputs(&[sensor.clone()]), "gsn_structure");
    let mut input = inputs(&[sensor]);
    let raw = String::from_utf8(SENSOR.to_vec())?
        .replace(
            "\"kind\":\"design\"",
            "\"kind\":\"design\",\"kind\":\"observed\"",
        )
        .into_bytes();
    input.0["cases"][0]["byte_len"] = json!(raw.len());
    input.0["cases"][0]["sha256"] = json!(sha256(&raw));
    input.1.insert("top/case.json".into(), raw);
    refused(&input, "duplicate_key");
    Ok(())
}

#[test]
fn refuse_inconsistent_sets_before_drawing() -> Checked {
    let top = argument("top", &["leaf"]);
    let leaf = argument("leaf", &[]);
    let base = inputs(&[top.clone(), leaf.clone()]);
    for (pointer, value) in [
        ("/cases/0/id", json!("leaf")),
        ("/cases/1/key", json!("top/case.json")),
        ("/cases/1/key", json!("TOP/CASE.JSON")),
        ("/cases/0/id", json!("_bad")),
        ("/cases/1/byte_len", json!(1.5)),
        ("/cases/0/sha256", json!("A".repeat(64))),
        ("/root", json!("absent")),
    ] {
        let mut input = base.clone();
        *input.0.pointer_mut(pointer).ok_or("fixture pointer")? = value;
        refused(&input, "gsn_structure");
    }
    for path in [
        "../file", "/file", "C:/file", "a\\b", "a/./b", "a//b", "con.txt", "a/LPT1", "a./b",
    ] {
        let mut input = base.clone();
        input.0["cases"][0]["key"] = json!(path);
        refused(&input, "gsn_structure");
    }
    let mut input = base.clone();
    input.1.remove("leaf/case.json");
    refused(&input, "dependency_incomplete");
    let mut input = base.clone();
    input.1.get_mut("leaf/case.json").ok_or("leaf")?.push(b' ');
    refused(&input, "gsn_binding");
    let mut input = base.clone();
    input.0["cases"][0]["sha256"] = json!("0".repeat(64));
    refused(&input, "gsn_binding");
    let mut input = base.clone();
    input.0["links"] = json!([]);
    refused(&input, "gsn_structure");
    let mut input = base.clone();
    input.0["cases"][0]["byte_len"] = json!(1_048_577);
    refused(&input, "limit_exceeded");
    let mut input = base.clone();
    input.0["cases"] = json!(vec![base.0["cases"][0].clone(); 33]);
    refused(&input, "limit_exceeded");
    let mut input = base.clone();
    input.0["cases"] = json!([]);
    refused(&input, "gsn_structure");
    refused(
        &inputs(&[argument("top", &[]), leaf.clone()]),
        "gsn_structure",
    );
    refused(
        &inputs(&[top.clone(), argument("leaf", &["top"])]),
        "gsn_structure",
    );
    refused(&inputs(std::slice::from_ref(&top)), "gsn_structure");
    let mut wrong = top.clone();
    wrong["nodes"][1]["module"] = json!("other");
    refused(&inputs(&[wrong, leaf.clone()]), "gsn_structure");
    let mut wrong = top.clone();
    wrong["authority_boundary"]["domain_acceptance"] = json!(true);
    refused(&inputs(&[wrong, leaf.clone()]), "gsn_structure");
    let mut wrong = top.clone();
    wrong["nodes"][1]["kind"] = json!("away_goal");
    let sensor: Value = serde_json::from_slice(SENSOR)?;
    for goal in ["absent", "Sn1"] {
        wrong["nodes"][1]["away"] = json!({"module":"sensor","goal":goal});
        wrong["case"]["modules"][0]["id"] = json!("sensor");
        refused(&inputs(&[wrong.clone(), sensor.clone()]), "gsn_structure");
    }
    for field in ["nodes", "links"] {
        let mut large = top.clone();
        large[field] = json!(vec![json!({}); 1025]);
        refused(&inputs(&[large]), "limit_exceeded");
    }
    let repeated = br#"{"format":"critx.assurance-set/1","\u0066ormat":"x"}"#;
    assert_eq!(
        gsn::transform(repeated, &base.1, &Limits::bounded(), &NeverCancel)
            .err()
            .map(|e| e.code),
        Some("duplicate_key")
    );
    Ok(())
}
