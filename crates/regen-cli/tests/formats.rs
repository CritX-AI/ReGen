// SPDX-License-Identifier: Apache-2.0
#[path = "support/chains.rs"]
mod chains;
#[cfg(feature = "diagram")]
#[path = "support/formalizations.rs"]
mod formalizations;
#[path = "support/portable.rs"]
mod portable;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-format-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        fs::write(self.0.join(name), bytes).unwrap();
    }
    fn run(&self, command: &str, options: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .arg(command)
            .args(options)
            .output()
            .unwrap()
    }
    fn files(&self, directory: &str) -> BTreeMap<String, Vec<u8>> {
        fn visit(root: &Path, path: &Path, output: &mut BTreeMap<String, Vec<u8>>) {
            for entry in fs::read_dir(path).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(root, &path, output);
                } else {
                    output.insert(
                        portable::relative_name(path.strip_prefix(root).unwrap()),
                        fs::read(path).unwrap(),
                    );
                }
            }
        }
        let root = self.0.join(directory);
        let mut output = BTreeMap::new();
        visit(&root, &root, &mut output);
        output
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn success(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
fn normalized(directory: &Directory, format: &str, input: &str, output: &str) -> Value {
    success(directory.run(
        "normalize",
        &[
            "--format", format, "--input", input, "--output", output, "--json",
        ],
    ))
}

/// YAML no longer reserves 256 bytes for each byte of a document before reading it (DD-21 rule 4): one scalar of
/// 2 MiB or 5 MiB, refused by that reservation before, normalizes at every capacity and evidence level, and what
/// the reader keeps is what is charged.
#[cfg(feature = "yaml")]
#[test]
fn yaml_once_refused_for_its_parsers_reservation_now_normalizes() {
    let dir = Directory::new();
    let normalize = |capacity: &str, evidence: &str| {
        let _ = fs::remove_dir_all(dir.0.join("out"));
        dir.run(
            "normalize",
            &[
                "--format",
                "yaml",
                "--input",
                "input",
                "--output",
                "out",
                "--capacity",
                capacity,
                "--evidence",
                evidence,
            ],
        )
    };
    for size in [2 << 20, 5 << 20] {
        dir.write("input", &vec![b'x'; size]);
        for (capacity, evidence) in [
            ("bounded", "none"),
            ("bounded", "summary"),
            ("large", "none"),
            ("large", "summary"),
        ] {
            let output = normalize(capacity, evidence);
            assert!(
                output.status.success(),
                "{size} {capacity} {evidence}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}

/// A plain conversion counts no source units (DD-21 rule 1): a document with more values than the ceiling of
/// 1,000,000 source units converts at `--evidence none` and is refused for that ceiling where a record or summary
/// lists its units.
#[test]
fn plain_conversions_count_no_source_units() {
    let dir = Directory::new();
    let mut values = "0,".repeat(1_000_000);
    values.push('0');
    dir.write("input", format!("[{values}]").as_bytes());
    let normalize = |evidence: &str| {
        let _ = fs::remove_dir_all(dir.0.join("out"));
        dir.run(
            "normalize",
            &[
                "--format",
                "json",
                "--input",
                "input",
                "--output",
                "out",
                "--evidence",
                evidence,
            ],
        )
    };
    let output = normalize("none");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(dir.files("out").keys().collect::<Vec<_>>(), ["result.json"]);
    let output = normalize("summary");
    assert_eq!(output.status.code(), Some(5));
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(
        message.contains("JSON value count")
            && message.contains("Try --evidence none, which counts no units")
            && message.contains("--capacity large"),
        "{message}"
    );
    assert!(!dir.0.join("out").exists());
}

#[cfg(feature = "evidence-zip")]
#[test]
fn complete_population_refusals_name_the_next_capacity_or_what_to_split() {
    let dir = Directory::new();
    for (capacity, limit, remedy) in [
        ("bounded", 1_000_000, "--capacity large"),
        ("large", 4_000_000, "no named capacity admits it"),
    ] {
        dir.write("input", format!("[{}0]", "0,".repeat(limit)).as_bytes());
        let output = dir.run(
            "normalize",
            &[
                "--format",
                "json",
                "--input",
                "input",
                "--output",
                "out",
                "--evidence",
                "complete",
                "--capacity",
                capacity,
            ],
        );
        let message = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(5), "{message}");
        assert!(
            message.contains(remedy)
                && message.contains("split")
                && message.contains(&format!("allowed {limit}"))
                && !message.contains("invocation_sha256")
                && message
                    .matches("https://regen.critx.ai/guide/workload-size/")
                    .count()
                    == 1,
            "{message}"
        );
        assert!(!dir.0.join("out").exists());
    }
}

#[cfg(feature = "csv")]
#[test]
fn tsv_keeps_commas_in_cells_and_uses_its_own_extension() {
    let dir = Directory::new();
    dir.write("input.tsv", b"\xef\xbb\xbfa,b\tc\r\n1,2\t3\r\n");
    normalized(&dir, "tsv", "input.tsv", "normal");
    let tabs = b"a,b\tc\n1,2\t3\n";
    assert_eq!(
        dir.files("normal").get("result.tsv").map(Vec::as_slice),
        Some(tabs.as_slice())
    );
    for (from, to, input, out, file, expected) in [
        (
            "tsv",
            "csv",
            "input.tsv",
            "commas",
            "result.csv",
            b"\"a,b\",c\n\"1,2\",3\n".as_slice(),
        ),
        (
            "csv",
            "tsv",
            "commas/result.csv",
            "tabs",
            "result.tsv",
            tabs.as_slice(),
        ),
    ] {
        success(dir.run(
            "convert",
            &[
                "--from", from, "--to", to, "--input", input, "--output", out, "--json",
            ],
        ));
        assert_eq!(dir.files(out).get(file).map(Vec::as_slice), Some(expected));
    }
}

/// A table with more cells than the ceiling on source units converts at `--evidence none`.
#[cfg(feature = "csv")]
#[test]
fn plain_conversions_of_a_table_count_no_cells() {
    let dir = Directory::new();
    let columns: Vec<String> = (0..250).map(|i| format!("c{i}")).collect();
    let mut table = columns.join(",");
    table.push('\n');
    let row = vec!["1"; 250].join(",");
    for _ in 0..4001 {
        table.push_str(&row);
        table.push('\n');
    }
    dir.write("table.csv", table.as_bytes());
    let output = dir.run(
        "convert",
        &[
            "--from",
            "csv",
            "--to",
            "jsonl",
            "--input",
            "table.csv",
            "--output",
            "out",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines = dir.files("out").get("result.jsonl").map(|bytes| {
        bytes
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .count()
    });
    assert_eq!(lines, Some(4001));
}

/// A refusal on the plain path states the limit's name, the observed and the allowed quantity, and a remedy
/// that holds: nesting is limited at every capacity, so none is named.
#[test]
fn plain_refusals_state_the_limit_both_quantities_and_a_remedy() {
    let dir = Directory::new();
    dir.write(
        "deep.json",
        format!("{}{}", "[".repeat(66), "]".repeat(66)).as_bytes(),
    );
    let output = dir.run(
        "normalize",
        &[
            "--format",
            "json",
            "--input",
            "deep.json",
            "--output",
            "out",
        ],
    );
    assert_eq!(output.status.code(), Some(5));
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(
        message.contains("Limit depth (JSON depth): more than 64 levels needed, 64 levels allowed. No capacity changes nesting limits")
            && message.matches("https://regen.critx.ai/guide/workload-size/").count() == 1
            && !message.contains("--capacity large"),
        "{message}"
    );
}

#[cfg(feature = "diagram")]
#[test]
fn gsn_installs_one_bound_book_and_preserves_it_on_refusal()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let set = include_bytes!("../../../examples/diagrams/gsn/set.json");
    let sensor = include_bytes!("../../../examples/diagrams/gsn/sensor.json");
    dir.write("set.json", set);
    dir.write(
        "system.json",
        include_bytes!("../../../examples/diagrams/gsn/system.json"),
    );
    dir.write("sensor.json", sensor);
    let run = |sources: &[&str]| {
        let mut args = vec!["--input", "set.json", "--output", "out", "--json"];
        for source in sources {
            args.extend(["--source", source]);
        }
        dir.run("gsn", &args)
    };
    let system = "system/case.json=system.json";
    let child = "sensor/case.json=sensor.json";
    let report = success(run(&[system, child]));
    assert_eq!(
        report.get("format"),
        Some(&json!("regen.gsn-publication/1"))
    );
    let files = dir.files("out");
    let trace: Value = serde_json::from_slice(files.get("trace.json").ok_or("trace")?)?;
    let data = files.get("diagram-data.json").ok_or("book")?;
    let book: Value = serde_json::from_slice(data)?;
    for (record, path, expected) in [
        (&trace, "/set/sha256", regen_core::sha256(set)),
        (&trace, "/diagram/sha256", regen_core::sha256(data)),
        (&trace, "/cases/1/source/sha256", regen_core::sha256(sensor)),
        (&trace, "/cases/0/pointer", "/cases/1".into()),
        (
            &trace,
            "/cases/0/mapping/cross_references/0/target/node",
            "sensor:G1".into(),
        ),
        (
            &trace,
            "/cases/1/mapping/links/1/pointer",
            "/links/1".into(),
        ),
        (&book, "/views/0/nodes/0/id", "system:G1".into()),
        (&book, "/views/1/nodes/0/id", "sensor:G1".into()),
        (&book, "/views/1/edges/1/to", "sensor:L1".into()),
        (&book, "/views/1/nodes/1/data/claim_point", "CP1".into()),
        (
            &book,
            "/views/1/nodes/1/data/evidence/path",
            "sensor/plan.txt".into(),
        ),
    ] {
        assert_eq!(
            record.pointer(path).and_then(Value::as_str),
            Some(expected.as_str()),
            "{path}"
        );
    }
    assert!(
        std::str::from_utf8(files.get("index.html").ok_or("entry")?)?.contains("spec/range.txt")
    );
    success(run(&[child, system]));
    assert_eq!(dir.files("out"), files);
    assert_eq!(run(&[system]).status.code(), Some(4));
    assert_eq!(run(&[system, child, child]).status.code(), Some(2));
    assert_eq!(
        run(&[system, child, "extra=sensor.json"]).status.code(),
        Some(2)
    );
    assert_eq!(
        run(&[system, "sensor/case.json=out/index.html"])
            .status
            .code(),
        Some(2)
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("sensor.json", dir.0.join("alias"))?;
        assert!(!run(&[system, "sensor/case.json=alias"]).status.success());
    }
    dir.write("sensor.json", b"{}");
    let changed = run(&[system, child]);
    assert_eq!(changed.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&changed.stdout).contains("gsn_binding"));
    assert_eq!(dir.files("out"), files);

    // A standalone argument can enter a guide with its original anchors.
    let single = json!({"format":"critx.assurance-set/1","root":"sensor","cases":[{
        "id":"sensor","key":"sensor.json","byte_len":sensor.len(),"sha256":regen_core::sha256(sensor)
    }]});
    dir.write("set.json", single.to_string().as_bytes());
    dir.write("sensor.json", sensor);
    success(run(&["sensor.json=sensor.json"]));
    let files = dir.files("out");
    let book: Value = serde_json::from_slice(files.get("diagram-data.json").ok_or("book")?)?;
    let trace: Value = serde_json::from_slice(files.get("trace.json").ok_or("trace")?)?;
    for (record, path, expected) in [
        (&book, "/views/0/nodes/0/id", "G1"),
        (&book, "/views/0/edges/0/id", "L1"),
        (&book, "/views/0/edges/1/to", "L1"),
        (&book, "/views/0/nodes/1/data/evidence/path", "plan.txt"),
        (&trace, "/cases/0/source/id", "sensor"),
        (&trace, "/cases/0/mapping/links/1/output/edge", "L2"),
    ] {
        assert_eq!(record.pointer(path).and_then(Value::as_str), Some(expected));
    }
    Ok(())
}

#[cfg(feature = "diagram")]
#[test]
fn gsn_shortens_the_description_but_retains_and_validates_every_citation()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let run = |cites: &[Value]| {
        let case = json!({
            "format":"critx.assurance-case/2",
            "case":{"id":"top","title":"Recorder","subject":"Temperature","root_goal":"G1",
                "revision":{"number":1,"predecessor_sha256":null},"modules":[]},
            "nodes":[
                {"id":"G1","kind":"goal","statement":"The recorder meets the specification.",
                 "claim_kind":"design_goal","status":"not_run","undeveloped":true,"uninstantiated":false},
                {"id":"C1","kind":"context","statement":"Applicable specifications.",
                 "status":"supported","undeveloped":false,"uninstantiated":false,"cites":cites}
            ],
            "links":[{"id":"L1","kind":"in_context_of","from":"G1","to":"C1"}],
            "authority_boundary":{"domain_acceptance":false,"external_authority":false}
        }).to_string();
        let set = json!({"format":"critx.assurance-set/1","root":"top","cases":[{
            "id":"top","key":"case.json","byte_len":case.len(),"sha256":regen_core::sha256(case.as_bytes())
        }]});
        dir.write("case.json", case.as_bytes());
        dir.write("set.json", set.to_string().as_bytes());
        dir.run(
            "gsn",
            &[
                "--input",
                "set.json",
                "--source",
                "case.json=case.json",
                "--output",
                "out",
                "--json",
            ],
        )
    };
    let digest = format!("sha256:{}", regen_core::sha256(b"specification"));
    let mut cites: Vec<_> = (0..60)
        .map(|i| json!({"path":format!("spec/file-{i}.txt"),"sha256":digest}))
        .collect();
    success(run(&cites));
    let files = dir.files("out");
    let book: Value = serde_json::from_slice(files.get("diagram-data.json").ok_or("book")?)?;
    let description = book
        .pointer("/views/0/nodes/1/description")
        .and_then(Value::as_str)
        .ok_or("context description")?;
    assert_eq!(description.chars().count(), 4096);
    assert!(description.ends_with('…'));
    let trace: Value = serde_json::from_slice(files.get("trace.json").ok_or("trace")?)?;
    assert_eq!(
        trace.get("losses"),
        Some(&json!([{"view":"top-v1","node":"C1","field":"description","reason":"shortened"}]))
    );
    assert_eq!(
        trace.pointer("/cases/0/mapping/nodes/1/cites"),
        Some(&json!(cites))
    );

    *cites.last_mut().ok_or("last citation")? = json!({"path":"../escape","sha256":digest});
    let refused = run(&cites);
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stdout).contains("citation leaves the set directory"));
    assert_eq!(dir.files("out"), files);
    Ok(())
}

#[cfg(feature = "diagram")]
#[test]
fn diagram_exchange_binds_the_original_and_commits_only_valid_results()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let source = b"flowchart LR\r\nsrc[Read] -->|valid| dest[Write]\r\n";
    dir.write("input.mmd", source);
    let convert = |from: &str, file: &str, to: &str, out: &str| {
        dir.run(
            "diagram",
            &[
                "--from", from, "--input", file, "--to", to, "--output", out, "--json",
            ],
        )
    };
    let report = success(convert("mermaid", "input.mmd", "plantuml", "out"));
    let files = dir.files("out");
    let trace = files
        .get("diagram-exchange.json")
        .ok_or("missing exchange record")?;
    let text = files.get("diagram.puml").ok_or("missing PlantUML")?;
    assert_eq!(
        report.pointer("/exchange/sha256"),
        Some(&json!(regen_core::sha256(trace)))
    );
    let record: Value = serde_json::from_slice(trace)?;
    assert_eq!(
        record.pointer("/source/sha256"),
        Some(&json!(regen_core::sha256(source)))
    );
    assert_eq!(
        record.pointer("/target/files/0/sha256"),
        Some(&json!(regen_core::sha256(text)))
    );
    for (side, original) in [("source", source.as_slice()), ("target", text.as_slice())] {
        let spans = record
            .pointer(&format!("/{side}/origins"))
            .and_then(Value::as_array)
            .ok_or("missing origins")?;
        assert_eq!(spans.len(), 3);
        for span in spans {
            let at = |field: &str| {
                span.get(field)
                    .and_then(Value::as_u64)
                    .and_then(|n| usize::try_from(n).ok())
            };
            let bytes = original
                .get(at("start").ok_or("start")?..at("end").ok_or("end")?)
                .ok_or("bad span")?;
            assert!(!bytes.is_empty());
            if span.get("kind") == Some(&json!("edge")) {
                assert!(std::str::from_utf8(bytes)?.contains("valid"));
            }
        }
    }
    success(convert("plantuml", "out/diagram.puml", "regen", "native"));
    let book: Value = serde_json::from_slice(&fs::read(dir.0.join("native/diagram-data.json"))?)?;
    assert_eq!(
        book.pointer("/views/0/layout/direction"),
        Some(&json!("right"))
    );
    assert_eq!(book.pointer("/views/0/edges/0/from"), Some(&json!("src")));
    assert_eq!(book.pointer("/views/0/edges/0/to"), Some(&json!("dest")));
    assert_eq!(
        book.pointer("/views/0/edges/0/label"),
        Some(&json!("valid"))
    );
    success(convert(
        "regen",
        "native/diagram-data.json",
        "mermaid",
        "back",
    ));
    assert!(dir.0.join("back/diagram.mmd").is_file());
    for (bad, status, code) in [
        (
            "%%{init: {}}%%\nflowchart LR\nA --> B\n",
            3,
            "diagram_exchange_unsupported",
        ),
        ("flowchart LR\nA --> B\nB -->\n", 2, "diagram_exchange"),
    ] {
        dir.write("bad.mmd", bad.as_bytes());
        let refusal = convert("mermaid", "bad.mmd", "plantuml", "out");
        assert_eq!(refusal.status.code(), Some(status));
        let error: Value = serde_json::from_slice(&refusal.stdout)?;
        assert_eq!(error.pointer("/diagnostics/0/code"), Some(&json!(code)));
        assert_eq!(dir.files("out"), files);
    }
    Ok(())
}

