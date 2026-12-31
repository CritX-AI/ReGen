// SPDX-License-Identifier: Apache-2.0
use super::*;
use serde_json::{Value, json};

/// A render step with a template beside it, and a refused input on a lane of its own.
fn trace() -> Value {
    let artifact = |media: &str, bytes: u64| json!({"id":"a","media_type":media,"bytes":bytes,"sha256":"0".repeat(64)});
    let element = |address: &str, kind: &str, label: &str, group: Value| json!({"address":address,"role":"value","kind":kind,"label":label,"group":group});
    json!({"format":"regen.element-trace/1","title":"Chain","summary":"One render and one refusal.","metrics_sha256":null,
        "listing":{"mode":"grouped","method":"groups_for_unaddressed_runs","elements_listed":8,"elements_total":15,"links_listed":2,"links_total":7},
        "layers":[
            {"id":"in","label":"Input JSON","role":"source","rank":0,"lane":0,"artifact":artifact("application/json",40),"universe":"typed_values","unit":"typed values","totals":{"elements":4,"listed":4},
                "groups":[{"label":"root","parent":null,"address":"","kind":"object","element":0,"elements":3,"listed":3}],
                "elements":[element("","object","root",Value::Null),element("/title","member name","title",json!(0)),element("/title","string","title",json!(0)),element("/owner","string","owner",json!(0))]},
            {"id":"shape","label":"Template","role":"side_input","rank":0,"lane":0,"artifact":artifact("text/x-tera",90),"universe":"template_nodes","unit":"template nodes","totals":{"elements":4,"listed":2},
                "groups":[{"label":"template text","parent":null,"kind":"template text","element":null,"elements":3,"listed":1}],
                "elements":[element("0-10","template text","text 0–10",json!(0)),{"address":"10-21","role":"node","kind":"interpolation","label":"{{ title }}","text":"{{ title }}","group":null}]},
            {"id":"out","label":"Report","role":"target","rank":1,"lane":0,"artifact":artifact("text/html",120),"universe":"report_bytes","unit":"byte ranges","totals":{"elements":7,"listed":2},
                "groups":[{"label":"context values","parent":null,"kind":"html text","element":null,"elements":2,"listed":2},{"label":"markup and labels","parent":null,"kind":"template text","element":null,"elements":5,"listed":0}],
                "elements":[element("10-15","html text","title",json!(0)),element("30-35","html text","title",json!(0))]},
            {"id":"null","label":"JSON with null","role":"source","rank":0,"lane":1,"artifact":artifact("application/json",18),"universe":"typed_values","unit":"typed values","totals":{"elements":1,"listed":1},
                "groups":[],"elements":[element("/nested/0","null","nested[0]",Value::Null)]}],
        "steps":[
            {"id":"render","label":"Render","disposition":"completed","sources":["in","shape"],"target":"out","adapter":"tera","scope":{"universe":"scalar_values","measured":2,"outside":2,"reason":"Member names and containers are outside it."},
                "rules":[{"label":"{{ title }}","effect":"mapped","basis":"run","source_kind":null,"target_kind":"html text","code":null,"general":"interpolation: escaped as HTML text","site":{"layer":"shape","element":1},"count":2},
                    {"label":"template text: copied unchanged","effect":"mapped","basis":"table","when":"reads nothing","code":null,"count":5},
                    {"label":"excluded: normalization-loss","effect":"excluded","basis":"table","code":null,"count":9},
                    {"label":"refused: json_toml_null","effect":"refused","basis":"table","code":"json_toml_null","count":0}],
                "links":[{"from":2,"to":0,"rule":0,"same":["value","class"]},{"from":2,"to":1,"rule":0}],
                "bundles":[{"source":1,"from_group":0,"to_group":1,"rule":1,"count":5,"bytes":60}],
                "ends":[{"element":3,"state":"omitted","rule":null,"count":1,"reason":"No template expression reads this value."},
                    {"units":{"universe":"syntax","label":"syntax"},"state":"excluded","rule":2,"count":4,"reason":"Normalization excludes syntax.","policy":"normalization-loss"},
                    {"units":{"universe":"lexical_trivia","label":"lexical: punctuation"},"state":"excluded","rule":2,"count":5,"bytes":5,"reason":"Normalization excludes syntax."}],
                "starts":[{"units":{"universe":"source_bytes","label":"target bytes"},"state":"normalized","rule":null,"count":1,"reason":"Written by the target format's writer."}],
                "totals":{"links":7,"carried":1,"ended":10,"started":1},"evidence":[]},
            {"id":"refuse-null","label":"Refuse null","disposition":"unsupported","sources":["null"],"target":null,"adapter":"json-to-toml-checked","scope":{"universe":"typed_values","measured":1,"outside":0},
                "rules":[{"label":"refused: json_toml_null","effect":"refused","basis":"table","code":"json_toml_null","count":1}],
                "links":[],"ends":[{"element":0,"state":"refused","rule":0,"count":1,"reason":"json_toml_null: JSON null has no native TOML value","code":"json_toml_null"}],"starts":[],
                "totals":{"links":0,"carried":0,"ended":1,"started":0},"evidence":[]}]})
}
fn metric(id: &str, form: &str, rest: Value) -> Value {
    let mut entry = json!({"id":id,"question":"effectivity","form":form,"basis":"observation","scope":"input","checked_by":"host","from":["dispositions"],"anchor":{"step":"render"}});
    entry
        .as_object_mut()
        .unwrap()
        .extend(rest.as_object().unwrap().clone());
    entry
}
fn metrics() -> Value {
    let artifact = |id: &str, label: &str, role: &str, media: &str| json!({"id":id,"label":label,"role":role,"profile":null,"media_type":media,"bytes":40,"sha256":"0".repeat(64)});
    let render = json!({"format":"regen.transformation-metrics/1","id":"render","label":"Render","operation":"render","disposition":"completed","conversion":"tera","implementation":null,
        "inputs":[artifact("in","Input JSON","source","application/json"),artifact("shape","Template","side_input","text/x-tera")],"output":artifact("out","Report","output","text/html"),"evidence":[],
        "measured":{"universe":"scalar_values","unit":"scalar values","relation":"html_text","denominators":"independent","oracle":"none"},
        "metrics":[metric("coverage.scalars","share",json!({"value":1,"of":2,"unit":"scalar values"})),
            metric("loss.units","count",json!({"value":1,"unit":"scalar values","checked_by":"producer","parts":[{"key":"not referenced","value":1}]})),
            metric("accounting.reconciled","verdict",json!({"state":"pass","parts":[{"key":"units found by a second reading","value":2,"of":2,"state":"pass"}]})),
            metric("roundtrip.grade","grade",json!({"grade":"none","checked_by":"comparator"})),
            metric("agreement.values","verdict",json!({"state":"unsupported","reason":"No reference was supplied for this input."})),
            metric("table.rules","count",json!({"value":4,"unit":"rules","basis":"table","scope":"adapter","checked_by":"declared"}))],
        "rules":[{"index":0,"universe":"program_branches","source":"text","when":"reads nothing","effect":"mapped","target":"the same bytes","code":null,"label":"template text: copied unchanged","fired":5},
            {"index":1,"universe":"program_branches","source":"interpolation","effect":"mapped","label":"{{ expression }}: escaped as HTML text","fired":2},
            {"index":2,"universe":"program_branches","source":"if","effect":"silent","label":"{% if %}: decides, writes nothing","fired":1},
            {"index":3,"universe":"syntax","effect":"excluded","label":"excluded: normalization-loss","fired":9},
            {"index":4,"universe":"typed_values","effect":"refused","code":"json_toml_null","label":"refused: json_toml_null","fired":0}]});
    let refuse = json!({"format":"regen.transformation-metrics/1","id":"refuse-null","label":"Refuse null","operation":"serialize","disposition":"unsupported","conversion":"json-to-toml-checked",
        "inputs":[artifact("null","JSON with null","source","application/json")],"output":null,"evidence":[],"measured":{"universe":"typed_values","unit":"typed values","denominators":"independent","oracle":"none"},
        "metrics":[metric("refusal.located","verdict",json!({"state":"pass"}))],"rules":[{"index":0,"universe":"typed_values","effect":"refused","code":"json_toml_null","label":"refused: json_toml_null","fired":1}]});
    json!({"format":"regen.transformation-metrics-set/1","title":"Chain","population":{"cases":2,"completed":1,"refused":1,"invalid":0,"failed":0,"held":1,"missing":0,"manifest_sha256":"0".repeat(64)},
        "members":[{"id":"render","label":"Render","adapter":"tera","disposition":"completed","record_sha256":null,"headline":[metric("coverage.scalars","share",json!({"value":1,"of":2,"unit":"scalar values"}))]},
            {"id":"refuse-null","label":"Refuse null","disposition":"unsupported","record_sha256":null}],
        "records":[render,refuse],"adapters":[],"metrics":[metric("acceptance.inputs","share",json!({"value":1,"of":2,"unit":"transformations","scope":"set"}))]})
}
fn checks() -> Vec<Check> {
    vec![Check {
        view: "render".to_owned(),
        outcome: Outcome::Failed,
        title: "All values rendered".to_owned(),
        summary: "One value is absent.".to_owned(),
        reversible: Some(Reversible::None),
    }]
}
fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}
fn traced() -> Scene {
    from_records(Some(&bytes(&trace())), Some(&bytes(&metrics())), &checks())
        .unwrap()
        .unwrap()
}
fn layer<'a>(scene: &'a Scene, id: &str) -> &'a Layer {
    scene.layers.iter().find(|layer| layer.id == id).unwrap()
}
fn step<'a>(scene: &'a Scene, id: &str) -> &'a Step {
    scene.steps.iter().find(|step| step.id == id).unwrap()
}
fn cell<'a>(layer: &'a Layer, id: &str) -> &'a Cell {
    layer.cells.iter().find(|cell| cell.id == id).unwrap()
}

