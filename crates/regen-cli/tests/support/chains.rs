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
        ("yaml", "csv", vec!["json", "jsonl"]),
        ("yaml", "sysml", vec!["json"]),
        ("sysml-json", "yaml", vec!["json"]),
        ("yaml", "xhtml", vec!["json", "xml"]),
        ("html", "xml", vec!["xhtml"]),
        ("xhtml", "commonmark", vec!["html"]),
        ("xml", "commonmark", vec!["xhtml", "html"]),
        ("commonmark", "toml", vec!["html", "xhtml", "xml", "json"]),
        ("yaml", "commonmark", vec!["json", "xml", "xhtml", "html"]),
        ("needs-json", "yaml", vec!["rst-needs", "json"]),
        ("sql-sqlite", "yaml", vec!["json"]),
    ] {
        assert_eq!(
            chains.contains(&json!({"from":from,"to":to,"via":via})),
            present(from) && present(to) && via.into_iter().all(present)
        );
    }
    for (from, to) in [
        ("jsonl", "toml"),
        ("csv", "sysml"),
        ("xml", "sysml"),
        ("html", "reqif"),
        ("commonmark", "jsonl"),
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
    for (from, to, via) in [("yaml", "jsonl", "toml,json"), ("jsonl", "toml", "auto")] {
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
            "jsonl",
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
        "do not substitute the named requirements-table adapter"
    );
    dir.write("in", b"- count: 7\n");
    let refused = dir.run(
        "convert",
        &[
            "--from",
            "yaml",
            "--via",
            "json,jsonl",
            "--to",
            "csv",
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
        Some(&json!("jsonl-to-csv-checked"))
    );
    assert_eq!(
        doc.pointer("/provider_diagnostics/0/diagnostics/0/spans"),
        Some(&json!([{"artifact_id":"layer-2","start":9,"end":9}]))
    );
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
    convert("json", "csv", r#"[{"sku":"005"}]"#, &[], "005")?;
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
        ("html", "<h1>Clock</h1><p>Read <em>time</em>.</p>"),
    ] {
        for to in ["xhtml", "xml", "json", "yaml", "toml"] {
            if from == "html" && to == "xhtml" {
                continue; // direct pair
            }
            let product = convert(from, to, sample, &[], "Clock")?;
            let back = convert(to, from, &product, &[], "Clock")?;
            if from == "html" {
                assert!(back.contains("<em>time</em>"), "{back}");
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
    assert_eq!(exercised.len(), paths.len(), "duplicate route");
    assert_eq!(exercised, paths.iter().map(Value::to_string).collect());
    Ok(())
}