#[cfg(feature = "diagram")]
#[test]
fn diagram_state_projection_keeps_geometry_separate_from_text()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let source = b"@startuml\n[*] --> Idle\nIdle --> [*] : done\n@enduml\n";
    dir.write("cycle.puml", source);
    let read = |file: &str| -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::from_slice(&fs::read(
            dir.0.join("out").join(file),
        )?)?)
    };
    for (target, projection) in [
        ("mermaid", "flat-state-machine"),
        ("html", "presentation"),
        ("tikz", "presentation"),
        ("cetz", "presentation"),
        ("svg", "presentation"),
        #[cfg(feature = "diagram-png")]
        ("png", "presentation"),
    ] {
        let report = success(dir.run(
            "diagram",
            &[
                "--from",
                "plantuml",
                "--input",
                "cycle.puml",
                "--to",
                target,
                "--output",
                "out",
                "--json",
            ],
        ));
        let trace = read("diagram-exchange.json")?;
        assert_eq!(trace.get("projection"), Some(&json!(projection)));
        assert_eq!(trace.get("view"), Some(&json!("diagram")));
        assert!(
            trace
                .get("normalization")
                .and_then(Value::as_str)
                .is_some_and(|s| s.contains('ε') && s.contains("[*]"))
        );
        assert_eq!(
            trace.pointer("/source/sha256"),
            Some(&json!(regen_core::sha256(source)))
        );
        let path = report
            .pointer("/convenience/entry")
            .and_then(Value::as_str)
            .ok_or("entry")?;
        let bytes = fs::read(dir.0.join("out").join(path))?;
        let digest = json!(regen_core::sha256(&bytes));
        let files = trace
            .pointer("/target/files")
            .and_then(Value::as_array)
            .ok_or("files")?;
        assert!(
            files
                .iter()
                .any(|f| f.get("path") == Some(&json!(path)) && f.get("sha256") == Some(&digest))
        );
        if target == "html" {
            let native = fs::read(dir.0.join("out/diagram-data.json"))?;
            let geometry = read("regen-diagram.json")?;
            assert_eq!(
                geometry.pointer("/source/sha256"),
                Some(&json!(regen_core::sha256(&native)))
            );
            assert_ne!(
                geometry.pointer("/source/sha256"),
                trace.pointer("/source/sha256")
            );
        } else if matches!(target, "svg" | "png") {
            let media = if target == "png" {
                "image/png"
            } else {
                "image/svg+xml"
            };
            assert_eq!(
                report.pointer("/convenience/media_type"),
                Some(&json!(media))
            );
            assert_eq!(
                trace.pointer("/target/files/0/media_type"),
                Some(&json!(media))
            );
            assert!(path.ends_with(&format!("/figure.{target}")));
            if target == "png" {
                assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            } else {
                let svg = std::str::from_utf8(&bytes)?;
                assert!(
                    svg.contains("<svg")
                        && !svg.contains("<script")
                        && !svg.contains("<foreignObject")
                );
            }
        } else if target == "mermaid" {
            let text = std::str::from_utf8(&bytes)?;
            assert!(text.contains("[*] --> Idle\n") && text.contains("Idle --> [*] : done"));
        } else {
            assert!(path.ends_with(if target == "tikz" {
                "preview.tex"
            } else {
                "preview.typ"
            }));
        }
    }
    Ok(())
}

