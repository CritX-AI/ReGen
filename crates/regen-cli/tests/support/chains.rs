// SPDX-License-Identifier: Apache-2.0
use super::{Directory, Value, json, success};
#[cfg(all(feature = "yaml", feature = "jsonl"))]
use std::process::Command;

type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn discovery_requires_every_reader_and_a_non_direct_pair() -> Test {
    let dir = Directory::new();
    let full = success(dir.run("capabilities", &[]));
    let selected = success(dir.run("capabilities", &["--select", "chains"]));
    assert_eq!(selected.pointer("/selected/chains"), full.get("chains"));
    let chains = full
        .get("chains")
        .and_then(Value::as_array)
        .ok_or("chains")?;
    let direct = full
        .get("conversions")
        .and_then(Value::as_array)
        .ok_or("pairs")?;
    for path in chains {
        let from = path.get("from").ok_or("from")?;
        let to = path.get("to").ok_or("to")?;
        assert_ne!(from, to);
        assert!(
            !direct
                .iter()
                .any(|d| d.get("from") == Some(from) && d.get("to") == Some(to))
        );
        let mut previous = from;
        for next in path
            .get("via")
            .and_then(Value::as_array)
            .ok_or("via")?
            .iter()
            .chain([to])
        {
            assert!(
                direct
                    .iter()
                    .any(|d| d.get("from") == Some(previous) && d.get("to") == Some(next)),
                "{path}"
            );
            previous = next;
        }
    }
    let present = |name| {
        full.get("formats")
            .and_then(Value::as_array)
            .is_some_and(|fs| {
                fs.iter().any(|f| {
                    f.get("name") == Some(&json!(name)) && f.get("read") == Some(&json!(true))
                })
            })
    };
    for (from, to, via) in [
        ("yaml", "jsonl", vec!["json"]),
        ("jsonl", "yaml", vec!["json"]),
        ("yaml", "csv", vec!["json"]),
        ("csv", "yaml", vec!["json"]),
        ("tsv", "yaml", vec!["json"]),
        ("yaml", "tsv", vec!["json"]),
        ("tsv", "commonmark", vec!["csv", "html"]),
        ("sql-pg", "tsv", vec!["csv"]),
        ("tsv", "sysml", vec!["csv", "rst-needs"]),
        ("plan", "tsv", vec!["rst-needs", "csv"]),
        ("yaml", "sysml", vec!["json"]),
        ("sysml-json", "yaml", vec!["json"]),
        ("yaml", "xhtml", vec!["json", "xml"]),
        ("html", "xml", vec!["xhtml"]),
        ("rst", "yaml", vec!["json"]),
        ("toml", "rst", vec!["json"]),
        ("rst", "xhtml", vec!["html"]),
        ("xml", "rst", vec!["xhtml", "html"]),
        ("needs-json", "reqif", vec!["rst-needs"]),
        ("xhtml", "commonmark", vec!["html"]),
        ("xml", "commonmark", vec!["xhtml", "html"]),
        ("commonmark", "toml", vec!["html", "xhtml", "xml", "json"]),
        ("yaml", "commonmark", vec!["json", "xml", "xhtml", "html"]),
        ("asciidoc", "toml", vec!["html", "xhtml", "xml", "json"]),
        ("yaml", "asciidoc", vec!["json", "xml", "xhtml", "html"]),
        ("yaml-frontmatter", "toml", vec!["json"]),
        ("toml-frontmatter", "yaml", vec!["json"]),
        ("needs-json", "yaml", vec!["rst-needs", "json"]),
        ("sql-sqlite", "yaml", vec!["json"]),
        ("xml", "sysml", vec!["xhtml", "html", "csv", "rst-needs"]),
        ("html", "reqif", vec!["csv", "rst-needs"]),
        ("commonmark", "jsonl", vec!["html", "csv"]),
        ("sql-pg", "packet", vec!["csv", "inventory"]),
        ("sql-sqlite", "k8s", vec!["csv", "compose"]),
        ("csv", "xhtml", vec!["html"]),
        ("csv", "xml", vec!["html", "xhtml"]),
        ("jsonl", "html", vec!["csv"]),
        ("jsonl", "xml", vec!["csv", "html", "xhtml"]),
        ("k8s", "csv", vec!["compose"]),
        ("csv", "k8s", vec!["compose"]),
        ("k8s", "inventory", vec!["compose"]),
        ("compose", "packet", vec!["inventory"]),
        ("sysml", "csv", vec!["rst-needs"]),
        ("csv", "sysml", vec!["rst-needs"]),
        ("plan", "sysml", vec!["rst-needs"]),
        ("policy", "jsonl", vec!["csv"]),
        ("test-discovery", "html", vec!["csv"]),
        ("examination", "packet", vec!["inventory"]),
        ("examination", "sysml", vec!["rst-needs"]),
    ] {
        assert_eq!(
            chains.contains(&json!({"from":from,"to":to,"via":via})),
            present(from) && present(to) && via.into_iter().all(present),
            "{from} -> {to}"
        );
    }
    for (from, to) in [
        ("jsonl", "toml"),
        ("compose", "sysml"),
        ("reqif", "k8s"),
        ("yaml-frontmatter", "html"),
        ("toml-frontmatter", "xml"),
        ("sql-pg", "csv"),
    ] {
        assert!(!chains.iter().any(
            |path| path.get("from") == Some(&json!(from)) && path.get("to") == Some(&json!(to))
        ));
    }
    Ok(())
}

#[cfg(all(
    feature = "markdown",
    not(all(feature = "xhtml", feature = "html-convert"))
))]
#[test]
fn chain_auto_cannot_select_an_unlisted_markup_reader() -> Test {
    let dir = Directory::new();
    let result = dir.run(
        "convert",
        &[
            "--from",
            "commonmark",
            "--to",
            "json",
            "--via",
            "auto",
            "--input",
            "absent",
            "--output",
            "out",
            "--json",
        ],
    );
    let doc: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(result.status.code(), Some(3), "{doc}");
    assert_eq!(
        doc.pointer("/diagnostics/0/code"),
        Some(&json!("conversion_profile"))
    );
    assert!(!dir.0.join("out").exists());
    Ok(())
}

#[cfg(not(feature = "sysml"))]
#[test]
fn missing_reader_precedes_input_capture_and_names_the_feature() -> Test {
    for (to, via) in [("sysml", "auto"), ("json", "sysml")] {
        let out = Directory::new().run(
            "convert",
            &[
                "--from", "json", "--to", to, "--via", via, "--input", "absent", "--output", "out",
                "--json",
            ],
        );
        let doc: Value = serde_json::from_slice(&out.stdout)?;
        if to == "json" {
            assert_eq!(out.status.code(), Some(2), "same endpoint: {doc}");
        } else {
            assert_eq!(out.status.code(), Some(3));
            assert_eq!(
                doc.pointer("/diagnostics/0/code"),
                Some(&json!("format_feature"))
            );
            assert_eq!(doc.pointer("/next/feature"), Some(&json!("sysml")));
        }
    }
    Ok(())
}

#[cfg(all(feature = "yaml", feature = "jsonl"))]
#[test]
fn explicit_path_and_auto_bind_exact_values_and_only_replace_the_final_tree() -> Test {
    let dir = Directory::new();
    let input = "- value: 9007199254740993\n  flags: [false, null]\n- value: '003'\n";
    let middle = "[{\"value\":9007199254740993,\"flags\":[false,null]},{\"value\":\"003\"}]\n";
    let output = "{\"value\":9007199254740993,\"flags\":[false,null]}\n{\"value\":\"003\"}\n";
    dir.write("in", input.as_bytes());
    std::fs::create_dir(dir.0.join("out"))?;
    dir.write("out/old", b"old");
    for via in ["auto", "json"] {
        let report = success(dir.run(
            "convert",
            &[
                "--from",
                "yaml",
                "--to",
                "jsonl",
                "--via",
                via,
                "--input",
                "in",
                "--output",
                "out",
                "--destination",
                "rows",
                "--capacity",
                "bounded",
                "--evidence",
                "none",
                "--json",
            ],
        ));
        assert_eq!(report.pointer("/chain/via"), Some(&json!(["json"])));
        assert_eq!(
            report.pointer("/chain/steps/0/mode"),
            Some(&json!("yaml-to-json-checked"))
        );
        assert_eq!(
            report.pointer("/chain/steps/1/mode"),
            Some(&json!("json-to-jsonl-checked"))
        );
        for (i, bytes) in [input, middle, output].into_iter().enumerate() {
            let layer = report
                .pointer(&format!("/chain/layers/{i}"))
                .ok_or("missing layer")?;
            assert_eq!(layer.get("bytes"), Some(&json!(bytes.len())));
            assert_eq!(
                layer.get("sha256"),
                Some(&json!(regen_core::sha256(bytes.as_bytes())))
            );
        }
        assert_eq!(
            dir.files("out"),
            [("rows".into(), output.as_bytes().to_vec())].into()
        );
    }
    Ok(())
}