#[test]
fn one_unit_end_is_marked_even_without_a_container() -> Result<()> {
    let mut record = trace();
    let end = record
        .pointer_mut("/steps/0/ends")
        .and_then(Value::as_array_mut)
        .and_then(Vec::pop);
    assert!(end.is_some());
    let total = record
        .pointer_mut("/steps/0/totals/ended")
        .ok_or_else(|| refuse("missing end total"))?;
    *total = json!(5);
    let scene = from_records(Some(&bytes(&record)), None, &[])?
        .ok_or_else(|| refuse("missing trace scene"))?;
    let mut ends = step(&scene, "render")
        .links
        .iter()
        .filter(|l| l.outside_elements);
    let end = ends.next().ok_or_else(|| refuse("missing unit end"))?;
    let source = cell(layer(&scene, "in"), end.from.as_deref().unwrap_or_default());
    assert_eq!((source.kind.as_str(), end.count), ("syntax", 4));
    assert!(source.within.is_none() && ends.next().is_none());
    Ok(())
}

#[test]
fn a_trace_becomes_layers_of_cells_in_their_places() {
    let scene = traced();
    assert!(
        scene.tracing && scene.title == "Chain" && scene.summary == "One render and one refusal."
    );
    // The trace's own listing statement travels with the scene.
    let listing = scene.listing.as_ref().unwrap();
    assert_eq!(
        (
            listing.mode,
            listing.elements_listed,
            listing.elements_total,
            listing.links_listed,
            listing.links_total
        ),
        (ListingMode::Grouped, 8, 15, 2, 7)
    );
    // Rank and lane come from the trace; a side input stands above the axis, level with its step's source.
    assert_eq!(
        scene
            .layers
            .iter()
            .map(|layer| (layer.id.as_str(), layer.place, layer.rank, layer.lane))
            .collect::<Vec<_>>(),
        [
            ("in", Place::Chain, 0, 0),
            ("shape", Place::Support, 0, -1),
            ("out", Place::Chain, 1, 0),
            ("null", Place::Branch, 0, 1)
        ]
    );
    assert_eq!(
        (
            layer(&scene, "in").kind,
            layer(&scene, "shape").kind,
            layer(&scene, "out").kind
        ),
        (Some(Kind::Data), Some(Kind::Template), Some(Kind::Document))
    );
    assert_eq!(
        (
            layer(&scene, "out").unit.as_str(),
            layer(&scene, "out").total,
            layer(&scene, "out").bytes
        ),
        ("byte ranges", Some(7), Some(120))
    );
    // One cell per listed element; a container element holds what its group counts.
    let source = layer(&scene, "in");
    assert_eq!(
        (
            cell(source, "in/0").holds,
            cell(source, "in/0").count,
            cell(source, "in/2").within.as_deref(),
            cell(source, "in/2").address.as_deref()
        ),
        (
            Some(Holds {
                total: 3,
                listed: 3
            }),
            1,
            Some("in/0"),
            Some("/title")
        )
    );
    // A group without a container element is a row of its own, before its members; unlisted, it stands for all of them.
    let report = layer(&scene, "out");
    assert_eq!(
        report
            .cells
            .iter()
            .map(|cell| (cell.id.as_str(), cell.count, cell.within.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("out/g0", 2, None),
            ("out/0", 1, Some("out/g0")),
            ("out/1", 1, Some("out/g0")),
            ("out/g1", 5, None),
            ("out/starts-render-0", 1, None)
        ]
    );
    assert_eq!(
        (
            cell(report, "out/g1").holds,
            cell(report, "out/g1").kind.as_str()
        ),
        (
            Some(Holds {
                total: 5,
                listed: 0
            }),
            "template text"
        )
    );
    assert_eq!(
        cell(layer(&scene, "shape"), "shape/g0").holds,
        Some(Holds {
            total: 3,
            listed: 1
        })
    );
}

#[test]
fn links_bundles_ends_and_starts_keep_their_rules_states_and_counts() {
    let scene = traced();
    let render = step(&scene, "render");
    let found = |from: Option<&str>, to: Option<&str>| {
        render
            .links
            .iter()
            .find(|link| link.from.as_deref() == from && link.to.as_deref() == to)
            .unwrap()
    };
    // A listed link carries one element and says what stayed the same; a bundle joins two groups with its exact count.
    assert_eq!(
        (
            found(Some("in/2"), Some("out/0")).rule,
            found(Some("in/2"), Some("out/0")).same.as_slice(),
            found(Some("in/2"), Some("out/1")).count
        ),
        (Some(0), [Same::Value, Same::Class].as_slice(), 1)
    );
    assert_eq!(
        (
            found(Some("shape/g0"), Some("out/g1")).count,
            found(Some("shape/g0"), Some("out/g1")).rule
        ),
        (5, Some(1))
    );
    // An element that ends keeps its state and reason; no rule is invented for it.
    let omitted = found(Some("in/3"), None);
    assert_eq!(
        (omitted.state, omitted.rule, omitted.reason.as_str()),
        (
            State::Omitted,
            None,
            "No template expression reads this value."
        )
    );
    // Units that are not elements are rows of the layer they belong to: one per end, under one closed row that counts them.
    let source = layer(&scene, "in");
    assert_eq!(
        (
            cell(source, "in/ends-render").count,
            cell(source, "in/ends-render-1").label.as_str(),
            cell(source, "in/ends-render-1").kind.as_str(),
            cell(source, "in/ends-render-2").within.as_deref()
        ),
        (9, "syntax", "syntax", Some("in/ends-render"))
    );
    assert_eq!(
        (
            found(Some("in/ends-render-2"), None).count,
            found(Some("in/ends-render-2"), None).state,
            found(Some("in/ends-render-2"), None).rule
        ),
        (5, State::Excluded, Some(2))
    );
    let begun = found(None, Some("out/starts-render-0"));
    assert_eq!(
        (begun.state, begun.count, begun.reason.as_str()),
        (
            State::Normalized,
            1,
            "Written by the target format's writer."
        )
    );
    // Scope and totals are the trace's; a run rule names the cell where it is written; an unexercised rule stays, with 0.
    assert_eq!(
        render.scope,
        Some(Scope {
            universe: "scalar values".to_owned(),
            measured: 2,
            outside: 2,
            reason: "Member names and containers are outside it.".to_owned()
        })
    );
    assert_eq!(
        render.totals,
        Some(Totals {
            links: 7,
            carried: 1,
            ended: 10,
            started: 1
        })
    );
    assert_eq!(
        (
            render.rules[0].basis,
            render.rules[0].site.as_deref(),
            render.rules[0].general.as_deref(),
            render.rules[3].count,
            render.rules[1].when.as_str()
        ),
        (
            RuleBasis::Run,
            Some("shape/1"),
            Some("interpolation: escaped as HTML text"),
            0,
            "reads nothing"
        )
    );
    assert_eq!(
        (
            render.from.as_slice(),
            render.to.as_deref(),
            render.adapter.as_str()
        ),
        (
            ["in".to_owned(), "shape".to_owned()].as_slice(),
            Some("out"),
            "tera"
        )
    );
    // The showcase's check supplies outcome and words; without one a refusal is told by its disposition.
    assert_eq!(
        (render.outcome, render.title.as_str(), render.reversible),
        (
            Outcome::Failed,
            "All values rendered",
            Some(Reversible::None)
        )
    );
    // The step shows the count its check states, not a count of another universe; without one it keeps none.
    assert_eq!(
        (
            render.headline.as_ref(),
            traced()
                .with_headlines(&[(
                    "render".to_owned(),
                    Headline {
                        value: 1,
                        of: 2,
                        unit: "values".to_owned()
                    }
                )])
                .steps[0]
                .headline
                .as_ref()
                .map(|count| (count.value, count.of))
        ),
        (None, Some((1, 2)))
    );
    let refuse = step(&scene, "refuse-null");
    assert_eq!(
        (
            refuse.outcome,
            refuse.title.as_str(),
            refuse.to.as_deref(),
            refuse.links.len(),
            refuse.links[0].state
        ),
        (Outcome::Refused, "Refuse null", None, 1, State::Refused)
    );
}

#[test]
fn metrics_keep_their_form_basis_scope_and_who_checked_them() {
    let scene = traced();
    let render = step(&scene, "render");
    let found = |id: &str| {
        render
            .measures
            .iter()
            .find(|measure| measure.id == id)
            .unwrap()
    };
    let share = found("coverage.scalars");
    assert_eq!(
        (
            share.form,
            share.value,
            share.of,
            share.unit.as_str(),
            share.basis,
            share.scope,
            share.checked_by,
            share.headline
        ),
        (
            Form::Share,
            Some(1),
            Some(2),
            "scalar values",
            Basis::Observation,
            Reach::Input,
            CheckedBy::Host,
            true
        )
    );
    assert_eq!(
        (
            found("loss.units").form,
            found("loss.units").checked_by,
            found("loss.units").headline,
            found("loss.units").parts[0].key.as_str()
        ),
        (Form::Count, CheckedBy::Producer, false, "not referenced")
    );
    assert_eq!(
        (
            found("accounting.reconciled").word.as_deref(),
            found("accounting.reconciled").parts[0].word.as_deref(),
            found("roundtrip.grade").word.as_deref()
        ),
        (Some("pass"), Some("pass"), Some("none"))
    );
    // A verdict that could not be given says why.
    assert_eq!(
        (
            found("agreement.values").word.as_deref(),
            found("agreement.values").reason.as_deref()
        ),
        (
            Some("unsupported"),
            Some("No reference was supplied for this input.")
        )
    );
    // A property of the rule table is never restated as an observation on these inputs.
    assert_eq!(
        (
            found("table.rules").basis,
            found("table.rules").scope,
            found("table.rules").checked_by
        ),
        (Basis::Table, Reach::Adapter, CheckedBy::Declared)
    );
    assert_eq!(
        (
            scene.measures.len(),
            scene.measures[0].scope,
            scene.measures[0].id.as_str()
        ),
        (1, Reach::Set, "acceptance.inputs")
    );
    // One record alone attaches to its step; a trace alone carries no measures.
    let single = from_records(
        Some(&bytes(&trace())),
        Some(&bytes(&metrics()["records"][0])),
        &[],
    )
    .unwrap()
    .unwrap();
    assert!(
        step(&single, "render").measures.len() == 6
            && step(&single, "refuse-null").measures.is_empty()
            && step(&single, "render").outcome == Outcome::Unchecked
    );
    let bare = from_records(Some(&bytes(&trace())), None, &[])
        .unwrap()
        .unwrap();
    assert!(
        bare.tracing
            && bare.steps.iter().all(|step| step.measures.is_empty())
            && bare.measures.is_empty()
    );
}

#[test]
fn metrics_alone_give_plain_layers_and_one_ribbon_per_fired_rule() {
    let scene = from_records(None, Some(&bytes(&metrics())), &checks())
        .unwrap()
        .unwrap();
    assert!(
        !scene.tracing
            && scene.listing.is_none()
            && scene.layers.iter().all(|layer| layer.cells.is_empty())
    );
    assert_eq!(
        scene
            .layers
            .iter()
            .map(|layer| (
                layer.id.as_str(),
                layer.label.as_str(),
                layer.place,
                layer.rank,
                layer.lane,
                layer.bytes
            ))
            .collect::<Vec<_>>(),
        [
            ("in", "Input JSON", Place::Chain, 0, 0, Some(40)),
            ("shape", "Template", Place::Support, 0, -1, Some(40)),
            ("out", "Report", Place::Chain, 1, 0, Some(40)),
            ("null", "JSON with null", Place::Branch, 0, 1, Some(40))
        ]
    );
    let render = step(&scene, "render");
    // A ribbon names no cell: its rule and the count the record states for it. A silent or unfired rule has none.
    assert_eq!(
        render
            .links
            .iter()
            .map(|link| (
                link.rule,
                link.state,
                link.count,
                link.from.is_none() && link.to.is_none()
            ))
            .collect::<Vec<_>>(),
        [
            (Some(0), State::Mapped, 5, true),
            (Some(1), State::Mapped, 2, true),
            (Some(3), State::Excluded, 9, true)
        ]
    );
    assert_eq!(
        (
            render.rules.len(),
            render.rules[2].effect,
            render.rules[4].count,
            render.measures.len(),
            render.outcome
        ),
        (5, Effect::Silent, 0, 6, Outcome::Failed)
    );
    assert_eq!(
        (
            step(&scene, "refuse-null").to.as_deref(),
            step(&scene, "refuse-null").links[0].state
        ),
        (None, State::Refused)
    );
    // Neither record: nothing to explore.
    assert!(from_records(None, None, &[]).unwrap().is_none());
}

#[test]
fn terminal_unit_counts_must_fit_the_closed_row() -> Result<()> {
    let with_count = |count: u64| {
        let mut record = trace();
        *record
            .pointer_mut("/steps/0/ends/1/count")
            .ok_or_else(|| refuse("missing unit count"))? = json!(count);
        from_records(Some(&bytes(&record)), None, &[])?.ok_or_else(|| refuse("missing trace scene"))
    };
    let scene = with_count(u64::MAX - 5)?;
    assert_eq!(cell(layer(&scene, "in"), "in/ends-render").count, u64::MAX);
    assert_eq!(
        with_count(u64::MAX).err().map(|e| e.message).as_deref(),
        Some("terminal unit counts exceed u64")
    );
    Ok(())
}

#[test]
fn trace_and_metrics_are_bounded_before_deserializing_their_fields() {
    // Neither record type admits an array. A typed read first would report a schema error.
    let check = |input: &[u8], budget| {
        for (trace, metrics) in [(Some(input), None), (None, Some(input))] {
            let refusal = from_records(trace, metrics, &[])
                .err()
                .and_then(|e| e.refusal);
            assert_eq!(refusal.map(|r| r.budget), Some(budget));
        }
    };
    let mut oversized = b"[]".to_vec();
    oversized.resize((4 << 20) + 1, b' ');
    check(&oversized, "input_resource_bytes");
    check(
        format!("{}0{}", "[".repeat(65), "]".repeat(65)).as_bytes(),
        "depth",
    );
    check(format!("[{}0]", "0,".repeat(999_999)).as_bytes(), "units");
}

#[test]
fn records_that_break_their_references_are_refused() {
    let attempt = |change: &dyn Fn(&mut Value)| {
        let mut bad = trace();
        change(&mut bad);
        from_records(Some(&bytes(&bad)), None, &[]).is_err()
    };
    assert!(!attempt(&|_| {}));
    assert!(attempt(&|bad| bad["steps"][0]["links"][0]["to"] = json!(9)));
    assert!(attempt(
        &|bad| bad["steps"][0]["links"][0]["rule"] = json!(2)
    ));
    assert!(attempt(
        &|bad| bad["steps"][0]["links"][0]["source"] = json!(4)
    ));
    assert!(attempt(
        &|bad| bad["steps"][0]["bundles"][0]["to_group"] = json!(7)
    ));
    assert!(attempt(
        &|bad| bad["steps"][0]["sources"][0] = json!("absent")
    ));
    assert!(attempt(
        &|bad| bad["steps"][0]["ends"][0]["state"] = json!("normalized")
    ));
    assert!(attempt(
        &|bad| bad["steps"][0]["starts"][0]["state"] = json!("omitted")
    ));
    assert!(attempt(
        &|bad| bad["steps"][0]["rules"][0]["site"]["element"] = json!(5)
    ));
    assert!(attempt(
        &|bad| bad["steps"][1]["links"] = json!([{"from":0,"to":0,"rule":0}])
    ));
    assert!(attempt(
        &|bad| bad["layers"][0]["elements"][1]["group"] = json!(3)
    ));
    assert!(attempt(
        &|bad| bad["layers"][2]["groups"][1]["elements"] = json!(0)
    ));
    assert!(attempt(&|bad| bad["layers"][1]["id"] = json!("in")));
    assert!(attempt(&|bad| {
        if let Some(lane) = bad.pointer_mut("/layers/0/lane") {
            *lane = json!(i32::MIN);
        }
    }));
    assert!(from_records(Some(b"{"), None, &[]).is_err());
    assert!(
        from_records(
            None,
            Some(&bytes(&json!({"format":"regen.static-showcase/1"}))),
            &[]
        )
        .is_err()
    );
}

#[test]
fn the_embedded_scene_is_inert_and_reads_back() {
    let mut record = trace();
    record["title"] = json!("</script><b>&\u{2028}");
    let scene = from_records(Some(&bytes(&record)), None, &[])
        .unwrap()
        .unwrap();
    let block = scene.embedded().unwrap();
    let (body, marks) = block
        .strip_prefix("<script type=\"application/json\" data-rgx-scene>")
        .unwrap()
        .split_once("</script>")
        .unwrap();
    assert!(!body.contains(['<', '>', '&', '\u{2028}']));
    assert_eq!(serde_json::from_str::<Scene>(body).unwrap(), scene);
    // The marks travel beside the data as inert native geometry, one per outcome, reversibility and kind.
    assert!(
        marks
            .starts_with("<template data-rgx-icons><svg class=\"rgs-icon\" data-rgx-icon=\"held\"")
            && marks.ends_with("</svg></template>")
            && marks.matches("data-rgx-icon=").count() == 11
            && marks.contains(icons::UNDO.body)
    );
    assert!(ENTRY.contains(" hidden>") && ENTRY.contains("data-rgx-entry"));
}

/// The part of JSON Schema 2020-12 the scene contract uses.
fn conforms(schema: &Value, root: &Value, value: &Value, at: &str) -> Result<(), String> {
    let fail = |why: &str| Err(format!("{at}: {why}"));
    if let Some(target) = schema.get("$ref").and_then(Value::as_str) {
        conforms(
            root.pointer(target.trim_start_matches('#'))
                .ok_or(format!("{at}: unresolved {target}"))?,
            root,
            value,
            at,
        )?;
    }
    if let Some(fixed) = schema.get("const")
        && fixed != value
    {
        return fail("const");
    }
    if let Some(choices) = schema.get("enum").and_then(Value::as_array)
        && !choices.contains(value)
    {
        return fail("enum");
    }
    match schema.get("type").and_then(Value::as_str) {
        Some("object") => {
            let Some(object) = value.as_object() else {
                return fail("object");
            };
            let properties = schema
                .get("properties")
                .and_then(Value::as_object)
                .ok_or(format!("{at}: object schema without properties"))?;
            if schema.get("additionalProperties") != Some(&json!(false)) {
                return fail("open object schema");
            }
            for name in schema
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
                conforms(
                    properties
                        .get(name)
                        .ok_or(format!("{at}: unknown member {name}"))?,
                    root,
                    member,
                    &format!("{at}/{name}"),
                )?;
            }
        }
        Some("array") => {
            let Some(items) = value.as_array() else {
                return fail("array");
            };
            if schema
                .get("minItems")
                .and_then(Value::as_u64)
                .is_some_and(|least| (items.len() as u64) < least)
                || schema
                    .get("maxItems")
                    .and_then(Value::as_u64)
                    .is_some_and(|most| items.len() as u64 > most)
            {
                return fail("item count");
            }
            for (index, item) in items.iter().enumerate() {
                conforms(&schema["items"], root, item, &format!("{at}/{index}"))?;
            }
        }
        Some("string") => {
            let Some(text) = value.as_str() else {
                return fail("string");
            };
            let length = text.chars().count() as u64;
            if schema
                .get("minLength")
                .and_then(Value::as_u64)
                .is_some_and(|least| length < least)
                || schema
                    .get("maxLength")
                    .and_then(Value::as_u64)
                    .is_some_and(|most| length > most)
            {
                return fail("length");
            }
        }
        Some(kind @ ("integer" | "number")) => {
            let Some(number) = value.as_f64() else {
                return fail("number");
            };
            if kind == "integer" && number.fract() != 0.0 {
                return fail("integer");
            }
            if schema
                .get("minimum")
                .and_then(Value::as_f64)
                .is_some_and(|least| number < least)
                || schema
                    .get("maximum")
                    .and_then(Value::as_f64)
                    .is_some_and(|most| number > most)
            {
                return fail("range");
            }
        }
        Some("boolean") => {
            if !value.is_boolean() {
                return fail("boolean");
            }
        }
        Some(other) => return fail(&format!("unsupported type {other}")),
        None => {}
    }
    Ok(())
}

