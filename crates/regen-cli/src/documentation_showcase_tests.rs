// SPDX-License-Identifier: Apache-2.0
use super::*;

#[test]
fn retained_project_refuses_unbound_or_unsafe_artifacts()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let directory = super::super::tests::Directory::new();
    let project = directory.0.join("examples/report-mapping");
    fs::create_dir_all(&project)?;
    fs::write(project.join("x"), b"x")?;
    let inputs = Inputs::default();
    let root = InputRoot::authorize(&directory.0, &inputs)?;
    let refuse = |field: &str,
                  value: Value,
                  code: &str|
     -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut item = json!({"id":"x","href":"x","bytes":1,"sha256":sha256(b"x")});
        *item.get_mut(field).ok_or("unknown artifact field")? = value;
        fs::write(
            project.join("showcase.json"),
            encode(&json!({"artifacts":[item]}))?,
        )?;
        assert!(
            produce(
                &root,
                "mapped-findings",
                &["private".into()],
                &Limits::bounded()
            )
            .is_err_and(|e| e.code == code),
            "{field}"
        );
        Ok(())
    };
    refuse("sha256", json!(sha256(b"y")), "docs_showcase")?;
    refuse("bytes", json!(2), "docs_showcase")?;
    refuse("href", json!("../x"), "host_path")?;
    refuse("href", json!("private/x"), "docs_showcase")?;
    refuse("id", json!("a.b"), "docs_showcase")?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("x", project.join("link"))?;
        refuse("href", json!("link"), "symlink")?;
    }
    Ok(())
}

#[test]
fn a_project_figure_requires_its_recording_version_and_original_inputs()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let directory = super::super::tests::Directory::new();
    let inputs = Inputs::default();
    let root = InputRoot::authorize(&directory.0, &inputs)?;
    let path = "examples/specification/entries.md";
    let pins = directory.0.join(PROJECT_RECORD);
    fs::create_dir_all(pins.parent().ok_or("parent")?)?;
    fs::create_dir_all(directory.0.join("examples/specification"))?;
    fs::write(directory.0.join(path), b"first")?;
    let model = b"measured model";
    let check = || verify_project(&root, "specification", model, &Limits::bounded());
    let mut record = json!({"format":"regen.documentation-project-cases/1","regen_version":env!("CARGO_PKG_VERSION"),"executable_sha256":sha256(b"program"),"cases":{"specification":{"model_sha256":sha256(model),"inputs":{(path):sha256(b"first")}}}});
    fs::write(&pins, encode(&record)?)?;
    check()?;
    record["regen_version"] = json!("0.0.1");
    fs::write(&pins, encode(&record)?)?;
    assert!(matches!(check(), Err(error) if error.message.contains("recording version")));
    record["regen_version"] = json!(env!("CARGO_PKG_VERSION"));
    fs::write(&pins, encode(&record)?)?;
    fs::write(directory.0.join(path), b"second")?;
    assert!(matches!(check(), Err(error) if error.message.contains(path)));
    Ok(())
}