#[cfg(all(feature = "yaml", feature = "jsonl"))]
#[test]
fn selection_and_stage_refusals_leave_the_previous_tree_intact() -> Test {
    let dir = Directory::new();
    dir.write("in", b"not: a-sequence\n");
    std::fs::create_dir(dir.0.join("out"))?;
    dir.write("out/old", b"old");
    let before = dir.files("out");
    let run = |from: &str, to: &str, extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&dir.0)
            .env("REGEN_EVIDENCE", "summary")
            .args([
                "convert", "--from", from, "--to", to, "--input", "in", "--output", "out", "--json",
            ])
            .args(extra)
            .output()
    };
    for (options, status, code) in [
        (&[][..], 3, "conversion_profile"),
        (&["--via", "auto"], 3, "chain_evidence"),
        (
            &[
                "--via",
                "auto",
                "--evidence",
                "none",
                "--destination",
                "report.ReqIFZ",
            ],
            3,
            "chain_packed",
        ),
        (
            &["--via", "json", "--evidence", "complete"],
            3,
            "chain_evidence",
        ),
        (
            &["--via", "json", "--evidence", "none", "--loss", "absent"],
            2,
            "usage",
        ),
        (
            &["--via", "auto", "--evidence", "none", "--mapping", "absent"],
            2,
            "usage",
        ),
        (
            &[
                "--via",
                "auto",
                "--evidence",
                "none",
                "--needs-config",
                "absent",
            ],
            2,
            "usage",
        ),
        (
            &[
                "--via",
                "auto",
                "--evidence",
                "none",
                "--conversion",
                "yaml-to-json-checked",
            ],
            2,
            "usage",
        ),
    ] {
        let out = run("yaml", "jsonl", options)?;
        let doc: Value = serde_json::from_slice(&out.stdout)?;
        assert_eq!(out.status.code(), Some(status), "{doc}");
        assert_eq!(
            doc.pointer("/diagnostics/0/code"),
            Some(&json!(code)),
            "{doc}"
        );
        if options.is_empty() {
            assert!(
                doc.pointer("/next/command")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.contains("--via json"))
            );
        } else if code == "chain_evidence" {
            assert!(doc.to_string().contains("trace --steps"));
        }
    }
    for (from, to, via) in [
        ("yaml", "yaml", "auto"),
        ("yaml", "json", "auto"),
        ("yaml", "jsonl", ""),
        ("yaml", "jsonl", "json,"),
        ("yaml", "jsonl", "json,json"),
        ("yaml", "jsonl", "jsonl"),
        ("yaml", "jsonl", "yaml,json"),
        ("yaml", "jsonl", " JSON"),
        ("yaml", "jsonl", "Json"),
        ("yaml", "jsonl", "json, toml"),
        ("yaml", "jsonl", "unknown"),
    ] {
        let out = run(from, to, &["--via", via, "--evidence", "none"])?;
        assert_eq!(out.status.code(), Some(2), "{from} {via} {to}");
    }
    #[cfg(feature = "toml")]
    for (from, to, via) in [("yaml", "jsonl", "toml,json"), ("jsonl", "toml", "xml")] {
        let unavailable = run(from, to, &["--via", via, "--evidence", "none"])?;
        let refusal: Value = serde_json::from_slice(&unavailable.stdout)?;
        assert_eq!(unavailable.status.code(), Some(3), "{refusal}");
        assert_eq!(
            refusal.pointer("/next/command"),
            Some(&json!("regen capabilities --select chains"))
        );
    }
    #[cfg(not(feature = "sysml"))]
    {
        let missing = run(
            "yaml",
            "jsonl",
            &["--via", "json,sysml", "--evidence", "none"],
        )?;
        let refusal: Value = serde_json::from_slice(&missing.stdout)?;
        assert_eq!(missing.status.code(), Some(3));
        assert_eq!(refusal.pointer("/next/feature"), Some(&json!("sysml")));
    }
    let out = run("yaml", "jsonl", &["--via", "auto", "--evidence", "none"])?;
    let doc: Value = serde_json::from_slice(&out.stdout)?;
    assert_eq!(out.status.code(), Some(3), "{doc}");
    assert_eq!(
        doc.get("where"),
        Some(&json!({"step":2,"from":"json","to":"jsonl","mode":"json-to-jsonl-checked"}))
    );
    assert_eq!(
        doc.pointer("/provider_diagnostics/0/diagnostics/0/code"),
        Some(&json!("json_jsonl_root"))
    );
    let human = dir.run(
        "convert",
        &[
            "--from",
            "yaml",
            "--via",
            "auto",
            "--to",
            "jsonl",
            "--input",
            "in",
            "--output",
            "out",
            "--evidence",
            "none",
        ],
    );
    let message = doc
        .pointer("/diagnostics/0/message")
        .and_then(Value::as_str)
        .ok_or("missing step message")?;
    assert!(message.starts_with("step 2 (json to jsonl, json-to-jsonl-checked):"));
    assert_eq!(human.status.code(), Some(3));
    let stderr = std::str::from_utf8(&human.stderr)?;
    assert!(stderr.contains(message) && stderr.contains("json_jsonl_root"));
    assert_eq!(
        doc.pointer("/chain/layers/1/sha256"),
        Some(&json!(regen_core::sha256(b"{\"not\":\"a-sequence\"}\n")))
    );
    assert!(doc.pointer("/chain/layers/2").is_none());
    assert_eq!(doc.get("installation"), Some(&json!("not_attempted")));
    let out = dir.run(
        "convert",
        &[
            "--from",
            "jsonl",
            "--to",
            "yaml",
            "--via",
            "auto",
            "--input",
            "out/old",
            "--output",
            "out",
            "--evidence",
            "none",
            "--json",
        ],
    );
    let overlap: Value = serde_json::from_slice(&out.stdout)?;
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        overlap.pointer("/diagnostics/0/code"),
        Some(&json!("input_output_overlap"))
    );
    assert_eq!(dir.files("out"), before);
    Ok(())
}