#[test]
fn the_schema_declares_the_same_closed_contract() {
    let schema: Value = serde_json::from_slice(SCHEMA).unwrap();
    assert_eq!(
        (&schema["$id"], &schema["properties"]["format"]["const"]),
        (&json!(SCHEMA_ID), &json!(FORMAT))
    );
    let closed = |name: &str| schema["$defs"][name]["additionalProperties"] == json!(false);
    assert!(
        schema["additionalProperties"] == json!(false)
            && [
                "listing", "layer", "cell", "step", "rule", "link", "measure"
            ]
            .into_iter()
            .all(closed)
    );
    let value = serde_json::to_value(traced()).unwrap();
    conforms(&schema, &schema, &value, "").unwrap();
    conforms(
        &schema,
        &schema,
        &serde_json::to_value(
            from_records(None, Some(&bytes(&metrics())), &[])
                .unwrap()
                .unwrap(),
        )
        .unwrap(),
        "",
    )
    .unwrap();
    // Each object the scene uses refuses a member the contract does not name, in the schema and in the native reader alike.
    for pointer in [
        "",
        "/listing",
        "/layers/0",
        "/layers/0/cells/0",
        "/layers/0/cells/0/holds",
        "/steps/0",
        "/steps/0/scope",
        "/steps/0/totals",
        "/steps/0/rules/0",
        "/steps/0/links/0",
        "/steps/0/measures/0",
        "/steps/0/measures/1/parts/0",
        "/measures/0",
    ] {
        let mut open = value.clone();
        open.pointer_mut(pointer)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), json!(1));
        assert!(
            conforms(&schema, &schema, &open, "").is_err()
                && serde_json::from_value::<Scene>(open).is_err(),
            "{pointer}"
        );
    }
    // Closed vocabularies and bounds are the same on both sides.
    for (pointer, bad) in [
        ("/format", json!("regen.coverage-scene/2")),
        ("/tracing", json!("yes")),
        ("/listing/mode", json!("random")),
        ("/layers/0/place", json!("floating")),
        ("/layers/0/kind", json!("image")),
        ("/layers/0/rank", json!(32)),
        ("/layers/0/lane", json!(16)),
        ("/layers/0/cells/0/count", json!(0)),
        ("/steps/0/outcome", json!("passed")),
        ("/steps/0/reversible", json!("maybe")),
        ("/steps/0/rules/0/effect", json!("dropped")),
        ("/steps/0/rules/0/basis", json!("guess")),
        ("/steps/0/links/0/state", json!("lost")),
        ("/steps/0/links/0/count", json!(0)),
        ("/steps/0/links/0/same", json!(["meaning"])),
        ("/steps/0/measures/0/form", json!("score")),
        ("/steps/0/measures/0/basis", json!("estimate")),
        ("/steps/0/measures/0/scope", json!("everything")),
        ("/steps/0/measures/0/checked_by", json!("nobody")),
        ("/steps/0/label", json!("")),
    ] {
        let mut wrong = value.clone();
        *wrong.pointer_mut(pointer).unwrap() = bad;
        assert!(
            conforms(&schema, &schema, &wrong, "").is_err(),
            "schema admits {pointer}"
        );
        assert!(
            serde_json::from_value::<Scene>(wrong)
                .map_err(|error| error.to_string())
                .and_then(|scene| scene.validate().map_err(|error| error.to_string()))
                .is_err(),
            "native reader admits {pointer}"
        );
    }
}

