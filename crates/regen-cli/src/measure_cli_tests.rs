// SPDX-License-Identifier: Apache-2.0
//! The whole landing chain, measured the way a chain producer obtains its
//! records: every conversion through the evaluator with its native records,
//! the render through the template engine, the refusal as an executed failure,
//! then one set and one trace. Compared with the W0 fixtures member by member;
//! every difference is named with the decision that resolves it.
use super::*;
use regen_formats::measure::{MemberInput, SetInput, trace::Trace};
use regen_render::{template, template_measure};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
fn file(path: &str) -> Vec<u8> {
    std::fs::read(format!("{ROOT}/{path}")).unwrap_or_else(|error| panic!("{path}: {error}"))
}
/// The fixture as this package's run states it: `implementation.version` and `implementation.package_sha256`
/// identify the producer, so the fixture keeps its retained producer's and the run names this package's version.
/// Every other field is compared as the fixture holds it; `package_sha256` is not compared.
fn as_this_package(fixture: &Value) -> Value {
    let mut fixture = fixture.clone();
    if let Some(version) = fixture.pointer_mut("/implementation/version") {
        *version = json!(env!("CARGO_PKG_VERSION"));
    }
    fixture
}
fn fixture(name: &str) -> Value {
    serde_json::from_slice(&file(&format!(
        "crates/regen-core/contracts/fixtures/measure/{name}"
    )))
    .unwrap()
}
fn document(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}
fn named<'a>(items: &'a Value, key: &str, id: &str) -> &'a Value {
    items
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item[key] == id)
        .unwrap_or_else(|| panic!("no {key} {id}"))
}
/// Decision: the product omits an empty breakdown; the fixtures write `"parts": []`.
fn pruned(mut value: Value) -> Value {
    fn walk(value: &mut Value) {
        match value {
            Value::Object(members) => {
                if members.contains_key("id")
                    && members
                        .get("parts")
                        .and_then(Value::as_array)
                        .is_some_and(Vec::is_empty)
                {
                    members.remove("parts");
                }
                members.values_mut().for_each(walk);
            }
            Value::Array(items) => items.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut value);
    value
}

/// Compare the streaming sample against a separate decode of the retained
/// dispositions. Respelled names, escaped pointers and folded groups must
/// keep their original byte intervals and group ancestry.
#[test]
fn streamed_json_sample_matches_the_retained_decisions() -> Result<()> {
    let limits = Limits::bounded();
    let input = format!(
        "[{}]\r\n",
        (0..100)
            .map(|i| format!(r#"{{ "k\u002f~": [{i},true,"\\","\u00e9",null] }}"#))
            .collect::<Vec<_>>()
            .join(",\n")
    );
    let input = input.as_bytes();
    let context = regen_formats::Context::default();
    let producer = MeasureProducer::new(&limits)?;
    let args = Args::parse(vec!["measure".into()])?;
    let stage = producer
        .transform(&args, input, Profile::Json, Profile::Json, &limits)
        .map_err(|failure| failure.error)?;
    let observed = measure::Observation::convert(
        "same-profile",
        Some(true),
        Profile::Json,
        Profile::Json,
        input,
        &context,
        &limits,
        &NeverCancel,
    )?;
    assert_eq!(observed.output, stage.result);
    let source = Bound {
        layer: "input",
        artifact: "input",
        label: "Input",
        role: "source",
        rank: 0,
        lane: 0,
        profile: Profile::Json,
        media_type: "application/json",
        bytes: input,
    };
    let subject = Subject {
        id: "normalize",
        label: "Normalize",
        operation: "serialize",
        conversion: "same-profile",
        source,
        target: Some(Bound {
            layer: "output",
            artifact: "result.json",
            label: "Output",
            role: "target",
            rank: 1,
            bytes: &observed.output,
            ..source
        }),
        target_profile: None,
    };
    let retained =
        Conversion::Retained(Box::new(stage)).measure(&subject, &context, &limits, &NeverCancel)?;
    let (live, sampled) =
        measure::normalized_json(&subject, Some(&observed), Some(80), &limits, &NeverCancel)?;
    assert!(sampled);
    assert_eq!(
        product::metrics(&live.record)?,
        product::metrics(&retained.record)?
    );
    let expected = Trace::assemble(
        "JSON",
        "",
        None,
        vec![
            retained.source,
            retained.target.ok_or_else(|| Error::missing("target"))?,
        ],
        vec![retained.step],
    )?;
    let reduced = trace::reduce(&expected, 80, trace::DEFAULT_PER_STRATUM)?;
    assert_eq!(Some(&live.source), reduced.layers.first());
    assert_eq!(live.target.as_ref(), reduced.layers.get(1));
    let step = reduced
        .steps
        .first()
        .ok_or_else(|| Error::missing("trace step"))?;
    assert_eq!(live.step.links, step.links);
    assert_eq!(live.step.bundles, step.bundles);
    Ok(())
}

#[test]
fn the_landing_chain_equals_the_fixture_set_and_trace() {
    use Profile::{Json, Toml};
    let (limits, cancel) = (Limits::bounded(), NeverCancel);
    let args = Args::parse(vec!["measure".into()]).unwrap();
    let producer = MeasureProducer::new(&limits).unwrap();
    // The fixtures name the per-unit records of the landing generation: this library-level comparison reads that
    // form of each evaluation (the `carried` tests hold the two forms of one evaluation equal).
    let run = |bytes: &[u8], from, to| {
        format_cli::PER_UNIT.set(true);
        producer
            .transform(&args, bytes, from, to, &limits)
            .inspect(|_| format_cli::PER_UNIT.set(false))
            .unwrap_or_else(|failure| panic!("{}", failure.error))
    };
    let (input, null) = (
        file("examples/documentation/showcase/deployment.json"),
        file("examples/transformations/inputs/null.json"),
    );
    // Format, Convert, Reconstruct, and Convert again on the reconstruction.
    let format = run(&input, Json, Json);
    let forward = run(&format.result, Json, Toml);
    let inverse = run(&forward.result, Toml, Json);
    let again = run(&inverse.result, Json, Toml);
    fn bound<'a>(
        layer: &'a str,
        artifact: &'a str,
        label: &'a str,
        role: &'a str,
        rank: u64,
        profile: Profile,
        bytes: &'a [u8],
    ) -> Bound<'a> {
        Bound {
            layer,
            artifact,
            label,
            role,
            rank,
            lane: 0,
            profile,
            media_type: crate::format_cli::media(profile),
            bytes,
        }
    }
    let layers = [
        bound("input", "input", "Original JSON", "source", 0, Json, &input),
        bound(
            "formatted",
            "formatted",
            "Formatted JSON",
            "intermediate",
            1,
            Json,
            &format.result,
        ),
        bound(
            "toml",
            "forward-result",
            "TOML",
            "intermediate",
            2,
            Toml,
            &forward.result,
        ),
        bound(
            "rebuilt",
            "inverse-result",
            "Rebuilt JSON",
            "intermediate",
            3,
            Json,
            &inverse.result,
        ),
    ];
    fn records<'a>(stage: &'a Stage, ids: [&'a str; 3]) -> Run<'a> {
        Run {
            dispositions: Retained {
                id: ids[0],
                bytes: &stage.dispositions,
            },
            provenance: Retained {
                id: ids[1],
                bytes: &stage.provenance,
            },
            inventory: stage
                .inventory
                .as_ref()
                .map(|bytes| Retained { id: ids[2], bytes }),
        }
    }
    let measured = |index: usize,
                    id: &'static str,
                    label: &'static str,
                    conversion: &'static str,
                    run: Run<'_>| {
        measure::conversion(
            &Subject {
                id,
                label,
                conversion,
                operation: "serialize",
                source: layers[index],
                target: Some(layers[index + 1]),
                target_profile: None,
            },
            Some(&run),
            &limits,
            &cancel,
        )
        .unwrap()
    };
    let mut formatted = measured(
        0,
        "format",
        "Format",
        "same-profile",
        records(
            &format,
            [
                "preformat-dispositions",
                "preformat-provenance",
                "preformat-output-inventory",
            ],
        ),
    );
    let mut converted = measured(
        1,
        "convert",
        "Convert",
        "json-to-toml-checked",
        records(
            &forward,
            [
                "forward-dispositions",
                "forward-provenance",
                "forward-output-inventory",
            ],
        ),
    );
    let mut rebuilt = measured(
        2,
        "reconstruct",
        "Reconstruct",
        "toml-to-json-checked",
        records(
            &inverse,
            [
                "inverse-dispositions",
                "inverse-provenance",
                "inverse-output-inventory",
            ],
        ),
    );
    // The laws, from the comparisons a chain producer retains as its comparison record.
    let from = ["comparison"];
    formatted.record.insert_laws(
        laws::normalization(
            Json,
            &input,
            &format.result,
            "format",
            ["input", "formatted"],
            &from,
            &limits,
            &cancel,
        )
        .unwrap(),
    );
    let trip = laws::Trip {
        profile: Json,
        name: "formatted input",
        source: &format.result,
        back: &inverse.result,
        original: Some(("original input", &input)),
    };
    let (restored, grade) = laws::source_restored(
        &trip,
        "convert",
        &["formatted", "rebuilt"],
        &from,
        &limits,
        &cancel,
    )
    .unwrap();
    converted.record.insert_laws(vec![
        restored,
        laws::target_restored(&forward.result, &again.result, "convert", &["toml"], &from),
        laws::grade(grade, "convert", &from),
    ]);
    let back = laws::Trip {
        profile: Toml,
        name: "TOML",
        source: &forward.result,
        back: &again.result,
        original: None,
    };
    let (restored, grade) =
        laws::source_restored(&back, "reconstruct", &["toml"], &from, &limits, &cancel).unwrap();
    rebuilt
        .record
        .insert_laws(vec![restored, laws::grade(grade, "reconstruct", &from)]);
    for record in [&mut formatted.record, &mut converted.record] {
        record.measured.relation = Some(laws::value_relation(Json).to_owned());
    }
    // Render, from the engine's own observations.
    let (report_template, summary, policy_bytes) = (
        file("examples/documentation/showcase/report.html"),
        file("examples/documentation/showcase/summary.html"),
        file("examples/documentation/showcase/render-policy.json"),
    );
    let policy: template::Policy = serde_json::from_slice(&policy_bytes).unwrap();
    let rendered = template::render(
        &[
            template::Resource {
                name: "report.html",
                artifact: "report-template",
                bytes: &report_template,
            },
            template::Resource {
                name: "summary.html",
                artifact: "report-summary",
                bytes: &summary,
            },
        ],
        "report.html",
        template::ContextInput {
            bytes: &inverse.result,
            artifact: "inverse-result",
        },
        &policy,
        Some(template::Resource {
            name: "render-policy.json",
            artifact: "render-policy",
            bytes: &policy_bytes,
        }),
        &limits,
        &cancel,
    )
    .unwrap();
    let observations = serde_json::to_vec(&rendered).unwrap();
    let templates = [
        template_measure::SideInput {
            artifact: "report-template",
            label: "Template",
            media_type: "text/x-tera",
            bytes: &report_template,
        },
        template_measure::SideInput {
            artifact: "report-summary",
            label: "Summary template",
            media_type: "text/x-tera",
            bytes: &summary,
        },
    ];
    let render = template_measure::measure(
        &template_measure::RenderInput {
            id: "render",
            label: "Render",
            context: layers[3],
            templates: &templates,
            side_inputs: &[template_measure::SideInput {
                artifact: "render-policy",
                label: "Report rendering policy",
                media_type: "application/json",
                bytes: &policy_bytes,
            }],
            report: template_measure::Report {
                layer: "report",
                artifact: "report",
                label: "Report",
                rank: 4,
                lane: 0,
                media_type: "text/html",
                bytes: &rendered.bytes,
            },
            rendered: &rendered,
            html: policy.context == template::OutputContext::HtmlText,
            coverage_id: "render-coverage",
            observations: Retained {
                id: "report-observations",
                bytes: &observations,
            },
        },
        &limits,
        &cancel,
    )
    .unwrap();
    // The executed refusal, in its own lane.
    let failure = producer
        .transform(&args, &null, Json, Toml, &limits)
        .err()
        .expect("null is refused");
    let (code, text, offset) = cause(&failure, limits.report_bytes);
    let refusal = measure::refusal(
        &Subject {
            id: "refuse-null",
            label: "Refuse null",
            conversion: "json-to-toml-checked",
            operation: "serialize",
            source: Bound {
                layer: "unsupported-input",
                artifact: "unsupported-input",
                label: "JSON with null",
                role: "source",
                rank: 0,
                lane: 1,
                profile: Json,
                media_type: "application/json",
                bytes: &null,
            },
            target: None,
            target_profile: Some(Toml),
        },
        &Refusal {
            disposition: disposition_name(failure.error.disposition),
            code: &code,
            message: &text,
            offset,
            evidence: None,
        },
        &limits,
        &cancel,
    )
    .unwrap();
    // One trace: eight layers, five steps. Then the set, with the chain survival walked on that trace.
    let (title, summary_text) = (
        "JSON to TOML, back to JSON, then a report",
        "Every typed value of the original JSON, followed through formatting, conversion to TOML and reconstruction, and every scalar value from there into the report; one value ends at the template, and a null stops a second conversion.",
    );
    let value_of = |bytes: &[u8], profile| laws::value_sha256(profile, bytes, &limits, &cancel);
    let (first, values) = (
        formatted.source.clone(),
        [
            value_of(&input, Json),
            value_of(&format.result, Json),
            value_of(&forward.result, Toml),
        ],
    );
    let [a, b, c] = values;
    let (format_member, format_step, _, formatted_layer) = formatted.member(None, false, None, a);
    let (convert_member, convert_step, _, toml_layer) = converted.member(None, false, None, b);
    let (rebuilt_member, rebuilt_step, _, rebuilt_layer) = rebuilt.member(None, false, None, c);
    let template_measure::RenderMeasured {
        measured: render_measured,
        templates: template_layers,
        adapter: renderer,
        ..
    } = render;
    let render_member = MemberInput {
        adapter: Some(template::IMPLEMENTATION.to_owned()),
        record: render_measured.record,
        table: None,
        fired: render_measured.fired,
        code: None,
        expectation: None,
        held: false,
        value_sha256: None,
    };
    let (refusal_member, refusal_step, refusal_layer, _) = refusal.member(
        Some(measure::Expectation {
            completed: false,
            code: Some("json_toml_null".to_owned()),
        }),
        false,
        Some(code.clone()),
        None,
    );
    let mut all_layers = vec![
        first,
        formatted_layer.unwrap(),
        toml_layer.unwrap(),
        rebuilt_layer.unwrap(),
    ];
    all_layers.extend(template_layers);
    all_layers.extend([render_measured.target.unwrap(), refusal_layer]);
    let steps = vec![
        format_step,
        convert_step,
        rebuilt_step,
        render_measured.step,
        refusal_step,
    ];
    let draft =
        Trace::assemble(title, summary_text, None, all_layers.clone(), steps.clone()).unwrap();
    // The fixtures were derived with only the JSON model declared; reading the tables that way reproduces them (the TOML model is tested where it is declared).
    let set = measure::set(SetInput {
        title: title.to_owned(),
        members: vec![
            format_member,
            convert_member,
            rebuilt_member,
            render_member,
            refusal_member,
        ],
        missing: Vec::new(),
        models: vec![model::declared(Json).unwrap()],
        adapters: vec![renderer],
        chain: measure::chain_survival(&draft, "input", "report"),
        reference: None,
        caveats: vec!["listing_grouped".to_owned()],
    })
    .unwrap();
    let traced = Trace::assemble(
        title,
        summary_text,
        Some(sha256(&set.to_bytes().unwrap())),
        all_layers,
        steps,
    )
    .unwrap();
    landing_equals_fixtures(
        &document(&set),
        &document(&traced),
        &sha256(&set.to_bytes().unwrap()),
        false,
    );
}
/// Compare a landing set and trace with the W0 fixtures, member by member. `producer` says the records come
/// from the documentation producer: it retains its comparison and refusal records as evidence, and reads the
/// rule tables against every model this build declares (the fixtures were derived with the JSON model alone).
pub(crate) fn landing_equals_fixtures(
    found: &Value,
    found_trace: &Value,
    set_sha256: &str,
    producer: bool,
) {
    let (expected, mut expected_trace) = (
        pruned(fixture("example.landing.metrics-set.json")),
        fixture("example.landing.element-trace.json"),
    );

    // ---- the trace: every layer, element, group, rule, link, bundle, end, start, total and the listing.
    let mut product_trace = found_trace.clone();
    for trace in [&mut product_trace, &mut expected_trace] {
        // Decisions: the digest binds this run's set; step evidence names this build's provenance (it holds the package digest) and no producer-kept refusal record.
        trace["metrics_sha256"] = Value::Null;
        for step in trace["steps"].as_array_mut().unwrap() {
            step.as_object_mut().unwrap().remove("evidence");
        }
    }
    for (layer, wanted) in product_trace["layers"]
        .as_array()
        .unwrap()
        .iter()
        .zip(expected_trace["layers"].as_array().unwrap())
    {
        assert_eq!(layer, wanted, "layer {}", wanted["id"]);
    }
    for (step, wanted) in product_trace["steps"]
        .as_array()
        .unwrap()
        .iter()
        .zip(expected_trace["steps"].as_array().unwrap())
    {
        for member in [
            "links",
            "ends",
            "starts",
            "rules",
            "bundles",
            "totals",
            "scope",
            "sources",
            "target",
            "adapter",
            "disposition",
            "label",
        ] {
            assert_eq!(
                step.get(member),
                wanted.get(member),
                "step {}: {member}",
                wanted["id"]
            );
        }
    }
    assert_eq!(product_trace, expected_trace);
    assert_eq!(found_trace["metrics_sha256"], json!(set_sha256));

    // ---- the set.
    assert_eq!(found["population"], expected["population"]);
    assert_eq!(
        (
            &found["title"],
            found["members"].as_array().unwrap().len(),
            found["records"].as_array().unwrap().len()
        ),
        (&expected["title"], 5, 5)
    );
    for (member, wanted) in found["members"]
        .as_array()
        .unwrap()
        .iter()
        .zip(expected["members"].as_array().unwrap())
    {
        for name in ["id", "label", "adapter", "disposition"] {
            assert_eq!(member[name], wanted[name], "member {}", wanted["id"]);
        }
        assert_eq!(
            member["headline"]
                .as_array()
                .unwrap()
                .iter()
                .map(|metric| &metric["id"])
                .collect::<Vec<_>>(),
            wanted["headline"]
                .as_array()
                .unwrap()
                .iter()
                .map(|metric| &metric["id"])
                .collect::<Vec<_>>()
        );
        // Decision: the product states each record's digest; the fixture left it null.
        assert_eq!(
            (
                member["record_sha256"].as_str().map(str::len),
                &wanted["record_sha256"]
            ),
            (Some(64), &Value::Null)
        );
    }
    for (record, wanted) in found["records"]
        .as_array()
        .unwrap()
        .iter()
        .zip(expected["records"].as_array().unwrap())
    {
        let id = wanted["id"].as_str().unwrap();
        for metric in wanted["metrics"].as_array().unwrap() {
            let (name, mut product, mut metric) = (
                metric["id"].as_str().unwrap(),
                named(&record["metrics"], "id", metric["id"].as_str().unwrap()).clone(),
                metric.clone(),
            );
            match (id, name) {
                // Decision: the fixture could not re-extract syntax units (not_run); the product re-reads them with the profile's own extractor.
                (_, "accounting.reconciled") => {
                    assert_eq!(
                        (
                            product["parts"][2]["state"].as_str(),
                            metric["parts"][2]["state"].as_str(),
                            product["parts"][2]["value"] == product["parts"][2]["of"]
                        ),
                        (Some("pass"), Some("not_run"), true),
                        "{id}"
                    );
                    for side in [&mut product, &mut metric] {
                        side["parts"].as_array_mut().unwrap().truncate(2);
                    }
                }
                // Decision: the product lists each relation it evaluated; the fixture's comparison record held none for this step.
                ("reconstruct", "roundtrip.source_restored") => {
                    product.as_object_mut().unwrap().remove("parts");
                }
                _ => {}
            }
            assert_eq!(product, metric, "{id}: {name}");
        }
        assert_eq!(
            record["metrics"].as_array().unwrap().len(),
            wanted["metrics"].as_array().unwrap().len(),
            "{id}: no metric beyond the fixture's"
        );
        for member in [
            "kinds",
            "rules",
            "inputs",
            "output",
            "measured",
            "operation",
            "disposition",
            "conversion",
            "label",
        ] {
            assert_eq!(record[member], wanted[member], "{id}: {member}");
        }
        // Evidence: the same records with the same sizes; the dispositions, coverage and observation records with the same digests.
        // Decisions: provenance holds the package digest of the executable that ran, and the output inventory the request id derived
        // from the plan that binds it, so both digests belong to this build; the comparison and refusal records are the chain producer's own and it attaches them.
        for evidence in record["evidence"].as_array().unwrap() {
            let retained = named(&wanted["evidence"], "id", evidence["id"].as_str().unwrap());
            assert_eq!(
                (&evidence["role"], &evidence["bytes"]),
                (&retained["role"], &retained["bytes"]),
                "{id}: {}",
                evidence["id"]
            );
            if evidence["role"] != "provenance" && evidence["role"] != "inventory" {
                assert_eq!(
                    evidence["sha256"], retained["sha256"],
                    "{id}: {}",
                    evidence["id"]
                );
            }
        }
        let kept: Vec<&str> = wanted["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|evidence| {
                !record["evidence"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|own| own["id"] == evidence["id"])
            })
            .map(|evidence| evidence["role"].as_str().unwrap())
            .collect();
        assert!(
            if producer {
                kept.is_empty()
            } else {
                kept.iter()
                    .all(|role| ["comparison", "refusal"].contains(role))
            },
            "{id}: {kept:?}"
        );
        // Decisions: conversions carry correlated_parser (the host reads with the adapter's parser); the refusal names no implementation in either.
        let mut caveats = wanted["caveats"].as_array().unwrap().clone();
        if id != "render" {
            caveats.push(json!("correlated_parser"));
        }
        assert_eq!(
            record["caveats"].as_array().unwrap().len(),
            caveats.len(),
            "{id}"
        );
        assert!(
            caveats
                .iter()
                .all(|caveat| record["caveats"].as_array().unwrap().contains(caveat)),
            "{id}"
        );
        let wanted = &as_this_package(wanted);
        assert_eq!(
            (
                &record["implementation"]["adapter_id"],
                &record["implementation"]["version"]
            ),
            (
                &wanted["implementation"]["adapter_id"],
                &wanted["implementation"]["version"]
            ),
            "{id}"
        );
    }
    for (adapter, wanted) in found["adapters"]
        .as_array()
        .unwrap()
        .iter()
        .zip(expected["adapters"].as_array().unwrap())
    {
        let id = wanted["id"].as_str().unwrap();
        for metric in wanted["metrics"].as_array().unwrap() {
            let product = named(&adapter["metrics"], "id", metric["id"].as_str().unwrap());
            // Decision: with the TOML model declared the kinds a table reads or writes are a share of that model; the fixture, derived without it, could only count them.
            if producer && metric["state"] == "unknown" {
                assert_eq!(
                    (
                        product["form"].as_str(),
                        &product["value"],
                        product["of"].as_u64(),
                        product.get("state")
                    ),
                    (Some("share"), &metric["value"], Some(15), None),
                    "adapter {id}: {}",
                    metric["id"]
                );
                continue;
            }
            assert_eq!(product, metric, "adapter {id}: {}", metric["id"]);
        }
        for member in ["id", "source", "target", "rules"] {
            assert_eq!(adapter[member], wanted[member], "adapter {id}: {member}");
        }
        assert_eq!(
            (
                &adapter["table"]["rules"],
                &adapter["table"]["round_trip"],
                &adapter["table"]["held_by"]
            ),
            (
                &wanted["table"]["rules"],
                &wanted["table"]["round_trip"],
                &wanted["table"]["held_by"]
            ),
            "adapter {id}"
        );
        // Decisions: the product supplies the table digest; rule tables also state that specification coverage is unsupported.
        assert_eq!(
            (
                adapter["table"]["sha256"].as_str().map(str::len),
                &wanted["table"]["sha256"]
            ),
            (Some(64), &Value::Null)
        );
        let beyond: Vec<&str> = adapter["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|metric| metric["id"].as_str().unwrap())
            .filter(|id| {
                wanted["metrics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|metric| metric["id"] != *id)
            })
            .collect();
        assert_eq!(
            beyond,
            if id == template::IMPLEMENTATION {
                vec![]
            } else {
                vec!["spec.constructs_ruled"]
            },
            "adapter {id}"
        );
    }
    for metric in expected["metrics"].as_array().unwrap() {
        let (name, mut product, mut metric) = (
            metric["id"].as_str().unwrap(),
            named(&found["metrics"], "id", metric["id"].as_str().unwrap()).clone(),
            metric.clone(),
        );
        // Decision: the definition counts every expected outcome, completed or refused; the fixture's unit named the one expectation it held.
        if name == "refusal.expected" {
            for side in [&mut product, &mut metric] {
                side.as_object_mut().unwrap().remove("unit");
            }
        }
        assert_eq!(product, metric, "set: {name}");
    }
    // Decisions: specification coverage is reported as unsupported, with the reason; the set also lifts its members' own caveats.
    let beyond: Vec<&str> = found["metrics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|metric| metric["id"].as_str().unwrap())
        .filter(|id| {
            expected["metrics"]
                .as_array()
                .unwrap()
                .iter()
                .all(|metric| metric["id"] != *id)
        })
        .collect();
    assert_eq!(beyond, ["spec.constructs_tested"]);
    for caveat in expected["caveats"].as_array().unwrap() {
        // Decision: a build that declares the TOML model has no undeclared-model caveat to state.
        let declared = producer
            && caveat
                .as_str()
                .is_some_and(|caveat| caveat.ends_with("_model_undeclared"));
        assert_eq!(
            found["caveats"].as_array().unwrap().contains(caveat),
            !declared,
            "{caveat}"
        );
    }
    let lifted: Vec<&Value> = found["caveats"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|caveat| !expected["caveats"].as_array().unwrap().contains(caveat))
        .collect();
    assert_eq!(
        lifted,
        [
            &json!("scalar_universe_only"),
            &json!("refusal_stops_at_first")
        ]
    );
}

/// What the records of a requirements conversion state where a rule rewrites the value it carries and where the
/// conversion moves a value to another address: run through the evaluator as the commands run it, in both forms.
#[cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
mod carried {
    use super::*;
    use Profile::{Reqif, RstNeeds, Sysml};
    use regen_formats::{
        records,
        rules::{Adapter, Effect},
    };
    const SATELLITE: &str = "examples/transformations/inputs/requirements/projects/satellite";
    const PARAGRAPH: &str = "<THE-VALUE><xhtml:div>Reject repeated or backward acquisition sequences despite a valid packet CRC.</xhtml:div></THE-VALUE>";
    /// The fixture: the satellite's first requirement with its text in two paragraphs held by one `div`, as a
    /// tool's ReqIF export writes them. Both target formats write the two paragraphs as two blocks of the text.
    fn two_paragraphs() -> Vec<u8> {
        let text = String::from_utf8(file(&format!("{SATELLITE}/satellite.reqif"))).unwrap();
        assert_eq!(text.matches(PARAGRAPH).count(), 1);
        text.replace(PARAGRAPH, "<THE-VALUE><xhtml:div><xhtml:p>Reject repeated or backward acquisition sequences.</xhtml:p><xhtml:p>A valid packet CRC does not admit a sequence.</xhtml:p></xhtml:div></THE-VALUE>").into_bytes()
    }
    fn limits() -> Limits {
        regen_core::capacity::SiteCapacity::LargeV1.limits()
    }
    /// One conversion of the satellite's resources, its records read row by row; a compact run's expansion is
    /// checked against the per-unit run of the same input, byte for byte.
    fn run(
        input: &[u8],
        target: Profile,
        table: Option<&'static Adapter>,
        moves: Option<&[(&str, &str, usize)]>,
    ) -> (Stage, Vec<records::Disposed>) {
        let (mapping, loss, needs) = (
            file(&format!("{SATELLITE}/mapping.json")),
            file(&format!("{SATELLITE}/loss.json")),
            file(&format!("{SATELLITE}/ubproject.toml")),
        );
        let bound = regen_formats::Context {
            needs_configuration: (target == RstNeeds).then_some(&needs[..]),
            mapping: Some(&mapping),
            loss: Some(&loss),
            ..Default::default()
        };
        run_as(input, (Reqif, target, None), &bound, table, moves)
    }
    /// [`run`] of any conversion, named where the two formats do not select it, under the resources `bound`.
    fn run_as(
        input: &[u8],
        (from, to, mode): (Profile, Profile, Option<&'static str>),
        bound: &regen_formats::Context<'_>,
        table: Option<&'static Adapter>,
        moves: Option<&[(&str, &str, usize)]>,
    ) -> (Stage, Vec<records::Disposed>) {
        let limits = limits();
        let producer = MeasureProducer::new(&limits).unwrap();
        let stage = |compact: bool| {
            // A constant argument list, which parses.
            let args =
                Args::parse(vec!["measure".into()]).unwrap_or_else(|error| unreachable!("{error}"));
            // A measurement reads compact rows; the per-unit form of the same evaluation is reached in tests alone.
            format_cli::PER_UNIT.set(!compact);
            regen_formats::with_supplied(table, moves, || {
                producer.transform_as(&args, input, from, to, mode, bound, &limits, false, None)
            })
            .unwrap_or_else(|failure| panic!("{}", failure.error))
        };
        let (per_unit, compact) = (stage(false), stage(true));
        format_cli::PER_UNIT.set(false);
        let (source, output) = compact
            .units
            .as_ref()
            .expect("a compact run writes its unit tables");
        let tables = records::Tables::parse(source, output, &limits).unwrap();
        let mut expanded = Vec::new();
        records::expand_dispositions(&compact.dispositions, &tables, &limits, &mut expanded)
            .unwrap();
        assert!(
            expanded == per_unit.dispositions,
            "the compact record states what the per-unit one does"
        );
        let rows = |bytes: &[u8], tables: Option<&records::Tables<'_>>| {
            let mut rows = Vec::new();
            records::dispositions(bytes, tables, &limits, |row| {
                rows.push(row);
                Ok(())
            })
            .unwrap();
            rows
        };
        let (one, other) = (
            rows(&per_unit.dispositions, None),
            rows(&compact.dispositions, Some(&tables)),
        );
        assert!(one == other);
        (per_unit, one)
    }
    fn of_kind<'a>(
        rows: &'a [records::Disposed],
        kind: &str,
        disposition: &str,
    ) -> Vec<&'a records::Disposed> {
        rows.iter()
            .filter(|row| row.unit.path.join("/") == kind && row.disposition == disposition)
            .collect()
    }
    /// The measurement of a run from its records, or by address where `records` is false.
    fn measured(
        input: &[u8],
        target: Profile,
        mode: &str,
        stage: &Stage,
        records: bool,
    ) -> Measured {
        let (limits, mapping, loss, needs) = (
            limits(),
            file(&format!("{SATELLITE}/mapping.json")),
            file(&format!("{SATELLITE}/loss.json")),
            file(&format!("{SATELLITE}/ubproject.toml")),
        );
        let bound = regen_formats::Context {
            needs_configuration: (target == RstNeeds).then_some(&needs[..]),
            mapping: Some(&mapping),
            loss: Some(&loss),
            ..Default::default()
        };
        let side = |layer: &'static str,
                    role: &'static str,
                    rank: u64,
                    profile: Profile,
                    bytes: &'static [u8]| Bound {
            layer,
            artifact: layer,
            label: layer,
            role,
            rank,
            lane: 0,
            profile,
            media_type: crate::format_cli::media(profile),
            bytes,
        };
        let (input, output): (&'static [u8], &'static [u8]) = (
            Box::leak(input.to_vec().into_boxed_slice()),
            Box::leak(stage.result.clone().into_boxed_slice()),
        );
        let subject = Subject {
            id: "convert",
            label: "Convert",
            conversion: mode,
            operation: "serialize",
            source: side("reqif", "source", 0, Reqif, input),
            target: Some(side("output", "target", 1, target, output)),
            target_profile: None,
        };
        let run = Run {
            dispositions: Retained {
                id: "dispositions",
                bytes: &stage.dispositions,
            },
            provenance: Retained {
                id: "provenance",
                bytes: &stage.provenance,
            },
            inventory: None,
        };
        measure::conversion_in(
            &subject,
            records.then_some(&run),
            &bound,
            &limits,
            &NeverCancel,
        )
        .unwrap()
    }

    #[test]
    fn a_rule_that_rewrites_its_value_maps_what_differs_and_any_other_rule_leaves_it_failed() {
        let real = rules::adapter("reqif-to-sysml", Reqif, Sysml).unwrap();
        let rule = |kind: &str| {
            real.observed_at("typed_values", &["reqif", kind], Some(&["sysml", kind]))
                .unwrap()
        };
        let (tag, types) = (rule("text-tag"), rule("type-ref"));
        // The table as this build holds it, its type rule carrying the value as it is, and the rule of a paragraph's tag
        // carrying it as it is or declaring that it rewrites it: whatever the build's own table declares of either.
        let table = |rewrites: bool| -> &'static Adapter {
            let mut changed = real.rules.to_vec();
            changed[types].effect = Effect::Mapped {
                target: real.rules[types].effect.target().unwrap(),
            };
            let target = real.rules[tag].effect.target().unwrap();
            changed[tag].effect = if rewrites {
                Effect::Rewritten { target }
            } else {
                Effect::Mapped { target }
            };
            Box::leak(Box::new(Adapter {
                rules: Box::leak(changed.into_boxed_slice()),
                ..*real
            }))
        };
        let input = file(&format!("{SATELLITE}/satellite.reqif"));
        let ((_, plain), (stage, marked)) = (
            run(&input, Sysml, Some(table(false)), None),
            run(&input, Sysml, Some(table(true)), None),
        );
        // Without the declaration a `div` written as a paragraph's `p` is failed; with it, mapped under that rule's reason.
        let failed = of_kind(&plain, "reqif/text-tag", "failed").len();
        let reason = regen_formats::rewritten_reason("reqif-to-sysml", Reqif.id(), Sysml.id(), tag);
        let rewritten: Vec<_> = marked.iter().filter(|row| row.reason == reason).collect();
        assert!(
            failed > 0
                && rewritten.len() == failed
                && of_kind(&marked, "reqif/text-tag", "failed").is_empty(),
            "{failed} failed, {} rewritten",
            rewritten.len()
        );
        assert!(rewritten.iter().all(|row| row.disposition == "mapped"
            && row.outputs.len() == 1
            && row.outputs[0].path == ["sysml", "text-tag"]));
        // The type name differs too, under a rule that does not rewrite: it stays failed, so a corrupted value reads as unaccounted.
        let types = of_kind(&plain, "reqif/type-ref", "failed").len();
        assert!(types > 0 && of_kind(&marked, "reqif/type-ref", "failed").len() == types);
        // A measurement attributes the rewritten tags to their rule and still counts the difference in value fidelity.
        let found = measured(&input, Sysml, "reqif-to-sysml", &stage, true);
        let links: Vec<_> = found
            .step
            .links
            .iter()
            .filter(|link| link.rule == tag as u64)
            .collect();
        assert!(
            links.len() >= failed
                && links
                    .iter()
                    .filter(|link| !link.same.iter().any(|same| same == "value"))
                    .count()
                    == failed
        );
        assert_eq!(found.fired[tag], links.len() as u64);
        // Without the run's records the host pairs by address, and says so: a move is not known to it.
        assert!(
            !found
                .record
                .caveats
                .iter()
                .any(|caveat| caveat == "pairs_by_address")
        );
        assert!(
            measured(&input, Sysml, "reqif-to-sysml", &stage, false)
                .record
                .caveats
                .iter()
                .any(|caveat| caveat == "pairs_by_address")
        );
    }

    #[test]
    fn a_requirements_format_and_toml_are_compared_by_what_the_conversion_carries() {
        use Profile::Toml;
        // The Sphinx-Needs configuration of the satellite's definitions: each type moves to a table of its own, and the
        // two are compared, where before ReqIF and TOML had no comparison and every moved value stood unknown.
        let input = file(&format!("{SATELLITE}/satellite.reqif"));
        let mapping = file(&format!("{SATELLITE}/mapping.json"));
        let (_, rows) = run_as(
            &input,
            (Reqif, Toml, Some("reqif-to-needs-config")),
            &regen_formats::Context {
                mapping: Some(&mapping),
                ..Default::default()
            },
            None,
            None,
        );
        let moved = |rule: usize| {
            regen_formats::moved_reason("reqif-to-needs-config", Reqif.id(), Toml.id(), rule)
        };
        let typed: Vec<_> = rows
            .iter()
            .filter(|row| row.unit.universe == regen_core::contracts::Universe::TypedValues)
            .collect();
        let types: Vec<_> = typed.iter().filter(|row| row.reason == moved(2)).collect();
        assert!(
            !types.is_empty()
                && types.iter().all(|row| row.disposition == "mapped"
                    && row.unit.path == ["reqif", "meta"]
                    && row.outputs[0].path == ["toml", "table"]),
            "{types:?}"
        );
        // The name of each type moves with it, under the rule of its own kind pair: a name written as a table's key.
        let names: Vec<_> = typed.iter().filter(|row| row.reason == moved(4)).collect();
        assert!(
            names.len() == types.len()
                && names.iter().all(|row| row.disposition == "mapped"
                    && row.outputs[0].path == ["toml", "string-key"]),
            "{names:?}"
        );
        // Nothing stands unknown for want of a comparison, and no record names an incomparable pair.
        let incomparable = regen_formats::incomparable_reason(Reqif.id(), Toml.id());
        assert!(
            typed.iter().all(|row| row.reason != incomparable),
            "{incomparable}"
        );
        let failed: Vec<_> = typed
            .iter()
            .filter(|row| row.disposition == "failed")
            .map(|row| row.unit.path.join("/"))
            .collect();
        println!(
            "failed: {failed:?}; unknown: {}",
            typed
                .iter()
                .filter(|row| row.disposition == "unknown")
                .count()
        );
    }

    #[test]
    fn a_name_moved_to_a_value_and_a_value_moved_to_a_name_are_compared_by_their_text() {
        let (records, mapping) = (
            file(&format!("{SATELLITE}/records.json")),
            file(&format!("{SATELLITE}/records-mapping.json")),
        );
        let bound = regen_formats::Context {
            mapping: Some(&mapping),
            ..Default::default()
        };
        let json = Profile::Json;
        // A record's identifier, a string, becomes the item's member name; the record's own member name `id` does not move.
        let forward = "json-records-to-requirements";
        let (stage, rows) = run_as(
            &records,
            (json, json, Some(forward)),
            &bound,
            None,
            Some(&[("/requirements/0/id", "/items/REQ-R01", 4)]),
        );
        let reason = |mode: &str| regen_formats::renamed_reason(mode, json.id(), json.id(), 4);
        let renamed: Vec<_> = rows
            .iter()
            .filter(|row| row.reason == reason(forward))
            .collect();
        assert!(
            renamed.len() == 1
                && renamed[0].disposition == "mapped"
                && renamed[0].unit.path == ["json", "string"]
                && renamed[0].outputs[0].path == ["json", "string-key"],
            "{renamed:?}"
        );
        // And back: the item's member name becomes the record's identifier, a string.
        let back = "requirements-to-json-records";
        let (_, rows) = run_as(
            &stage.result,
            (json, json, Some(back)),
            &bound,
            None,
            Some(&[("/items/REQ-R01", "/requirements/0/id", 4)]),
        );
        let renamed: Vec<_> = rows
            .iter()
            .filter(|row| row.reason == reason(back))
            .collect();
        assert!(
            renamed.len() == 1
                && renamed[0].disposition == "mapped"
                && renamed[0].unit.path == ["json", "string-key"]
                && renamed[0].outputs[0].path == ["json", "string"],
            "{renamed:?}"
        );
        // A name stated as a value that differs from it is not mapped by the statement: failed, or excluded where the
        // conversion states that it drops it.
        let (_, rows) = run_as(
            &stage.result,
            (json, json, Some(back)),
            &bound,
            None,
            Some(&[("/items/REQ-R02", "/requirements/0/id", 4)]),
        );
        assert!(rows.iter().all(|row| row.reason != reason(back)));
    }

    #[test]
    fn a_value_excluded_with_its_container_states_the_excluding_row_of_its_own_kind() {
        let input = file(&format!("{SATELLITE}/satellite.reqif"));
        let ((_, rows), table) = (
            run(&input, Sysml, None, None),
            rules::adapter("reqif-to-sysml", Reqif, Sysml).unwrap(),
        );
        // The rules the conversion's statements name, each for a container or a value of its own.
        let (mapping, loss) = (
            file(&format!("{SATELLITE}/mapping.json")),
            file(&format!("{SATELLITE}/loss.json")),
        );
        let sink = regen_formats::Exclusions::default();
        regen_formats::requirements::conversion(
            "reqif-to-sysml",
            Reqif,
            Sysml,
            &input,
            &regen_formats::Context {
                mapping: Some(&mapping),
                loss: Some(&loss),
                excluded: Some(&sink),
                ..Default::default()
            },
            &limits(),
            &NeverCancel,
        )
        .unwrap();
        let named: std::collections::BTreeSet<usize> = sink
            .take_stated()
            .values()
            .filter_map(|(_, rule)| *rule)
            .collect();
        let rule_of = |row: &records::Disposed| {
            row.reason
                .strip_prefix("rule reqif-to-sysml/")
                .and_then(|rest| rest.split_once('#'))
                .and_then(|(_, rest)| rest.split_once(':'))
                .and_then(|(rule, _)| rule.parse::<usize>().ok())
        };
        let own = |kind: &[String]| {
            table
                .rules
                .iter()
                .enumerate()
                .filter(|(_, rule)| {
                    rule.universe == "typed_values"
                        && rule.effect == Effect::Excluded
                        && rule.source.is_some_and(|source| source == kind)
                })
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
        };
        // A value of a kind with one excluding row of its own states that row, unless a statement names the value itself;
        // a value of a kind without one states the rule of the statement above it.
        let (mut by_own, mut by_container) = (
            std::collections::BTreeSet::new(),
            std::collections::BTreeSet::new(),
        );
        for row in rows.iter().filter(|row| {
            row.unit.universe == regen_core::contracts::Universe::TypedValues
                && row.disposition == "excluded"
        }) {
            let (rule, kind) = (rule_of(row), row.unit.path.join("/"));
            match own(&row.unit.path)[..] {
                [only] => {
                    assert!(
                        rule == Some(only) || rule.is_some_and(|rule| named.contains(&rule)),
                        "{kind}: {rule:?}"
                    );
                    if rule == Some(only) && !named.contains(&only) {
                        by_own.insert(kind);
                    }
                }
                _ => {
                    assert!(
                        rule.is_none_or(|rule| named.contains(&rule)),
                        "{kind}: {rule:?}"
                    );
                    by_container.insert(kind);
                }
            }
        }
        // The rows of the ReqIF header's values fire: each kind that has one is named by it, and other kinds keep their container's.
        assert!(
            ["reqif/meta-key", "reqif/meta-string"]
                .iter()
                .all(|kind| by_own.contains(*kind))
                && !by_container.is_empty(),
            "{by_own:?} {by_container:?}"
        );
        assert!(
            of_kind(&rows, "reqif/meta-key", "excluded")
                .iter()
                .all(|row| rule_of(row) == Some(own(&["reqif".into(), "meta-key".into()])[0]))
        );
    }

    #[test]
    fn a_value_the_conversion_moved_is_mapped_to_the_unit_at_its_new_address()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let input = two_paragraphs();
        for (target, mode, prefix) in [
            (RstNeeds, "reqif-to-rst-needs", "rst"),
            (Sysml, "reqif-to-sysml", "sysml"),
        ] {
            let table = rules::adapter(mode, Reqif, target).unwrap();
            let rule = |kind: &str| {
                table
                    .observed_at("typed_values", &["reqif", kind], Some(&[prefix, kind]))
                    .unwrap()
            };
            let (node, text) = (rule("text-node"), rule("text-run"));
            // Each paragraph leaves the `div` and becomes a block of the text of its own.
            let moves = [
                ("/items/REQ-R01/text/0/c/0", "/items/REQ-R01/text/0", node),
                ("/items/REQ-R01/text/0/c/1", "/items/REQ-R01/text/1", node),
            ];
            // By address, as no statement is made; and with the two statements in place of whatever the conversion states.
            let ((_, plain), (stage, moved)) = (
                run(&input, target, None, Some(&[])),
                run(&input, target, None, Some(&moves)),
            );
            let reason =
                |rule: usize| regen_formats::moved_reason(mode, Reqif.id(), target.id(), rule);
            // The paragraphs follow the statement's rule; the text inside them the rule of its own kind pair.
            for (rule, kind) in [(node, "text-node"), (text, "text-run")] {
                let rows: Vec<_> = moved
                    .iter()
                    .filter(|row| row.reason == reason(rule))
                    .collect();
                assert!(
                    rows.len() == 2
                        && rows.iter().all(|row| row.disposition == "mapped"
                            && row.outputs.len() == 1
                            && row.outputs[0].path == [prefix, kind]),
                    "{mode}: {kind}"
                );
            }
            // By address no value follows a move; the statements' own values all do.
            assert!(
                plain
                    .iter()
                    .all(|row| row.reason != reason(node) && row.reason != reason(text)),
                "{mode}"
            );
            // The trace joins the two addresses under the rule, the value the same and the address not.
            let found = measured(&input, target, mode, &stage, true);
            let at = |layer: &trace::Layer, element: u64| {
                layer.elements[element as usize].address.clone()
            };
            let output = found.target.as_ref().unwrap();
            let link = found
                .step
                .links
                .iter()
                .find(|link| at(&found.source, link.from) == "/items/REQ-R01/text/0/c/1/c/0")
                .ok_or("missing moved text")?;
            assert_eq!(
                (at(output, link.to).as_str(), link.rule),
                ("/items/REQ-R01/text/1/c/0", text as u64),
                "{mode}"
            );
            assert!(
                link.same.iter().any(|same| same == "value")
                    && !link.same.iter().any(|same| same == "address"),
                "{mode}: {:?}",
                link.same
            );
            assert!(
                !found
                    .record
                    .caveats
                    .iter()
                    .any(|caveat| caveat == "pairs_by_address")
            );
        }
        Ok(())
    }
}
