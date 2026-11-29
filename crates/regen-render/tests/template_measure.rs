// SPDX-License-Identifier: Apache-2.0
//! The Render step of the landing example, measured by the product from the
//! engine's own observations, against the W0 fixtures. The fixture's Render
//! record was derived from the retained coverage and observation records of
//! one generation by a script that shares no code with this crate.
#![cfg(all(feature = "html", feature = "tera"))]
#[path = "../../regen-core/tests/support/measure_check.rs"]
mod check;
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Profile,
    measure::{Bound, Retained},
};
use regen_render::template::{self, ContextInput, OutputContext, Policy, Resource};
use regen_render::template_measure::{self, RenderInput, Report, SideInput};
use serde_json::{Value, json};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
fn file(path: &str) -> Vec<u8> {
    std::fs::read(format!("{ROOT}/{path}")).unwrap_or_else(|error| panic!("{path}: {error}"))
}
fn fixture(name: &str) -> Value {
    serde_json::from_slice(&file(&format!(
        "crates/regen-core/contracts/fixtures/measure/{name}"
    )))
    .unwrap()
}
fn value(document: &impl serde::Serialize) -> Value {
    serde_json::to_value(document).unwrap()
}
fn named<'a>(items: &'a Value, key: &str, id: &str) -> &'a Value {
    items
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item[key] == id)
        .unwrap_or_else(|| panic!("no {key} {id}"))
}