#[test]
fn native_validation_holds_what_the_schema_cannot_state() {
    let good = traced();
    let attempt = |change: &dyn Fn(&mut Scene)| {
        let mut scene = good.clone();
        change(&mut scene);
        scene.validate()
    };
    assert!(attempt(&|_| {}).is_ok());
    // Identities are unique; a link joins cells of its own step's layers under a rule of matching effect.
    assert!(attempt(&|scene| scene.layers[1].id = "in".to_owned()).is_err());
    assert!(attempt(&|scene| scene.layers[2].cells[0].id = "in/0".to_owned()).is_err());
    assert!(attempt(&|scene| scene.steps[0].links[0].to = Some("null/0".to_owned())).is_err());
    assert!(attempt(&|scene| scene.steps[0].links[0].to = None).is_err());
    assert!(attempt(&|scene| scene.steps[0].links[0].rule = Some(2)).is_err());
    assert!(attempt(&|scene| scene.steps[0].links[0].rule = Some(99)).is_err());
    assert!(
        attempt(&|scene| scene.steps[0]
            .links
            .iter_mut()
            .find(|link| link.state == State::Omitted)
            .unwrap()
            .to = Some("out/0".to_owned()))
        .is_err()
    );
    assert!(
        attempt(&|scene| scene.steps[0]
            .links
            .iter_mut()
            .find(|link| link.state == State::Normalized)
            .unwrap()
            .from = Some("in/0".to_owned()))
        .is_err()
    );
    assert!(attempt(&|scene| scene.steps[0].to = Some("in".to_owned())).is_err());
    assert!(attempt(&|scene| scene.steps[0].rules[0].site = Some("absent/0".to_owned())).is_err());
    // A container comes first; a scene that cannot be traced holds no cell; a measure holds what its form requires.
    assert!(attempt(&|scene| scene.layers[0].cells[0].within = Some("in/3".to_owned())).is_err());
    assert!(attempt(&|scene| scene.tracing = false).is_err());
    assert!(attempt(&|scene| scene.steps[0].measures[0].of = None).is_err());
    assert!(attempt(&|scene| scene.steps[0].measures[0].value = Some(3)).is_err());
    assert!(attempt(&|scene| scene.steps[0].measures[2].word = None).is_err());
    assert!(attempt(&|scene| scene.listing.as_mut().unwrap().elements_listed = 99).is_err());
}