#[cfg(feature = "diagram")]
#[test]
fn diagram_book_copy_and_view_selection_are_distinct() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let view = |id: &str| {
        json!({"id":id,"title":"Test","description":"An input","size":"fit",
        "layout":{"kind":"architecture","direction":"right"},
        "nodes":[{"id":id,"label":id,"data":{"kind":"component","role":"backend"}}],"edges":[]})
    };
    let book = json!({"format":"regen.diagram/1","id":"example","title":"Test","description":"Two views",
        "root":"first","views":[view("first"),view("second")]});
    let native = serde_json::to_vec_pretty(&book)?;
    dir.write("source.json", &native);
    let run = |target: &str, extra: &[&str]| {
        let mut args = vec![
            "--input",
            "source.json",
            "--to",
            target,
            "--output",
            "out",
            "--json",
        ];
        args.extend_from_slice(extra);
        dir.run("diagram", &args)
    };
    success(run("regen", &[]));
    let record = || -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::from_slice(&fs::read(
            dir.0.join("out/diagram-exchange.json"),
        )?)?)
    };
    assert_eq!(record()?.get("view"), Some(&Value::Null));
    assert_eq!(record()?.get("projection"), Some(&json!("book")));
    assert_eq!(run("plantuml", &[]).status.code(), Some(2));
    assert_eq!(fs::read(dir.0.join("out/diagram-data.json"))?, native);
    success(run("plantuml", &["--view", "second"]));
    assert_eq!(record()?.get("view"), Some(&json!("second")));
    assert_eq!(record()?.get("projection"), Some(&json!("portable-graph")));
    let text = fs::read_to_string(dir.0.join("out/diagram.puml"))?;
    assert!(text.contains("second") && !text.contains("first"));
    success(run("svg", &[]));
    let both = dir.files("out");
    assert!(
        both.contains_key("view-1-first/figure.svg")
            && both.contains_key("view-2-second/figure.svg")
    );
    assert_eq!(run("svg", &["--view", "absent"]).status.code(), Some(2));
    assert_eq!(dir.files("out"), both);
    success(run("svg", &["--view", "second"]));
    let one = dir.files("out");
    assert_eq!(
        one.get("view-2-second/figure.svg"),
        both.get("view-2-second/figure.svg")
    );
    assert!(!one.contains_key("view-1-first/figure.svg"));
    let image = "view-2-second/figure.svg";
    let svg = std::str::from_utf8(one.get(image).ok_or("missing selected image")?)?;
    assert!(!svg.contains(r#"<rect width="100%""#));
    let configured = |background: &str| {
        let cfg = json!({"format":"regen.diagram-config/1","theme":"critx-ai-2026",
            "view":"second","appearance":"dark","background":background});
        dir.write("config.json", cfg.to_string().as_bytes());
        run("svg", &["--config", "config.json"])
    };
    success(configured("transparent"));
    let transparent = fs::read_to_string(dir.0.join("out").join(image))?;
    assert!(!transparent.contains(r#"<rect width="100%""#));
    success(configured("paper"));
    let opaque = fs::read_to_string(dir.0.join("out").join(image))?;
    let paper = r##"<rect width="100%" height="100%" fill="#101216"/>"##;
    let (before, after) = opaque.split_once(paper).ok_or("missing dark paper")?;
    assert_eq!(transparent.strip_prefix(before), Some(after));
    assert_eq!(configured("opaque").status.code(), Some(2));
    assert_eq!(fs::read_to_string(dir.0.join("out").join(image))?, opaque);
    Ok(())
}

#[cfg(not(feature = "diagram-png"))]
#[test]
fn png_requires_the_raster_feature_before_source_capture() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = Directory::new();
    let refusal = dir.run(
        "diagram",
        &[
            "--input",
            "absent.json",
            "--output",
            "out",
            "--to",
            "png",
            "--json",
        ],
    );
    assert_eq!(refusal.status.code(), Some(3));
    let error: Value = serde_json::from_slice(&refusal.stdout)?;
    assert_eq!(
        error.pointer("/diagnostics/0/code"),
        Some(&json!("diagram_png_unavailable"))
    );
    assert_eq!(
        error.get("next"),
        Some(&json!({"action":"needs_feature","feature":"diagram-png"}))
    );
    assert!(!dir.0.join("out").exists());
    Ok(())
}

#[cfg(feature = "diagram")]
#[test]
fn diagram_topology_requires_consent_and_maps_emitted_ids_to_originals()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let native = include_bytes!("../../../examples/diagrams/graph/publication-ids.json");
    dir.write("api.json", native);
    let project = |input: &str, target: &str, projection: Option<&str>| {
        let mut args = vec![
            "--input", input, "--output", "out", "--to", target, "--json",
        ];
        if let Some(value) = projection {
            args.extend(["--projection", value]);
        }
        dir.run("diagram", &args)
    };
    success(project("api.json", "mermaid", Some("topology")));
    let saved = dir.files("out");
    let text = saved.get("diagram.mmd").ok_or("missing output")?;
    let trace: Value =
        serde_json::from_slice(saved.get("diagram-exchange.json").ok_or("missing map")?)?;
    assert_eq!(trace.get("projection"), Some(&json!("topology")));
    assert_eq!(trace.get("source_layout"), Some(&json!("architecture")));
    assert_eq!(
        trace.pointer("/source/sha256"),
        Some(&json!(regen_core::sha256(native)))
    );
    let alias = trace
        .get("aliases")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|pair| pair.get(0) == Some(&json!("api.v2")))
        })
        .and_then(|pair| pair.get(1))
        .and_then(Value::as_str)
        .ok_or("missing native ID alias")?;
    assert_ne!(alias, "api.v2");
    let origins = trace
        .pointer("/target/origins")
        .and_then(Value::as_array)
        .ok_or("missing origins")?;
    let node = origins
        .iter()
        .find(|row| row.get("id") == Some(&json!("api.v2")))
        .ok_or("missing original node")?;
    let offset = |key: &str| {
        node.get(key)
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
    };
    let line = text
        .get(offset("start").ok_or("start")?..offset("end").ok_or("end")?)
        .ok_or("missing node span")?;
    assert!(std::str::from_utf8(line)?.contains(alias));
    assert!(
        origins
            .iter()
            .any(|row| row.get("id") == Some(&json!("api:read/v2")))
    );
    assert!(
        trace
            .get("omitted_from_text")
            .and_then(Value::as_array)
            .is_some_and(|v| v.iter().any(|reason| reason
                .as_str()
                .is_some_and(|text| text.contains("role") || text.contains("component"))))
    );
    dir.write(
        "case.json",
        include_bytes!("../../../examples/diagrams/graph/assurance-case.json"),
    );
    for (input, to, projection, status) in [
        ("api.json", "mermaid", None, 3),
        ("api.json", "svg", Some("topology"), 2),
        ("api.json", "plantuml", Some("guess"), 2),
        ("case.json", "mermaid", Some("topology"), 3),
    ] {
        assert_eq!(project(input, to, projection).status.code(), Some(status));
        assert_eq!(dir.files("out"), saved);
    }
    Ok(())
}