#[cfg(all(feature = "reqif", feature = "yaml"))]
#[test]
fn chain_does_not_ignore_a_mapping_or_trust_a_partial_loss_document() -> Test {
    let dir = Directory::new();
    dir.write("input", b"unrelated: data\n");
    dir.write(
        "mapping",
        br#"{"format":"regen.requirements-mapping/1","sysml":{"types":{"req":"requirement"}}}"#,
    );
    dir.write("loss", br#"{"residue":"exclude"}"#);
    for (option, path, cause) in [
        ("--mapping", "mapping", "requirements_mapping"),
        ("--loss", "loss", "requirements_loss"),
    ] {
        let out = dir.run(
            "convert",
            &[
                "--from",
                "yaml",
                "--to",
                "reqif",
                "--via",
                "auto",
                "--input",
                "input",
                "--output",
                "out",
                "--json",
                "--evidence",
                "none",
                option,
                path,
            ],
        );
        let report: Value = serde_json::from_slice(&out.stdout)?;
        assert_eq!(out.status.code(), Some(2), "{report}");
        assert_eq!(report.pointer("/where/step"), Some(&json!(2)));
        assert_eq!(
            report.pointer("/provider_diagnostics/0/diagnostics/0/code"),
            Some(&json!(cause))
        );
        assert!(!dir.0.join("out").exists());
    }
    Ok(())
}

#[cfg(all(feature = "yaml", feature = "sysml"))]
#[test]
fn a_yaml_requirements_view_is_not_an_arbitrary_mapping() -> Test {
    let dir = Directory::new();
    let args = [
        "--from",
        "yaml",
        "--via",
        "json",
        "--to",
        "sysml",
        "--input",
        "in",
        "--output",
        "out",
        "--json",
        "--evidence",
        "none",
    ];
    dir.write("in", b"items:\n  R17:\n    type: requirement\n    title: Timer\n    text: [{e: p, c: ['Report within 5 ms.']}]\ndocuments:\n  - id: TIME\n    title: Clock\n    outline: [{item: R17}]\n");
    success(dir.run("convert", &args));
    let text = std::fs::read_to_string(dir.0.join("out/result.sysml"))?;
    assert!(
        text.contains("requirement <'R17'> 'Timer'")
            && text.contains("doc /* Report within 5 ms. */"),
        "{text}"
    );
    let before = dir.files("out");
    dir.write("in", br#"{"arbitrary":true}"#);
    let out = dir.run("convert", &args);
    let doc: Value = serde_json::from_slice(&out.stdout)?;
    assert_eq!(out.status.code(), Some(3), "{doc}");
    assert_eq!(doc.pointer("/where/step"), Some(&json!(2)));
    assert_eq!(
        doc.pointer("/provider_diagnostics/0/diagnostics/0/code"),
        Some(&json!("json_sysml_shape"))
    );
    assert_eq!(before, dir.files("out"));
    Ok(())
}

#[cfg(all(
    feature = "yaml",
    feature = "toml",
    feature = "csv",
    feature = "xhtml",
    feature = "sql",
    feature = "reqif",
    feature = "rst",
    feature = "sysml-json"
))]
#[test]
fn every_offered_pair_has_a_concrete_witness() -> Test {
    use std::collections::BTreeSet;
    let dir = Directory::new();
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/transformations/inputs/requirements");
    for file in ["ubproject.toml", "mapping.json", "loss.json"] {
        dir.write(file, &std::fs::read(fixtures.join(file))?);
    }
    let config = &["--needs-config", "ubproject.toml"][..];
    let mapped = &[
        "--needs-config",
        "ubproject.toml",
        "--mapping",
        "mapping.json",
        "--loss",
        "loss.json",
    ][..];
    let caps = success(dir.run("capabilities", &[]));
    let paths = caps
        .get("chains")
        .and_then(Value::as_array)
        .ok_or("chains")?;
    let fourteen = "json,toml,csv,xml,xhtml,reqif,rst,rst-needs,needs-json,sysml,sysml-json,sql-pg,sql-sqlite,commonmark";
    for (via, code) in [(fourteen.to_owned(), 3), (format!("{fourteen},html"), 2)] {
        let out = dir.run(
            "convert",
            &[
                "--from", "yaml", "--to", "jsonl", "--via", &via, "--input", "absent", "--output",
                "out", "--json",
            ],
        );
        assert_eq!(out.status.code(), Some(code));
    }
    let malformed = dir.run(
        "convert",
        &[
            "--from",
            "compose",
            "--via",
            "auto",
            "--to",
            "sysml",
            "--mapping",
            "mapping.json",
            "--input",
            "absent",
            "--output",
            "out",
            "--json",
        ],
    );
    assert_eq!(
        malformed.status.code(),
        Some(3),
        "do not substitute a deployment-to-requirements chain"
    );
    dir.write("in", b"- count: 7\n");
    for target in ["csv", "tsv"] {
        let refused = dir.run(
            "convert",
            &[
                "--from",
                "yaml",
                "--via",
                "json,jsonl",
                "--to",
                target,
                "--input",
                "in",
                "--output",
                "out",
                "--json",
            ],
        );
        let doc: Value = serde_json::from_slice(&refused.stdout)?;
        assert_eq!(doc.pointer("/where/step"), Some(&json!(3)), "{doc}");
        assert_eq!(
            doc.pointer("/where/mode"),
            Some(&json!(format!("jsonl-to-{target}-checked")))
        );
        assert_eq!(
            doc.pointer("/provider_diagnostics/0/diagnostics/0/spans"),
            Some(&json!([{"artifact_id":"layer-2","start":9,"end":9}]))
        );
    }
    let archive = dir.run(
        "convert",
        &[
            "--from",
            "reqif",
            "--via",
            "auto",
            "--to",
            "yaml",
            "--input",
            "missing.reqifz",
            "--output",
            "out",
            "--json",
        ],
    );
    let refused: Value = serde_json::from_slice(&archive.stdout)?;
    assert_eq!(
        refused.pointer("/diagnostics/0/code"),
        Some(&json!("chain_packed"))
    );
    let mut exercised = BTreeSet::new();
    let mut convert = |from: &str,
                       to: &str,
                       input: &str,
                       flags: &[&str],
                       marker: &str|
     -> Result<String, Box<dyn std::error::Error>> {
        dir.write("in", input.as_bytes());
        let args = [
            "--from",
            from,
            "--to",
            to,
            "--via",
            "auto",
            "--input",
            "in",
            "--output",
            "out",
            "--destination",
            "product",
            "--evidence",
            "none",
            "--json",
        ];
        let out = dir.run("convert", &[&args[..], flags].concat());
        let report: Value = serde_json::from_slice(&out.stdout)?;
        assert!(out.status.success(), "{from} to {to}: {report}");
        let row = json!({"from":from,"to":to,"via":report.pointer("/chain/via")});
        assert!(paths.contains(&row), "{row}");
        exercised.insert(row.to_string());
        let result = std::fs::read_to_string(dir.0.join("out/product"))?;
        assert!(result.contains(marker), "{from} to {to}: {result}");
        Ok(result)
    };
    let rows = convert("jsonl", "yaml", "{\"sku\":\"005\"}\n", &[], "005")?;
    assert_eq!(
        convert("yaml", "jsonl", &rows, &[], "005")?,
        "{\"sku\":\"005\"}\n"
    );
    assert_eq!(
        convert("yaml", "csv", "- sku: '005'\n", &[], "005")?,
        "sku\n005\n"
    );
    convert("csv", "yaml", "sku\n005\n", &[], "005")?;
    let tsv_sample = "sku\tlabel\n005\tClock\n";
    let yaml = convert("tsv", "yaml", tsv_sample, &[], "005")?;
    assert_eq!(convert("yaml", "tsv", &yaml, &[], "005")?, tsv_sample);
    // Direct json <-> csv conversion (no --via auto chain needed).
    dir.write("direct-json.json", br#"[{"sku":"005"}]"#);
    success(dir.run(
        "convert",
        &[
            "--from",
            "json",
            "--to",
            "csv",
            "--input",
            "direct-json.json",
            "--output",
            "direct-csv-out",
            "--evidence",
            "none",
            "--json",
        ],
    ));
    assert_eq!(
        std::fs::read_to_string(dir.0.join("direct-csv-out/result.csv"))?,
        "sku\n005\n"
    );
    for (fm, sample) in [
        ("yaml-frontmatter", "---\ntitle: \"Clock\"\n---\n# Clock\n"),
        ("toml-frontmatter", "+++\ntitle = \"Clock\"\n+++\n# Clock\n"),
    ] {
        for pivot in ["yaml", "toml"] {
            let projected = convert(fm, pivot, sample, &[], "Clock")?;
            let back = convert(pivot, fm, &projected, &[], "Clock")?;
            assert!(back.contains("# Clock"), "{fm} <-> {pivot}: {back}");
        }
    }
    for sql in ["sql-pg", "sql-sqlite"] {
        let typed = convert(
            sql,
            "yaml",
            "CREATE TABLE ticks(v integer); INSERT INTO ticks VALUES(17);",
            &["--strict"],
            "regen.db.typed-dump/1",
        )?;
        let dump = convert("yaml", sql, &typed, &[], "ticks")?;
        assert!(dump.contains("17"));
    }
    let api = r#"[{"@id":"r","@type":"RequirementUsage","declaredShortName":"TIME17","declaredName":"Timer"}]"#;
    let exchange = r#"{"current_version":"1","versions":{"1":{"needs":{"TIME17":{"id":"TIME17","type":"req","title":"Timer","content":"Read the clock."}}}}}"#;
    for pivot in ["yaml", "toml", "json"] {
        for (native, sample, flags, marker) in [
            (
                "xhtml",
                "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>Clock</body></html>",
                &[][..],
                "Clock",
            ),
            ("needs-json", exchange, config, "TIME17"),
            (
                "xml",
                "<clock unit=\"ms\">before<tick/>after</clock>",
                &[],
                "before",
            ),
            ("rst", "Read the clock.\n", &[], "clock"),
            (
                "rst-needs",
                ".. req:: Timer\n   :id: TIME17\n",
                config,
                "TIME17",
            ),
            (
                "sysml",
                "package <T> Clock { requirement <TIME17> Timer; }",
                &[],
                "TIME17",
            ),
            ("sysml-json", api, &[], "TIME17"),
        ] {
            if pivot == "json" && !matches!(native, "needs-json" | "xhtml") {
                continue;
            }
            let data = convert(native, pivot, sample, flags, marker)?;
            let back = convert(pivot, native, &data, flags, marker)?;
            match native {
                "sysml-json" => assert_eq!(
                    serde_json::from_str::<Value>(&back)?,
                    serde_json::from_str::<Value>(api)?
                ),
                "xml" => assert!(back.contains("before<tick") && back.contains("after</clock>")),
                "needs-json" => assert_eq!(
                    serde_json::from_str::<Value>(&back)?.pointer("/versions//needs/TIME17/title"),
                    Some(&json!("Timer"))
                ),
                _ => (),
            }
        }
    }
    #[cfg(feature = "html-convert")]
    for (from, sample) in [
        ("commonmark", "# Clock\n\nRead *time*.\n"),
        ("rst", "Clock\n=====\n\nRead *time*.\n"),
        ("asciidoc", "= Clock\n\nRead __time__.\n"),
        ("html", "<h1>Clock</h1><p>Read <em>time</em>.</p>"),
    ] {
        for to in ["xhtml", "xml", "json", "yaml", "toml"] {
            if from == "rst" && !matches!(to, "xml" | "xhtml") {
                continue;
            }
            if from == "html" && to == "xhtml" {
                continue; // direct pair
            }
            let product = convert(from, to, sample, &[], "Clock")?;
            let back = convert(to, from, &product, &[], "Clock")?;
            if from == "html" {
                assert!(back.contains("<em>time</em>"), "{back}");
            } else if from == "rst" {
                assert!(
                    back.contains("Clock\n=====") && back.contains("*time*"),
                    "{back}"
                );
            } else if from == "asciidoc" {
                assert!(back.contains("= Clock") && back.contains("time"), "{back}");
            } else {
                assert!(back.contains("# Clock") && back.contains("time"), "{back}");
            }
        }
    }
    let reqif = std::fs::read_to_string(fixtures.join("lock.reqif"))?;
    let view = convert("reqif", "yaml", &reqif, &[], "LOCK-R01")?;
    convert("yaml", "reqif", &view, &[], "LOCK-R01")?;
    let header = "[reqif.header]\nidentifier='hdr-minimal'\ncreation-time='2026-11-11T10:00:00+01:00'\nreq-if-tool-id='regen'\nreq-if-version='1.0'\nsource-tool-id='fixture'\ntitle='Minimal'\n";
    convert("toml", "reqif", header, &[], "hdr-minimal")?;
    convert("reqif", "needs-json", &reqif, mapped, "LOCK-R01")?;
    for target in ["sysml", "sysml-json"] {
        let result = convert("needs-json", target, exchange, mapped, "TIME17")?;
        convert(target, "needs-json", &result, mapped, "TIME17")?;
    }
    let mut mapping: Value =
        serde_json::from_slice(&std::fs::read(fixtures.join("mapping.json"))?)?;
    dir.write("missing-id", exchange.as_bytes());
    let refused = dir.run(
        "convert",
        &[
            &[
                "--from",
                "needs-json",
                "--via",
                "auto",
                "--to",
                "reqif",
                "--input",
                "missing-id",
                "--output",
                "no-spec",
                "--evidence",
                "none",
                "--json",
            ][..],
            mapped,
        ]
        .concat(),
    );
    assert!(!refused.status.success() && !dir.0.join("no-spec").exists());
    let error: Value = serde_json::from_slice(&refused.stdout)?;
    assert_eq!(error.pointer("/where/step"), Some(&json!(2)));
    mapping["reqif"]["specification_id"] = json!("ClockSpec");
    dir.write("mapping.json", &serde_json::to_vec(&mapping)?);
    let reqif = convert("needs-json", "reqif", exchange, mapped, "TIME17")?;
    assert!(reqif.contains("ClockSpec"));
    let present = |name: &str| {
        caps.get("formats")
            .and_then(Value::as_array)
            .is_some_and(|fs| {
                fs.iter().any(|f| {
                    f.get("name") == Some(&json!(name)) && f.get("read") == Some(&json!(true))
                })
            })
    };
    let chain_offered = |from: &str, to: &str| {
        paths
            .iter()
            .any(|p| p.get("from") == Some(&json!(from)) && p.get("to") == Some(&json!(to)))
    };

    let markup_profiles = ["commonmark", "asciidoc", "rst", "html", "xhtml", "xml"];
    let tables = [
        "commonmark",
        "asciidoc",
        "rst",
        "html",
        "xhtml",
        "xml",
        "sql-pg",
        "sql-sqlite",
    ];
    // Ordered records, including SQL and the six markup encodings.
    let csv_sample = "sku,label\n005,Clock\n";
    let jsonl_sample = "{\"sku\":\"005\",\"label\":\"Clock\"}\n";
    for markup in ["commonmark", "asciidoc", "rst", "xhtml", "xml"] {
        if chain_offered("csv", markup) {
            let m = convert("csv", markup, csv_sample, &[], "Clock")?;
            let restored = convert(markup, "csv", &m, &[], "Clock")?;
            assert_eq!(restored, csv_sample, "csv <-> {markup}");
        }
    }
    for markup in tables {
        for (format, sample) in [("jsonl", jsonl_sample), ("tsv", tsv_sample)] {
            if chain_offered(format, markup) {
                let m = convert(format, markup, sample, &[], "Clock")?;
                let restored = convert(markup, format, &m, &[], "Clock")?;
                assert_eq!(restored, sample, "{format} <-> {markup}");
            }
        }
    }

    for sql in ["sql-sqlite", "sql-pg"] {
        let dump = convert("jsonl", sql, jsonl_sample, &[], "Clock")?;
        for markup in markup_profiles {
            if chain_offered(sql, markup) {
                let table = convert(sql, markup, &dump, &[], "Clock")?;
                assert_eq!(convert(markup, sql, &table, &[], "Clock")?, dump);
            }
        }
    }

    // Requirements <-> Records (csv, tsv, jsonl)
    if chain_offered("rst-needs", "jsonl") {
        let rst_sample =
            ".. req:: Timer\n   :id: TIME17\n   :status: approved\n\n   Read the clock.\n";
        let jl = convert("rst-needs", "jsonl", rst_sample, &[], "TIME17")?;
        let back = convert("jsonl", "rst-needs", &jl, &[], "TIME17")?;
        assert_eq!(back, rst_sample);
    }
    let lock_reqif = std::fs::read_to_string(fixtures.join("lock.reqif"))?;
    dir.write(
        "orig-mapping.json",
        &std::fs::read(fixtures.join("mapping.json"))?,
    );
    dir.write(
        "loss-reduce.json",
        br#"{"format":"regen.requirements-loss/2","residue":"exclude","text":"reduce","computed":"refuse"}"#,
    );
    let reqif_out_flags: &[&str] = &[
        "--needs-config",
        "ubproject.toml",
        "--mapping",
        "orig-mapping.json",
        "--loss",
        "loss-reduce.json",
    ];
    let req_sources: [(&str, &str, &[&str]); 5] = [
        (
            "rst-needs",
            ".. req:: Timer\n   :id: TIME17\n\n   Read the clock.\n",
            &[],
        ),
        ("reqif", &lock_reqif, reqif_out_flags),
        ("needs-json", exchange, &[]),
        (
            "sysml",
            "package <T> Clock { requirement <TIME17> Timer; }",
            &["--mapping", "orig-mapping.json"],
        ),
        (
            "sysml-json",
            api,
            &[
                "--mapping",
                "orig-mapping.json",
                "--loss",
                "loss-reduce.json",
            ],
        ),
    ];
    for (req_fmt, req_sample, out_flags) in req_sources {
        let marker = if req_fmt == "reqif" {
            "LOCK-R01"
        } else {
            "TIME17"
        };
        let in_flags: &[&str] = if req_fmt == "reqif" {
            mapped
        } else if matches!(req_fmt, "sysml" | "sysml-json") {
            &["--mapping", "orig-mapping.json"]
        } else {
            &[]
        };
        let row_csv =
            "id,kind,title,status,links,statement\nTIME17,req,Timer,approved,,Read the clock.\n";
        let row_tsv = "id\tkind\ttitle\tstatus\tlinks\tstatement\nTIME17\treq\tTimer\tapproved\t\tRead the clock.\n";
        let row_jsonl = "{\"id\":\"TIME17\",\"kind\":\"req\",\"title\":\"Timer\",\"status\":\"approved\",\"links\":\"\",\"statement\":\"Read the clock.\"}\n";
        for peer in tables {
            if chain_offered(req_fmt, peer) {
                convert(req_fmt, peer, req_sample, out_flags, marker)?;
                let encoded = convert("jsonl", peer, row_jsonl, &[], "TIME17")?;
                convert(peer, req_fmt, &encoded, in_flags, "TIME17")?;
            }
        }
        for target in ["assurance-case", "plan", "examination"] {
            if chain_offered(req_fmt, target) {
                convert(req_fmt, target, req_sample, out_flags, marker)?;
            }
        }
        for (format, row) in [("csv", row_csv), ("tsv", row_tsv), ("jsonl", row_jsonl)] {
            if chain_offered(req_fmt, format) {
                convert(req_fmt, format, req_sample, out_flags, marker)?;
                convert(format, req_fmt, row, in_flags, "TIME17")?;
            }
        }
    }

    // Deployment <-> Records (csv, tsv, jsonl), Markup (html, xhtml, xml), and CritX Foundation
    if present("compose") {
        let single_compose = "services:\n  api:\n    image: registry.example.org/critx/runner@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n    ports:\n      - \"8080:8080\"\n    read_only: true\n";
        dir.write("single.compose.yaml", single_compose.as_bytes());
        let other_workloads = [
            "quadlet",
            "k8s",
            "pod",
            "nixos",
            "ansible",
            "terraform",
            "puppet",
            "chef",
            "salt",
        ];
        for wl in other_workloads {
            let dest = format!("sample-{wl}");
            let receipt = success(dir.run(
                "convert",
                &[
                    "--from",
                    "compose",
                    "--to",
                    wl,
                    "--input",
                    "single.compose.yaml",
                    "--output",
                    &dest,
                    "--destination",
                    "sample",
                    "--evidence",
                    "none",
                    "--json",
                ],
            ));
            let _ = receipt;
            let wl_sample = std::fs::read_to_string(dir.0.join(format!("{dest}/sample")))?;
            for rec in ["csv", "tsv", "jsonl"] {
                if chain_offered(wl, rec) {
                    let rows = convert(wl, rec, &wl_sample, &[], "api")?;
                    convert(rec, wl, &rows, &[], "api")?;
                }
            }
            for markup in tables {
                if chain_offered(wl, markup) {
                    let table = convert(wl, markup, &wl_sample, &[], "api")?;
                    convert(markup, wl, &table, &[], "api")?;
                }
            }
            for fnd in ["inventory", "packet", "record"] {
                if chain_offered(wl, fnd) {
                    convert(wl, fnd, &wl_sample, &[], "compose.yaml")?;
                }
            }
        }
        for markup in tables.into_iter().chain(["tsv"]) {
            if chain_offered("compose", markup) {
                let table = convert("compose", markup, single_compose, &[], "api")?;
                let restored = convert(markup, "compose", &table, &[], "api")?;
                assert!(restored.contains("8080:8080"), "{restored}");
            }
        }
        for fnd in ["packet", "record"] {
            if chain_offered("compose", fnd) {
                convert("compose", fnd, single_compose, &[], "compose.yaml")?;
            }
        }
    }

    #[cfg(feature = "foundation")]
    {
        let records = include_str!("../../../regen-formats/tests/fixtures/foundation.jsonl");
        let fixture = |name: &str| {
            records
                .lines()
                .find(|line| {
                    serde_json::from_str::<Value>(line)
                        .is_ok_and(|v| v.get("format").is_some_and(|id| id == name))
                })
                .ok_or("missing Foundation fixture")
        };
        let inventory = fixture("critx.inventory/1")?;
        let packet = fixture("critx-wire.packet/1")?;
        let add = fixture("critx.add-bundle/1")?;
        dir.write("inventory.json", inventory.as_bytes());
        for format in ["csv", "jsonl"] {
            // Export is direct. The return still goes through an inventory.
            success(dir.run(
                "convert",
                &[
                    "--from",
                    "record",
                    "--to",
                    format,
                    "--input",
                    "inventory.json",
                    "--output",
                    "records",
                    "--destination",
                    "rows",
                    "--json",
                ],
            ));
            let rows = std::fs::read_to_string(dir.0.join("records/rows"))?;
            assert!(rows.contains("src/a"));
            let back = convert(format, "record", &rows, &[], "critx.inventory/1")?;
            assert_eq!(back.trim_end(), inventory);
            let projected = convert("packet", format, packet, &[], "doc/readme")?;
            convert(format, "packet", &projected, &[], "doc/readme")?;
            convert("add-bundle", format, add, &[], "graph")?;
        }
        for markup in tables.into_iter().chain(["tsv"]) {
            if chain_offered("inventory", markup) {
                let table = convert("inventory", markup, inventory, &[], "src/a")?;
                let restored = convert(markup, "inventory", &table, &[], "src/a")?;
                assert_eq!(restored.trim_end(), inventory);
            }
            if chain_offered("packet", markup) {
                let table = convert("packet", markup, packet, &[], "doc/readme")?;
                convert(markup, "packet", &table, &[], "doc/readme")?;
            }
            if chain_offered("record", markup) {
                let table = convert("record", markup, inventory, &[], "src/a")?;
                let restored = convert(markup, "record", &table, &[], "critx.inventory/1")?;
                assert_eq!(restored.trim_end(), inventory);
            }
            if chain_offered("add-bundle", markup) {
                convert("add-bundle", markup, add, &[], "graph")?;
            }
        }
        // Plan with criteria -> requirements and records
        let mut plan_val: Value = serde_json::from_str(fixture("critx.plan/1")?)?;
        plan_val["scope"]["outputs"] = json!(["out/report.json"]);
        plan_val["criteria"] = json!([{
            "id": "REQ-REL-1",
            "subject": "out/report.json",
            "basis": "evidence",
            "claim": "Pinned release inventory binds every generated artifact digest",
            "condition": "All inventory entries match installed SHA-256 digests",
            "checks": []
        }]);
        let plan_with_criteria = serde_json::to_string(&plan_val)?;
        for target in ["reqif", "needs-json", "sysml", "sysml-json", "csv", "jsonl"] {
            if chain_offered("plan", target) {
                let flags: &[&str] = if matches!(target, "reqif" | "sysml" | "sysml-json") {
                    &["--mapping", "orig-mapping.json"]
                } else {
                    &[]
                };
                convert("plan", target, &plan_with_criteria, flags, "REQ-REL-1")?;
            }
        }

        let [cert_policy, test_disc, exam, case] = review_inputs()?;
        let sha_a = "a".repeat(64);
        let citations = json!({"format":"critx.inventory/1","entries":[{"key":"clock.log","byte_len":12,"sha256":sha_a}]});
        dir.write("citations.json", &serde_json::to_vec(&citations)?);
        if chain_offered("assurance-case", "packet") {
            convert(
                "assurance-case",
                "packet",
                &case,
                &["--mapping", "citations.json"],
                "clock.log",
            )?;
        }
        for target in ["plan", "examination"] {
            if chain_offered("assurance-case", target) {
                convert("assurance-case", target, &case, &[], "G1")?;
            }
        }
        for peer in tables.into_iter().chain(["jsonl", "tsv"]) {
            if chain_offered("plan", peer) {
                let fwd = convert("plan", peer, &plan_with_criteria, &[], "REQ-REL-1")?;
                convert(peer, "plan", &fwd, &[], "critx.verification-recipe/1")?;
            }
            if chain_offered("assurance-case", peer) {
                let fwd = convert("assurance-case", peer, &case, &[], "clock.log")?;
                let back = convert(peer, "assurance-case", &fwd, &[], "clock.log")?;
                assert_eq!(
                    serde_json::from_str::<Value>(&back)?["nodes"][1]["evidence"]["sha256"],
                    format!("sha256:{sha_a}")
                );
            }
            if chain_offered("policy", peer) {
                let fwd = convert("policy", peer, &cert_policy, &[], "workload.json")?;
                let back = convert(peer, "policy", &fwd, &[], "critx-cert-policy/1")?;
                assert_eq!(back.trim_end(), cert_policy, "cert-policy <-> {peer}");
            }
            if chain_offered("test-discovery", peer) {
                let fwd = convert("test-discovery", peer, &test_disc, &[], "regen-formats")?;
                let back = convert(peer, "test-discovery", &fwd, &[], "critx.test-discovery/1")?;
                assert_eq!(back.trim_end(), test_disc, "test-discovery <-> {peer}");
            }
            if chain_offered("examination", peer) {
                let table = convert("examination", peer, &exam, &[], "workload.json")?;
                convert(
                    peer,
                    "examination",
                    &table,
                    &[],
                    "svc.gate.read_only_rootfs",
                )?;
            }
        }
        for target in ["reqif", "needs-json", "sysml", "sysml-json"] {
            if chain_offered("examination", target) {
                let flags: &[&str] = if matches!(target, "reqif" | "sysml" | "sysml-json") {
                    &["--mapping", "orig-mapping.json"]
                } else {
                    &[]
                };
                convert("examination", target, &exam, flags, "OBL-1")?;
                convert("assurance-case", target, &case, flags, "G1")?;
                convert("policy", target, &cert_policy, flags, "GATE_R1")?;
            }
        }
        if chain_offered("examination", "packet") {
            convert("examination", "packet", &exam, &[], "workload.json")?;
        }
    }
    let missing: Vec<_> = paths
        .iter()
        .filter(|row| !exercised.contains(&row.to_string()))
        .collect();
    assert!(missing.is_empty(), "unexercised paths {missing:?}");
    assert_eq!(exercised.len(), paths.len(), "duplicate route");
    assert_eq!(exercised, paths.iter().map(Value::to_string).collect());

    // Also verify typed SQL <-> TOML round-trip, AsciiDoc <-> CommonMark/HTML round-trip,
    // and explicit multi-hop --via deployment & requirements chaining!
    dir.write(
        "typed.sql",
        b"CREATE TABLE meters (id integer PRIMARY KEY, label varchar(32), reading numeric);\nINSERT INTO meters VALUES (1, 'alpha', 42.5);\n",
    );
    success(dir.run(
        "roundtrip",
        &[
            "--from",
            "sql-pg",
            "--via",
            "toml",
            "--input",
            "typed.sql",
            "--output",
            "rt-sql-toml",
            "--evidence",
            "none",
            "--json",
        ],
    ));
    dir.write(
        "doc.adoc",
        b"= Architecture\n\nVerify **deterministic** `sha256`.\n",
    );
    success(dir.run(
        "roundtrip",
        &[
            "--from",
            "asciidoc",
            "--via",
            "commonmark",
            "--input",
            "doc.adoc",
            "--output",
            "rt-adoc-md",
            "--evidence",
            "none",
            "--json",
        ],
    ));
    #[cfg(feature = "workload")]
    {
        dir.write(
            "app.compose.yaml",
            b"services:\n  api:\n    image: registry.example.org/critx/runner@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n    ports:\n      - \"8080:8080\"\n    read_only: true\n",
        );
        let direct_tf = success(dir.run(
            "convert",
            &[
                "--from",
                "compose",
                "--to",
                "terraform",
                "--input",
                "app.compose.yaml",
                "--output",
                "out-tf",
                "--evidence",
                "none",
                "--json",
            ],
        ));
        assert_eq!(
            direct_tf.pointer("/destinations/0/relative_path"),
            Some(&json!("result.tf"))
        );
        let chained_nix = success(dir.run(
            "convert",
            &[
                "--from",
                "compose",
                "--via",
                "k8s",
                "--to",
                "nixos",
                "--input",
                "app.compose.yaml",
                "--output",
                "out-nix",
                "--evidence",
                "none",
                "--json",
            ],
        ));
        assert_eq!(chained_nix.pointer("/chain/via"), Some(&json!(["k8s"])));
        assert_eq!(
            chained_nix.pointer("/destinations/0/relative_path"),
            Some(&json!("result.nixos.json"))
        );
        success(dir.run(
            "roundtrip",
            &[
                "--from",
                "compose",
                "--via",
                "terraform",
                "--input",
                "app.compose.yaml",
                "--output",
                "rt-compose-tf",
                "--evidence",
                "none",
                "--json",
            ],
        ));
    }
    // Explicit ReqIF --via json --to TOML requirements-view chain (complementing direct reqif-to-needs-config).
    dir.write("lock.reqif", reqif.as_bytes());
    let reqif_toml_view = success(dir.run(
        "convert",
        &[
            "--from",
            "reqif",
            "--via",
            "json",
            "--to",
            "toml",
            "--input",
            "lock.reqif",
            "--output",
            "out-reqif-toml",
            "--evidence",
            "none",
            "--json",
        ],
    ));
    assert_eq!(
        reqif_toml_view.pointer("/chain/via"),
        Some(&json!(["json"]))
    );
    Ok(())
}

/// Each authored source has the same pinned image, arguments and environment.
/// Kubernetes also specifies Always, which must survive its Compose projection.
#[cfg(feature = "workload")]
#[test]
fn all_ten_deployment_sources_convert_and_roundtrip_against_authored_products() -> Test {
    let dir = Directory::new();
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/deployment");
    for (from, source) in [
        ("compose", "source.compose.yaml"),
        ("k8s", "source.k8s.yaml"),
        ("pod", "source.pod.json"),
        ("nixos", "source.nixos.json"),
        ("quadlet", "source.container.review"),
        ("ansible", "source.ansible.yaml"),
        ("terraform", "source.tf"),
        ("puppet", "source.pp"),
        ("chef", "source.rb"),
        ("salt", "source.sls"),
    ] {
        dir.write(source, &std::fs::read(fixtures.join(source))?);
        let (via, product, expected) = if from == "compose" {
            ("terraform", "result.tf", "source.tf")
        } else {
            ("compose", "result.compose.yaml", "source.compose.yaml")
        };
        let mut bytes = std::fs::read(fixtures.join(expected))?;
        if from == "k8s" {
            bytes.extend_from_slice(b"    restart: \"always\"\n");
        }
        let direct = success(dir.run(
            "convert",
            &[
                "--from",
                from,
                "--to",
                via,
                "--input",
                source,
                "--output",
                "converted",
                "--evidence",
                "none",
                "--json",
            ],
        ));
        assert_eq!(
            direct.pointer("/destinations/0/relative_path"),
            Some(&json!(product)),
            "{from}"
        );
        assert_eq!(
            std::fs::read(dir.0.join("converted").join(product))?,
            bytes,
            "{from}"
        );
        let trip = success(dir.run(
            "roundtrip",
            &[
                "--from",
                from,
                "--via",
                via,
                "--input",
                source,
                "--output",
                "trip",
                "--evidence",
                "none",
                "--json",
            ],
        ));
        assert_eq!(
            trip.pointer("/relation/selected"),
            Some(&json!("workload-values")),
            "{from}"
        );
        assert_eq!(
            trip.pointer("/relation/verdict"),
            Some(&json!("pass")),
            "{from}"
        );
        let forward = trip
            .pointer("/forward_output/id")
            .and_then(Value::as_str)
            .ok_or("missing forward product")?;
        assert_eq!(
            std::fs::read(dir.0.join("trip").join(forward))?,
            bytes,
            "{from}"
        );
        let back = trip
            .pointer("/reconstructed_output/id")
            .and_then(Value::as_str)
            .ok_or("missing reconstruction")?;
        let reconstructed = std::fs::read_to_string(dir.0.join("trip").join(back))?;
        for field in [
            "reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "--mode=offline",
            "--limit=2",
            "PUBLIC_REGION",
            "eu-test",
        ] {
            assert!(
                reconstructed.contains(field),
                "{from} reconstruction lost {field}"
            );
        }
    }
    Ok(())
}

#[cfg(all(feature = "rst", feature = "markdown"))]
#[test]
fn rst_markup_roundtrips() -> Test {
    let dir = Directory::new();
    let rst = "Mühle\n=====\n\nRead *time* and **power** with ``probe`` at `site <doc/guide>`_.\n\n.. image:: plant.png\n   :alt: Mühle\n\n- First\n\n  1. Nested\n  2. Child\n- Next\n\nQuote follows.\n\n   Quoted text.\n\n.. code-block:: rust\n\n   let x = 1;\n\n.. note:: Detail.\n\n----\n\nDone.\n";
    for (peer, marker) in [
        ("commonmark", "[site](<doc/guide>)"),
        ("asciidoc", "link:doc/guide[site]"),
        #[cfg(feature = "html-convert")]
        ("html", "<a href=\"doc/guide\">site</a>"),
    ] {
        dir.write("manual", rst.as_bytes());
        let trip = success(dir.run(
            "roundtrip",
            &[
                "--from",
                "rst",
                "--via",
                peer,
                "--input",
                "manual",
                "--output",
                "trip",
                "--evidence",
                "none",
                "--json",
            ],
        ));
        assert_eq!(trip["relation"]["verdict"], "pass", "{peer}");
        let product = std::fs::read_to_string(
            dir.0
                .join("trip")
                .join(trip["forward_output"]["id"].as_str().ok_or("product")?),
        )?;
        for word in [
            marker,
            "Mühle",
            "Nested",
            "plant.png",
            "probe",
            "power",
            "Detail",
        ] {
            assert!(product.contains(word), "{word} in {product}");
        }
        dir.write("projected", product.as_bytes());
        let inverse = success(dir.run(
            "roundtrip",
            &[
                "--from",
                peer,
                "--via",
                "rst",
                "--input",
                "projected",
                "--output",
                "back",
                "--evidence",
                "none",
                "--json",
            ],
        ));
        assert_eq!(inverse["relation"]["verdict"], "pass", "{peer}");
        for (from, to, input, text) in [
            ("rst", peer, "manual", rst),
            (peer, "rst", "projected", product.as_str()),
        ] {
            let args = ["--from", from, "--to", to, "--input", input];
            let trace = success(dir.run("trace", &args));
            let list = trace["layers"][0]["elements"]
                .as_array()
                .ok_or("missing source elements")?;
            let slices = list
                .iter()
                .filter_map(|e| {
                    let s = &e["span"];
                    text.get(s["start"].as_u64()? as usize..s["end"].as_u64()? as usize)
                })
                .collect::<Vec<_>>();
            assert!(slices.contains(&"Mühle"), "{from} {to} {slices:?}");
            assert!(
                trace["steps"][0]["links"]
                    .as_array()
                    .is_some_and(|links| links.len() > 25)
            );
            success(
                dir.run(
                    "measure",
                    &[
                        &args[..],
                        &["--output", "measurement", "--inverse", "--trace", "--json"],
                    ]
                    .concat(),
                ),
            );
            let saved: Value = serde_json::from_slice(&std::fs::read(
                dir.0.join("measurement/regen-trace.json"),
            )?)?;
            assert_eq!(saved["steps"].as_array().ok_or("no inverse")?.len(), 2);
            #[cfg(feature = "evidence-zip")]
            success(
                dir.run(
                    "convert",
                    &[
                        &args[..],
                        &["--output", "complete", "--evidence", "complete", "--json"],
                    ]
                    .concat(),
                ),
            );
        }
    }
    dir.write("manual", b"Clock\n=====\n\nFirst *tick*.\n");
    success(dir.run(
        "convert",
        &[
            "--from",
            "rst",
            "--via",
            "commonmark",
            "--to",
            "asciidoc",
            "--input",
            "manual",
            "--output",
            "via",
            "--evidence",
            "none",
            "--json",
        ],
    ));
    assert!(std::fs::read_to_string(dir.0.join("via/result.adoc"))?.contains("__tick__"));
    Ok(())
}

#[cfg(all(feature = "rst", feature = "markdown"))]
#[test]
fn rst_tables_and_refusals() -> Test {
    let dir = Directory::new();
    for text in [
        "=====  =====\nName   Unit\n=====  =====\nInlet  kPa\n=====  =====\n",
        "| Name | Unit |\n| --- | --- |\n| Inlet | kPa |\n",
    ] {
        dir.write("in", text.as_bytes());
        for peer in [
            "asciidoc",
            #[cfg(feature = "html-convert")]
            "html",
        ] {
            let result = success(dir.run(
                "roundtrip",
                &[
                    "--from", "rst", "--via", peer, "--input", "in", "--output", "out", "--json",
                ],
            ));
            assert_eq!(result["relation"]["verdict"], "pass");
        }
    }
    for (from, to, input) in [
        ("rst", "commonmark", ".. req:: Hidden\n   :id: R1"),
        ("rst", "asciidoc", ".. include:: private.rst"),
        ("rst", "commonmark", "| a | b |\n| c | d |"),
        ("rst", "asciidoc", ".. [1] note"),
        ("rst", "commonmark", "Read :ref:`clock`"),
        ("rst", "commonmark", ".. raw:: html\n\n   <div>text</div>"),
        ("rst", "commonmark", "- parent\n - bad indent"),
        ("rst", "commonmark", "A |substitution|."),
        ("commonmark", "rst", ".. include:: private.rst"),
        ("commonmark", "rst", "<div>hidden</div>"),
        ("commonmark", "rst", "[text](path \"lost title\")"),
        ("asciidoc", "rst", "link:doc[title,role=external]"),
        #[cfg(feature = "html-convert")]
        ("html", "rst", "<p id=\"keep\">body</p>"),
        #[cfg(feature = "html-convert")]
        (
            "html",
            "rst",
            "<table><thead><tr><th>A</th><th>B</th></tr><tr><th>C</th><th>D</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>",
        ),
        #[cfg(feature = "html-convert")]
        (
            "html",
            "rst",
            "<table><tbody><tr><th>Heading</th><td>A</td></tr></tbody></table>",
        ),
    ] {
        dir.write("in", input.as_bytes());
        let output = dir.run(
            "convert",
            &[
                "--from", from, "--to", to, "--input", "in", "--output", "refused", "--json",
            ],
        );
        let report: Value = serde_json::from_slice(&output.stdout)?;
        assert!(
            !output.status.success() && !dir.0.join("refused").exists(),
            "{input} {report}"
        );
        let code = report
            .pointer("/provider_diagnostics/0/diagnostics/0/code")
            .and_then(Value::as_str)
            .ok_or("no refusal code")?;
        let mode = format!("{from}-to-{to}-checked");
        let table = regen_formats::rules::all()
            .iter()
            .find(|t| t.id == mode)
            .ok_or("table")?;
        assert!(table.refusal(code).is_some(), "{from} {input} {code}");
    }
    Ok(())
}

#[cfg(all(feature = "rst", feature = "markdown"))]
#[test]
fn independently_authored_markup_keeps_block_values_via_rst() -> Test {
    let dir = Directory::new();
    for (from, input, word) in [
        ("commonmark", "- first\n  - sub\n- second\n", "sub"),
        ("commonmark", "1. one\n2. two\n", "two"),
        ("commonmark", "First line\nother line\n", "other line"),
        (
            "asciidoc",
            "= Head\n\nNOTE: Check __limits__.\n",
            "*limits*",
        ),
        #[cfg(feature = "html-convert")]
        (
            "html",
            "<h1>Mühle</h1><p><strong>Read</strong> now.</p>",
            "**Read**",
        ),
        #[cfg(feature = "html-convert")]
        (
            "html",
            "<img src=\"valve.svg\" alt=\"Valve\">",
            ".. image:: valve.svg",
        ),
        #[cfg(feature = "html-convert")]
        ("html", "<ol><li>one</li><li>two</li></ol>", "two"),
    ] {
        dir.write("peer", input.as_bytes());
        let rt = success(dir.run(
            "roundtrip",
            &[
                "--from", from, "--via", "rst", "--input", "peer", "--output", "trip", "--json",
            ],
        ));
        assert_eq!(rt["relation"]["verdict"], "pass", "{input}");
        let bytes = std::fs::read_to_string(dir.0.join("trip/forward.rst"))?;
        assert!(bytes.contains(word), "{bytes}");
    }
    Ok(())
}

#[cfg(all(feature = "csv", feature = "html-convert"))]
#[test]
fn cross_group_csv_html_and_chains_round_trip() -> Test {
    let dir = Directory::new();
    let csv_in = "service,port,note\napi,8443,\"TLS & <strict>\"\nstore,5432,primary\n";
    dir.write("table.csv", csv_in.as_bytes());
    let rt = success(dir.run(
        "roundtrip",
        &[
            "--from",
            "csv",
            "--via",
            "html",
            "--input",
            "table.csv",
            "--output",
            "rt-csv-html",
            "--json",
        ],
    ));
    assert_eq!(rt["relation"]["verdict"], "pass", "{rt}");
    let html_bytes = std::fs::read_to_string(dir.0.join("rt-csv-html/forward.html"))?;
    assert!(
        html_bytes.starts_with("<table><thead><tr><th>service</th>")
            && html_bytes.contains("TLS &amp; &lt;strict&gt;")
    );

    // Refusal checks on invalid HTML table inputs
    for (bad_html, expected_code) in [
        ("<p>not a table</p>", "html_table_fragment"),
        (
            "<table><thead><tr><th colspan=\"2\">a</th></tr></thead></table>",
            "html_table_attribute",
        ),
        (
            "<table><tbody><tr><td>1</td></tr></tbody></table>",
            "html_table_section",
        ),
        (
            "<table><thead><tr><th>a</th><th>b</th></tr></thead><tbody><tr><td>1</td></tr></tbody></table>",
            "html_table_width",
        ),
        (
            "<table><thead><tr><th>a</th></tr></thead><tbody><tr><td><em>1</em></td></tr></tbody></table>",
            "html_table_cell",
        ),
    ] {
        dir.write("bad.html", bad_html.as_bytes());
        let out = dir.run(
            "convert",
            &[
                "--from", "html", "--to", "csv", "--input", "bad.html", "--output", "bad-out",
                "--json",
            ],
        );
        let doc: Value = serde_json::from_slice(&out.stdout)?;
        assert!(!out.status.success(), "{bad_html}: {doc}");
        assert_eq!(
            doc.pointer("/provider_diagnostics/0/diagnostics/0/code"),
            Some(&json!(expected_code)),
            "{bad_html}: {doc}"
        );
    }
    Ok(())
}

#[cfg(all(
    feature = "rst",
    feature = "csv",
    feature = "workload",
    feature = "foundation"
))]
#[test]
fn cross_group_requirements_records_and_plan_chains_round_trip() -> Test {
    let dir = Directory::new();

    // 1. rst-needs <-> csv lossless roundtrip + measure
    let rst_in = ".. req:: Verify digest\n   :id: REQ-REL-1\n   :links: REQ-REL-2\n   :status: approved\n\n   Every release artifact shall carry a verified SHA-256 digest.\n";
    dir.write("reqs.rst", rst_in.as_bytes());
    let rt_req = success(dir.run(
        "roundtrip",
        &[
            "--from",
            "rst-needs",
            "--via",
            "csv",
            "--input",
            "reqs.rst",
            "--output",
            "rt-req-csv",
            "--json",
        ],
    ));
    assert_eq!(rt_req["relation"]["verdict"], "pass", "{rt_req}");

    // 2. compose <-> csv & jsonl lossless roundtrip, hand-authored CSV, and mismatch refusal
    let compose_in = "services:\n  gate:\n    image: ghcr.io/critx-ai/critx-cert-gate:0.2.0@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n    user: \"65532:65532\"\n    ports:\n      - \"8443:8443/tcp\"\n    read_only: true\n    restart: on-failure\n";
    dir.write("stack.compose.yaml", compose_in.as_bytes());
    for pivot in ["csv", "jsonl"] {
        let rt_wl = success(dir.run(
            "roundtrip",
            &[
                "--from",
                "compose",
                "--via",
                pivot,
                "--input",
                "stack.compose.yaml",
                "--output",
                &format!("rt-wl-{pivot}"),
                "--json",
            ],
        ));
        assert_eq!(rt_wl["relation"]["verdict"], "pass", "{pivot}: {rt_wl}");
    }
    // Hand-authored CSV without `spec` column constructs canonical Compose
    let hand_csv = "service,image,ports,read_only\ngate,ghcr.io/critx-ai/critx-cert-gate:0.2.0@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef,8443:8443/tcp,true\n";
    dir.write("hand.csv", hand_csv.as_bytes());
    success(dir.run(
        "convert",
        &[
            "--from",
            "csv",
            "--to",
            "compose",
            "--input",
            "hand.csv",
            "--output",
            "hand-compose",
            "--evidence",
            "none",
            "--json",
        ],
    ));
    assert!(
        std::fs::read_to_string(dir.0.join("hand-compose/result.compose.yaml"))?
            .contains("8443:8443")
    );
    // Tampering scalar column while keeping `spec` fails closed with workload_row_mismatch
    let exported_csv = std::fs::read_to_string(dir.0.join("rt-wl-csv/forward.csv"))?;
    let tampered = exported_csv.replacen("8443:8443/tcp", "9443:9443/tcp", 1);
    dir.write("tampered.csv", tampered.as_bytes());
    let mismatch = dir.run(
        "convert",
        &[
            "--from",
            "csv",
            "--to",
            "compose",
            "--input",
            "tampered.csv",
            "--output",
            "mismatch-out",
            "--json",
        ],
    );
    let mismatch_doc: Value = serde_json::from_slice(&mismatch.stdout)?;
    assert!(!mismatch.status.success());
    assert_eq!(
        mismatch_doc.pointer("/provider_diagnostics/0/diagnostics/0/code"),
        Some(&json!("workload_row_mismatch")),
        "{mismatch_doc}"
    );

    // 3. compose -> inventory & backward-compatible critx-inventory alias
    success(dir.run(
        "convert",
        &[
            "--from",
            "compose",
            "--to",
            "inventory",
            "--input",
            "stack.compose.yaml",
            "--output",
            "inv-out",
            "--evidence",
            "none",
            "--json",
        ],
    ));
    let inv: Value = serde_json::from_slice(&std::fs::read(dir.0.join("inv-out/result.json"))?)?;
    assert_eq!(inv["format"], "critx.inventory/1");
    assert_eq!(inv["entries"].as_array().map(Vec::len), Some(2));
    success(dir.run(
        "normalize",
        &[
            "--format",
            "critx-inventory",
            "--input",
            "inv-out/result.json",
            "--output",
            "inv-alias-norm",
            "--evidence",
            "none",
            "--json",
        ],
    ));
    Ok(())
}