#[test]
fn a_showcase_that_names_its_records_offers_the_explorer_and_one_that_does_not_is_unchanged() {
    use crate::showcase::render_fragment;
    use regen_core::sha256;
    let artifact = |id: &str, label: &str, role: &str, content: &str| json!({"id":id,"label":label,"role":role,"media_type":"application/json","content":content,"sha256":sha256(content.as_bytes())});
    let (trace, metrics) = (trace().to_string(), metrics().to_string());
    let plain = json!({"format":"regen.static-showcase/1","title":"Chain","summary":"A render and a refusal",
        "artifacts":[artifact("in","Input JSON","input","{}"),artifact("out","Report","output","<p>"),artifact("trace","Element trace","evidence",&trace),artifact("metrics","Metrics","evidence",&metrics)],
        "relations":[{"from":"in","to":"out","label":"Render","check":{"outcome":"failed","title":"All values rendered","summary":"One value is absent.","measure":{"covered":1,"total":2,"unit":"values"},"reversible":"none","view":"render"}}],
        "views":[{"id":"render","level":"transformation","title":"Render","summary":"Values and expressions.","source":"Input JSON","target":"Report","rules":[{"label":"{{ title }}","state":"mapped","source":{"label":"title"},"target":{"label":"bytes 10–15"}}]}],
        "notes":[]});
    let render = |case: &Value| {
        render_fragment(
            &serde_json::to_vec(case).unwrap(),
            "case-1",
            &Limits::bounded(),
            &NeverCancel,
        )
        .map(|bytes| String::from_utf8(bytes).unwrap())
    };
    let with = |explore: Value| {
        let mut case = plain.clone();
        case["explore"] = explore;
        render(&case)
    };
    let bare = render(&plain).unwrap();
    assert!(!bare.contains("rgx"));
    // With a trace: one entry beside the lineage's own control, hidden until script reveals it, and one inert data block.
    let traced = with(json!({"trace":"trace","metrics":"metrics"})).unwrap();
    assert_eq!(
        (
            traced.matches(ENTRY).count(),
            traced
                .matches("<script type=\"application/json\" data-rgx-scene>")
                .count(),
            traced.matches("<template data-rgx-icons>").count()
        ),
        (1, 1, 1)
    );
    assert!(traced.contains(&format!(
        "data-rgs-part=\"tools\">{ENTRY}<button type=\"button\" data-rgs-trace"
    )));
    // The scene takes the outcome and words of the check whose view bears the step's identity.
    let scene: Scene = serde_json::from_str(
        traced
            .split_once("data-rgx-scene>")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0,
    )
    .unwrap();
    assert_eq!(
        (
            scene.tracing,
            step(&scene, "render").outcome,
            step(&scene, "render").title.as_str(),
            step(&scene, "render").measures.len()
        ),
        (true, Outcome::Failed, "All values rendered", 6)
    );
    // Everything else is the showcase as it renders without the member, byte for byte.
    assert_eq!(
        traced
            .replace(ENTRY, "")
            .replace(&scene.embedded().unwrap(), "")
            .replace(&scene.tables(), ""),
        bare
    );
    // Without script and in print the same records stand as tables after the lineage: totals with the listing
    // statement, paths hop by hop, and every metric with its basis, scope and who checked it.
    let tables = scene.tables();
    assert!(
        traced.contains(&tables)
            && tables.starts_with("<section class=\"rgx-tables\" data-rgx-tables>")
            && tables.matches("<table class=\"rgs-parts\">").count() == 5
    );
    assert!(tables.contains("<p>Grouped listing. 8 of 15 elements and 2 of 7 links are listed one by one; the rest stand in their groups with exact counts.</p>"));
    assert!(tables.contains("<tr><td>Render</td><td>1 of 2 values</td><td>2 scalar values</td><td>1</td><td>10</td><td>1</td><td>2</td></tr>"));
    assert_eq!(
        step(&scene, "render").headline,
        Some(Headline {
            value: 1,
            of: 2,
            unit: "values".to_owned()
        })
    );
    assert!(tables.contains("<tr><td>Input JSON</td><td>/title (string)</td><td>{{ title }}</td><td>Carried by Render to Report: 10-15</td></tr>"));
    assert!(tables.contains("<tr><td>Input JSON</td><td>/owner (string)</td><td>–</td><td>Omitted at Render: No template expression reads this value.</td></tr>"));
    assert!(tables.contains("<tr><td>Input JSON</td><td>/title (member name)</td><td>–</td><td>Outside what Render measures: neither carried nor lost</td></tr>"));
    assert!(tables.contains("<tr><td>JSON with null</td><td>/nested/0 (null)</td><td>refused: json_toml_null</td><td>Refused at Refuse null: json_toml_null: JSON null has no native TOML value</td></tr>"));
    assert!(tables.contains("<details><summary>Metrics of Render (6)</summary>"));
    assert!(tables.contains("<td>unsupported. No reference was supplied for this input.</td>"));
    assert!(
        tables.contains("<details><summary>Metrics of the set of transformations (1)</summary>")
    );
    assert!(
        tables.contains(
            "<details><summary>Paths of the 5 listed source elements, hop by hop</summary>"
        )
    );
    // Metrics alone give a scene that cannot be traced; naming neither record changes nothing.
    let counted = with(json!({"metrics":"metrics"})).unwrap();
    assert!(counted.contains("\"tracing\":false") && counted.contains(ENTRY));
    assert_eq!(with(json!({})).unwrap(), bare);
    // The member is closed, names retained artifacts with inline content, and its records must hold.
    assert!(
        with(json!({"trace":"absent"})).is_err()
            && with(json!({"trace":"trace","views":true})).is_err()
            && with(json!({"trace":"in"})).is_err()
            && with(json!({"metrics":"trace"})).is_err()
    );
    let schema: Value = serde_json::from_slice(crate::showcase::SCHEMA).unwrap();
    assert_eq!(
        (
            &schema["properties"]["explore"]["additionalProperties"],
            &schema["properties"]["explore"]["properties"]["trace"]["$ref"],
            &schema["properties"]["explore"]["properties"]["metrics"]["$ref"]
        ),
        (&json!(false), &json!("#/$defs/id"), &json!("#/$defs/id"))
    );
    assert!(
        !schema["required"]
            .as_array()
            .unwrap()
            .contains(&json!("explore"))
    );
}