#[cfg(feature = "diagram")]
#[test]
fn diagram_strict_projection_retains_branch_and_ownership_roles()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    for (profile, source, role) in [
        (
            "flowchart",
            "flowchart LR\nS([Start]) --> Q{Ready?}\nQ -->|yes| F([Done])\nQ -->|no| H([Hold])\n",
            "<<decision>>",
        ),
        (
            "uml-class",
            "classDiagram\nclass Page\nclass Section\nPage \"1\" *-- \"1..*\" Section : owns\n",
            "--* \"1\" Page",
        ),
    ] {
        dir.write("input.mmd", source.as_bytes());
        success(dir.run(
            "diagram",
            &[
                "--from",
                "mermaid",
                "--input",
                "input.mmd",
                "--to",
                "plantuml",
                "--output",
                "out",
                "--json",
            ],
        ));
        let trace: Value =
            serde_json::from_slice(&fs::read(dir.0.join("out/diagram-exchange.json"))?)?;
        assert_eq!(trace.get("projection"), Some(&json!(profile)));
        assert!(fs::read_to_string(dir.0.join("out/diagram.puml"))?.contains(role));
    }
    Ok(())
}

#[cfg(not(feature = "diagram"))]
#[test]
fn exchange_requires_the_diagram_feature_before_opening_a_source()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let mut args = vec![
        "--from",
        "plantuml",
        "--to",
        "mermaid",
        "--input",
        "missing.puml",
        "--output",
        "out",
    ];
    let refused = dir.run("diagram", &args);
    assert_eq!(refused.status.code(), Some(3));
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(message.contains("diagram_unavailable") && !message.contains("regen recover"));
    args.push("--json");
    let refused = dir.run("diagram", &args);
    assert_eq!(refused.status.code(), Some(3));
    let error: Value = serde_json::from_slice(&refused.stdout)?;
    assert_eq!(error.get("disposition"), Some(&json!("unsupported")));
    assert_eq!(
        error.pointer("/diagnostics/0/code"),
        Some(&json!("diagram_unavailable"))
    );
    assert_eq!(
        error.get("next"),
        Some(&json!({"action":"needs_feature","feature":"diagram"}))
    );
    assert!(!dir.0.join("out").exists());
    Ok(())
}