#[cfg(all(feature = "sql", feature = "csv", feature = "toml"))]
#[test]
fn ordered_record_tables() -> Test {
    let dir = Directory::new();
    let convert = |from: &str, to: &str, input: &str| {
        dir.write("input", input.as_bytes());
        dir.run(
            "convert",
            &[
                "--from",
                from,
                "--to",
                to,
                "--input",
                "input",
                "--output",
                "table",
                "--destination",
                "data",
                "--evidence",
                "none",
                "--json",
            ],
        )
    };
    let product = || std::fs::read_to_string(dir.0.join("table/data"));
    let csv = "z,a\n9,\"Clock, O'Neil\"\n005,\"two\nlines\"\n005,\"\"\n";
    for peer in ["sql-sqlite", "sql-pg", "toml"] {
        success(convert("csv", peer, csv));
        let out = product()?;
        if peer == "toml" {
            assert_eq!(out.matches("[[records]]").count(), 3);
        } else {
            assert!(out.starts_with(
                "CREATE TABLE \"records\" (\"z\" TEXT NOT NULL, \"a\" TEXT NOT NULL);\n"
            ));
            assert!(out.contains("('9', 'Clock, O''Neil')"));
        }
        success(convert(peer, "csv", &out));
        assert_eq!(product()?, csv);
        for bad in ["same,same\na,b\n", ",b\na,b\n"] {
            assert!(!convert("csv", peer, bad).status.success());
            assert_eq!(product()?, csv);
        }
    }
    for peer in ["sql-sqlite", "sql-pg"] {
        for bad in [
            "CREATE TABLE a(x TEXT); CREATE TABLE b(x TEXT);",
            "CREATE TABLE a(x TEXT); INSERT INTO a VALUES(NULL);",
            if peer == "sql-pg" {
                "CREATE TABLE a(x bytea); INSERT INTO a VALUES('\\xFF');"
            } else {
                "CREATE TABLE a(x BLOB); INSERT INTO a VALUES(X'FF');"
            },
        ] {
            assert!(!convert(peer, "csv", bad).status.success());
            assert_eq!(product()?, csv);
        }
        success(convert(
            peer,
            "csv",
            "CREATE TABLE a(z INTEGER,a TEXT); INSERT INTO a VALUES(47, '005');",
        ));
        assert_eq!(product()?, "z,a\n47,005\n");
        success(convert("csv", peer, csv));
        success(convert(peer, "csv", &product()?));
    }
    let tsv = "z\ta\n9\tClock, O'Neil\n005\t\"two\nlines\"\n005\t\"\"\n";
    success(convert("tsv", "toml", tsv));
    success(convert("toml", "tsv", &product()?));
    assert_eq!(product()?, tsv);
    let lines = "{\"id\":12,\"ok\":false}\n";
    success(convert("jsonl", "toml", lines));
    success(convert("toml", "jsonl", &product()?));
    assert_eq!(product()?, lines);
    for bad in ["id=12", "records=[1]", "other=1\n[[records]]\na=1"] {
        assert!(!convert("toml", "jsonl", bad).status.success());
    }
    Ok(())
}