#[test]
fn metric_rows_keep_their_own_evidence_in_print_and_without_script() -> Result<()> {
    let mut scene = traced();
    let mut inventory = scene
        .measures
        .first()
        .cloned()
        .ok_or_else(|| refuse("missing set metric"))?;
    inventory.id = "spec.constructs".to_owned();
    inventory.basis = Basis::Specification;
    inventory.scope = Reach::Format;
    inventory.checked_by = CheckedBy::Declared;
    scene.measures.push(inventory);
    let tables = scene.tables();
    assert_eq!(tables.matches("not rechecked").count(), 1);
    for (id, value, signs, words) in [
        (
            "coverage.scalars",
            "1 of 2 scalar values",
            ["observation", "input", "host"],
            "Observation, Input, Host",
        ),
        (
            "loss.units",
            "1 scalar values",
            ["observation", "input", "producer"],
            "Observation, Input, Producer only",
        ),
        (
            "roundtrip.grade",
            "none",
            ["observation", "input", "comparator"],
            "Observation, Input, Comparator",
        ),
        (
            "table.rules",
            "4 rules",
            ["table", "adapter", "declared"],
            "Rule table, Adapter, Declared",
        ),
        (
            "acceptance.inputs",
            "1 of 2 transformations",
            ["observation", "set", "host"],
            "Observation, Set, Host",
        ),
        (
            "spec.constructs",
            "1 of 2 transformations",
            ["specification", "format", "declared"],
            "Inventory, Format, Declared",
        ),
    ] {
        let needle = format!("<code>{id}</code>");
        let row = tables
            .split("</tr>")
            .find(|row| row.contains(&needle))
            .ok_or_else(|| refuse(format!("missing {id}")))?;
        assert!(
            row.contains(&format!("<td>{value}</td>")) && row.contains(words),
            "{id}"
        );
        let tokens = row
            .split("data-rgx-sign=\"")
            .skip(1)
            .filter_map(|s| s.split('"').next());
        assert!(tokens.eq(signs), "{id}");
    }
    Ok(())
}