#[cfg(feature = "diagram")]
#[test]
fn diagram_targets_and_refusals_preserve_the_installed_figure()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    dir.write(
        "book.json",
        include_bytes!("../../../examples/diagrams/graph/publication-ids.json"),
    );
    let run = |extra: &[&str]| {
        let mut args = vec!["--input", "book.json", "--output", "out", "--json"];
        args.extend_from_slice(extra);
        dir.run("diagram", &args)
    };
    let report = success(run(&[]));
    let html = dir.files("out");
    assert_eq!(
        report.get("diagram"),
        Some(&serde_json::from_slice(
            html.get("regen-diagram.json").ok_or("missing geometry")?,
        )?)
    );
    assert_eq!(
        html.get("diagram-data.json").ok_or("missing source")?,
        &fs::read(dir.0.join("book.json"))?
    );
    dir.write("bad.json", br#"{"format":"unknown"}"#);
    assert_eq!(run(&["--view", "absent"]).status.code(), Some(2));
    assert_eq!(dir.files("out"), html);
    for target in [
        "html",
        "svg",
        "tikz",
        "cetz",
        #[cfg(feature = "diagram-png")]
        "png",
    ] {
        let refused = run(&["--to", target, "--config", "bad.json"]);
        assert_eq!(refused.status.code(), Some(2));
        let error: Value = serde_json::from_slice(&refused.stdout)?;
        assert_eq!(
            error.pointer("/diagnostics/0/code"),
            Some(&json!("diagram_render")),
            "{target}"
        );
        assert_eq!(dir.files("out"), html);
    }
    success(run(&["--to", "html"]));
    assert_eq!(dir.files("out"), html);
    for (target, ext) in [("tikz", "tex"), ("cetz", "typ")] {
        let report = success(run(&["--to", target, "--view", "fig.1:v/main"]));
        let entry = report
            .pointer("/convenience/entry")
            .and_then(Value::as_str)
            .ok_or("missing preview")?;
        let (dir_name, _) = entry.split_once('/').ok_or("missing view directory")?;
        assert!(
            dir_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        );
        let files = dir.files("out");
        assert!(files.contains_key(&format!("{dir_name}/figure.{ext}")));
        for (options, diagnostic) in [
            (&["--to", "absent"][..], "--to requires"),
            (
                &["--to", target, "--view", "absent"][..],
                "view does not exist",
            ),
            (&["--format", target][..], "--format"),
        ] {
            let failure = run(options);
            assert_eq!(failure.status.code(), Some(2));
            assert!(failure.stderr.is_empty());
            assert!(String::from_utf8_lossy(&failure.stdout).contains(diagnostic));
            assert_eq!(dir.files("out"), files);
        }
    }
    Ok(())
}

#[test]
fn normalization_preserves_exact_json_values_and_releases_its_installation() {
    let directory = Directory::new();
    directory.write("source.json", " { \"n\":9007199254740993, \"z\":-0, \"f\":false, \"null\":null, \"empty\":[], \"text\":\"é\" }\r\n".as_bytes());
    let first = normalized(&directory, "json", "source.json", "out");
    assert_eq!(
        fs::read(directory.0.join("out/result.json")).unwrap(),
        "{\"n\":9007199254740993,\"z\":-0,\"f\":false,\"null\":null,\"empty\":[],\"text\":\"é\"}\n"
            .as_bytes()
    );
    assert_eq!(first["installation"]["outcome"], "new");
    assert_eq!(first["installation"]["recovery"], Value::Null);
    let retained = directory.files("out");
    // Without a selected evidence level only the result is installed; the result's inventory binds it.
    assert_eq!(
        retained.keys().map(String::as_str).collect::<Vec<_>>(),
        ["result.json"]
    );
    assert_eq!(
        first.get("evidence"),
        Some(&serde_json::json!({"level":"none","origin":"default"}))
    );
    let result = retained
        .get("result.json")
        .map(|bytes| regen_core::sha256(bytes));
    assert!(
        first
            .get("inventory")
            .zip(result)
            .is_some_and(|(inventory, digest)| inventory.to_string().contains(&digest))
    );
    let repeated = normalized(&directory, "json", "source.json", "out");
    assert_eq!(
        first["convenience"]["request_id"],
        repeated["convenience"]["request_id"]
    );
    assert_eq!(retained, directory.files("out"));
    directory.write("source.json", b"false");
    let changed = normalized(&directory, "json", "source.json", "out");
    assert_ne!(
        first["convenience"]["request_id"],
        changed["convenience"]["request_id"]
    );
    assert_eq!(
        fs::read(directory.0.join("out/result.json")).unwrap(),
        b"false\n"
    );
}

#[test]
fn json_normalization_keeps_private_serde_keys_as_data() -> std::io::Result<()> {
    let directory = Directory::new();
    directory.write(
        "source.json",
        br#"[ {"$serde_json::private::RawValue":"[false,null]"}, {"$serde_json::private::Number":"001"} ]"#,
    );
    normalized(&directory, "json", "source.json", "out");
    assert_eq!(
        fs::read(directory.0.join("out/result.json"))?,
        br#"[{"$serde_json::private::RawValue":"[false,null]"},{"$serde_json::private::Number":"001"}]
"#
    );
    Ok(())
}