#[test]
fn native_case_retains_real_outputs_and_both_comparison_relations()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let inputs = Inputs::default();
    let root = InputRoot::authorize(path, &inputs).unwrap();
    let limits = Limits::native_documentation();
    let captured = measure_case(&root, &limits)?;
    let case = &captured.model;
    let records = case["artifacts"].as_array().unwrap();
    let find = |id: &str| records.iter().find(|record| record["id"] == id).unwrap();
    let content = |id: &str| match find(id)["content"].as_str() {
        Some(text) => text,
        None => std::str::from_utf8(&captured.captures[id]).unwrap(),
    };
    for record in records {
        let id = record["id"].as_str().unwrap();
        assert_eq!(record["sha256"], sha256(content(id).as_bytes()));
        assert_eq!(
            record["href"],
            format!(
                "{id}.{}",
                if record["media_type"] == "text/html" {
                    "html"
                } else {
                    "txt"
                }
            )
        );
        if record.get("content").is_none() {
            assert_eq!(record["bytes"], content(id).len());
        }
    }
    let source = find("input")["content"].as_str().unwrap();
    let formatted = find("formatted")["content"].as_str().unwrap();
    let reconstructed = find("inverse-result")["content"].as_str().unwrap();
    let equal = |left: &str, right: &str, relation| {
        crate::format_cli::reconstruction_equal(
            left.as_bytes(),
            right.as_bytes(),
            relation,
            &limits,
        )
        .unwrap()
    };
    // The round trip starts from the normalized input and is compared with it;
    // the original stays retained and both comparisons are recomputed here.
    assert!(equal(source, formatted, "json-values") && !equal(source, formatted, "bytes"));
    assert!(
        equal(formatted, reconstructed, "json-values")
            && equal(source, reconstructed, "json-values")
    );
    let (bytes_equal, original_bytes) = (
        equal(formatted, reconstructed, "bytes"),
        equal(source, reconstructed, "bytes"),
    );
    let spaces = added_spaces(formatted.as_bytes(), reconstructed.as_bytes());
    assert_eq!(bytes_equal, spaces == Some(0));
    // Conversions and formatting share one native JSON writer, so the round
    // trip from the normalized input returns the formatted bytes.
    assert_eq!(reconstructed, formatted);
    let checks: Value = serde_json::from_str(find("checks")["content"].as_str().unwrap()).unwrap();
    assert_eq!(checks["compared_input"], "formatted");
    assert_eq!(checks["formatted_sha256"], sha256(formatted.as_bytes()));
    assert_eq!(checks["selected_relation"]["equal"], true);
    assert_eq!(
        checks["byte_identity"],
        json!({"equal":bytes_equal,"reconstruction_only_adds_spaces":spaces})
    );
    assert_eq!(
        checks["original_input"],
        json!({"selected_relation_equal":true,"byte_identity_equal":original_bytes})
    );
    assert_eq!(
        checks["preformat"],
        json!({"selected_relation_equal":true,"byte_identity_equal":false,"stable_when_formatted_again":true})
    );
    assert_eq!(
        checks["reconversion"]["byte_identity_with_forward"],
        checks["reconversion"]["sha256"] == checks["forward_sha256"]
    );
    let refusal: Value =
        serde_json::from_str(find("refusal")["content"].as_str().unwrap()).unwrap();
    assert_eq!(refusal["code"], "json_toml_null");
    assert_eq!(refusal["target_produced"], false);
    let report = find("report")["content"].as_str().unwrap();
    let parsed_report = regen_render::html::parse(
        report.as_bytes(),
        "report",
        &regen_render::html::ParsePolicy::document_recovery(),
        &limits,
        &NeverCancel,
    )
    .unwrap();
    fn text_nodes(node: &regen_render::html::DomNode, text: &mut String) {
        if let regen_render::html::NodeValue::Text { text: value } = &node.value {
            text.push_str(value);
        }
        for child in &node.children {
            text_nodes(child, text);
        }
    }
    let mut report_text = String::new();
    text_nodes(parsed_report.tree(), &mut report_text);
    assert!(
        report_text.contains("9007199254740993")
            && report_text.contains("false")
            && report_text.contains("/events")
    );
    let evaluation: Value = serde_json::from_str(content("forward-evaluation")).unwrap();
    assert!(
        evaluation["documentation_inputs"]["plan_utf8"]
            .as_str()
            .unwrap()
            .contains("regen.build-plan/1")
    );
    assert!(
        !evaluation["documentation_inputs"]["controls"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let schemas: Value = serde_json::from_str(content("shared-schemas")).unwrap();
    assert_eq!(schemas["controls"].as_object().unwrap().len(), 6);
    for id in [
        "preformat-evaluation",
        "forward-evaluation",
        "inverse-evaluation",
    ] {
        let stage: Value = serde_json::from_str(content(id)).unwrap();
        for control in stage["documentation_inputs"]["controls"]
            .as_array()
            .unwrap()
        {
            if control["artifact"]["role"] != "schema" {
                continue;
            }
            assert!(control.get("content_utf8").is_none());
            assert_eq!(
                control["content_reference"]["artifact_id"],
                "shared-schemas"
            );
            let captured = schemas
                .pointer(control["content_reference"]["pointer"].as_str().unwrap())
                .unwrap();
            assert_eq!(control["artifact"], captured["artifact"]);
            assert_eq!(
                control["artifact"]["sha256"],
                if let Some(path) = captured["source_path"].as_str() {
                    assert_eq!(path, "crates/regen-core/contracts/profiles-v1.json");
                    sha256(regen_core::PROFILES_BYTES)
                } else {
                    sha256(
                        captured["content_utf8"]
                            .as_str()
                            .ok_or("schema content")?
                            .as_bytes(),
                    )
                }
            );
        }
    }
    let fragment = regen_render::showcase::render_fragment_with_trace(
        &encode(&case).unwrap(),
        "native-case",
        &captured.captures["element-trace"],
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let html = String::from_utf8(fragment).unwrap();
    assert!(html.contains("Reading projection lineage and losses"));
    // The page states only what this producer computed for each transformation.
    // Relations sharing a target and a label are one transformation: every one
    // carries exactly one check, on its first relation, and none is unchecked.
    let relations = case["relations"].as_array().unwrap();
    let mut groups = BTreeMap::<(&str, &str), Vec<&Value>>::new();
    for relation in relations {
        groups
            .entry((
                relation["to"].as_str().unwrap(),
                relation["label"].as_str().unwrap(),
            ))
            .or_default()
            .push(relation);
    }
    assert_eq!(
        groups.keys().map(|key| key.1).collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "Compare",
            "Convert",
            "Normalize",
            "Prepare Pod",
            "NixOS",
            "Quadlet",
            "Reconstruct",
            "Refuse null",
            "Render"
        ])
    );
    for members in groups.values() {
        assert!(
            members[0]["check"]["outcome"] != "unchecked"
                && members[0].get("check").is_some()
                && members[1..]
                    .iter()
                    .all(|relation| relation.get("check").is_none())
        );
    }
    assert!(
        html.contains("data-rgs-checked=\"9\" data-rgs-total=\"9\"")
            && !html.contains("class=\"rgs-unchecked\"")
    );
    let inputs = |label: &str| {
        relations
            .iter()
            .filter(|relation| relation["label"] == label)
            .map(|relation| relation["from"].as_str().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        inputs("Render"),
        ["inverse-result", "report-template", "report-summary"]
    );
    assert_eq!(inputs("Compare"), ["formatted", "inverse-result"]);
    assert_eq!(inputs("Prepare Pod"), ["inverse-result"]);
    let pod = content("launch-pod");
    let parsed = regen_formats::workload::parse("pod", pod.as_bytes())?;
    assert_eq!(parsed.workload_id, "ledger");
    assert_eq!(parsed.env["PUBLIC_REGION"], "eu-west");
    assert_eq!(
        parsed.args,
        [
            "check-release-routing",
            "--port=8443",
            "--revision=9007199254740993",
            "--no-activate"
        ]
    );
    for (label, format, id) in [
        ("NixOS", "nixos", "nixos-options"),
        ("Quadlet", "quadlet", "podman-quadlet"),
    ] {
        assert_eq!(inputs(label), ["launch-pod"]);
        let reverse =
            regen_formats::workload::project(format, "pod", content(id).as_bytes(), true, true)?;
        assert_eq!(reverse.candidate, pod.as_bytes());
        assert_eq!(reverse.receipt["applied"], false);
        assert!(html.contains(&format!("id=\"native-case~level-{id}\"")));
    }
    assert!(content("nixos-module").contains("autoStart = false;"));
    assert!(content("nixos-module").contains("\"--revision=9007199254740993\""));
    assert!(content("podman-quadlet").contains(
        "Exec=check-release-routing --port=8443 --revision=9007199254740993 --no-activate\n"
    ));
    let check = |label: &str| {
        &relations
            .iter()
            .find(|relation| relation["label"] == label)
            .unwrap()["check"]
    };
    // Short names for the figure, distinct claims, and one sentence per result.
    let labels = |ids: &[&str]| {
        ids.iter()
            .map(|id| find(id)["label"].as_str().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels(&[
            "input",
            "formatted",
            "forward-result",
            "inverse-result",
            "report",
            "checks",
            "unsupported-input",
            "refusal",
            "report-template",
            "report-summary",
            "render-coverage"
        ]),
        [
            "Original JSON",
            "Normalized JSON",
            "TOML",
            "Rebuilt JSON",
            "Report",
            "Comparison",
            "JSON with null",
            "Refusal",
            "Template",
            "Summary template",
            "Coverage map"
        ]
    );
    assert_eq!(
        [
            "Normalize",
            "Convert",
            "Reconstruct",
            "Compare",
            "Render",
            "Refuse null"
        ]
        .map(|label| check(label)["title"].as_str().unwrap()),
        [
            "Normalization keeps values unchanged",
            "All values carried to TOML",
            "All values carried back",
            "Round trip reversible",
            "All values rendered",
            "Refused as declared"
        ]
    );
    for members in groups.values() {
        let summary = members[0]["check"]["summary"].as_str().unwrap();
        assert!(
            summary.chars().count() <= 140
                && summary.ends_with('.')
                && summary.matches(". ").count() == 0,
            "{summary}"
        );
    }
    // Each stage measure is the scalar values of its own dispositions record, recounted here.
    for (label, evidence) in [
        ("Normalize", "preformat-dispositions"),
        ("Convert", "forward-dispositions"),
        ("Reconstruct", "inverse-dispositions"),
    ] {
        let dispositions: Vec<Value> = serde_json::from_str(content(evidence)).unwrap();
        let typed = dispositions
            .iter()
            .filter(|record| record["unit"]["universe"] == "typed_values")
            .count();
        assert!(
            typed > 0
                && dispositions
                    .iter()
                    .filter(|record| record["unit"]["universe"] == "typed_values")
                    .all(|record| record["disposition"] == "mapped")
        );
        assert_eq!(
            (&check(label)["outcome"], &check(label)["evidence"]),
            (&json!("held"), &json!(evidence))
        );
        let scalars = dispositions
            .iter()
            .filter(|record| {
                record["unit"]["universe"] == "typed_values"
                    && record["unit"]["path"]
                        .as_array()
                        .and_then(|path| path.last())
                        .and_then(Value::as_str)
                        .is_some_and(|kind| {
                            !["object", "array", "string-key", "table", "inline-table"]
                                .contains(&kind)
                        })
            })
            .count();
        assert_eq!(
            check(label)["measure"],
            json!({"covered":scalars,"total":scalars,"unit":"values"})
        );
        assert_eq!(
            check(label)["facts"][0],
            json!({"label":"Values carried","value":format!("{scalars} of {scalars}")})
        );
    }
    assert_eq!(check("Normalize")["reversible"], "values");
    assert_eq!(
        check("Normalize").pointer("/facts/5"),
        Some(&json!({"label":"Stable when normalized again","value":"yes"}))
    );
    // One sentence per step, read from its metrics record: the comparable parts as counts, then what the laws found.
    assert_eq!(
        [
            "Normalize",
            "Convert",
            "Reconstruct",
            "Render",
            "Refuse null"
        ]
        .map(|label| check(label)["summary"].as_str().unwrap()),
        [
            "12 of 12 values, 13 of 13 names and 6 of 6 containers kept, each the same value in the same place; only spacing and spelling changed.",
            "12 of 12 values, 13 of 13 names and 6 of 6 containers carried, each the same value in the same place; restored to the byte both ways.",
            "12 of 12 values, 13 of 13 names and 6 of 6 containers returned, each the same value in the same place; converting again reproduces the TOML.",
            "11 of 12 values written and all 11 read back as their value; owner is not referenced and 2 are respelled as HTML text.",
            "TOML has no null value, so the conversion stops at nested[0] and writes nothing; the 4 units around it are not examined."
        ]
    );
    // The rows count one unit, values, so no row carries a unit word: 12/12, 12/12, 12/12 and 11/12.
    assert!(!html.contains("data-rgs-units") && !html.contains("class=\"rgs-unit\""));
    assert_eq!((html.matches("<span class=\"rgs-count\" aria-hidden=\"true\"><span>12</span><span>/12</span></span>").count(), html.matches("<span class=\"rgs-count\" aria-hidden=\"true\"><span>11</span><span>/12</span></span>").count()), (3, 1));
    // The explorer opens on the inline metrics and the exact trace download.
    assert_eq!(
        case["explore"],
        json!({"trace":"element-trace","metrics":"metrics"})
    );
    assert!(
        find("metrics")["content"].is_string()
            && find("element-trace")["bytes"] == content("element-trace").len()
            && html.contains("element-trace.txt")
            && html.contains("data-rgx-scene")
            && html.contains("Explore")
    );
    assert_eq!(
        regen_formats::serialize(
            Profile::Json,
            formatted.as_bytes(),
            &limits,
            &NeverCancel,
            true
        )
        .unwrap(),
        formatted.as_bytes()
    );
    // Compare decides reversibility from the two recomputed relations; Convert
    // restates it, and Reconstruct is assessed by converting its output again.
    let grade = if bytes_equal { "bytes" } else { "values" };
    assert_eq!(
        (
            &check("Compare")["outcome"],
            &check("Compare")["reversible"],
            &check("Compare")["evidence"]
        ),
        (&json!("held"), &json!(grade), &json!("checks"))
    );
    assert_eq!(
        check("Compare")["facts"],
        json!([{"label":"Relation","value":"json-values"},{"label":"Values equal","value":"yes"},{"label":"Bytes identical","value":yes(bytes_equal)},
        {"label":"Byte difference","value":if bytes_equal { "none".to_owned() } else { format!("{} added spaces, nothing else", spaces.unwrap()) }},
        {"label":"Values equal to original","value":"yes"},{"label":"Bytes identical to original","value":yes(original_bytes)}])
    );
    assert_eq!(
        (
            &check("Convert")["reversible"],
            &checks["assessed_reversibility"]
        ),
        (&json!(grade), &json!(grade))
    );
    let reconverted = regen_formats::toml::from_json_checked(
        &regen_formats::json::Document::parse(reconstructed.as_bytes(), &limits).unwrap(),
        &limits,
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(reconverted).unwrap().trim_end(),
        find("forward-result")["content"]
            .as_str()
            .unwrap()
            .trim_end()
    );
    assert_eq!(
        (
            &check("Reconstruct")["reversible"],
            &check("Reconstruct")["facts"][5]
        ),
        (
            &json!("bytes"),
            &json!({"label":"Converting again reproduces the TOML","value":"yes"})
        )
    );
    assert_eq!(check("Refuse null")["outcome"], "refused");
    assert_eq!(
        check("Refuse null")["facts"],
        json!([{"label":"Refusal code","value":"json_toml_null"},{"label":"Output produced","value":"no"},{"label":"Declared by the rule table","value":"1 of 1"},
        {"label":"Addresses a source element","value":"1 of 1"},{"label":"Units failed and unknown","value":"1 and 4"}])
    );
    // Render coverage: the one value no template reads is omitted with its
    // reason; every carried value reads back from its recorded report range.
    let coverage: Value = serde_json::from_str(content("render-coverage")).unwrap();
    assert_eq!(
        (
            &coverage["format"],
            &coverage["context"]["sha256"],
            &coverage["output_sha256"]
        ),
        (
            &json!("regen.documentation-render-coverage/1"),
            &json!(sha256(reconstructed.as_bytes())),
            &json!(sha256(report.as_bytes()))
        )
    );
    let values = coverage["values"].as_array().unwrap();
    let leaves = |value: &Value| {
        fn count(value: &Value) -> usize {
            match value {
                Value::Array(items) => items.iter().map(count).sum(),
                Value::Object(members) => members.values().map(count).sum(),
                _ => 1,
            }
        }
        count(value)
    };
    let context: Value = serde_json::from_str(reconstructed).unwrap();
    assert_eq!(values.len(), leaves(&context));
    let mut ranges = 0;
    for value in values {
        let expected = context.pointer(value["pointer"].as_str().unwrap()).unwrap();
        let (start, end) = (
            value["source"]["start"].as_u64().unwrap() as usize,
            value["source"]["end"].as_u64().unwrap() as usize,
        );
        assert_eq!(
            serde_json::from_str::<Value>(&reconstructed[start..end]).unwrap(),
            *expected
        );
        if value["pointer"] == "/owner" {
            assert_eq!(
                (
                    &value["state"],
                    &value["reason"],
                    value["outputs"].as_array().unwrap().len()
                ),
                (&json!("omitted"), &json!("not_referenced"), 0)
            );
            continue;
        }
        assert_eq!(
            (&value["state"], &value["reason"]),
            (&json!("carried"), &Value::Null)
        );
        let text = expected
            .as_str()
            .map_or_else(|| expected.to_string(), str::to_owned);
        for output in value["outputs"].as_array().unwrap() {
            let written = &report[output["start"].as_u64().unwrap() as usize
                ..output["end"].as_u64().unwrap() as usize];
            assert_eq!(
                (written.replace("&#x2F;", "/"), &output["read_back"]),
                (text.clone(), &json!(true))
            );
            ranges += 1;
        }
    }
    assert_eq!(
        values
            .iter()
            .find(|value| value["pointer"] == "/title")
            .unwrap()["outputs"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let carried = values.len() - 1;
    assert_eq!(
        (
            &check("Render")["outcome"],
            &check("Render")["reversible"],
            &check("Render")["evidence"]
        ),
        (&json!("failed"), &json!("none"), &json!("render-coverage"))
    );
    assert_eq!(
        check("Render")["measure"],
        json!({"covered":carried,"total":values.len(),"unit":"values"})
    );
    assert_eq!(
        check("Render")["facts"],
        json!([{"label":"Values written","value":format!("{carried} of {}", values.len())},
        {"label":"Read back as their value","value":format!("{carried} of {carried}")},{"label":"Keep their spelling","value":format!("{} of {carried}", carried - 2)},{"label":"Omitted: not referenced","value":"1"},
        {"label":"Report bytes from values","value":format!("107 of {}", report.len())},{"label":"Report byte ranges recorded","value":ranges.to_string()}])
    );
    let parts = check("Render")["parts"].as_array().unwrap();
    assert_eq!(
        parts[0],
        json!({"part":"/owner","state":"omitted","detail":"No template expression reads this value."})
    );
    assert_eq!(
        (
            parts.len(),
            parts[1..].iter().all(|part| part["state"] == "carried"
                && part["detail"]
                    .as_str()
                    .unwrap()
                    .starts_with("Report bytes "))
        ),
        (values.len(), true)
    );
    let summary = case["summary"].as_str().ok_or("missing showcase summary")?;
    assert!(
        !report.contains("platform-team")
            && summary.contains("which value the template omits")
            && summary.contains("NixOS")
            && summary.contains("Podman Quadlet")
    );
    assert_eq!(crate::format_cli::value_coverage(br#"[{"unit":{"universe":"typed_values"},"disposition":"mapped"},{"unit":{"universe":"typed_values"},"disposition":"passthrough"},{"unit":{"universe":"typed_values"},"disposition":"excluded"},{"unit":{"universe":"syntax"},"disposition":"excluded"}]"#), Some((2, 3, 1)));
    assert_eq!(crate::format_cli::value_coverage(b"[]"), None);
    assert_eq!(
        crate::format_cli::value_coverage(br#"{"unexpected":true}"#),
        None
    );
    // Guard both native component admission and the second JSON-escaping layer
    // used by the actual documentation page; neither capacity is enlarged.
    assert!(encode(&html).unwrap().len() <= BOUNDED.normalized as usize - 4096);
    assert!(encode(case).unwrap().len() as u64 <= limits.control_bytes);
    for id in [
        "preformat-provenance",
        "forward-provenance",
        "inverse-provenance",
        "preformat-dispositions",
        "forward-dispositions",
        "inverse-dispositions",
        "shared-schemas",
    ] {
        assert!(find(id).get("content").is_none());
        assert!(captured.captures.contains_key(id));
    }
    Ok(())
}

fn coverage_of(template: &str, context: &str) -> (Value, Value, String) {
    use regen_render::template::{
        AttributePolicy, ContextInput, OutputContext, Policy, Resource, render,
    };
    let limits = Limits::bounded();
    let policy = Policy {
        context: OutputContext::HtmlText,
        trusted_safe: false,
        environment: BTreeMap::new(),
        attributes: AttributePolicy::Deny,
    };
    let rendered = render(
        &[Resource {
            name: "page.html",
            artifact: "template",
            bytes: template.as_bytes(),
        }],
        "page.html",
        ContextInput {
            bytes: context.as_bytes(),
            artifact: "context",
        },
        &policy,
        None,
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let observations = encode(&rendered).unwrap();
    let measured = template_measure::measure(
        &template_measure::RenderInput {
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
                bytes: context.as_bytes(),
            },
            templates: &[template_measure::SideInput {
                artifact: "template",
                label: "Template",
                media_type: "text/x-tera",
                bytes: template.as_bytes(),
            }],
            side_inputs: &[],
            report: template_measure::Report {
                layer: "report",
                artifact: "report",
                label: "Report",
                rank: 1,
                lane: 0,
                media_type: "text/html",
                bytes: &rendered.bytes,
            },
            rendered: &rendered,
            html: true,
            coverage_id: "render-coverage",
            observations: Retained {
                id: "observations",
                bytes: &observations,
            },
        },
        &limits,
        &NeverCancel,
    )
    .unwrap();
    (
        measured.coverage.record.clone(),
        render_check(&measured.coverage, &measured.measured.record),
        String::from_utf8(rendered.bytes).unwrap(),
    )
}

#[test]
fn render_coverage_names_each_omitted_value_with_its_reason_and_reads_carried_values_back() {
    let context =
        r#"{"title":"A & B","enabled":true,"unused":"kept out","count":3,"tags":["x","y"]}"#;
    // One value is never read, one only steers a condition, one container is written whole.
    let (record, check, output) = coverage_of(
        "<p>{% if enabled %}{{ title }}{% endif %}</p><p>{{ count }}</p><p>{{ tags }}</p>",
        context,
    );
    assert_eq!(output, "<p>A &amp; B</p><p>3</p><p>[x, y]</p>");
    assert_eq!(
        (&check["outcome"], &check["title"], &check["reversible"]),
        (
            &json!("failed"),
            &json!("All values rendered"),
            &json!("none")
        )
    );
    assert_eq!(
        check["measure"],
        json!({"covered":2,"total":6,"unit":"values"})
    );
    assert_eq!(
        check["parts"],
        json!([
        {"part":"/enabled","state":"omitted","detail":"Read only for control flow (if); no report bytes are attributed to it."},
        {"part":"/unused","state":"omitted","detail":"No template expression reads this value."},
        {"part":"/tags/0","state":"omitted","detail":"Only its enclosing array or object is written as a whole; it has no report range of its own."},
        {"part":"/tags/1","state":"omitted","detail":"Only its enclosing array or object is written as a whole; it has no report range of its own."},
        {"part":"/title","state":"carried","detail":"Report bytes 3–12 (template)"},
        {"part":"/count","state":"carried","detail":"Report bytes 19–20 (template)"}])
    );
    assert_eq!(
        check["facts"],
        json!([{"label":"Values written","value":"2 of 6"},{"label":"Read back as their value","value":"2 of 2"},{"label":"Keep their spelling","value":"1 of 2"},
        {"label":"Omitted: not referenced","value":"1"},{"label":"Omitted: read but not written","value":"1"},{"label":"Omitted: only inside a container","value":"2"}])
    );
    assert_eq!(
        check["summary"],
        "2 of 6 values written and all 2 read back as their value; enabled and unused and 2 more are left out and 1 is respelled as HTML text."
    );
    let value = |pointer: &str| {
        record["values"]
            .as_array()
            .unwrap()
            .iter()
            .find(|value| value["pointer"] == pointer)
            .unwrap()
            .clone()
    };
    assert_eq!(
        (
            &value("/enabled")["reason"],
            &value("/enabled")["read_by"],
            &value("/unused")["reason"],
            &value("/tags/1")["reason"]
        ),
        (
            &json!("read_not_written"),
            &json!(["if"]),
            &json!("not_referenced"),
            &json!("container_only")
        )
    );
    assert_eq!(value("/title")["outputs"][0]["read_back"], true);
    assert_eq!(
        (&output[3..12], &context[9..16]),
        ("A &amp; B", "\"A & B\"")
    );
    assert_eq!(
        (
            &value("/title")["source"],
            &record["universe"]["member_names_outside"],
            &record["universe"]["containers_outside"]
        ),
        (&json!({"start":9,"end":16}), &json!(5), &json!(2))
    );
    // Full coverage is not reversibility: a transformed value is written but cannot be read back.
    let (_, exact, _) = coverage_of(
        "<p>{{ title }} {{ count }}</p>",
        r#"{"title":"A & B","count":3}"#,
    );
    assert_eq!(
        (&exact["outcome"], &exact["measure"], &exact["reversible"]),
        (
            &json!("held"),
            &json!({"covered":2,"total":2,"unit":"values"}),
            &json!("values")
        )
    );
    assert_eq!(
        exact["summary"],
        "2 of 2 values written and all 2 read back as their value; 1 is respelled as HTML text."
    );
    let (_, changed, output) = coverage_of(
        "<p>{{ title | upper }} {{ count }}</p>",
        r#"{"title":"Tea & milk","count":3}"#,
    );
    assert_eq!(output, "<p>TEA &amp; MILK 3</p>");
    assert_eq!(
        (
            &changed["outcome"],
            &changed["measure"],
            &changed["reversible"]
        ),
        (
            &json!("held"),
            &json!({"covered":2,"total":2,"unit":"values"}),
            &json!("none")
        )
    );
    assert_eq!(
        changed["facts"][1],
        json!({"label":"Read back as their value","value":"1 of 2"})
    );
    assert_eq!(
        changed["summary"],
        "2 of 2 values written, 1 of them reading back as their value; 1 is respelled as HTML text."
    );
    assert_eq!(
        changed["parts"][0],
        json!({"part":"/title","state":"carried","detail":"Report bytes 3–17 (template); the written text is not the value's own text"})
    );
    assert_eq!(
        (
            added_spaces(b"{\"a\":1}", b"{\"a\": 1}"),
            added_spaces(b"{\"a\":1}", b"{\"a\":2}"),
            added_spaces(b"ab", b"ab")
        ),
        (Some(1), None, Some(0))
    );
}

#[test]
fn preformatting_is_stable_and_the_round_trip_from_it_is_compared_byte_for_byte() {
    let limits = Limits::native_documentation();
    let native = crate::format_cli::DocumentationProducer::new(&limits).unwrap();
    let run = |input: &[u8], from, to| {
        let (evaluation, _) = native.transform(input, from, to, &limits).unwrap();
        let read = |id: &str| {
            evaluation
                .generation
                .get(id)
                .unwrap()
                .read_bytes(BOUNDED.attachment, &NeverCancel)
                .unwrap()
                .to_vec()
        };
        (
            read("result"),
            crate::format_cli::value_coverage(&read("dispositions")).unwrap(),
        )
    };
    let original =
        " { \"n\" : 9007199254740993 ,\r\n \"text\" : \"\\u00e9\", \"list\" : [ false , 7 ] }\n"
            .as_bytes();
    let (formatted, kept) = run(original, Profile::Json, Profile::Json);
    assert_eq!(
        String::from_utf8(formatted.clone()).unwrap(),
        "{\"n\":9007199254740993,\"text\":\"é\",\"list\":[false,7]}\n"
    );
    assert_eq!((kept.0, kept.0 > 0), (kept.1, true));
    assert!(
        crate::format_cli::reconstruction_equal(original, &formatted, "json-values", &limits)
            .unwrap()
    );
    // Formatting the formatted bytes passes every unit through unchanged.
    let (again, passed) = run(&formatted, Profile::Json, Profile::Json);
    assert_eq!((again, passed.0), (formatted.clone(), passed.1));
    let (toml, _) = run(&formatted, Profile::Json, Profile::Toml);
    let (reconstructed, _) = run(&toml, Profile::Toml, Profile::Json);
    assert!(
        crate::format_cli::reconstruction_equal(&formatted, &reconstructed, "json-values", &limits)
            .unwrap()
    );
    // Conversions into JSON write through the JSON format's own writer, so
    // the round trip from the normalized input returns it byte for byte.
    let identical =
        crate::format_cli::reconstruction_equal(&formatted, &reconstructed, "bytes", &limits)
            .unwrap();
    assert_eq!(
        String::from_utf8(reconstructed.clone()).unwrap(),
        "{\"n\":9007199254740993,\"text\":\"é\",\"list\":[false,7]}\n"
    );
    assert_eq!(
        (
            identical,
            added_spaces(&formatted, &reconstructed),
            reconstructed == formatted
        ),
        (true, Some(0), true)
    );
    // From the unformatted original the same values return, in other bytes.
    assert!(
        !crate::format_cli::reconstruction_equal(original, &reconstructed, "bytes", &limits)
            .unwrap()
    );
    assert_eq!(
        regen_formats::serialize(Profile::Json, &reconstructed, &limits, &NeverCancel, true)
            .unwrap(),
        formatted
    );
}

#[test]
fn markdown_requests_cannot_choose_paths_or_commands() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"));
    let inputs = Inputs::default();
    let root = InputRoot::authorize(path, &inputs).unwrap();
    let pages = [Page {
        order: None,
        description: None,
        features: Vec::new(),
        assurance: Vec::new(),
        source: "README.md".into(),
        title: "Case".into(),
        slug: String::new(),
        id: "case".into(),
    }];
    let mut closure = Closure {
        blobs: Vec::new(),
        total: 0,
    };
    let mut assets = BTreeMap::new();
    let mut cases = BTreeMap::new();
    let limits = Limits::bounded();
    let mut adapter = Adapter {
        regen_brand: false,
        root: &root,
        inputs: &root,
        path,
        pages: &pages,
        closure: &mut closure,
        assets: &mut assets,
        showcases: &mut cases,
        rewrites: Vec::new(),
        diagram_palette: None,
        includes: &NO_INCLUDES,
        identifiers: None,
        pending: &mut Default::default(),
        excluded_components: &[],
        missing_links: MissingLinks::Refuse,
        included: Vec::new(),
        components: BTreeSet::new(),
        embeds: Default::default(),
        layout: true,
        limits: &limits,
        routing: None,
    };
    for request in [
        r#"{"producer":"document-engine","command":"shell"}"#,
        r#"{"producer":"document-engine","input":"../../private"}"#,
        r#"{"producer":"document-engine","layout":"float"}"#,
        r#"{"producer":"unknown"}"#,
    ] {
        assert!(
            Request::parse(request.as_bytes(), &limits)
                .and_then(|request| adapter.showcase_fragment(&pages[0], &request, "closed"))
                .is_err()
        );
    }
    assert!(cases.is_empty());
    assert!(assets.is_empty());
}

#[test]
fn size_diagnostic_counts_exact_json_without_serialized_copies() {
    let case = json!({"artifacts":[{"id":"unicode","content":"é\n\""}]});
    let diagnostic = size_breakdown(&case, 4096).unwrap();
    assert!(diagnostic.contains(&format!(
        "manifest_json_bytes={}",
        serde_json::to_vec(&case).unwrap().len()
    )));
    assert!(diagnostic.contains("unicode:utf8=4,"));
    assert!(size_breakdown(&case, 4).is_err());
}

#[test]
fn external_captures_move_once_and_manifest_root_and_nested_routes_stay_exact() {
    let trace = b"complete native trace\n";
    let case = Case::capture(json!({"format":regen_render::showcase::FORMAT,"title":"Capture routing","summary":"Fixture",
        "artifacts":[artifact("input","Input","input","text/plain",b"A").unwrap(),
            artifact("trace","Trace","trace","application/json",trace).unwrap()],"relations":[],"notes":[]})).unwrap();
    let canonical = case.model.clone();
    let landing = case
        .presentation("index.html", "guide/assets/showcase/document-engine")
        .unwrap();
    assert_eq!(
        landing["artifacts"][1]["href"],
        "guide/assets/showcase/document-engine/trace.txt"
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR"));
    let inputs = Inputs::default();
    let root = InputRoot::authorize(path, &inputs).unwrap();
    let pages = [
        Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: "README.md".into(),
            title: "Home".into(),
            slug: String::new(),
            id: "home".into(),
        },
        Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: "README.md".into(),
            title: "Nested".into(),
            slug: "nested".into(),
            id: "nested".into(),
        },
    ];
    let mut closure = Closure {
        blobs: Vec::new(),
        total: 0,
    };
    let mut assets = BTreeMap::new();
    let mut cases = BTreeMap::from([("document-engine".into(), case)]);
    let limits = Limits::bounded();
    let mut adapter = Adapter {
        regen_brand: false,
        root: &root,
        inputs: &root,
        path,
        pages: &pages,
        closure: &mut closure,
        assets: &mut assets,
        showcases: &mut cases,
        rewrites: Vec::new(),
        diagram_palette: None,
        includes: &NO_INCLUDES,
        identifiers: None,
        pending: &mut Default::default(),
        excluded_components: &[],
        missing_links: MissingLinks::Refuse,
        included: Vec::new(),
        components: BTreeSet::new(),
        embeds: Default::default(),
        layout: true,
        limits: &limits,
        routing: None,
    };
    let request = &Request {
        producer: "document-engine".into(),
        layout: Layout::Auto,
    };
    let first = String::from_utf8(
        adapter
            .showcase_fragment(&pages[0], request, "first")
            .unwrap(),
    )
    .unwrap();
    let nested = String::from_utf8(
        adapter
            .showcase_fragment(&pages[1], request, "nested")
            .unwrap(),
    )
    .unwrap();
    assert!(first.contains("href=\"assets/showcase/document-engine/trace.txt\""));
    assert!(nested.contains("href=\"../assets/showcase/document-engine/trace.txt\""));
    drop(adapter);
    assert!(cases["document-engine"].captures.is_empty());
    assert_eq!(cases["document-engine"].model, canonical);
    let captured = closure
        .blobs
        .iter()
        .find(|blob| blob.name == "showcase/document-engine/trace")
        .unwrap();
    assert_eq!(captured.bytes.as_slice(), &trace[..]);
    assert_eq!(
        captured.artifact.digest(),
        canonical["artifacts"][1]["sha256"].as_str().unwrap()
    );
    let manifest = closure
        .blobs
        .iter()
        .find(|blob| blob.name == "showcase/document-engine/manifest")
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&manifest.bytes).unwrap(),
        canonical
    );
    assert_eq!(closure.blobs.len(), 3);
}

#[test]
fn drill_down_views_restate_native_records_and_adapter_tables()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    use regen_formats::rules::{Effect, adapter};
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let inputs = Inputs::default();
    let root = InputRoot::authorize(path, &inputs).unwrap();
    let limits = Limits::native_documentation();
    let captured = measure_case(&root, &limits)?;
    let case = &captured.model;
    let view = |id: &str| {
        case["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|view| view["id"] == id)
            .unwrap_or_else(|| panic!("view {id}"))
    };
    let check = |label: &str| {
        &case["relations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|relation| relation["label"] == label && relation["check"].is_object())
            .unwrap()["check"]
    };
    let record = |id: &str| -> Vec<Value> {
        let artifact = case["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|artifact| artifact["id"] == id)
            .unwrap();
        serde_json::from_slice(
            artifact["content"]
                .as_str()
                .map(str::as_bytes)
                .unwrap_or_else(|| &captured.captures[id][..]),
        )
        .unwrap()
    };
    for (label, id) in [
        ("Prepare Pod", "prepare-pod"),
        ("NixOS", "nixos-options"),
        ("Quadlet", "podman-quadlet"),
    ] {
        assert_eq!(check(label)["view"], id);
        assert_eq!(check(label)["outcome"], "held");
        assert!(check(label).get("measure").is_none());
        assert_eq!(view(id)["level"], "transformation");
    }
    assert_eq!(check("NixOS")["evidence"], "nixos-module");
    // Every transformation opens a view; the three conversions open their adapter's table from there.
    for (label, id, rules) in [
        ("Normalize", "format", "rules-json-format"),
        ("Convert", "convert", "rules-json-to-toml"),
        ("Reconstruct", "reconstruct", "rules-toml-to-json"),
        ("Render", "render", "rules-template"),
        ("Compare", "compare", "rules-comparison"),
        ("Refuse null", "refuse-null", "rules-json-to-toml"),
    ] {
        assert_eq!(
            (
                &check(label)["view"],
                &view(id)["adapter"],
                &view(id)["level"],
                &view(rules)["level"]
            ),
            (
                &json!(id),
                &json!(rules),
                &json!("transformation"),
                &json!("adapter")
            ),
            "{label}"
        );
    }
    for (stage, mode, from, to) in [
        ("format", "same-profile", Profile::Json, Profile::Json),
        (
            "convert",
            "json-to-toml-checked",
            Profile::Json,
            Profile::Toml,
        ),
        (
            "reconstruct",
            "toml-to-json-checked",
            Profile::Toml,
            Profile::Json,
        ),
    ] {
        let table = adapter(mode, from, to).unwrap();
        let records = record(&format!(
            "{}-dispositions",
            match stage {
                "format" => "preformat",
                "convert" => "forward",
                _ => "inverse",
            }
        ));
        // The stage's views count each typed value once: the top view and the member views it opens.
        let own: Vec<&Value> = case["views"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|view| {
                view["id"]
                    .as_str()
                    .is_some_and(|id| id == stage || id.starts_with(&format!("{stage}-")))
            })
            .collect();
        let counted = |state: &str| {
            own.iter()
                .flat_map(|view| view["rules"].as_array().unwrap())
                .filter(|rule| rule["state"] == state)
                .map(|rule| rule["count"].as_u64().unwrap())
                .sum::<u64>()
        };
        let typed = records
            .iter()
            .filter(|record| record["unit"]["universe"] == "typed_values")
            .count() as u64;
        assert_eq!(
            (counted("mapped"), counted("excluded")),
            (typed, records.len() as u64 - typed),
            "{stage}"
        );
        // The row's measure and the view's units are the step's metrics record: scalar values on the row, typed values and losses in the view.
        let metrics: Value = serde_json::from_str(
            case["artifacts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|artifact| artifact["id"] == "metrics")
                .unwrap()["content"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        let measured = metrics["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|record| record["id"] == stage)
            .unwrap();
        let metric = |id: &str| {
            measured["metrics"]
                .as_array()
                .unwrap()
                .iter()
                .find(|metric| metric["id"] == id)
                .unwrap()
        };
        assert_eq!(
            (
                metric("coverage.typed_values")["value"].as_u64(),
                metric("loss.units")["value"].as_u64()
            ),
            (Some(typed), Some(records.len() as u64 - typed)),
            "{stage}"
        );
        assert_eq!(
            check(match stage {
                "format" => "Normalize",
                "convert" => "Convert",
                _ => "Reconstruct",
            })
            .pointer("/measure/covered"),
            Some(&metric("coverage.scalars")["value"])
        );
        // The table claims no exclusion the run did not record, and every rule a view shows is the table's.
        for rule in table
            .rules
            .iter()
            .filter(|rule| rule.effect == Effect::Excluded)
        {
            assert!(
                records
                    .iter()
                    .any(|record| record["unit"]["universe"] == rule.universe
                        && record["disposition"] == "excluded"
                        && record["policy"]["id"] == "normalization-loss"),
                "{stage}: {}",
                rule.universe
            );
        }
        assert!(
            own.len() > 1
                && own[0]["rules"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|rule| rule["opens"] == format!("{stage}-service")),
            "{stage} opens a member view"
        );
    }
    // Convert, by structure: scalars that share a rule share a row, a small array follows its row, a large member opens.
    let rows: Vec<(String, String, u64)> = view("convert")["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rule| {
            (
                rule["source"]["label"].as_str().unwrap().to_owned(),
                rule["label"].as_str().unwrap().to_owned(),
                rule["count"].as_u64().unwrap(),
            )
        })
        .collect();
    let expect = |name: &str, rule: &str, count: u64| {
        assert!(
            rows.contains(&(name.to_owned(), rule.to_owned(), count)),
            "{name} {rule} {count} in {rows:?}"
        )
    };
    expect("whole document", "one document", 1);
    expect("root", "object → table", 1);
    expect("title, owner", "string → string", 2);
    expect("revision", "number → integer", 1);
    expect("enabled", "boolean → boolean", 1);
    expect("regions", "array → array", 1);
    expect("regions[*]", "string → string", 2);
    expect("service", "object → inline table", 1);
    expect("title, revision, enabled, +3", "member name → key", 6);
    expect(
        "Syntax, punctuation and spacing",
        "excluded: normalization-loss",
        299,
    );
    let inside: Vec<(&str, u64)> = view("convert-service")["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rule| {
            (
                rule["label"].as_str().unwrap(),
                rule["count"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        inside,
        [
            ("member name → key", 7),
            ("string → string", 5),
            ("number → integer", 1),
            ("array → array", 1),
            ("object → inline table", 2)
        ]
    );
    // The adapter view is the table: one row per rule, same-type rules sharing one, each refusal with its code.
    let rules = view("rules-json-to-toml")["rules"].as_array().unwrap();
    let table = adapter("json-to-toml-checked", Profile::Json, Profile::Toml).unwrap();
    let refusals: Vec<&str> = table
        .rules
        .iter()
        .filter_map(|rule| match rule.effect {
            Effect::Refused { code } => Some(code),
            _ => None,
        })
        .collect();
    assert_eq!(
        rules
            .iter()
            .filter(|rule| rule["state"] == "refused")
            .map(|rule| rule["label"]
                .as_str()
                .unwrap()
                .trim_start_matches("refused: "))
            .collect::<Vec<_>>(),
        refusals
    );
    assert!(
        refusals.contains(&"json_toml_null")
            && rules[0]["label"] == "same type"
            && rules.last().unwrap()["label"] == "excluded: normalization-loss"
    );
    assert!(view("rules-json-to-toml")["summary"].as_str().unwrap().ends_with("pre-formatted input returns as the same bytes, other input as equal values (json-values); an integer written -0 returns as 0."));
    // The refusal view names the value the executed conversion stopped at.
    let refused = &view("refuse-null")["rules"][0];
    assert_eq!(
        (
            &refused["label"],
            &refused["source"]["label"],
            &refused["source"]["kind"]
        ),
        (
            &json!("refused: json_toml_null"),
            &json!("nested[0]"),
            &json!("null")
        )
    );
    // Render: every scalar of the coverage record is in one row; the absent one keeps its reason.
    let render = view("render")["rules"].as_array().unwrap();
    assert_eq!(
        render
            .iter()
            .filter(|rule| rule["source"].is_object())
            .map(|rule| rule["count"].as_u64().unwrap())
            .sum::<u64>(),
        check("Render")["measure"]["total"].as_u64().unwrap()
    );
    assert!(
        render.iter().any(|rule| rule["label"] == "{{ title }}"
            && rule["target"]["kind"] == "2 templates"
            && rule["target"]["label"] == "bytes 181–196, 273–288")
            && render.iter().any(|rule| rule["label"] == "not referenced"
                && rule["state"] == "omitted"
                && rule["source"]["label"] == "owner")
    );
    assert_eq!(render.last().unwrap()["label"], "template text");
    // Compare: one row per relation that holds; here every member returns byte for byte.
    assert_eq!(
        view("compare")["rules"],
        json!([{"label":"identical bytes","state":"mapped","count":6,"source":{"label":"title, revision, enabled, +3","kind":"6 members"},"target":{"label":"title, revision, enabled, +3","kind":"6 members"}}])
    );
    let relation: Vec<(&str, &str)> = view("rules-comparison")["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rule| {
            (
                rule["source"]["label"].as_str().unwrap(),
                rule["state"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        relation,
        [
            ("spacing and line breaks", "mapped"),
            ("string escape spelling", "mapped"),
            ("number spelling", "omitted"),
            ("member order", "omitted"),
            ("value", "omitted")
        ]
    );
    // The renderer admits the whole case and writes every level once.
    let html = String::from_utf8(
        regen_render::showcase::render_fragment_with_trace(
            &encode(
                &captured
                    .presentation("index.html", "guide/assets/showcase/document-engine")
                    .unwrap(),
            )
            .unwrap(),
            "lineage",
            &captured.captures["element-trace"],
            &limits,
            &NeverCancel,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        html.matches("<div class=\"rgs-level\"").count(),
        case["views"].as_array().unwrap().len()
    );
    assert!(
        html.contains("id=\"lineage~level-convert\"")
            && html.contains(
                "data-rgs-into=\"lineage~level-rules-json-to-toml\">Open JSON to TOML rules</a>"
            )
    );
    Ok(())
}

#[test]
fn the_manifest_carries_the_metrics_and_trace_of_the_fixtures()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let inputs = Inputs::default();
    let root = InputRoot::authorize(path, &inputs).unwrap();
    let captured = measure_case(&root, &Limits::native_documentation())?;
    let set = captured.model["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|artifact| artifact["id"] == "metrics")
        .unwrap()["content"]
        .as_str()
        .unwrap();
    let traced = std::str::from_utf8(&captured.captures["element-trace"])?;
    // The two records the page reads are the W0 fixtures in every metric value, rule count, link and end; the
    // differences are the recorded decisions the shared comparison names.
    crate::measure_cli::tests::landing_equals_fixtures(
        &serde_json::from_str(set).unwrap(),
        &serde_json::from_str(traced).unwrap(),
        &sha256(set.as_bytes()),
        true,
    );
    // Each measured row uses its record's scalar coverage.
    let metrics: Value = serde_json::from_str(set).unwrap();
    for (label, id) in [
        ("Normalize", "format"),
        ("Convert", "convert"),
        ("Reconstruct", "reconstruct"),
        ("Render", "render"),
    ] {
        let check = &captured.model["relations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|relation| relation["label"] == label && relation["check"].is_object())
            .unwrap()["check"];
        let record = metrics["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|record| record["id"] == id)
            .unwrap();
        let scalars = record["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|metric| metric["id"] == "coverage.scalars")
            .unwrap();
        assert_eq!(
            (
                &check["measure"]["covered"],
                &check["measure"]["total"],
                check["measure"]["unit"].as_str()
            ),
            (&scalars["value"], &scalars["of"], Some("values")),
            "{label}"
        );
    }
    Ok(())
}

#[test]
fn the_landing_fragment_fits_the_html_budget_of_one_page()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let inputs = Inputs::default();
    let root = InputRoot::authorize(path, &inputs).unwrap();
    let limits = Limits::native_documentation();
    let captured = measure_case(&root, &limits)?;
    let model = captured
        .presentation("index.html", "guide/assets/showcase/document-engine")
        .unwrap();
    let fragment = regen_render::showcase::render_fragment_with_trace(
        &encode(&model).unwrap(),
        "landing-showcase",
        &captured.captures["element-trace"],
        &limits,
        &NeverCancel,
    )
    .unwrap();
    // The site observes a page's HTML at about one unit a byte and admits at most 1,000,000 units. The landing page adds
    // some 20,000 units around this fragment, so the fragment keeps a margin: with the two measurement records
    // classified token by token (media type application/json) it needs more than the whole budget.
    let mut budget = limits;
    budget.units = 900_000;
    regen_render::html::parse(
        &fragment,
        "landing",
        &regen_render::html::ParsePolicy::document_recovery(),
        &budget,
        &NeverCancel,
    )
    .map(|_| ())
    .unwrap();
    let artifact = |id: &str| {
        captured.model["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|artifact| artifact["id"] == id)
            .unwrap()
    };
    assert_eq!(
        (
            artifact("metrics")["media_type"].as_str(),
            artifact("element-trace")["media_type"].as_str()
        ),
        (Some(METRICS_MEDIA_TYPE), Some(TRACE_MEDIA_TYPE))
    );
    assert!(METRICS_MEDIA_TYPE.ends_with("+json") && TRACE_MEDIA_TYPE.ends_with("+json"));
    // The landing page now mounts deployment-review with its own element trace and metrics set.
    let deployment = deployment::measure(&limits, &mut |path| {
        root.capture(path, Ceilings::of(&limits).attachment)
    })?;
    let deploy_model = deployment
        .presentation("index.html", "guide/assets/showcase/deployment-review")
        .unwrap();
    let deploy_fragment = regen_render::showcase::render_fragment_with_trace(
        &encode(&deploy_model).unwrap(),
        "landing-showcase",
        deployment.capture_bytes("element-trace").unwrap(),
        &limits,
        &NeverCancel,
    )
    .unwrap();
    let deploy_html = String::from_utf8(deploy_fragment.clone()).unwrap();
    assert!(
        deploy_html.contains("data-rgx-scene")
            && deploy_html.contains("Explore")
            && deploy_html.contains("element-trace.txt")
            && deploy_html.contains("id=\"landing-showcase~level-refuse-unpinned\"")
            && deploy_html.contains("id=\"landing-showcase~level-render-rows\"")
            && deploy_html.contains("id=\"landing-showcase~level-rules-compose-quadlet\"")
    );
    // Verify the horizontal `wide` SVG fits desktop viewports cleanly without falling back to a skinny tower.
    let wide_marker = "data-rgs-arrangement=\"wide\"";
    let wide_pos = deploy_html
        .find(wide_marker)
        .expect("missing wide SVG in deployment-review fragment");
    let viewbox_slice = &deploy_html[wide_pos..];
    let vb_start = viewbox_slice
        .find("viewBox=\"")
        .expect("missing viewBox on wide SVG")
        + "viewBox=\"".len();
    let vb_end = viewbox_slice[vb_start..]
        .find('"')
        .expect("unterminated viewBox");
    let vb_parts: Vec<f64> = viewbox_slice[vb_start..vb_start + vb_end]
        .split_whitespace()
        .map(|part| part.parse::<f64>().expect("numeric viewBox component"))
        .collect();
    assert_eq!(vb_parts.len(), 4);
    eprintln!(
        "deployment-review wide SVG viewBox: 0 0 {:.1} {:.1} (container min-width: {:.0}px)",
        vb_parts[2],
        vb_parts[3],
        (vb_parts[2] * 12.0 / 13.0).ceil() + 26.0
    );
    assert!(
        vb_parts[2] <= 1080.0,
        "deployment-review wide SVG width {} exceeds 1080px desktop budget",
        vb_parts[2]
    );
    regen_render::html::parse(
        &deploy_fragment,
        "landing-deployment",
        &regen_render::html::ParsePolicy::document_recovery(),
        &budget,
        &NeverCancel,
    )
    .map(|_| ())
    .unwrap();
    Ok(())
}

#[test]
fn deployment_review_embeds_element_trace_adapter_views_and_unpinned_refusal()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .ok_or("checkout")?;
    let limits = Limits::native_documentation();
    let inputs = Inputs::default();
    let root = InputRoot::authorize(checkout, &inputs)?;
    let captured = deployment::measure(&limits, &mut |path| {
        root.capture(path, Ceilings::of(&limits).attachment)
    })?;
    let model = &captured.model;
    assert_eq!(
        model["explore"],
        json!({"trace": "element-trace", "metrics": "metrics"})
    );
    let artifacts = model["artifacts"].as_array().ok_or("artifacts")?;
    let find = |id: &str| artifacts.iter().find(|a| a["id"] == id).unwrap();
    for id in [
        "requirements",
        "legacy-cell",
        "compose",
        "k8s-manifest",
        "podman-quadlet",
        "rebuilt-compose",
        "service-table",
        "cell-policy",
        "gate-policy",
        "edited-policy",
        "edit-trace",
        "release-inventory",
        "field-trace",
        "report",
        "rollout-review",
        "k8s-receipt",
        "quadlet-receipt",
        "rebuilt-receipt",
        "render-coverage",
        "report-template",
        "render-policy",
        "report-observations",
        "refusal",
        "metrics",
        "element-trace",
    ] {
        assert_eq!(find(id)["id"], id);
    }
    let refusal: Value = serde_json::from_str(find("refusal")["content"].as_str().unwrap())?;
    assert_eq!(refusal["code"], "sha256_pin_required");
    assert_eq!(refusal["policy_refusal_code"], "cert_policy_unpinned_image");
    assert_eq!(refusal["target_produced"], false);
    let views = model["views"].as_array().ok_or("views")?;
    for id in [
        "k8s-manifest",
        "podman-quadlet",
        "reconstruct",
        "service-table",
        "cell-policy",
        "release-inventory",
        "surgical-edit",
        "refuse-unpinned",
        "render",
        "render-rows",
        "render-files",
        "render-sources",
        "rules-ansible-compose",
        "rules-compose-k8s",
        "rules-compose-quadlet",
        "rules-quadlet-compose",
        "rules-compose-csv",
        "rules-compose-cert-policy",
        "rules-compose-inventory",
        "rules-surgical-edit",
        "rules-template",
    ] {
        assert!(views.iter().any(|v| v["id"] == id), "missing view {id}");
    }
    let trace_bytes = captured
        .capture_bytes("element-trace")
        .ok_or("missing element-trace capture")?;
    let trace: Value = serde_json::from_slice(trace_bytes)?;
    assert_eq!(trace["listing"]["mode"], "complete");
    let layers = trace["layers"].as_array().ok_or("layers")?;
    for layer in layers {
        let id = layer["id"].as_str().ok_or("layer id")?;
        let source = captured
            .capture_bytes(id)
            .or_else(|| find(id)["content"].as_str().map(str::as_bytes))
            .ok_or("layer bytes")?;
        assert_eq!(layer["artifact"]["sha256"], sha256(source), "{id}");
        let mut ranges = BTreeMap::new();
        for element in layer["elements"].as_array().ok_or("elements")? {
            let path = element["address"].as_str().ok_or("address")?;
            if let Some(span) = element["span"].as_object() {
                let start = span["start"].as_u64().ok_or("start")? as usize;
                let end = span["end"].as_u64().ok_or("end")? as usize;
                let text = std::str::from_utf8(source)?
                    .get(start..end)
                    .ok_or("invalid UTF-8 byte range")?;
                if element["role"] == "value" && path.starts_with("/services/") {
                    ranges.insert(path, (start, end, text));
                }
            }
        }
        if matches!(id, "podman-quadlet" | "k8s-manifest") {
            let (start, end, duration) = ranges["/services/cert-gate/healthcheck/start_period"];
            let (_, interval_end, _) = ranges["/services/cert-gate/healthcheck/interval"];
            assert!(start >= interval_end, "{id} overlaps the interval");
            assert_eq!(duration, if id == "k8s-manifest" { "5" } else { "5s" });
            let line = std::str::from_utf8(&source[..end])?
                .lines()
                .last()
                .ok_or("empty line")?;
            assert!(
                ["initialDelaySeconds", "HealthStartPeriod"]
                    .iter()
                    .any(|key| line.contains(key)),
                "{id}: {line}"
            );
            assert_ne!(
                ranges["/services/cert-gate/deploy/resources/limits/memory"].0,
                ranges["/services/regen-mcp/deploy/resources/limits/memory"].0
            );
        }
    }
    let relations = model
        .get("relations")
        .and_then(Value::as_array)
        .ok_or("relations")?;
    for (view, satisfied, outcome) in [
        ("k8s-manifest", 4, "failed"),
        ("podman-quadlet", 6, "held"),
        ("reconstruct", 6, "held"),
    ] {
        let check = relations
            .iter()
            .filter_map(|row| row.get("check"))
            .find(|check| check.get("view").and_then(Value::as_str) == Some(view))
            .ok_or("target readback")?;
        assert_eq!(
            check.get("measure").ok_or("measure")?,
            &json!({"covered":satisfied,"total":6,"unit":"requirements"})
        );
        assert_eq!(check.get("outcome").ok_or("outcome")?, outcome);
        let rules = views
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(view))
            .ok_or("readback view")?
            .get("rules")
            .and_then(Value::as_array)
            .ok_or("rules")?;
        assert_eq!(rules.len(), 6);
        for (i, rule) in rules.iter().enumerate() {
            let status = if view == "k8s-manifest" && matches!(i, 1 | 5) {
                "conditional"
            } else {
                "satisfied"
            };
            assert!(
                rule.get("detail")
                    .and_then(Value::as_str)
                    .ok_or("detail")?
                    .starts_with(&format!("REQ-REL-{} / {status}", i + 1))
            );
        }
    }
    let report = std::str::from_utf8(content(artifacts, "report")?)?;
    assert!(report.contains("conditional — ClusterIP"));
    assert!(report.contains("conditional — io.critx.depends-on"));
    let reconstruction = relations
        .iter()
        .find(|row| row.pointer("/check/view").and_then(Value::as_str) == Some("reconstruct"))
        .ok_or("missing reconstruction")?;
    assert_eq!(reconstruction["from"], "podman-quadlet");
    assert_eq!(reconstruction["to"], "rebuilt-compose");
    assert_eq!(reconstruction["check"]["reversible"], "values");
    assert_eq!(refusal["target_bytes"], 0);
    let legacy = find("legacy-cell")["content"]
        .as_str()
        .ok_or("legacy Ansible input")?;
    assert_eq!(
        refusal["offset"].as_u64(),
        legacy
            .find("\"ghcr.io/critx-ai/critx-cert-gate:latest\"")
            .map(|n| n as u64)
    );
    let metrics_str = find("metrics")["content"]
        .as_str()
        .ok_or("inline metrics")?;
    let metrics: Value = serde_json::from_str(metrics_str)?;
    assert_eq!(trace["metrics_sha256"], sha256(metrics_str.as_bytes()));
    let coverage = metrics["metrics"]
        .as_array()
        .ok_or("metrics")?
        .iter()
        .find(|m| m["id"] == "coverage.scalars")
        .ok_or("coverage")?;
    assert_eq!(coverage["value"], 64);
    assert_eq!(coverage["of"], 64);
    assert_eq!(
        coverage["parts"]
            .as_array()
            .ok_or("coverage per layer")?
            .len(),
        6
    );
    assert_eq!(metrics["population"]["cases"], 10);
    assert_eq!(metrics["population"]["completed"], 9);
    assert_eq!(metrics["population"]["refused"], 1);
    let scene =
        regen_render::explorer::from_records(Some(trace_bytes), Some(metrics_str.as_bytes()), &[])?
            .ok_or("explorer scene")?;
    scene.validate()?;
    let refuse_step = scene
        .steps
        .iter()
        .find(|step| step.id == "refuse-unpinned")
        .ok_or("refuse-unpinned step")?;
    assert_eq!(
        refuse_step
            .links
            .iter()
            .filter(|link| link.state == regen_render::explorer::State::Refused)
            .count(),
        1
    );
    assert!(
        refuse_step
            .links
            .iter()
            .filter(|link| link.state == regen_render::explorer::State::NotWritten)
            .count()
            >= 10
    );
    Ok(())
}

#[test]
fn deployment_record_tracks_changed_requirements_and_rejects_an_omitted_column()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .ok_or("checkout")?;
    let limits = generation(None, Records::None)?.limits;
    let inputs = Inputs::default();
    let root = InputRoot::authorize(checkout, &inputs)?;
    let (fresh, captures) = DEPLOYMENT.record(&root, &limits)?;
    assert_eq!(fs::read(checkout.join(DEPLOYMENT.path))?, fresh);
    for (path, bytes) in captures {
        assert_eq!(fs::read(checkout.join(path))?, bytes);
    }
    let directory = super::super::tests::Directory::new();
    for path in DEPLOYMENT.inputs.iter().copied().chain([DEPLOYMENT.path]) {
        let target = directory.0.join(path);
        fs::create_dir_all(target.parent().ok_or("parent")?)?;
        fs::copy(checkout.join(path), target)?;
    }
    // Editing only requirements.md without updating compose.yaml must fail readback verification.
    let source = directory.0.join(requirements::INPUT);
    let changed_req = fs::read_to_string(&source)?.replace("8443:8443/tcp", "9443:8443/tcp");
    fs::write(&source, &changed_req)?;
    let inputs = Inputs::default();
    let root = InputRoot::authorize(&directory.0, &inputs)?;
    assert!(
        matches!(DEPLOYMENT.recorded(&root, &limits), Err(e) if e.message.contains("requirements.md changed"))
    );
    assert!(
        DEPLOYMENT.record(&root, &limits).is_err(),
        "mismatched requirements.md and compose.yaml must fail closed"
    );
    // Updating compose.yaml to match propagates 9443:8443/tcp to every projected target, CERT policy, and report.
    let compose_path = directory.0.join(deployment::INPUTS[2]);
    let changed_compose =
        fs::read_to_string(&compose_path)?.replace("8443:8443/tcp", "9443:8443/tcp");
    fs::write(&compose_path, changed_compose)?;
    let inputs = Inputs::default();
    let root = InputRoot::authorize(&directory.0, &inputs)?;
    let (bytes, _) = DEPLOYMENT.record(&root, &limits)?;
    let record: Value = serde_json::from_slice(&bytes)?;
    let products = record["model"]["artifacts"].as_array().ok_or("products")?;
    for id in [
        "k8s-manifest",
        "podman-quadlet",
        "rebuilt-compose",
        "service-table",
        "cell-policy",
        "field-trace",
        "report",
    ] {
        let text = std::str::from_utf8(content(products, id)?)?;
        assert!(text.contains("9443"), "{id}");
    }
    let template = directory.0.join(deployment::INPUTS[4]);
    fs::write(
        &template,
        fs::read_to_string(&template)?.replace("{{ row.quadlet }}", "{{ row.k8s }}"),
    )?;
    let inputs = Inputs::default();
    let root = InputRoot::authorize(&directory.0, &inputs)?;
    let error = DEPLOYMENT
        .record(&root, &limits)
        .expect_err("missing Quadlet column");
    assert!(error.message.contains("/rows/0/quadlet"), "{error}");
    Ok(())
}

#[test]
fn the_kept_document_engine_case_is_read_verified_and_refused_by_name_when_stale()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .ok_or("checkout")?;
    let limits = generation(None, Records::None)?.limits;
    // The committed record is current for this checkout. Its figures are those a
    // measurement gives now; digests that name the measuring executable differ
    // between executables and are compared as digests only.
    fn figures(bytes: &[u8]) -> Vec<u8> {
        // Provider versions appear both in records and in embedded JSON.
        let mut normalized = String::from_utf8_lossy(bytes).into_owned();
        for previous in ["2.1.0", "2.1.1"] {
            for quote in ["\"", "\\\""] {
                let key = format!("{quote}version{quote}:{quote}");
                normalized = normalized.replace(
                    &format!("{key}{previous}{quote}"),
                    &format!("{key}{}{quote}", env!("CARGO_PKG_VERSION")),
                );
            }
        }
        let bytes = normalized.as_bytes();
        let mut kept = Vec::with_capacity(bytes.len());
        let mut at = 0;
        while at < bytes.len() {
            let run = bytes[at..]
                .iter()
                .take_while(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
                .count();
            if run == 64 {
                kept.extend_from_slice(b"<sha256>");
                at += run;
            } else {
                let step = run.max(1);
                kept.extend_from_slice(&bytes[at..at + step]);
                at += step;
            }
        }
        kept
    }
    let inputs = Inputs::default();
    let kept = produce(
        &InputRoot::authorize(checkout, &inputs)?,
        "document-engine",
        &[],
        &limits,
    )?;
    let measured = measure_case(&InputRoot::authorize(checkout, &inputs)?, &limits)?;
    assert_eq!(
        figures(&serde_json::to_vec(&kept.model)?),
        figures(&serde_json::to_vec(&measured.model)?)
    );
    assert_eq!(
        kept.captures.keys().collect::<Vec<_>>(),
        measured.captures.keys().collect::<Vec<_>>()
    );
    for (id, bytes) in &kept.captures {
        assert_eq!(figures(bytes), figures(&measured.captures[id]), "{id}");
    }
    // A copy of the inputs: kept, read, then refused by name once anything it read changes.
    let directory = super::super::tests::Directory::new();
    for path in CASE_INPUTS {
        let target = directory.0.join(path);
        fs::create_dir_all(target.parent().ok_or("parent")?)?;
        fs::copy(checkout.join(path), target)?;
    }
    let inputs = Inputs::default();
    let root = InputRoot::authorize(&directory.0, &inputs)?;
    let refused = |expected: &str| -> std::result::Result<(), Box<dyn std::error::Error>> {
        let inputs = Inputs::default();
        let root = InputRoot::authorize(&directory.0, &inputs)?;
        let Err(error) = produce(&root, "document-engine", &[], &limits) else {
            return Err("accepted a stale document-engine case".into());
        };
        assert_eq!(error.code, "docs_showcase");
        assert!(error.message.contains(expected), "{}", error.message);
        assert!(
            error
                .message
                .contains("regen documentation --record-showcase"),
            "{}",
            error.message
        );
        Ok(())
    };
    refused("cannot be read")?;
    let record_path = directory.0.join(DOCUMENT.path);
    let (bytes, files) = DOCUMENT.record(&root, &limits)?;
    fs::create_dir_all(directory.0.join(DOCUMENT.captures))?;
    for (path, content) in &files {
        fs::write(directory.0.join(path), content)?;
    }
    fs::write(&record_path, &bytes)?;
    produce(&root, "document-engine", &[], &limits)?;
    let mut older: Value = serde_json::from_slice(&bytes)?;
    older["regen_version"] = json!("0.0.0");
    fs::write(&record_path, serde_json::to_vec(&older)?)?;
    refused("was measured by ReGen \"0.0.0\"")?;
    fs::write(&record_path, &bytes)?;
    let template = directory.0.join(launch::INPUTS[1]);
    let original = fs::read_to_string(&template)?;
    fs::write(&template, original.replace("--no-activate", "--other-mode"))?;
    refused("is stale: examples/documentation/showcase/launch-pod.json.tera")?;
    let inputs = Inputs::default();
    let changed = InputRoot::authorize(&directory.0, &inputs)?;
    let error = DOCUMENT
        .record(&changed, &limits)
        .expect_err("both readers must not accept a wrong template");
    assert!(
        error
            .message
            .contains("does not match the release routing check")
    );
    fs::write(template, original)?;
    // An input document of the example changed: the case is stale.
    let input = directory
        .0
        .join("examples/documentation/showcase/report.html");
    let mut source = fs::read(&input)?;
    source.extend_from_slice(b"\n");
    fs::write(&input, source)?;
    refused("is stale: examples/documentation/showcase/report.html changed since it was measured")?;
    fs::remove_file(&input)?;
    refused("examples/documentation/showcase/report.html")?;
    fs::copy(
        checkout.join("examples/documentation/showcase/report.html"),
        &input,
    )?;
    // The code that measures the case is not among the files it binds.
    assert!(CASE_INPUTS.iter().all(|path| path.starts_with("examples/")));
    produce(&root, "document-engine", &[], &limits)?;
    let (first, _) = files.first().ok_or("no capture")?;
    fs::write(directory.0.join(first), b"changed")?;
    refused(&format!("does not match {first}"))?;
    Ok(())
}