#[cfg(all(feature = "html-convert", feature = "csv"))]
#[test]
fn pipe_tables_and_html_normalization() -> Test {
    let dir = Directory::new();
    let run = |from: &str, to: &str, input: &str| {
        dir.write("input", input.as_bytes());
        dir.run(
            "convert",
            &[
                "--from",
                from,
                "--to",
                to,
                "--input",
                "input",
                "--output",
                "table",
                "--destination",
                "data",
                "--evidence",
                "none",
                "--json",
            ],
        )
    };
    let product = || std::fs::read_to_string(dir.0.join("table/data"));
    let csv = "id,text\n005,\" x | \\ *x* <x> &\ny \"\n006,\"\"\n";
    success(run("csv", "html", csv));
    success(run("html", "commonmark", &product()?));
    let markdown = product()?;
    assert!(
        markdown.starts_with("| id | text |\n| --- | --- |\n"),
        "{markdown}"
    );
    success(run("commonmark", "html", &markdown));
    success(run("html", "csv", &product()?));
    assert_eq!(product()?, csv);
    for ragged in [
        "| a |\n| --- |\n| x | y |",
        "| a | b |\n| --- | --- |\n| x |",
    ] {
        assert!(!run("commonmark", "html", ragged).status.success());
        assert_eq!(product()?, csv);
    }
    let html = "<p class=\"test\">Read &amp; verify</p>";
    for src in ["<P CLASS=test>Read &amp; verify</P>", html] {
        success(run("html", "html", src));
        assert_eq!(product()?, html);
    }
    Ok(())
}