#[test]
fn human_output_names_the_custom_destination() {
    let directory = Directory::new();
    directory.write("input.json", b"null");
    let output = directory.run(
        "normalize",
        &[
            "--format",
            "json",
            "--input",
            "input.json",
            "--output",
            "out",
            "--destination",
            "data/value.json",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"Installed out/data/value.json. Evidence none from the default: no record kept.\n"
    );
    assert_eq!(
        fs::read(directory.0.join("out/data/value.json")).unwrap(),
        b"null\n"
    );
}

#[test]
fn rejected_controls_and_malformed_input_preserve_previous_generation() {
    let directory = Directory::new();
    directory.write("input.json", b"{\"keep\":true}");
    normalized(&directory, "json", "input.json", "out");
    let before = directory.files("out");
    for options in [
        vec![
            "--format",
            "json",
            "--input",
            "input.json",
            "--output",
            "out",
            "--destination",
            "format-provenance.json",
        ],
        vec![
            "--format",
            "json",
            "--input",
            "input.json",
            "--output",
            "out",
            "--format",
            "json",
        ],
        vec![
            "--format",
            "json",
            "--input",
            "input.json",
            "--output",
            "out",
            "--from",
            "json",
        ],
        vec![
            "--format",
            "json",
            "--input",
            "input.json",
            "--output",
            "out",
            "--source",
            "extra=input.json",
        ],
    ] {
        assert_eq!(directory.run("normalize", &options).status.code(), Some(2));
        assert_eq!(directory.files("out"), before);
    }
    directory.write("input.json", b"{\"a\":1,\"a\":2}");
    assert_eq!(
        directory
            .run(
                "normalize",
                &[
                    "--format",
                    "json",
                    "--input",
                    "input.json",
                    "--output",
                    "out",
                    "--json"
                ]
            )
            .status
            .code(),
        Some(2)
    );
    assert_eq!(directory.files("out"), before);
    assert!(!directory.0.join(".regen-recovery-out.json").exists());
}

#[test]
fn output_containing_explicit_input_or_source_is_located_and_preserved() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("out")).unwrap();
    directory.write("out/keep.json", b"true");
    for (command, options) in [
        (
            "convert",
            &["--from", "json", "--to", "json", "--input", "out/keep.json"][..],
        ),
        (
            "collect",
            &[
                "--input",
                "main.json",
                "--config",
                "config.json",
                "--source",
                "extra=out/keep.json",
            ][..],
        ),
    ] {
        let args = [options, &["--output", "out", "--json"]].concat();
        let result = directory.run(command, &args);
        assert_eq!(result.status.code(), Some(2));
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(
            text.contains("input_output_overlap") && text.contains("out/keep.json"),
            "{text}"
        );
        assert_eq!(
            fs::read(directory.0.join("out/keep.json")).unwrap(),
            b"true"
        );
    }
}
#[test]
fn replacing_a_directory_preserves_every_supplied_resource() -> std::io::Result<()> {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("out"))?;
    let path = "out/résumé notes.json";
    directory.write(path, b"keep");
    let before = directory.files("out");
    let formats = ["--input", "in.json", "--from", "json", "--to", "json"];
    let resources = ["--needs-config", "--mapping", "--loss"];
    for (command, options, flags) in [
        ("convert", formats.as_slice(), resources.as_slice()),
        (
            "normalize",
            &["--input", "in.json", "--format", "json"],
            &resources[..],
        ),
        (
            "roundtrip",
            &["--input", "in.json", "--from", "json", "--via", "toml"],
            &resources[..],
        ),
        ("measure", &formats[..], &resources[..]),
        (
            "measure",
            &formats[..],
            &[
                "--candidate",
                "--reference",
                "--input-elements",
                "--candidate-elements",
                "--rule-trace",
                "--inverse-candidate",
                "--rules",
                "--source-model",
                "--target-model",
                "--cases",
            ],
        ),
        (
            "select",
            &["--input", "in.json", "--pointer", ""],
            &["--schema", "--profiles", "--declaration"],
        ),
        (
            "extract-text",
            &["--root", ".", "--input", "in.json"],
            &["--selection"],
        ),
        (
            "transform",
            &["--root", ".", "--input", "in.json"],
            &["--config"],
        ),
        ("project", &["--input", "in.json"], &["--config"]),
        ("rename", &["--input", "in.json"], &["--config"]),
        ("order", &["--input", "in.json"], &["--config"]),
        ("resolve", &["--input", "in.json"], &["--config"]),
        ("index", &["--input", "in.json"], &["--config"]),
        #[cfg(feature = "site")]
        ("site-build", &["--root", "."], &["--plan"]),
        ("render", &["--input", "in.json"], &["--template"]),
        ("watch", &["--input", "in.json"], &["--template"]),
        ("site", &[], &["--config"]),
        ("diagram", &["--input", "in.json"], &["--config"]),
        ("graph", &["--input", "in.json"], &["--config"]),
        (
            "build",
            &["--root", "."],
            &[
                "--plan",
                "--descriptor",
                "--runtime-closure",
                "--package",
                "--memo-cache",
                "--payload-spool",
            ],
        ),
        (
            "executable-build",
            &["--root", "."],
            &["--registration", "--adapter-descriptor"],
        ),
    ] {
        for flag in flags {
            let args = [options, &[*flag, path, "--output", "out", "--json"]].concat();
            let result = directory.run(command, &args);
            let record = String::from_utf8_lossy(&result.stdout);
            assert!(
                result.status.code() == Some(2)
                    && record.contains("input_output_overlap")
                    && record.contains(path),
                "{command} {flag}: {record}"
            );
            assert_eq!(directory.files("out"), before);
        }
    }
    let args = [
        "--input", path, "--format", "json", "--output", path, "--json",
    ];
    directory.write("out/project.json", br#"{"format":"regen.project/1","kind":"document","input":"data.json","template":"report.html","resources":{},"config":null,"output":"out"}"#);
    let project_tree = directory.files("out");
    for command in ["run", "preview"] {
        let result = directory.run(command, &["--project", "out/project.json", "--json"]);
        assert!(String::from_utf8_lossy(&result.stdout).contains("input_output_overlap"));
        assert_eq!(directory.files("out"), project_tree);
    }
    let equal = directory.run("normalize", &args);
    assert!(String::from_utf8_lossy(&equal.stdout).contains("input_output_overlap"));
    assert_eq!(directory.files("out"), project_tree);
    Ok(())
}
#[test]
fn measure_preserves_files_named_by_case_manifest() -> std::io::Result<()> {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("out"))?;
    let path = "out/résumé notes.json";
    directory.write(path, b"true");
    directory.write("safe.json", b"false");
    let before = directory.files("out");
    for field in [
        "input",
        "candidate",
        "reference",
        "input_elements",
        "candidate_elements",
        "rule_trace",
        "inverse_candidate",
    ] {
        let mut case = BTreeMap::from([("id", "checked"), ("input", "safe.json")]);
        case.insert("candidate", "safe.json");
        case.insert(field, path);
        let manifest = json!({"format": "regen.measure-cases/2", "title": "overlap",
            "cases": [{"id": "safe", "input": "safe.json"}, case]});
        directory.write("cases.json", manifest.to_string().as_bytes());
        let result = directory.run(
            "measure",
            &[
                "--cases",
                "cases.json",
                "--from",
                "json",
                "--to",
                "json",
                "--output",
                "out",
                "--json",
            ],
        );
        let record = String::from_utf8_lossy(&result.stdout);
        assert_eq!(result.status.code(), Some(2), "{field}: {record}");
        assert!(
            record.contains("input_output_overlap") && record.contains(path),
            "{field}: {record}"
        );
        assert_eq!(directory.files("out"), before);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn unicode_directory_alias_preserves_the_source() -> std::io::Result<()> {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("Keep"))?;
    directory.write("Keep/input.json", b"true");
    let before = directory.files("Keep");
    let input = "\u{212A}eep/input.json";
    assert_eq!(fs::read(directory.0.join(input))?, b"true");
    let result = directory.run(
        "normalize",
        &[
            "--format", "json", "--input", input, "--output", "Keep", "--json",
        ],
    );
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stdout).contains("input_output_overlap"));
    assert_eq!(directory.files("Keep"), before);
    Ok(())
}

#[cfg(windows)]
#[test]
fn short_directory_spelling_preserves_the_long_named_source() -> std::io::Result<()> {
    let directory = Directory::new();
    let long = "long-output-directory";
    fs::create_dir(directory.0.join(long))?;
    directory.write("long-output-directory/input.json", b"true");
    let short = Command::new("cmd")
        .args([
            "/d",
            "/c",
            "for %I in (long-output-directory) do @echo %~snxI",
        ])
        .current_dir(&directory.0)
        .output()?;
    assert!(short.status.success());
    let name = String::from_utf8_lossy(&short.stdout);
    let input = format!("{}/input.json", name.trim());
    // Volumes without short names return the original spelling.
    let result = directory.run(
        "normalize",
        &[
            "--format", "json", "--input", &input, "--output", long, "--json",
        ],
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("input_output_overlap"));
    assert_eq!(
        fs::read(directory.0.join(long).join("input.json"))?,
        b"true"
    );
    Ok(())
}
#[test]
fn source_overlap_and_unsupported_conversion_fail_without_host_effects() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("source")).unwrap();
    directory.write("source/input.json", b"{\"keep\":true}");
    let before = directory.files("source");
    for output in ["source", "SOURCE", "."] {
        assert_eq!(
            directory
                .run(
                    "normalize",
                    &[
                        "--format",
                        "json",
                        "--input",
                        "source/input.json",
                        "--output",
                        output
                    ]
                )
                .status
                .code(),
            Some(2)
        );
        assert_eq!(directory.files("source"), before);
    }
    let output = directory.run(
        "convert",
        &[
            "--from", "json", "--to", "unknown", "--root", "absent", "--input", "missing",
            "--output", "out", "--json",
        ],
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(!directory.0.join("out").exists());
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_conversion_retains_expanded_occurrences_and_exact_numbers() {
    let directory = Directory::new();
    directory.write(
        "input.yaml",
        "number: 9007199254740993\nbase: &base [false, null, \"é\"]\ncopy: *base\n".as_bytes(),
    );
    let result = success(directory.run(
        "convert",
        &[
            "--from",
            "yaml",
            "--to",
            "json",
            "--input",
            "input.yaml",
            "--output",
            "out",
            "--json",
        ],
    ));
    let output: Value =
        serde_json::from_slice(&fs::read(directory.0.join("out/result.json")).unwrap()).unwrap();
    assert_eq!(
        output,
        json!({"number":9007199254740993u64,"base":[false,null,"é"],"copy":[false,null,"é"]})
    );
    assert_eq!(result["convenience"]["conversion"], "yaml-to-json-checked");
}

#[cfg(feature = "toml")]
#[test]
fn checked_toml_roundtrip_preserves_values_and_rejects_unrepresentable_types() {
    let directory = Directory::new();
    let expected = json!({"number":9007199254740993u64,"enabled":false,"name":"Δ"});
    directory.write("input.json", &serde_json::to_vec(&expected).unwrap());
    success(directory.run(
        "convert",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "input.json",
            "--output",
            "toml",
            "--json",
        ],
    ));
    success(directory.run(
        "convert",
        &[
            "--from",
            "toml",
            "--to",
            "json",
            "--input",
            "toml/result.toml",
            "--output",
            "json",
            "--json",
        ],
    ));
    let actual: Value =
        serde_json::from_slice(&fs::read(directory.0.join("json/result.json")).unwrap()).unwrap();
    assert_eq!(actual, expected);
    let before = directory.files("json");
    for input in [b"date = 2024-01-01\n".as_slice(), b"number = inf\n"] {
        directory.write("bad.toml", input);
        let rejected = directory.run(
            "convert",
            &[
                "--from", "toml", "--to", "json", "--input", "bad.toml", "--output", "json",
                "--json",
            ],
        );
        assert!(!rejected.status.success());
        assert_eq!(directory.files("json"), before);
    }
    directory.write("null.json", b"{\"value\":null}");
    let before = directory.files("toml");
    assert!(
        !directory
            .run(
                "convert",
                &[
                    "--from",
                    "json",
                    "--to",
                    "toml",
                    "--input",
                    "null.json",
                    "--output",
                    "toml",
                    "--json"
                ]
            )
            .status
            .success()
    );
    assert_eq!(directory.files("toml"), before);
}