/// The frozen measurement fixtures: the landing chain in full and sampled, its metrics set, one record and a set without a trace.
#[test]
fn every_frozen_fixture_loads_into_a_scene_that_holds_the_contract() {
    const TRACE: &[u8] = include_bytes!(
        "../../../regen-core/contracts/fixtures/measure/example.landing.element-trace.json"
    );
    const SAMPLED: &[u8] = include_bytes!(
        "../../../regen-core/contracts/fixtures/measure/example.landing.sampled.element-trace.json"
    );
    const SET: &[u8] = include_bytes!(
        "../../../regen-core/contracts/fixtures/measure/example.landing.metrics-set.json"
    );
    const CONVERT: &[u8] = include_bytes!(
        "../../../regen-core/contracts/fixtures/measure/example.convert.metrics.json"
    );
    const CASES: &[u8] = include_bytes!(
        "../../../regen-core/contracts/fixtures/measure/example.cases.metrics-set.json"
    );
    let schema: Value = serde_json::from_slice(SCHEMA).unwrap();
    let load = |trace: Option<&[u8]>, metrics: Option<&[u8]>| {
        let scene = from_records(trace, metrics, &[]).unwrap().unwrap();
        conforms(&schema, &schema, &serde_json::to_value(&scene).unwrap(), "").unwrap();
        scene
    };
    let (full, sampled) = (load(Some(TRACE), Some(SET)), load(Some(SAMPLED), Some(SET)));
    // Both traces tell one chain: the same layers and steps, and the record's own totals whatever is listed.
    for scene in [&full, &sampled] {
        assert_eq!(
            scene
                .steps
                .iter()
                .map(|step| (
                    step.id.as_str(),
                    step.totals.unwrap().carried,
                    step.scope.as_ref().unwrap().measured
                ))
                .collect::<Vec<_>>(),
            [
                ("format", 32, 32),
                ("convert", 32, 32),
                ("reconstruct", 32, 32),
                ("render", 11, 12),
                ("refuse-null", 0, 5)
            ]
        );
        assert_eq!(
            scene
                .layers
                .iter()
                .filter(|layer| layer.place == Place::Chain)
                .map(|layer| (layer.rank, layer.total))
                .collect::<Vec<_>>(),
            [
                (0, Some(32)),
                (1, Some(32)),
                (2, Some(32)),
                (3, Some(32)),
                (4, Some(33))
            ]
        );
        assert!(
            scene.tracing
                && scene.steps.iter().all(|step| !step.measures.is_empty())
                && !scene.measures.is_empty()
        );
    }
    let listed = |scene: &Scene| {
        scene
            .listing
            .as_ref()
            .map(|listing| {
                (
                    listing.mode,
                    listing.per_stratum,
                    listing.elements_listed,
                    listing.elements_total,
                    listing.links_listed,
                    listing.links_total,
                )
            })
            .unwrap()
    };
    assert_eq!(
        (listed(&full), listed(&sampled)),
        (
            (ListingMode::Grouped, None, 173, 194, 108, 129),
            (ListingMode::Sampled, Some(2), 109, 194, 72, 129)
        )
    );
    // A sampled layer lists fewer cells and says so on the container that holds the rest; what is not listed travels in a counted link.
    let service = |scene: &Scene| {
        scene.layers[0]
            .cells
            .iter()
            .find(|cell| cell.label == "service" && cell.holds.is_some())
            .and_then(|cell| cell.holds)
            .unwrap()
    };
    assert_eq!(
        (service(&full), service(&sampled)),
        (
            Holds {
                total: 16,
                listed: 16
            },
            Holds {
                total: 16,
                listed: 8
            }
        )
    );
    assert!(
        sampled.steps[0]
            .links
            .iter()
            .any(|link| link.state == State::Mapped && link.count > 1)
            && full.steps[0]
                .links
                .iter()
                .all(|link| link.state != State::Mapped || link.count == 1)
    );
    // The element path the contract names is there to walk: service.port from the original to its report range.
    let hop = |scene: &Scene, step: usize, from: &str| {
        scene.steps[step]
            .links
            .iter()
            .find(|link| link.from.as_deref() == Some(from) && link.to.is_some())
            .and_then(|link| link.to.clone())
            .unwrap()
    };
    let port = full.layers[0]
        .cells
        .iter()
        .find(|cell| cell.address.as_deref() == Some("/service/port") && cell.kind == "number")
        .unwrap();
    let (formatted, toml) = (
        hop(&full, 0, &port.id),
        hop(&full, 1, &hop(&full, 0, &port.id)),
    );
    let range = hop(&full, 3, &hop(&full, 2, &toml));
    assert!(
        formatted.starts_with("formatted/")
            && toml.starts_with("toml/")
            && full
                .layers
                .iter()
                .flat_map(|layer| &layer.cells)
                .any(|cell| cell.id == range && cell.address.as_deref() == Some("406-410"))
    );
    // One record alone, with and without a trace; a set without a trace cannot be traced.
    assert_eq!(
        load(Some(TRACE), Some(CONVERT))
            .steps
            .iter()
            .map(|step| step.measures.len())
            .collect::<Vec<_>>(),
        [0, 22, 0, 0, 0]
    );
    let (single, cases) = (load(None, Some(CONVERT)), load(None, Some(CASES)));
    assert!(
        !single.tracing
            && single.steps.len() == 1
            && single.layers.len() == 2
            && !cases.tracing
            && cases.steps.len() == 2
            && cases.layers.iter().all(|layer| layer.cells.is_empty())
    );
    assert!(
        cases.steps.iter().all(|step| !step.links.is_empty()
            && step
                .links
                .iter()
                .all(|link| link.from.is_none() && link.to.is_none()))
            && cases.steps[1].to.is_none()
    );
}