#[test]
fn the_landing_render_equals_the_fixture() {
    let limits = Limits::bounded();
    let (report_template, summary, policy_bytes) = (
        file("examples/documentation/showcase/report.html"),
        file("examples/documentation/showcase/summary.html"),
        file("examples/documentation/showcase/render-policy.json"),
    );
    // The render context of the landing chain is the reconstruction, which is the formatted input byte for byte.
    let context = regen_formats::serialize(
        Profile::Json,
        &file("examples/documentation/showcase/deployment.json"),
        &limits,
        &NeverCancel,
        true,
    )
    .unwrap();
    let policy: Policy = serde_json::from_slice(&policy_bytes).unwrap();
    let rendered = template::render(
        &[
            Resource {
                name: "report.html",
                artifact: "report-template",
                bytes: &report_template,
            },
            Resource {
                name: "summary.html",
                artifact: "report-summary",
                bytes: &summary,
            },
        ],
        "report.html",
        ContextInput {
            bytes: &context,
            artifact: "inverse-result",
        },
        &policy,
        Some(Resource {
            name: "render-policy.json",
            artifact: "render-policy",
            bytes: &policy_bytes,
        }),
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let observations = serde_json::to_vec(&rendered).unwrap();
    let templates = [
        SideInput {
            artifact: "report-template",
            label: "Template",
            media_type: "text/x-tera",
            bytes: &report_template,
        },
        SideInput {
            artifact: "report-summary",
            label: "Summary template",
            media_type: "text/x-tera",
            bytes: &summary,
        },
    ];
    let input = RenderInput {
        id: "render",
        label: "Render",
        context: Bound {
            layer: "rebuilt",
            artifact: "inverse-result",
            label: "Rebuilt JSON",
            role: "intermediate",
            rank: 3,
            lane: 0,
            profile: Profile::Json,
            media_type: "application/json",
            bytes: &context,
        },
        templates: &templates,
        side_inputs: &[SideInput {
            artifact: "render-policy",
            label: "Report rendering policy",
            media_type: "application/json",
            bytes: &policy_bytes,
        }],
        report: Report {
            layer: "report",
            artifact: "report",
            label: "Report",
            rank: 4,
            lane: 0,
            media_type: "text/html",
            bytes: &rendered.bytes,
        },
        rendered: &rendered,
        html: policy.context == OutputContext::HtmlText,
        coverage_id: "render-coverage",
        observations: Retained {
            id: "report-observations",
            bytes: &observations,
        },
    };
    let measured = template_measure::measure(&input, &limits, &NeverCancel).unwrap();
    let (set, trace) = (
        fixture("example.landing.metrics-set.json"),
        fixture("example.landing.element-trace.json"),
    );
    // The report and both retained records are the bytes the fixture was derived from: same digests, same sizes.
    let expected = named(&set["records"], "id", "render");
    assert_eq!(
        json!(regen_core::sha256(&rendered.bytes)),
        expected["output"]["sha256"]
    );
    assert_eq!(
        value(&measured.measured.record.evidence),
        expected["evidence"],
        "the coverage and observation records are byte-identical to the retained ones"
    );
    // The record: every metric with its parts and declarations, the kinds, the node rules, inputs and caveats.
    let record = value(&measured.measured.record);
    for metric in expected["metrics"].as_array().unwrap() {
        assert_eq!(
            named(&record["metrics"], "id", metric["id"].as_str().unwrap()),
            metric
        );
    }
    assert_eq!(record, *expected);
    check::conforms(
        &serde_json::from_slice(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES).unwrap(),
        &record,
    )
    .unwrap();
    check::record_holds(&record).unwrap();
    // The trace: the step with its run rules and sites, the two template layers, the report layer and the context layer.
    assert_eq!(
        value(&measured.measured.step),
        *named(&trace["steps"], "id", "render")
    );
    assert_eq!(
        value(&measured.measured.source),
        *named(&trace["layers"], "id", "rebuilt")
    );
    assert_eq!(
        value(measured.measured.target.as_ref().unwrap()),
        *named(&trace["layers"], "id", "report")
    );
    assert_eq!(
        value(&measured.templates),
        json!([
            named(&trace["layers"], "id", "report-template"),
            named(&trace["layers"], "id", "report-summary")
        ])
    );
    // The renderer as an adapter. Decision: the product supplies the digest of the node-rule table, which the fixture left null.
    let (mut adapter, expected) = (
        value(&measured.adapter),
        named(&set["adapters"], "id", template::IMPLEMENTATION),
    );
    assert_eq!(adapter["table"]["sha256"].as_str().map(str::len), Some(64));
    adapter["table"]["sha256"] = Value::Null;
    assert_eq!(adapter, *expected);
    // What the numbers say: 11 of 12 values written, all 11 read back, 9 keep their spelling, 107 of 847 report bytes.
    let metric = |id: &str| measured.measured.record.metric(id).unwrap();
    assert_eq!(
        (
            metric("coverage.scalars").value,
            metric("coverage.scalars").of,
            metric("fidelity.value").value,
            metric("fidelity.lexeme").value,
            metric("bytes.target_from_source").value,
            metric("bytes.target_from_source").of
        ),
        (Some(11), Some(12), Some(11), Some(9), Some(107), Some(847))
    );
    assert_eq!(
        (
            measured.coverage.covered(),
            measured.coverage.exact(),
            measured.coverage.reversible(),
            measured
                .coverage
                .values
                .iter()
                .filter(|value| value.reason == Some(0))
                .map(|value| value.pointer.as_str())
                .collect::<Vec<_>>()
        ),
        (11, 11, "none", vec!["/owner"])
    );
}
#[test]
fn a_plain_text_render_and_an_unread_context_are_measured_as_what_they_are() {
    let limits = Limits::bounded();
    let (context, source) = (
        br#"{"name":"a<b","count":2,"skip":true}"#.to_vec(),
        b"{{ name }} x{{ count }}{% if skip %}!{% endif %}".to_vec(),
    );
    let policy: Policy = serde_json::from_slice(
        br#"{"context":"plain_text","trusted_safe":false,"environment":{},"attributes":"deny"}"#,
    )
    .unwrap();
    let rendered = template::render(
        &[Resource {
            name: "t.txt",
            artifact: "template",
            bytes: &source,
        }],
        "t.txt",
        ContextInput {
            bytes: &context,
            artifact: "context",
        },
        &policy,
        None,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let observations = serde_json::to_vec(&rendered).unwrap();
    let input = RenderInput {
        id: "render",
        label: "Render",
        context: Bound {
            layer: "context",
            artifact: "context",
            label: "Context",
            role: "source",
            rank: 0,
            lane: 0,
            profile: Profile::Json,
            media_type: "application/json",
            bytes: &context,
        },
        templates: &[SideInput {
            artifact: "template",
            label: "Template",
            media_type: "text/x-tera",
            bytes: &source,
        }],
        side_inputs: &[],
        report: Report {
            layer: "report",
            artifact: "report",
            label: "Report",
            rank: 1,
            lane: 0,
            media_type: "text/plain",
            bytes: &rendered.bytes,
        },
        rendered: &rendered,
        html: policy.context == OutputContext::HtmlText,
        coverage_id: "render-coverage",
        observations: Retained {
            id: "observations",
            bytes: &observations,
        },
    };
    let measured = template_measure::measure(&input, &limits, &NeverCancel).unwrap();
    let record = &measured.measured.record;
    // `skip` is read for control flow and writes nothing: omitted, with the reason; it is in no disposition.
    let metric = |id: &str| record.metric(id).unwrap();
    assert_eq!(
        (
            metric("coverage.scalars").value,
            metric("coverage.scalars").of,
            metric("loss.units").value
        ),
        (Some(2), Some(3), Some(1))
    );
    assert_eq!(
        metric("loss.units")
            .parts
            .iter()
            .map(|part| (part.key.as_str(), part.value))
            .collect::<Vec<_>>(),
        [
            ("not_referenced", Some(0)),
            ("read_not_written", Some(1)),
            ("container_only", Some(0))
        ]
    );
    assert_eq!(
        (
            metric("fidelity.value").relation.as_deref(),
            record.measured.universe.as_str()
        ),
        (Some("plain_text"), "scalar_values")
    );
    assert!(
        record
            .kinds
            .iter()
            .all(|row| row.excluded == 0 && row.failed == 0 && row.mapped <= row.total)
    );
    let document = value(record);
    check::conforms(
        &serde_json::from_slice(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES).unwrap(),
        &document,
    )
    .unwrap();
    check::record_holds(&document).unwrap();
    let trace = json!({"format":"regen.element-trace/1","title":"t","summary":"s","metrics_sha256":null,"layers":[measured.measured.source, measured.templates[0], measured.measured.target],"steps":[measured.measured.step],
        "listing":{"mode":"grouped","method":"groups_for_unaddressed_runs","elements_listed":0,"elements_total":0,"links_listed":0,"links_total":0}});
    check::conforms(
        &serde_json::from_slice(regen_core::ELEMENT_TRACE_SCHEMA_BYTES).unwrap(),
        &trace,
    )
    .unwrap();
    // A report that is not the render result is refused.
    let other = RenderInput {
        report: Report {
            bytes: b"another report",
            ..input.report
        },
        ..input
    };
    assert_eq!(
        template_measure::measure(&other, &limits, &NeverCancel)
            .err()
            .map(|error| error.code),
        Some("render_measure")
    );
}