#[cfg(feature = "jsonl")]
#[test]
fn jsonl_normalization_retains_empty_stream_and_duplicate_records() {
    let directory = Directory::new();
    directory.write("records.jsonl", b" {\"x\":false}\r\n{\"x\":false}\nnull\n");
    normalized(&directory, "jsonl", "records.jsonl", "out");
    assert_eq!(
        fs::read(directory.0.join("out/result.jsonl")).unwrap(),
        b"{\"x\":false}\n{\"x\":false}\nnull\n"
    );
    directory.write("records.jsonl", b"");
    normalized(&directory, "jsonl", "records.jsonl", "out");
    assert_eq!(fs::read(directory.0.join("out/result.jsonl")).unwrap(), b"");
}

#[cfg(feature = "markdown")]
#[test]
fn commonmark_normalization_preserves_rendered_block_and_inline_meaning() {
    let directory = Directory::new();
    directory.write("input.md", b"# Title\n\nhello *world*\n");
    normalized(&directory, "commonmark", "input.md", "out");
    let rendered = regen_formats::render_markdown(
        regen_formats::Profile::CommonMark,
        &fs::read(directory.0.join("out/result.md")).unwrap(),
        &regen_core::contracts::Limits::bounded(),
        &regen_core::NeverCancel,
    )
    .unwrap();
    assert_eq!(rendered, b"<h1>Title</h1>\n<p>hello <em>world</em></p>\n");
}

#[cfg(not(feature = "yaml"))]
#[test]
fn format_admission_precedes_opening_a_root() -> serde_json::Result<()> {
    let directory = Directory::new();
    let result = directory.run(
        "normalize",
        &[
            "--format",
            "yaml",
            "--root",
            "absent",
            "--input",
            "missing.yaml",
            "--output",
            "out",
            "--json",
        ],
    );
    // Workspace feature unification can link the YAML reader through
    // another package. Only a linked reader may reach the missing root.
    let (status, code) = if regen_formats::Profile::Yaml.available() {
        (7, "host_io")
    } else {
        (3, "format_feature")
    };
    assert_eq!(result.status.code(), Some(status));
    let report: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(
        report
            .pointer("/diagnostics/0/code")
            .and_then(Value::as_str),
        Some(code)
    );
    assert_eq!(
        report.get("installation").and_then(Value::as_str),
        Some("not_attempted")
    );
    assert!(!directory.0.join("out").exists());
    Ok(())
}

/// A dump conversion named in a build without the dump formats names the feature it needs.
#[cfg(not(feature = "sql"))]
#[test]
fn a_dump_conversion_name_names_its_feature() -> serde_json::Result<()> {
    let directory = Directory::new();
    directory.write("in.json", b"{}");
    // Endpoint admission precedes mode selection. JSON is always available.
    for target in ["json", "yaml"] {
        let result = directory.run(
            "convert",
            &[
                "--from",
                "json",
                "--to",
                target,
                "--conversion",
                "sql-to-json-rows",
                "--input",
                "in.json",
                "--output",
                "out",
                "--json",
            ],
        );
        let (code, feature) = if target == "yaml" && !regen_formats::Profile::Yaml.available() {
            ("format_feature", "yaml")
        } else {
            ("sql_unavailable", "sql")
        };
        assert_eq!(result.status.code(), Some(3));
        let report: Value = serde_json::from_slice(&result.stdout)?;
        assert_eq!(report.pointer("/diagnostics/0/code"), Some(&json!(code)));
        assert_eq!(
            report.get("next"),
            Some(&json!({"action":"needs_feature","feature":feature}))
        );
        assert!(!directory.0.join("out").exists());
    }
    Ok(())
}