#[cfg(all(
    feature = "foundation",
    feature = "yaml",
    feature = "toml",
    feature = "csv",
    feature = "xhtml",
    feature = "sql",
    feature = "reqif",
    feature = "rst",
    feature = "sysml-json"
))]
fn review_inputs() -> serde_json::Result<[String; 4]> {
    let cert_policy = serde_json::to_string(&json!({
        "criteria": [{
            "check": "binding_field_equals",
            "expected": true,
            "id": "GATE_R1",
            "path": "workload.json",
            "pointer": "/services/gate/read_only_rootfs"
        }],
        "format": "critx-cert-policy/1",
        "release": "Hephaestus"
    }))?;
    let test_disc = serde_json::to_string(&json!({
        "format": "critx.test-discovery/1",
        "producer": "cargo-test",
        "suites": [{
            "cases": [{
                "classname": "cert",
                "ignored": false,
                "name": "policy_round_trip"
            }],
            "status": "listed",
            "suite": "regen-formats"
        }]
    }))?;
    let sha_a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let sha_b = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let exam = serde_json::to_string(&json!({
        "basis": "standalone",
        "checker": "critx-cert/0.3.0",
        "checks": [],
        "expected": [],
        "format": "critx.examination/1",
        "inventory": {
            "byte_len": 128,
            "format": "critx.inventory/1",
            "key": "inventory.json",
            "sha256": sha_a
        },
        "obligations": [{
            "check": 1,
            "criterion": "svc.gate.read_only_rootfs",
            "evidence": [{
                "byte_len": 512,
                "key": "workload.json",
                "sha256": sha_b
            }],
            "outcome": "pass",
            "reason": "matched",
            "required": true,
            "target": "workload.json#/services/gate/read_only_rootfs"
        }],
        "options": {},
        "policy": {
            "byte_len": 256,
            "format": "critx-cert-policy/1",
            "key": "policy.json",
            "sha256": sha_a
        },
        "profile": null,
        "purpose": "assess",
        "readers": [{
            "build": "pure-rust",
            "id": "critx-cert-workload-reader",
            "version": "1.0.0"
        }],
        "subjects": [{
            "byte_len": 512,
            "key": "workload.json",
            "sha256": sha_b
        }]
    }))?;
    let case = json!({
            "format":"critx.assurance-case/2",
            "case":{"id":"clock","root_goal":"G1","subject":"Timing","title":"Clock",
                    "revision":{"number":1,"predecessor_sha256":null}},
            "nodes":[
                {"id":"G1","kind":"goal","claim_kind":"observed","status":"supported","statement":"Read the clock.","undeveloped":false,"uninstantiated":false},
                {"id":"Sn1","kind":"solution","status":"supported","statement":"Observed clock.","undeveloped":false,"uninstantiated":false,
                  "evidence":{"class":"technical_check","kind":"observed","dimension":"observed_execution","property":"Timing","path":"clock.log","sha256":format!("sha256:{sha_a}")}}
            ],
            "links":[{"id":"L1","kind":"supported_by","from":"G1","to":"Sn1"}]
        }).to_string();
    Ok([cert_policy, test_disc, exam, case])
}