/// YAML and TOML documents of 1.2 MB convert and normalize in the default configuration (DD-21 rule 4): their
/// readers charge what they keep instead of reserving a multiple of the document's length.
#[cfg(all(feature = "yaml", feature = "toml"))]
#[test]
fn plain_conversions_of_yaml_and_toml_above_a_megabyte_complete() {
    let dir = Directory::new();
    let mut yaml = String::from("module:\n  requirements:\n");
    let mut toml = String::new();
    for i in 0..4000 {
        yaml.push_str(&format!(
            "    - id: R{i:07}\n      text: |-\n        Verify the sensor output at {i} °C on channel {}.\n      verifies:\n        - R{:07}\n      samples:\n        - - - - - - - - {i}\n      reading: {i}.25\n",
            i % 13,
            i.max(1) - 1
        ));
        toml.push_str(&format!(
            "[[module.requirements]]\nid=\"R{i:07}\"\ntext=\"Verify the sensor output at {i} °C on channel {}.\"\nverifies=[\"R{:07}\"]\nsamples=[[[[[[[[{i}]]]]]]]]\nreading={i}.25\n",
            i % 13,
            i.max(1) - 1
        ));
    }
    while yaml.len() < 1_200_000 || toml.len() < 1_200_000 {
        yaml.push_str("    - id: padding\n      text: |-\n        Repeat the calibration with the reference load connected.\n");
        toml.push_str("[[module.requirements]]\nid=\"padding\"\ntext=\"Repeat the calibration with the reference load connected.\"\n");
    }
    dir.write("input.yaml", yaml.as_bytes());
    dir.write("input.toml", toml.as_bytes());
    for (input, from, to) in [
        ("input.yaml", "yaml", "yaml"),
        ("input.yaml", "yaml", "json"),
        ("input.yaml", "yaml", "toml"),
        ("input.toml", "toml", "toml"),
        ("input.toml", "toml", "json"),
        ("input.toml", "toml", "yaml"),
    ] {
        let _ = fs::remove_dir_all(dir.0.join("out"));
        let output = if from == to {
            dir.run(
                "normalize",
                &["--format", from, "--input", input, "--output", "out"],
            )
        } else {
            dir.run(
                "convert",
                &[
                    "--from", from, "--to", to, "--input", input, "--output", "out",
                ],
            )
        };
        assert!(
            output.status.success(),
            "{from} to {to}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// HTML of the workload page's large class (1,000 paragraphs, about 160 KB) converts to CommonMark in the
/// default configuration: the CommonMark written from it is read back without reserving 384 times its length.
#[cfg(feature = "html-convert")]
#[test]
fn plain_conversion_of_large_html_to_commonmark() {
    let dir = Directory::new();
    let html: String = (0..1000)
        .map(|i| {
            format!(
                "<p><strong>R{i:07}</strong> Module {i}, channel {i}: verify the sensor output at 137 °C. Repeat the calibration with the reference load connected. <a href=\"#R{:07}\">calibration</a></p>\n",
                i + 1
            )
        })
        .collect();
    assert!(html.len() > 160_000);
    dir.write("input.html", html.as_bytes());
    let output = dir.run(
        "convert",
        &[
            "--from",
            "html",
            "--to",
            "commonmark",
            "--input",
            "input.html",
            "--output",
            "out",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(dir.files("out").keys().collect::<Vec<_>>(), ["result.md"]);
}

/// A megabyte of CommonMark normalizes in the default configuration (the reader once reserved 384 times its
/// length and refused it), and nesting beyond the limit in CommonMark and XML is refused in four parts.
#[cfg(all(feature = "markdown", feature = "xml"))]
#[test]
fn plain_conversions_of_markup_charge_what_they_build_and_refuse_nesting_in_four_parts() {
    let dir = Directory::new();
    let normalize = |format: &str| {
        let _ = fs::remove_dir_all(dir.0.join("out"));
        dir.run(
            "normalize",
            &["--format", format, "--input", "input", "--output", "out"],
        )
    };
    let record = "## Channel\n\n**R0000001**: verify the sensor output at 137 °C. Repeat the calibration with the reference load connected.\n\n> > [Calibration](#R0000002)\n\n";
    dir.write(
        "input",
        record.repeat(1_048_576 / record.len() + 1).as_bytes(),
    );
    let output = normalize("commonmark");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for (format, input, what) in [
        (
            "commonmark",
            format!("{}a\n", "> ".repeat(70)),
            "CommonMark nesting",
        ),
        ("xml", "<a>".repeat(70), "XML element depth"),
    ] {
        dir.write("input", input.as_bytes());
        let output = normalize(format);
        assert_eq!(output.status.code(), Some(5), "{format}");
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(
            message.contains(&format!("Limit depth ({what}):"))
                && message.contains("64 levels allowed")
                && !message.contains("--capacity large"),
            "{message}"
        );
        assert!(!dir.0.join("out").exists());
    }
}

#[cfg(all(feature = "site", feature = "evidence-zip"))]
#[test]
fn template_decisions_are_exact_and_missing_conditions_refuse_at_every_level() -> std::io::Result<()>
{
    for level in ["none", "summary", "complete"] {
        let directory = Directory::new();
        directory.write("site.json", br#"{"format":"regen.site-config/1","site_id":"decisions",
            "site":{"title":"Decisions","base_url":"https://example.org","default_language":"en"},
            "languages":[{"code":"en","name":"English","direction":"ltr","data":"empty.json"}],
            "pages":[{"translation_id":"home","language":"en","slug":"","template":"page.html","data":"page.json"}],
            "shared":"empty.json","root_context":"empty.json","assets":[],"mode":"offline","adapted_origins":[]}"#);
        directory.write("empty.json", b"{}");
        directory.write(
            "page.json",
            br#"{"title":"Test","description":"","data":{"k":true,"max":18446744073709551615,"min":-9223372036854775808}}"#,
        );
        let run = |body: &str| {
            directory.write("page.html", format!("<!doctype html><html><head><title>Test</title></head><body>{body}</body></html>").as_bytes());
            directory.run(
                "site",
                &[
                    "--config",
                    "site.json",
                    "--output",
                    "out",
                    "--evidence",
                    level,
                    "--json",
                ],
            )
        };
        for (body, status, diagnostic) in [
            ("{% if hold %}HOLD{% else %}PUBLISH{% endif %}", 3, "hold"),
            ("{% if not hold %}PUBLISH{% endif %}", 3, "hold"),
            (
                "{% if true and page.data.hold %}PUBLISH{% endif %}",
                3,
                "hold",
            ),
            (
                "{% if page.title | split(pat=hold) %}HOLD{% endif %}",
                3,
                "hold",
            ),
            ("{% if range(end=hold) %}HOLD{% endif %}", 3, "hold"),
            (
                "{% if page.data.max is divisibleby(hold) %}HOLD{% endif %}",
                3,
                "hold",
            ),
            ("{% if page.data[hold] %}HOLD{% endif %}", 3, "hold"),
            ("{{ page.data[hold] }}", 2, "hold"),
            ("{{ hold }}", 2, "hold"),
            ("{{ 1 / 0 }}", 2, "Division by zero"),
            ("{{ 1 / 0.0 }}", 2, "Division by zero"),
            ("{{ 1 % 0 }}", 2, "Modulo by zero"),
            ("{{ 1 % 0.0 }}", 2, "Modulo by zero"),
        ] {
            let output = run(body);
            assert_eq!(output.status.code(), Some(status), "{level} {body}");
            assert!(!directory.0.join("out/index.html").exists());
            let details = String::from_utf8_lossy(&output.stdout);
            assert!(details.contains(diagnostic), "{details}");
        }
        success(run(concat!(
            "{% if 9007199254740993 == 9007199254740992 %}wrong{% else %}distinct{% endif %}",
            "{% if page.data.max is odd and page.data.max / 1 == page.data.max %} exact{% endif %}",
            " {{ page.data.min % -1 }}",
            "{% if hold is undefined and page.data.k is defined and 'k' in page.data and hold | default(value=true) %} guarded{% endif %}"
        )));
        let html = fs::read_to_string(directory.0.join("out/index.html"))?;
        assert!(html.contains("distinct exact 0 guarded"), "{level} {html}");
        let installed = directory.files("out");
        for (body, diagnostic) in [
            ("{{ (page.data.max + 1) - 1 }}", "Integer out of bounds:"),
            ("{{ (page.data.min - 1) + 1 }}", "Integer out of bounds:"),
            (
                "{{ (page.data.max * page.data.max) * 0 }}",
                "Integer out of bounds:",
            ),
            ("{{ page.data.max / -1 }}", "Integer out of bounds:"),
            ("{{ 18446744073709551616 - 1 }}", "Integer out of bounds:"),
            ("{{ -9223372036854775809 + 1 }}", "Integer out of bounds:"),
            ("{% if 0 / 0 %}wrong{% endif %}", "Division by zero"),
            ("{% if 0 % 0 %}wrong{% endif %}", "Modulo by zero"),
        ] {
            let output = run(body);
            assert_eq!(output.status.code(), Some(2), "{level} {body}");
            let details = String::from_utf8_lossy(&output.stdout);
            assert!(details.contains(diagnostic), "{details}");
            assert_eq!(directory.files("out"), installed, "{level} {body}");
        }
    }
    Ok(())
}

#[test]
fn summary_discloses_grouping_above_the_last_per_unit_byte()
-> Result<(), Box<dyn std::error::Error>> {
    for size in [131_072, 131_073] {
        let directory = Directory::new();
        directory.write("input", format!("\"{}\"", "x".repeat(size - 2)).as_bytes());
        let report = success(directory.run(
            "normalize",
            &[
                "--format",
                "json",
                "--input",
                "input",
                "--evidence",
                "summary",
                "--output",
                "out",
                "--json",
            ],
        ));
        assert_eq!(
            report.get("format"),
            Some(&json!("regen.conversion-receipt/2"))
        );
        let bytes = fs::read(directory.0.join("out/regen-summary.json"))?;
        assert_eq!(
            regen_core::evidence::Summary::operation(&bytes)?,
            "regen.normalize"
        );
        let summary: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(
            summary.get("lexical_grouping"),
            Some(&json!({"active":size>131_072,"threshold_bytes":131_072}))
        );
    }
    Ok(())
}

#[test]
#[cfg(all(feature = "toml", feature = "evidence-zip"))]
fn a_depth_charge_survives_each_provider_and_evidence_path() -> serde_json::Result<()> {
    let dir = Directory::new();
    dir.write(
        "deep.json",
        format!("{}0{}", "[".repeat(70), "]".repeat(70)).as_bytes(),
    );
    for (command, options) in [
        ("convert", &["--to", "json", "--evidence", "none"][..]),
        ("convert", &["--to", "json", "--evidence", "summary"]),
        ("convert", &["--to", "json", "--evidence", "complete"]),
        ("measure", &["--to", "json"]),
        ("trace", &["--to", "json"]),
        ("roundtrip", &["--via", "toml"]),
    ] {
        let mut args = vec!["--from", "json", "--input", "deep.json", "--json"];
        if command != "trace" {
            args.extend(["--output", "out"]);
        }
        args.extend(options);
        let output = dir.run(command, &args);
        let document: Value = serde_json::from_slice(&output.stdout)?;
        let message = document
            .pointer("/diagnostics/0/message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            output.status.code(),
            Some(5),
            "{command} {options:?}: {document}"
        );
        assert!(
            message.contains("Limit depth")
                && message.contains("more than 64 levels needed")
                && message.contains("64 levels allowed")
                && message.contains("reduce the nesting")
                && !message.contains("--capacity large"),
            "{command} {options:?}: {document}"
        );
    }
    Ok(())
}