/// Execute the default adapter in every direct cell. Specialized views get
/// their own input, including a non-null revision for the TOML writer.
#[cfg(all(
    feature = "foundation",
    feature = "workload",
    feature = "html-convert",
    feature = "yaml",
    feature = "toml",
    feature = "csv",
    feature = "xhtml",
    feature = "sql",
    feature = "reqif",
    feature = "rst",
    feature = "sysml-json"
))]
#[test]
fn every_direct_matrix_cell_has_a_cli_witness() -> Test {
    use std::collections::BTreeSet;
    let matrix: Value =
        serde_json::from_str(include_str!("../../../../docs/data/format-matrix.json"))?;
    let names = matrix["columns"]["items"].as_array().ok_or("axis")?;
    let mut remaining = BTreeSet::new();
    for (from, cells) in matrix["cells"].as_object().ok_or("cells")? {
        for (to, mark) in names.iter().zip(cells.as_str().ok_or("row")?.chars()) {
            if mark == 'D' {
                remaining.insert((from.as_str(), to.as_str().ok_or("name")?));
            }
        }
    }
    let dir = Directory::new();
    let mut direct = |a: &'static str,
                      b: &'static str,
                      src: &str,
                      flags: &[&str]|
     -> Result<String, Box<dyn std::error::Error>> {
        dir.write("source", src.as_bytes());
        let args = [
            "--from",
            a,
            "--to",
            b,
            "--input",
            "source",
            "--output",
            "out",
            "--destination",
            "data",
            "--evidence",
            "none",
            "--json",
        ];
        let result = dir.run("convert", &[&args[..], flags].concat());
        assert!(
            result.status.success(),
            "{a} -> {b}: {}",
            String::from_utf8_lossy(&result.stdout)
        );
        let out = std::fs::read_to_string(dir.0.join("out/data"))?;
        assert!(!out.is_empty(), "{a} -> {b}");
        if !flags.contains(&"--conversion") {
            remaining.remove(&(a, b));
        }
        Ok(out)
    };

    for (a, src) in [
        ("json", r#"{"id":"005"}"#),
        ("yaml", "id: '005'"),
        ("toml", "id='005'"),
    ] {
        for b in ["json", "yaml", "toml"] {
            if a != b {
                direct(a, b, src, &[])?;
            }
        }
    }
    let csv = "sku,label\n005,Clock\n";
    for peer in ["json", "jsonl", "toml", "html", "sql-pg", "sql-sqlite"] {
        let encoded = direct("csv", peer, csv, &[])?;
        assert_eq!(direct(peer, "csv", &encoded, &[])?, csv);
    }
    let tsv = "sku\tlabel\n007\tClock, UTC\n";
    for peer in ["csv", "json", "jsonl", "toml"] {
        let encoded = direct("tsv", peer, tsv, &[])?;
        assert_eq!(direct(peer, "tsv", &encoded, &[])?, tsv);
    }
    for peer in ["json", "toml"] {
        let lines = "{\"id\":12}\n";
        let encoded = direct("jsonl", peer, lines, &[])?;
        assert_eq!(direct(peer, "jsonl", &encoded, &[])?, lines);
    }
    for (a, b) in [("sql-pg", "sql-sqlite"), ("sql-sqlite", "sql-pg")] {
        let sql = "CREATE TABLE ticks(v integer); INSERT INTO ticks VALUES(17);";
        direct(a, b, sql, &[])?;
        let typed = direct(a, "json", sql, &[])?;
        direct("json", a, &typed, &[])?;
        direct(a, "toml", sql, &[])?;
        let typed = direct(a, "toml", sql, &["--conversion", "sql-to-toml-typed"])?;
        direct("toml", a, &typed, &[])?;
    }
    for (a, input) in [
        ("commonmark", "Clock\n"),
        ("asciidoc", "Clock\n"),
        ("rst", "Clock\n"),
        ("html", "<p>Clock</p>"),
    ] {
        for b in ["commonmark", "asciidoc", "rst", "html"] {
            if a != b {
                assert!(direct(a, b, input, &[])?.contains("Clock"));
            }
        }
    }
    let xhtml = direct("html", "xhtml", "<p>Clock</p>", &[])?;
    direct("xhtml", "html", &xhtml, &[])?;
    let xml = direct("xhtml", "xml", &xhtml, &[])?;
    direct("xml", "xhtml", &xml, &[])?;
    for (a, input) in [("xml", xml.as_str()), ("rst", "Clock\n")] {
        let tree = direct(a, "json", input, &[])?;
        direct("json", a, &tree, &[])?;
    }

    dir.write("needs.toml", regen_formats::DEFAULT_CERT_NEEDS_CONFIG);
    dir.write(
        "map.json",
        include_bytes!("../../../../examples/transformations/inputs/requirements/mapping.json"),
    );
    dir.write("loss.json",br#"{"format":"regen.requirements-loss/2","residue":"exclude","text":"reduce","computed":"refuse"}"#);
    let config = &["--needs-config", "needs.toml"][..];
    let map = &["--mapping", "map.json", "--loss", "loss.json"][..];
    let mapped = [config, map].concat();
    let req = ".. _Spec:\n\nTiming\n======\n\n.. req:: Clock\n   :id: TIME17\n   :cert_check: binding_matches\n   :cert_path: clock.log\n\n   Read the clock.\n";
    let view = direct("rst-needs", "json", req, config)?;
    direct("json", "rst-needs", &view, config)?;
    direct("rst-needs", "policy", req, config)?;
    let rows = direct(
        "rst-needs",
        "csv",
        ".. req:: Clock\n   :id: TIME17\n",
        config,
    )?;
    direct("csv", "rst-needs", &rows, config)?;
    for peer in ["needs-json", "reqif", "sysml", "sysml-json"] {
        let flags = if peer == "needs-json" {
            config
        } else {
            &mapped[..]
        };
        let other = direct("rst-needs", peer, req, flags)?;
        direct(peer, "policy", &other, &[])?;
        direct(peer, "rst-needs", &other, flags)?;
        if peer == "needs-json" {
            continue;
        }
        let tree = direct(peer, "json", &other, &[])?;
        direct("json", peer, &tree, &[])?;
        if peer == "reqif" {
            direct(peer, "toml", &other, &[])?;
        }
        for to in ["reqif", "sysml", "sysml-json"] {
            if peer != to {
                direct(
                    peer,
                    to,
                    &other,
                    if peer == "reqif" || to == "reqif" {
                        map
                    } else {
                        &[]
                    },
                )?;
            }
        }
    }
    let workload = [
        "compose",
        "k8s",
        "pod",
        "nixos",
        "quadlet",
        "ansible",
        "terraform",
        "puppet",
        "chef",
        "salt",
    ];
    let compose = "services:\n  api:\n    image: registry.example.org/critx/runner@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n    read_only: true\n";
    for a in workload {
        let input = if a == "compose" {
            compose.to_owned()
        } else {
            direct("compose", a, compose, &[])?
        };
        for b in workload {
            if a != b && a != "compose" {
                direct(a, b, &input, &[])?;
            }
        }
        for b in ["json", "yaml", "toml"] {
            let encoded = direct(a, b, &input, &[])?;
            direct(b, a, &encoded, &[])?;
        }
        direct(a, "policy", &input, &[])?;
    }
    for b in ["csv", "jsonl"] {
        let encoded = direct("compose", b, compose, &[])?;
        direct(b, "compose", &encoded, &[])?;
    }
    let inv = direct("compose", "inventory", compose, &[])?;
    for b in ["csv", "jsonl", "packet"] {
        let encoded = direct("inventory", b, &inv, &[])?;
        direct(b, "inventory", &encoded, &[])?;
    }
    let packet = direct("inventory", "packet", &inv, &[])?;
    let [policy, discovery, exam, case] = review_inputs()?;
    let mut exam: Value = serde_json::from_str(&exam)?;
    exam["profile"] = json!({"key":"profile.json","format":"critx.profile/1","byte_len":3,"sha256":"a".repeat(64)});
    let mut case: Value = serde_json::from_str(&case)?;
    case["case"]["revision"] =
        json!({"number":2,"predecessor_sha256":format!("sha256:{}","b".repeat(64))});
    dir.write("citations",json!({"format":"critx.inventory/1","entries":[{"key":"clock.log","byte_len":12,"sha256":"a".repeat(64)}]}).to_string().as_bytes());
    let recipe = direct(
        "csv",
        "plan",
        "id,pillar,language,strength\nTIME17,test,rust,V2\n",
        &[],
    )?;
    let add_bundle = include_str!("../../../regen-formats/tests/fixtures/foundation.jsonl")
        .lines()
        .find(|line| {
            serde_json::from_str::<Value>(line)
                .is_ok_and(|v| v.get("format").is_some_and(|id| id == "critx.add-bundle/1"))
        })
        .ok_or("missing critx.add-bundle/1 fixture")?;
    for (a, input) in [
        ("inventory", inv.as_str()),
        ("packet", &packet),
        ("plan", &recipe),
        ("policy", &policy),
        ("test-discovery", &discovery),
        ("assurance-case", &case.to_string()),
        ("examination", &exam.to_string()),
        ("add-bundle", add_bundle),
        ("record", &inv),
    ] {
        for b in ["json", "yaml", "toml", "record"] {
            if a == b {
                continue;
            }
            let out = direct(a, b, input, &[])?;
            direct(b, a, &out, &[])?;
        }
        if a == "record" {
            direct(a, "jsonl", input, &[])?;
            direct(a, "csv", input, &[])?;
        }
        if a == "add-bundle" {
            direct(a, "inventory", input, &[])?;
            direct(a, "packet", input, &[])?;
        }
        if matches!(
            a,
            "policy" | "test-discovery" | "assurance-case" | "examination"
        ) {
            let table = direct(a, "csv", input, &[])?;
            direct("csv", a, &table, &[])?;
        }
        if matches!(a, "policy" | "plan" | "assurance-case" | "examination") {
            direct(a, "rst-needs", input, &[])?;
        }
        if matches!(a, "plan" | "assurance-case") {
            direct(a, "policy", input, &[])?;
        }
        if matches!(a, "examination" | "assurance-case") {
            let flags: &[&str] = if a == "assurance-case" {
                &["--mapping", "citations"]
            } else {
                &[]
            };
            direct(a, "inventory", input, flags)?;
        }
    }
    assert!(
        remaining.is_empty(),
        "unexercised direct pairs: {remaining:?}"
    );
    Ok(())
}

#[cfg(all(feature = "foundation", feature = "tsv", feature = "html-convert"))]
#[test]
fn foundation_repository_projections() -> Test {
    let dir = Directory::new();
    let graph = include_bytes!("../../../regen-formats/tests/fixtures/repo-graph.json");
    let brief = include_bytes!("../../../regen-formats/tests/fixtures/repo-brief.json");
    let bundle = include_bytes!("../../../regen-formats/tests/fixtures/add-bundle.json");
    let overlay = include_bytes!("../../../regen-formats/tests/fixtures/repo-graph-overlay.json");
    for (from, input, expected) in [
        ("record", graph.as_slice(), "src/lib.rs"),
        ("record", brief.as_slice(), "cargo test --locked"),
        ("add-bundle", bundle.as_slice(), "critx-guidelines.lock"),
    ] {
        dir.write("input", input);
        for (command, flag, to) in [
            ("convert", "--from", "csv"),
            ("convert", "--from", "jsonl"),
            ("project", "--from", "tsv"),
            ("normalize", "--format", "html"),
            ("convert", "--from", "markdown"),
        ] {
            success(dir.run(
                command,
                &[
                    flag,
                    from,
                    "--to",
                    to,
                    "--via",
                    "auto",
                    "--evidence",
                    "none",
                    "--input",
                    "input",
                    "--output",
                    "out",
                    "--json",
                ],
            ));
            let files = dir.files("out");
            assert!(
                files.values().any(|b| String::from_utf8_lossy(b)
                    .replace("&#32;", " ")
                    .contains(expected)),
                "{from} to {to}"
            );
        }
    }
    for raw in [
        graph.as_slice(),
        brief.as_slice(),
        bundle.as_slice(),
        overlay.as_slice(),
    ] {
        dir.write("input", raw);
        super::normalized(&dir, "record", "input", "checked");
        let before = dir.files("checked");
        assert!(before.values().any(|bytes| bytes == raw));
        dir.write(
            "input",
            std::str::from_utf8(raw)?
                .replace(
                    "\"release_authorized\":false",
                    "\"release_authorized\":true",
                )
                .as_bytes(),
        );
        assert_eq!(
            dir.run(
                "normalize",
                &[
                    "--format", "record", "--input", "input", "--output", "checked"
                ]
            )
            .status
            .code(),
            Some(2)
        );
        assert_eq!(dir.files("checked"), before);
    }
    Ok(())
}
