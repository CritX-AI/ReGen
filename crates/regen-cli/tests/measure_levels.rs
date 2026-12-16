// SPDX-License-Identifier: Apache-2.0
//! `regen measure` (one transformation, `--trace`, `--inverse`, `--cases`, a supplied pair), `regen roundtrip`
//! and `regen trace` (one transformation and a chain) at each evidence level, through the built binary. Every
//! level delivers the same product, byte for byte; `none` delivers it alone, `summary` adds `regen-summary.json`
//! and `complete` adds `regen-evidence.zip`, which opens and retains the product and each completed conversion
//! in its stage. A trace's product goes to standard output at every level and its companion under `--output`.
#![cfg(all(feature = "evidence-zip", feature = "toml"))]
use regen_core::evidence::read::Archive;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;
static NEXT: AtomicU64 = AtomicU64::new(0);
const LEVELS: [&str; 3] = ["none", "summary", "complete"];

struct Directory(PathBuf);
impl Directory {
    fn new() -> Fallible<Self> {
        let path = std::env::temp_dir().join(format!(
            "regen-measure-levels-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
    fn write(&self, name: &str, bytes: &[u8]) -> Fallible<()> {
        if let Some(parent) = self.0.join(name).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(self.0.join(name), bytes)?;
        Ok(())
    }
    fn read(&self, name: &str) -> Fallible<Vec<u8>> {
        Ok(fs::read(self.0.join(name))?)
    }
    /// Run `regen` here, with `REGEN_EVIDENCE` set to `environment` or removed, standard output into a pipe.
    fn run(&self, environment: Option<&str>, options: &[&str]) -> Fallible<Output> {
        let mut command = Command::new(env!("CARGO_BIN_EXE_regen"));
        command
            .current_dir(&self.0)
            .args(options)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        match environment {
            Some(value) => command.env("REGEN_EVIDENCE", value),
            None => command.env_remove("REGEN_EVIDENCE"),
        };
        Ok(command.output()?)
    }
    /// Every file below `out`, by its relative name.
    fn tree(&self, out: &str) -> Fallible<BTreeMap<String, Vec<u8>>> {
        fn walk(base: &Path, at: &Path, found: &mut BTreeMap<String, Vec<u8>>) -> Fallible<()> {
            for entry in fs::read_dir(at)? {
                let path = entry?.path();
                if path.is_dir() {
                    walk(base, &path, found)?;
                } else {
                    let name = path
                        .strip_prefix(base)?
                        .to_str()
                        .ok_or("non-UTF-8 product path")?
                        .replace(std::path::MAIN_SEPARATOR, "/");
                    found.insert(name, fs::read(&path)?);
                }
            }
            Ok(())
        }
        let mut found = BTreeMap::new();
        let base = self.0.join(out);
        if base.exists() {
            walk(&base, &base, &mut found)?;
        }
        Ok(found)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn text(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}
fn json_of(output: &Output) -> Fallible<Value> {
    Ok(serde_json::from_slice(&output.stdout)?)
}
fn sha256(bytes: &[u8]) -> String {
    regen_core::sha256(bytes)
}
/// C01's shape: 1,000 integer fields.
fn c01() -> Vec<u8> {
    let fields: Vec<String> = (0..1000).map(|i| format!("\"field_{i:04}\":{i}")).collect();
    format!("{{{}}}\n", fields.join(",")).into_bytes()
}
/// The dense Markdown fixture: 64 list items.
fn dense_markdown() -> Vec<u8> {
    (0..64)
        .map(|i| format!("- **p{i:03}** and `x`\n"))
        .collect::<String>()
        .into_bytes()
}
/// A complete record's members by path: stage, role and bytes.
type Members = BTreeMap<String, (String, String, Vec<u8>)>;
/// The members of a complete record, by path: stage, role and bytes.
fn members(zip: &[u8]) -> Fallible<Members> {
    let mut archive = Archive::open(std::io::Cursor::new(zip.to_vec()))?;
    let listed: Vec<_> = archive
        .members()
        .iter()
        .map(|m| (m.path.clone(), m.stage.clone(), m.role.clone()))
        .collect();
    let mut found = BTreeMap::new();
    for (path, stage, role) in listed {
        let mut bytes = Vec::new();
        archive.read(&path, &mut bytes)?;
        found.insert(path, (stage, role, bytes));
    }
    Ok(found)
}
/// Run one command at each level into `out-LEVEL` and check what every level shares: the same products, the
/// companion of the level and nothing else, a result that names the companion as installed, a summary whose
/// outputs are the products and a complete record that opens. Returns the complete record's members.
fn at_each_level(directory: &Directory, command: &[&str], products: &[&str]) -> Fallible<Members> {
    let mut first: Option<BTreeMap<String, Vec<u8>>> = None;
    let mut complete = BTreeMap::new();
    for level in LEVELS {
        let out = format!("out-{level}");
        let mut options = command.to_vec();
        options.extend(["--output", &out, "--evidence", level, "--json"]);
        let output = directory.run(None, &options)?;
        assert_eq!(output.status.code(), Some(0), "{level}: {}", text(&output));
        let result = json_of(&output)?;
        let mut tree = directory.tree(&out)?;
        let companion = match level {
            "summary" => tree.remove("regen-summary.json"),
            "complete" => tree.remove("regen-evidence.zip"),
            _ => None,
        };
        let names: Vec<&str> = tree.keys().map(String::as_str).collect();
        let mut expected: Vec<&str> = products.to_vec();
        expected.sort_unstable();
        assert_eq!(
            names, expected,
            "{level}: only the products and the companion"
        );
        assert_eq!(result.pointer("/evidence/level"), Some(&json!(level)));
        assert_eq!(result.pointer("/evidence/origin"), Some(&json!("explicit")));
        match &companion {
            None => assert!(result.pointer("/evidence/companion").is_none()),
            Some(bytes) => {
                assert_eq!(
                    result.pointer("/evidence/companion/bytes"),
                    Some(&json!(bytes.len()))
                );
                assert_eq!(
                    result
                        .pointer("/evidence/companion/sha256")
                        .cloned()
                        .unwrap_or_default(),
                    json!(sha256(bytes))
                );
            }
        }
        if level == "summary" {
            assert!(companion.as_ref().is_some_and(|bytes| bytes.len() <= 4096));
            let summary: Value = serde_json::from_slice(companion.as_deref().unwrap_or_default())?;
            assert_eq!(
                summary.pointer("/outputs/count"),
                Some(&json!(products.len()))
            );
            assert_eq!(
                summary
                    .pointer("/outputs/bytes")
                    .cloned()
                    .unwrap_or_default(),
                json!(tree.values().map(Vec::len).sum::<usize>())
            );
            if let [only] = products {
                assert_eq!(
                    summary.pointer("/outputs/sha256"),
                    tree.get(*only).map(|bytes| json!(sha256(bytes))).as_ref()
                );
            }
        }
        if level == "complete" {
            complete = members(companion.as_deref().unwrap_or_default())?;
        }
        match &first {
            Some(first) => assert_eq!(first, &tree, "{level}: the same products"),
            None => first = Some(tree),
        }
    }
    Ok(complete)
}
/// The stages of a record's members.
fn stages(members: &Members) -> Vec<String> {
    let mut stages: Vec<String> = members.values().map(|(stage, ..)| stage.clone()).collect();
    stages.sort();
    stages.dedup();
    stages
}

#[test]
fn a_measurement_delivers_the_same_product_at_every_level_and_keeps_its_conversion_stages()
-> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("small.json", b"{\"port\":8080}\n")?;
    directory.write("c01.json", &c01())?;
    directory.write("dense.md", &dense_markdown())?;
    for (input, from, to) in [
        ("small.json", "json", "toml"),
        ("c01.json", "json", "toml"),
        ("dense.md", "commonmark", "html"),
    ]
    .into_iter()
    .filter(|(_, _, to)| *to != "html" || cfg!(feature = "html-convert"))
    {
        let command = ["measure", "--from", from, "--to", to, "--input", input];
        let record = at_each_level(&directory, &command, &["regen-metrics.json"])?;
        assert_eq!(stages(&record), ["forward", "main"], "{input}");
        let product = directory.read("out-none/regen-metrics.json")?;
        let metrics: Value = serde_json::from_slice(&product)?;
        assert_eq!(
            metrics.get("format"),
            Some(&json!("regen.transformation-metrics/2"))
        );
        assert!(metrics.get("implementation").is_none());
        assert!(
            metrics
                .get("metrics")
                .and_then(Value::as_array)
                .is_some_and(|metrics| metrics
                    .iter()
                    .all(|m| m.get("id") != Some(&json!("size.record_bytes"))))
        );
        assert_eq!(
            metrics.get("disposition"),
            Some(&json!("completed")),
            "{input}: a completed member"
        );
        assert_eq!(
            record.get("regen-metrics.json").map(|m| &m.2),
            Some(&product)
        );
        assert_eq!(
            record.get("regen-metrics.json").map(|m| m.1.as_str()),
            Some("metrics")
        );
        // The converted output is retained, not installed, and is the conversion's own result.
        let converted = record
            .iter()
            .find(|(_, (stage, role, _))| stage == "forward" && role == "converted-output")
            .ok_or("no converted output")?;
        assert_eq!(
            metrics.pointer("/output/sha256"),
            Some(&json!(sha256(&converted.1.2)))
        );
        for role in [
            "dispositions",
            "output-inventory",
            "output-unit-table",
            "provenance",
            "source-unit-table",
            "native-observation",
        ] {
            assert!(
                record
                    .values()
                    .any(|(stage, r, _)| stage == "forward" && r == role),
                "{input}: forward {role}"
            );
        }
    }
    // With its trace and the declared inverse: both products the same at every level, three conversions kept.
    let command = [
        "measure",
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "c01.json",
        "--trace",
        "--inverse",
    ];
    let record = at_each_level(
        &directory,
        &command,
        &["regen-metrics.json", "regen-trace.json"],
    )?;
    assert_eq!(
        stages(&record),
        ["forward", "inverse", "layer/1/forward", "main"]
    );
    let trace: Value = serde_json::from_slice(&directory.read("out-none/regen-trace.json")?)?;
    assert_eq!(trace.get("format"), Some(&json!("regen.element-trace/2")));
    let metrics: Value = serde_json::from_slice(&directory.read("out-none/regen-metrics.json")?)?;
    let grade = metrics
        .get("metrics")
        .and_then(Value::as_array)
        .and_then(|metrics| {
            metrics
                .iter()
                .find(|m| m.get("id") == Some(&json!("roundtrip.grade")))
        })
        .ok_or("no round-trip grade")?;
    // The actual inverse relation: C01 comes back byte for byte.
    assert_eq!(grade["grade"], "bytes", "the actual inverse relation");
    Ok(())
}

#[test]
fn a_supplied_pair_runs_no_conversion_and_binds_both_sides() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"{\"a\":1}\n")?;
    directory.write("candidate.toml", b"a = 1\n")?;
    let command = [
        "measure",
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "input.json",
        "--candidate",
        "candidate.toml",
    ];
    let record = at_each_level(&directory, &command, &["regen-metrics.json"])?;
    assert_eq!(stages(&record), ["main"]);
    let manifest: Value =
        serde_json::from_slice(&record.get("manifest.json").ok_or("manifest")?.2)?;
    let keys: Vec<&str> = manifest
        .get("inputs")
        .and_then(Value::as_array)
        .ok_or("inputs")?
        .iter()
        .filter_map(|input| input.get("key").and_then(Value::as_str))
        .collect();
    assert_eq!(keys, ["candidate", "input"]);
    Ok(())
}

#[test]
fn a_population_refusal_is_the_same_measurement_at_every_level() -> Fallible<()> {
    let directory = Directory::new()?;
    // The array and its values fit the parser. The document and spelling groups do not.
    directory.write(
        "units.json",
        format!("[{}0]", "0,".repeat(999_994)).as_bytes(),
    )?;
    directory.write(
        "values.json",
        format!("[{}0]", "0,".repeat(1_000_000)).as_bytes(),
    )?;
    for (input, message) in [
        ("units.json", "source unit population"),
        ("values.json", "JSON value count"),
    ] {
        let mut first = None;
        for level in LEVELS {
            let output = directory.run(
                None,
                &[
                    "measure",
                    "--from",
                    "json",
                    "--to",
                    "json",
                    "--input",
                    input,
                    "--output",
                    "refused",
                    "--json",
                    "--evidence",
                    level,
                ],
            )?;
            assert_eq!(output.status.code(), Some(5), "{}", text(&output));
            let result = json_of(&output)?;
            let remedy = result
                .pointer("/diagnostics/0/message")
                .and_then(Value::as_str)
                .ok_or("no capacity advice")?;
            assert!(
                remedy.contains("--capacity large") && !remedy.contains("--evidence none"),
                "{remedy}"
            );
            assert_eq!(
                result.pointer("/provider_diagnostics/0/diagnostics/0/message"),
                Some(&json!(message))
            );
            let metrics = result.get("metrics").ok_or("no refusal metrics")?;
            assert_eq!(metrics.get("disposition"), Some(&json!("limit_exceeded")));
            let bytes = serde_json::to_vec(metrics)?;
            assert_eq!(
                first.get_or_insert_with(|| bytes.clone()),
                &bytes,
                "{input}: {level}"
            );
        }
    }
    directory.write("good.json", b"[1]")?;
    directory.write("cases.json", br#"{"format":"regen.measure-cases/1","title":"Population","cases":[{"id":"over","input":"units.json"},{"id":"good","input":"good.json"}]}"#)?;
    at_each_level(
        &directory,
        &[
            "measure",
            "--from",
            "json",
            "--to",
            "json",
            "--cases",
            "cases.json",
        ],
        &[
            "regen-metrics-set.json",
            "members/over.metrics.json",
            "members/good.metrics.json",
        ],
    )?;
    let set: Value = serde_json::from_slice(&directory.read("out-none/regen-metrics-set.json")?)?;
    assert_eq!(
        set.pointer("/members/0/disposition"),
        Some(&json!("limit_exceeded"))
    );
    assert_eq!(
        set.pointer("/members/1/disposition"),
        Some(&json!("completed"))
    );
    Ok(())
}

#[test]
fn folding_groups_is_sampling_even_when_all_links_fit() -> Fallible<()> {
    let directory = Directory::new()?;
    let arrays = ["[{},{},{},{},{}]"; 200].join(",");
    directory.write("groups.json", format!("[{arrays}]").as_bytes())?;
    at_each_level(
        &directory,
        &[
            "measure",
            "--from",
            "json",
            "--to",
            "json",
            "--input",
            "groups.json",
            "--trace",
        ],
        &["regen-metrics.json", "regen-trace.json"],
    )?;
    let trace: Value = serde_json::from_slice(&directory.read("out-none/regen-trace.json")?)?;
    assert_eq!(trace.pointer("/listing/links_listed"), Some(&json!(1202)));
    assert_eq!(trace.pointer("/listing/mode"), Some(&json!("sampled")));
    assert_eq!(
        trace.pointer("/listing/method"),
        Some(&json!("first_per_group_and_rule"))
    );
    assert_eq!(trace.pointer("/listing/per_stratum"), Some(&json!(8)));
    let metrics: Value = serde_json::from_slice(&directory.read("out-none/regen-metrics.json")?)?;
    assert!(
        metrics
            .get("caveats")
            .and_then(Value::as_array)
            .is_some_and(|caveats| caveats.contains(&json!("listing_sampled")))
    );
    Ok(())
}

#[test]
fn a_set_keeps_a_member_per_attempted_case_including_a_failure() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("good.json", &c01())?;
    directory.write("bad.json", b"{\"a\":null}\n")?;
    directory.write(
        "cases.json",
        br#"{"format":"regen.measure-cases/1","title":"Levels","cases":[{"id":"good","input":"good.json"},{"id":"bad","input":"bad.json"},{"id":"gone","input":"absent.json"}]}"#,
    )?;
    let command = [
        "measure",
        "--from",
        "json",
        "--to",
        "toml",
        "--cases",
        "cases.json",
    ];
    let record = at_each_level(
        &directory,
        &command,
        &[
            "regen-metrics-set.json",
            "members/good.metrics.json",
            "members/bad.metrics.json",
        ],
    )?;
    let set: Value = serde_json::from_slice(&directory.read("out-none/regen-metrics-set.json")?)?;
    assert_eq!(
        set.get("format"),
        Some(&json!("regen.transformation-metrics-set/2"))
    );
    assert_eq!(set.pointer("/population/completed"), Some(&json!(1)));
    assert_eq!(set.pointer("/population/missing"), Some(&json!(1)));
    assert_eq!(set.pointer("/population/cases"), Some(&json!(3)));
    // The good case completed its conversion; the failing one is a member with no conversion stage.
    assert_eq!(
        stages(&record),
        ["case/0/forward", "case/0/main", "case/1/main", "main"]
    );
    for (n, id) in [(0, "good"), (1, "bad")] {
        let member = directory.read(&format!("out-none/members/{id}.metrics.json"))?;
        assert_eq!(
            record
                .get(&format!("case/{n}/main/regen-metrics.json"))
                .map(|m| &m.2),
            Some(&member)
        );
        assert_eq!(
            set.pointer(&format!("/members/{n}/record_sha256")),
            Some(&json!(sha256(&member)))
        );
    }
    assert!(
        set.pointer("/members/2/record_sha256")
            .is_some_and(Value::is_null)
    );
    Ok(())
}

#[cfg(all(feature = "reqif", feature = "rst"))]
#[test]
fn a_table_requires_a_forward_mapping_before_either_writer() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("rows.json", br#"[{"Key":"A"}]"#)?;
    directory.write(
        "columns.json",
        br#"{"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"Key"}]}"#,
    )?;
    for to in ["rst-needs", "reqif"] {
        let output = directory.run(
            None,
            &[
                "convert",
                "--from",
                "json",
                "--to",
                to,
                "--input",
                "rows.json",
                "--output",
                "view",
                "--json",
            ],
        )?;
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(
            json_of(&output)?.pointer("/next/command"),
            Some(&json!(
                "regen convert --from json --to json --conversion json-table-to-requirements --mapping FILE --input TABLE --output VIEW"
            ))
        );
    }
    let output = directory.run(
        None,
        &[
            "roundtrip",
            "--from",
            "json",
            "--via",
            "json",
            "--conversion",
            "json-table-to-requirements",
            "--input",
            "rows.json",
            "--output",
            "view",
            "--json",
        ],
    )?;
    assert_eq!(output.status.code(), Some(3));
    let refusal = json_of(&output)?;
    assert_eq!(
        refusal.pointer("/diagnostics/0/code"),
        Some(&json!("roundtrip_forward_only"))
    );
    assert_eq!(refusal.pointer("/next/action"), Some(&json!("use_cli")));
    let command = refusal
        .pointer("/next/command")
        .and_then(Value::as_str)
        .ok_or("command")?;
    assert_eq!(
        command,
        "regen convert --from json --to json --conversion json-table-to-requirements --mapping MAPPING --input FILE --output DIR"
    );
    assert!(!directory.0.join("view").exists());
    let command = command
        .replace("MAPPING", "columns.json")
        .replace("FILE", "rows.json")
        .replace("DIR", "view");
    let converted = directory.run(
        None,
        &command.split_whitespace().skip(1).collect::<Vec<_>>(),
    )?;
    assert!(converted.status.success(), "{}", text(&converted));
    let view: Value = serde_json::from_slice(&directory.read("view/result.json")?)?;
    assert_eq!(view.pointer("/items/A/type"), Some(&json!("req")));
    Ok(())
}

#[cfg(all(feature = "rst", feature = "jsonl"))]
#[test]
fn the_table_mode_never_falls_back_to_direct_records() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("rows", b"{\"Key\":\"R\"}\n")?;
    let run = |extra: &[&str]| {
        let mut words = vec![
            "convert", "--from", "jsonl", "--to", "json", "--input", "rows", "--output", "out",
            "--json",
        ];
        words.extend_from_slice(extra);
        directory.run(None, &words)
    };
    let direct = run(&[])?;
    assert!(direct.status.success(), "{}", text(&direct));
    let bytes = directory.read("out/result.json")?;
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes)?,
        json!([{"Key":"R"}])
    );
    let mode = "jsonl-table-to-requirements";
    let missing = run(&["--conversion", mode])?;
    assert_eq!(missing.status.code(), Some(2));
    assert_eq!(
        json_of(&missing)?.pointer("/provider_diagnostics/0/diagnostics/0/code"),
        Some(&json!("records_mapping"))
    );
    assert_eq!(directory.read("out/result.json")?, bytes);
    directory.write(
        "columns",
        br#"{"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"Key"}]}"#,
    )?;
    let mapped = run(&["--conversion", mode, "--mapping", "columns"])?;
    assert!(mapped.status.success(), "{}", text(&mapped));
    let view: Value = serde_json::from_slice(&directory.read("out/result.json")?)?;
    assert_eq!(view.pointer("/items/R/type"), Some(&json!("req")));
    Ok(())
}

fn assert_forward_only_roundtrip(output: &Output, command: &str) -> Fallible<()> {
    assert_eq!(output.status.code(), Some(3), "{}", text(output));
    let refusal = json_of(output)?;
    assert_eq!(
        refusal.pointer("/diagnostics/0/code"),
        Some(&json!("roundtrip_forward_only"))
    );
    assert_eq!(
        refusal.get("next"),
        Some(&json!({"action": "use_cli", "command": command}))
    );
    Ok(())
}

#[test]
fn named_toml_round_trip_cannot_enable_an_undeclared_format_pair() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("sample.toml", b"name = \"A\"\n")?;
    let output = directory.run(
        None,
        &[
            "roundtrip",
            "--from",
            "toml",
            "--via",
            "json",
            "--conversion",
            "toml-to-json-checked",
            "--input",
            "sample.toml",
            "--output",
            "out",
            "--json",
        ],
    )?;
    assert_forward_only_roundtrip(
        &output,
        "regen convert --from toml --to json --conversion toml-to-json-checked --input FILE --output DIR",
    )
}

#[cfg(all(feature = "rst", feature = "jsonl"))]
#[test]
fn named_jsonl_table_round_trip_cannot_use_the_stream_inverse() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("rows.jsonl", b"{\"Key\":\"A\"}\n")?;
    directory.write(
        "columns.json",
        br#"{"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"Key"}]}"#,
    )?;
    let output = directory.run(
        None,
        &[
            "roundtrip",
            "--from",
            "jsonl",
            "--via",
            "json",
            "--conversion",
            "jsonl-table-to-requirements",
            "--mapping",
            "columns.json",
            "--input",
            "rows.jsonl",
            "--output",
            "out",
            "--json",
        ],
    )?;
    assert_forward_only_roundtrip(
        &output,
        "regen convert --from jsonl --to json --conversion jsonl-table-to-requirements --mapping MAPPING --input FILE --output DIR",
    )
}

#[cfg(feature = "rst")]
fn table_trace(from: &str, rows: &[u8], mapping: &Value) -> Fallible<(Value, Value)> {
    let directory = Directory::new()?;
    directory.write("rows", rows)?;
    directory.write("columns.json", mapping.to_string().as_bytes())?;
    let measured = directory.run(
        None,
        &[
            "measure",
            "--from",
            from,
            "--to",
            "json",
            "--conversion",
            &format!("{from}-table-to-requirements"),
            "--mapping",
            "columns.json",
            "--input",
            "rows",
            "--trace",
            "--output",
            "measured",
        ],
    )?;
    assert!(measured.status.success(), "{}", text(&measured));
    let trace: Value = serde_json::from_slice(&directory.read("measured/regen-trace.json")?)?;
    let metrics = serde_json::from_slice(&directory.read("measured/regen-metrics.json")?)?;
    Ok((trace, metrics))
}

#[cfg(feature = "rst")]
fn assert_table_exclusion(
    trace: &Value,
    metrics: &Value,
    address: &str,
    kind: &str,
    when: &str,
) -> Fallible<()> {
    let elements = trace
        .pointer("/layers/0/elements")
        .and_then(Value::as_array)
        .ok_or("source")?;
    let ends = trace
        .pointer("/steps/0/ends")
        .and_then(Value::as_array)
        .ok_or("ends")?;
    let element = elements
        .iter()
        .position(|e| e["address"] == address && e["kind"] == kind)
        .ok_or_else(|| format!("no {kind} at {address}"))?;
    let end = ends
        .iter()
        .find(|e| e["element"] == element)
        .ok_or_else(|| format!("{kind} at {address} did not end"))?;
    assert_eq!(end["state"], "excluded", "{address}");
    let rule = end["rule"].as_u64().ok_or("rule")?;
    assert_eq!(
        metrics.pointer(&format!("/rules/{rule}/when")),
        Some(&json!(when)),
        "{address}"
    );
    Ok(())
}

#[cfg(feature = "rst")]
#[test]
fn enclosing_objects_and_names_end_under_the_table_rules() -> Fallible<()> {
    for (rows, records, address, when) in [
        (
            br#"{"sets":{"rows":[{"Key":"A"}]}}"#.as_slice(),
            "/sets/rows",
            "/sets",
            "container above the records",
        ),
        (
            br#"{"items":[{"Key":"A"}]}"#.as_slice(),
            "/items",
            "/items",
            "table or link list",
        ),
        (
            br#"{"links":{"rows":[{"Key":"A"},{"Key":"B","Parent":"A"}]}}"#.as_slice(),
            "/links/rows",
            "/links",
            "container above the records",
        ),
        (
            br#"{"items":{"A":[{"Key":"A"}]}}"#.as_slice(),
            "/items/A",
            "/items/A",
            "table or link list",
        ),
    ] {
        let (trace, metrics) = table_trace(
            "json",
            rows,
            &json!({
                "format":"regen.records-mapping/2",
                "sets":[{"records":records,"type":"req","id":"Key","links":{"Parent":{"type":"parent","direction":"outgoing","endpoints":"existing"}}}]
            }),
        )?;
        assert_table_exclusion(
            &trace,
            &metrics,
            "",
            "object",
            "container above the records",
        )?;
        assert_table_exclusion(&trace, &metrics, address, "member name", when)?;
        let document = trace
            .pointer("/layers/0/elements")
            .and_then(Value::as_array)
            .and_then(|elements| elements.iter().position(|e| e["role"] == "document"))
            .ok_or("source document")?;
        assert!(
            trace
                .pointer("/steps/0/links")
                .and_then(Value::as_array)
                .is_some_and(|links| links.iter().any(|link| link["from"] == document)),
            "the root value's exclusion must not exclude the enclosing document"
        );
    }
    Ok(())
}

#[cfg(all(feature = "rst", feature = "jsonl"))]
#[test]
fn nested_table_mapping_exclusions_keep_their_rule() -> Fallible<()> {
    let rows = br#"{"sets":[{"rows":[{"Key":"A"}]}],"other":{"nested":{"list":[true],"s":"text","n":7,"nil":null}}}"#;
    for (from, prefix) in [("json", ""), ("jsonl", "/0")] {
        let (trace, metrics) = table_trace(
            from,
            rows,
            &json!({
                "format":"regen.records-mapping/2",
                "exclude":[format!("{prefix}/other")],
                "sets":[{"records":format!("{prefix}/sets/0/rows"),"type":"req","id":"Key"}]
            }),
        )?;
        for (address, kind) in [
            ("/other/nested", "object"),
            ("/other/nested/list", "array"),
            ("/other/nested/s", "member name"),
            ("/other/nested/s", "string"),
            ("/other/nested/n", "number"),
            ("/other/nested/list/0", "boolean"),
            ("/other/nested/nil", "member name"),
            ("/other/nested/nil", "null"),
        ] {
            assert_table_exclusion(
                &trace,
                &metrics,
                &format!("{prefix}{address}"),
                kind,
                "member the mapping excludes",
            )?;
        }
    }
    Ok(())
}

#[test]
fn a_round_trip_delivers_its_outputs_and_comparison_at_every_level() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("c01.json", &c01())?;
    let command = [
        "roundtrip",
        "--from",
        "json",
        "--via",
        "toml",
        "--conversion",
        "json-to-toml-checked",
        "--input",
        "c01.json",
    ];
    let record = at_each_level(
        &directory,
        &command,
        &["forward.toml", "reconstructed.json", "regen-roundtrip.json"],
    )?;
    assert_eq!(stages(&record), ["forward", "inverse", "main"]);
    let comparison: Value =
        serde_json::from_slice(&directory.read("out-none/regen-roundtrip.json")?)?;
    assert_eq!(comparison.get("format"), Some(&json!("regen.roundtrip/2")));
    assert_eq!(
        comparison.pointer("/relation/verdict"),
        Some(&json!("pass"))
    );
    assert!(comparison.get("forward").is_none() && comparison.get("request_id").is_none());
    let command = [
        "roundtrip",
        "--from",
        "json",
        "--via",
        "toml",
        "--input",
        "c01.json",
        "--preformat",
        "native",
    ];
    let record = at_each_level(
        &directory,
        &command,
        &[
            "formatted.json",
            "forward.toml",
            "reconstructed.json",
            "regen-roundtrip.json",
        ],
    )?;
    assert_eq!(stages(&record), ["forward", "inverse", "main", "preformat"]);
    Ok(())
}

/// A trace's product is standard output at every level, also in a pipe, byte for byte; the companion is
/// installed under `--output` before the trace is printed, replaces only a record of a trace and names the
/// conflict with any other file of its name.
#[test]
fn a_trace_writes_exactly_its_product_to_standard_output_at_every_level() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("c01.json", &c01())?;
    directory.write("dense.md", &dense_markdown())?;
    directory.write(
        "chain.json",
        br#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"toml","input":"c01.json"},{"from":"toml","to":"json"}]}"#,
    )?;
    fs::create_dir(directory.0.join("kept"))?;
    for command in [
        &[
            "trace", "--from", "json", "--to", "toml", "--input", "c01.json",
        ][..],
        &[
            "trace",
            "--from",
            "commonmark",
            "--to",
            "html",
            "--input",
            "dense.md",
        ],
        &["trace", "--steps", "chain.json"],
    ]
    .into_iter()
    .filter(|command| !command.contains(&"html") || cfg!(feature = "html-convert"))
    {
        let mut products = Vec::new();
        for level in LEVELS {
            let mut options = command.to_vec();
            options.extend(["--evidence", level, "--output", "kept"]);
            let output = directory.run(None, &options)?;
            assert_eq!(output.status.code(), Some(0), "{level}: {}", text(&output));
            let names: Vec<String> = fs::read_dir(directory.0.join("kept"))?
                .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
                .collect::<Fallible<_>>()?;
            // A level change replaces the trace's own companion; `none` keeps none and leaves the last.
            match level {
                "summary" => assert_eq!(names, ["regen-summary.json"]),
                "complete" => {
                    assert_eq!(names, ["regen-evidence.zip"]);
                    let record = members(&directory.read("kept/regen-evidence.zip")?)?;
                    // Standard output is the trace and the line feed every printing command ends with.
                    assert_eq!(
                        record
                            .get("regen-trace.json")
                            .map(|m| [&m.2[..], b"\n"].concat()),
                        Some(output.stdout.clone())
                    );
                    assert_eq!(
                        record.get("regen-trace.json").map(|m| m.1.as_str()),
                        Some("trace")
                    );
                    assert!(stages(&record).len() > 1, "the conversions are kept");
                }
                _ => {}
            }
            let trace: Value = serde_json::from_slice(&output.stdout)?;
            assert_eq!(trace.get("format"), Some(&json!("regen.element-trace/2")));
            products.push(output.stdout);
        }
        assert!(products.windows(2).all(|pair| pair.first() == pair.last()));
        // Back to summary: the complete record of the trace is replaced, not kept beside it.
        let mut options = command.to_vec();
        options.extend(["--evidence", "summary", "--output", "kept"]);
        assert_eq!(directory.run(None, &options)?.status.code(), Some(0));
        assert!(!directory.0.join("kept/regen-evidence.zip").exists());
        assert!(directory.0.join("kept/regen-summary.json").exists());
        fs::remove_file(directory.0.join("kept/regen-summary.json"))?;
    }
    // A file of the companion's name that is not a record of a trace is a conflict, and nothing is printed.
    directory.write("other/regen-evidence.zip", b"not a record")?;
    let output = directory.run(
        None,
        &[
            "trace",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "c01.json",
            "--evidence",
            "complete",
            "--output",
            "other",
        ],
    )?;
    assert_ne!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty(), "{}", text(&output));
    assert!(String::from_utf8_lossy(&output.stderr).contains("--output"));
    assert_eq!(directory.read("other/regen-evidence.zip")?, b"not a record");
    Ok(())
}

#[test]
fn a_level_change_in_place_replaces_the_companion_and_keeps_the_product() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("c01.json", &c01())?;
    let run = |level: &str| {
        directory.run(
            None,
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "c01.json",
                "--output",
                "out",
                "--evidence",
                level,
            ],
        )
    };
    let mut seen = Vec::new();
    for level in ["complete", "none", "summary", "complete", "summary", "none"] {
        let output = run(level)?;
        assert_eq!(output.status.code(), Some(0), "{level}: {}", text(&output));
        let tree = directory.tree("out")?;
        let mut names: Vec<&str> = tree.keys().map(String::as_str).collect();
        names.retain(|name| *name != "regen-metrics.json");
        assert_eq!(
            names,
            match level {
                "summary" => vec!["regen-summary.json"],
                "complete" => vec!["regen-evidence.zip"],
                _ => vec![],
            }
        );
        seen.push(tree.get("regen-metrics.json").cloned().ok_or("metrics")?);
    }
    assert!(seen.windows(2).all(|pair| pair.first() == pair.last()));
    Ok(())
}

#[test]
fn the_option_wins_over_the_environment_and_the_environment_over_the_default() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"{\"a\":1}\n")?;
    let base = [
        "measure",
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "input.json",
        "--json",
    ];
    for (environment, option, level, origin) in [
        (Some("complete"), Some("none"), "none", "explicit"),
        (Some("summary"), None, "summary", "environment"),
        (None, None, "none", "default"),
        (Some("not-a-level"), Some("summary"), "summary", "explicit"),
    ] {
        let out = format!("out-{level}-{origin}");
        let mut options = base.to_vec();
        options.extend(["--output", &out]);
        if let Some(option) = option {
            options.extend(["--evidence", option]);
        }
        let output = directory.run(environment, &options)?;
        assert_eq!(output.status.code(), Some(0), "{}", text(&output));
        let result = json_of(&output)?;
        assert_eq!(
            (
                result.pointer("/evidence/level").and_then(Value::as_str),
                result.pointer("/evidence/origin").and_then(Value::as_str)
            ),
            (Some(level), Some(origin))
        );
    }
    let output = directory.run(
        Some(""),
        &[
            "roundtrip",
            "--from",
            "json",
            "--via",
            "toml",
            "--input",
            "input.json",
            "--output",
            "empty",
        ],
    )?;
    assert_ne!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stderr).contains("REGEN_EVIDENCE"));
    Ok(())
}

#[test]
fn the_removed_selections_name_their_replacement() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"{\"a\":1}\n")?;
    for (command, option, value, replacement) in [
        (
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input.json",
                "--output",
                "o",
            ][..],
            "--records",
            "compact",
            "--evidence complete",
        ),
        (
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input.json",
                "--output",
                "o",
            ],
            "--mode",
            "quick",
            "--evidence none",
        ),
        (
            &[
                "roundtrip",
                "--from",
                "json",
                "--via",
                "toml",
                "--input",
                "input.json",
                "--output",
                "o",
            ],
            "--mode",
            "full",
            "--evidence complete",
        ),
        (
            &[
                "trace",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input.json",
            ],
            "--records",
            "auto",
            "--evidence complete",
        ),
    ] {
        let mut options = command.to_vec();
        options.extend([option, value, "--json"]);
        let output = directory.run(None, &options)?;
        assert_ne!(output.status.code(), Some(0));
        let document = json_of(&output)?;
        assert_eq!(
            document.pointer("/diagnostics/0/code"),
            Some(&json!("removed_option"))
        );
        assert_eq!(
            document.pointer("/next/action"),
            Some(&json!("replace_option"))
        );
        assert_eq!(
            document.pointer("/next/replacement"),
            Some(&json!(replacement))
        );
        assert!(
            document
                .pointer("/diagnostics/0/message")
                .and_then(Value::as_str)
                .is_some_and(|message| message.contains(replacement))
        );
        assert!(!directory.0.join("o").exists());
    }
    Ok(())
}

#[test]
fn a_reserved_name_is_refused_as_a_destination_at_every_level() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"{\"a\":1}\n")?;
    for level in LEVELS {
        for destination in [
            "regen-evidence.zip",
            "REGEN-SUMMARY.JSON",
            "regen-summary.json/result.toml",
            "native-observation.json",
            "format-dispositions.json",
        ] {
            let output = directory.run(
                None,
                &[
                    "measure",
                    "--from",
                    "json",
                    "--to",
                    "toml",
                    "--input",
                    "input.json",
                    "--output",
                    "o",
                    "--destination",
                    destination,
                    "--evidence",
                    level,
                ],
            )?;
            assert_ne!(output.status.code(), Some(0), "{destination}");
            assert!(!directory.0.join("o").exists());
        }
        let output = directory.run(
            None,
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input.json",
                "--output",
                &format!("o-{level}"),
                "--destination",
                "nested/regen-evidence.zip/result.toml",
                "--evidence",
                level,
            ],
        )?;
        assert_eq!(output.status.code(), Some(0), "{}", text(&output));
    }
    Ok(())
}

/// An installation that does not complete names no companion and nothing of its candidate; the previous
/// generation stays whole.
#[test]
fn a_refused_installation_names_no_companion() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"{\"a\":1}\n")?;
    let run = |level: &str| {
        directory.run(
            None,
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input.json",
                "--output",
                "out",
                "--evidence",
                level,
                "--json",
            ],
        )
    };
    assert_eq!(run("complete")?.status.code(), Some(0));
    let before = directory.tree("out")?;
    // A recovery journal of an interrupted installation blocks the next one.
    directory.write(".regen-recovery-out.json", b"{}")?;
    let output = run("summary")?;
    assert_eq!(output.status.code(), Some(8), "{}", text(&output));
    let document = json_of(&output)?;
    let allowed = [
        "disposition",
        "transformation",
        "installation",
        "installation_initial",
        "diagnostics",
        "next",
    ];
    assert!(
        document
            .as_object()
            .ok_or("an object")?
            .keys()
            .all(|name| allowed.contains(&name.as_str())),
        "{document}"
    );
    assert_eq!(
        document.pointer("/next/action"),
        Some(&json!("needs_operator"))
    );
    assert!(
        !output
            .stdout
            .windows(18)
            .any(|w| w == b"regen-summary.json")
    );
    assert_eq!(directory.tree("out")?, before);
    Ok(())
}

/// The summary's counts of one universe: its denominator, or `None` where it is not measured.
fn denominators(summary: &Value) -> Fallible<Vec<Option<u64>>> {
    let counts = summary.get("counts").ok_or("counts")?;
    Ok([
        "source_bytes",
        "lexical_trivia",
        "syntax",
        "typed_values",
        "domain_obligations",
        "program_branches",
    ]
    .iter()
    .map(|universe| {
        counts
            .get(*universe)
            .and_then(|cell| cell.get("denominator"))
            .and_then(Value::as_u64)
    })
    .collect())
}
/// The units a stage's expanded dispositions account for in each universe, as the summary orders them.
fn expanded(record: &[u8], member: &str) -> Fallible<Vec<Option<u64>>> {
    let mut archive = Archive::open(std::io::Cursor::new(record.to_vec()))?;
    let mut rows = Vec::new();
    archive.expand(member, &mut rows)?;
    let rows: Vec<Value> = serde_json::from_slice(&rows)?;
    let mut found = [None::<u64>; 6];
    for row in &rows {
        let at = match row.pointer("/unit/universe").and_then(Value::as_str) {
            Some("source_bytes") => 0,
            Some("lexical_trivia") => 1,
            Some("syntax") => 2,
            Some("typed_values") => 3,
            Some("domain_obligations") => 4,
            _ => 5,
        };
        if let Some(cell) = found.get_mut(at) {
            *cell = Some(cell.unwrap_or_default() + 1);
        }
    }
    Ok(found.to_vec())
}

/// A summary counts the conversion that read the run's input: the pre-formatting where it is selected, the
/// forward conversion of a measurement with its inverse and of a round trip, a chain's first step; a set counts
/// none. Each is held against the complete record's dispositions of that stage.
#[test]
fn a_summary_counts_the_conversion_that_read_the_input() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("spaced.json", b"{ \"a\" : [ 1, 2 ], \"b\" : true }\n")?;
    directory.write(
        "chain.json",
        br#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"toml","input":"spaced.json"},{"from":"toml","to":"json"}]}"#,
    )?;
    directory.write(
        "cases.json",
        br#"{"format":"regen.measure-cases/1","title":"One","cases":[{"id":"one","input":"spaced.json"}]}"#,
    )?;
    fs::create_dir(directory.0.join("kept"))?;
    let runs: [(&[&str], Option<&str>); 5] = [
        (
            &[
                "roundtrip",
                "--from",
                "json",
                "--via",
                "toml",
                "--input",
                "spaced.json",
                "--preformat",
                "native",
            ],
            Some("preformat/format-dispositions.json"),
        ),
        (
            &[
                "roundtrip",
                "--from",
                "json",
                "--via",
                "toml",
                "--input",
                "spaced.json",
            ],
            Some("forward/format-dispositions.json"),
        ),
        (
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "spaced.json",
                "--inverse",
            ],
            Some("forward/format-dispositions.json"),
        ),
        (
            &["trace", "--steps", "chain.json"],
            Some("layer/0/forward/format-dispositions.json"),
        ),
        (
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--cases",
                "cases.json",
            ],
            None,
        ),
    ];
    for (at, (command, counted)) in runs.into_iter().enumerate() {
        let trace = command.first() == Some(&"trace");
        let mut found = Vec::new();
        for level in ["summary", "complete"] {
            let out = format!("out-{at}-{level}");
            let mut options = command.to_vec();
            options.extend(["--evidence", level, "--output"]);
            options.push(if trace { "kept" } else { &out });
            let output = directory.run(None, &options)?;
            assert_eq!(
                output.status.code(),
                Some(0),
                "{command:?} {level}: {}",
                text(&output)
            );
            let base = if trace { "kept".to_owned() } else { out };
            let file = if level == "summary" {
                "regen-summary.json"
            } else {
                "regen-evidence.zip"
            };
            found.push(directory.read(&format!("{base}/{file}"))?);
        }
        let (Some(summary), Some(record)) = (found.first(), found.get(1)) else {
            return Err("companions".into());
        };
        let summary: Value = serde_json::from_slice(summary)?;
        let counts = denominators(&summary)?;
        match counted {
            Some(member) => assert_eq!(counts, expanded(record, member)?, "{command:?}"),
            None => assert!(
                counts.iter().all(Option::is_none),
                "{command:?}: a set counts none"
            ),
        }
    }
    Ok(())
}

/// Repack complete records without the writer so the strict reader sees the omitted stages.
#[cfg(unix)]
#[test]
fn incomplete_measuring_archives_are_refused_by_the_reader() -> Fallible<()> {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/check_measuring_archive.py");
    let result = Command::new("python3")
        .arg("-B")
        .arg(script)
        .arg(env!("CARGO_BIN_EXE_regen"))
        .output()?;
    assert!(result.status.success(), "{}", text(&result));
    Ok(())
}

/// A trace's companion replaces only a companion of a trace, and a refused trace (a view it cannot answer, a
/// file of a companion's name that is none) leaves the output directory byte for byte as it was. A measurement
/// refused for its view installs nothing.
#[test]
fn a_refused_trace_or_measurement_changes_nothing() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"{\"a\":1}\n")?;
    let trace = |level: &str, extra: &[&str]| {
        let mut options = vec![
            "trace",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "input.json",
            "--evidence",
            level,
            "--output",
            "kept",
        ];
        options.extend_from_slice(extra);
        directory.run(None, &options)
    };
    // A file that names itself a trace's summary and is none is the named conflict at every level.
    directory.write(
        "kept/regen-summary.json",
        br#"{"format":"regen.run-summary/1","operation":"regen.trace"}"#,
    )?;
    let before = directory.tree("kept")?;
    for level in ["summary", "complete"] {
        let output = trace(level, &[])?;
        assert_ne!(output.status.code(), Some(0), "{level}");
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("--output"));
        assert_eq!(directory.tree("kept")?, before, "{level}");
    }
    fs::remove_file(directory.0.join("kept/regen-summary.json"))?;
    // A trace's own summary is replaced by its record; a view the trace cannot answer changes nothing.
    assert_eq!(trace("summary", &[])?.status.code(), Some(0));
    let path = "kept/regen-summary.json";
    let mut reordered: Value = serde_json::from_slice(&directory.read(path)?)?;
    let fields = reordered.as_object_mut().ok_or("summary")?;
    let basis = fields.shift_remove("basis").ok_or("basis")?;
    fields.insert("basis".into(), basis);
    let mut invalid = reordered.clone();
    *invalid.pointer_mut("/producer/version").ok_or("version")? = json!("x");
    let invalid = serde_json::to_vec(&invalid)?;
    directory.write(path, &invalid)?;
    assert!(!trace("complete", &[])?.status.success());
    assert_eq!(directory.read(path)?, invalid);
    directory.write(path, &serde_json::to_vec_pretty(&reordered)?)?;
    let before = directory.tree("kept")?;
    let output = trace("complete", &["--select", "bogus"])?;
    assert_ne!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
    assert_eq!(directory.tree("kept")?, before);
    assert_eq!(trace("complete", &[])?.status.code(), Some(0));
    assert!(directory.0.join("kept/regen-evidence.zip").exists());
    assert!(!directory.0.join("kept/regen-summary.json").exists());
    // A measurement whose view is refused installs nothing and leaves an earlier output as it was.
    let measure = |extra: &[&str]| {
        let mut options = vec![
            "measure",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "input.json",
            "--output",
            "m",
            "--evidence",
            "complete",
        ];
        options.extend_from_slice(extra);
        directory.run(None, &options)
    };
    assert_eq!(measure(&[])?.status.code(), Some(0));
    directory.write("m/notes.txt", b"unrelated file")?;
    let before = directory.tree("m")?;
    directory.write("input.json", b"{\"a\":2}\n")?;
    let output = measure(&["--select", "bogus"])?;
    assert_ne!(output.status.code(), Some(0), "{}", text(&output));
    assert_eq!(directory.tree("m")?, before);
    let installed = measure(&["--json"])?;
    assert!(installed.status.success(), "{}", text(&installed));
    assert!(!directory.0.join("m/notes.txt").exists());
    assert_eq!(
        json_of(&installed)?.get("transformation"),
        Some(&json!("completed"))
    );
    Ok(())
}

/// A record states the destination its evaluation used: the converted output at that path, the parameters naming
/// it and the observation agreeing.
#[test]
fn a_chosen_destination_is_the_one_the_record_and_its_observation_state() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", b"{\"a\":1}\n")?;
    let output = directory.run(
        None,
        &[
            "measure",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "input.json",
            "--output",
            "out",
            "--destination",
            "chosen.toml",
            "--evidence",
            "complete",
        ],
    )?;
    assert_eq!(output.status.code(), Some(0), "{}", text(&output));
    let record = members(&directory.read("out/regen-evidence.zip")?)?;
    assert!(record.contains_key("forward/chosen.toml"));
    let receipt: Value = serde_json::from_slice(
        &record
            .get("forward/native-observation.json")
            .ok_or("receipt")?
            .2,
    )?;
    assert!(
        receipt
            .get("destinations")
            .and_then(Value::as_array)
            .is_some_and(|listed| listed
                .iter()
                .any(|d| d.get("relative_path") == Some(&json!("chosen.toml")))),
        "{receipt}"
    );
    let run: Value = serde_json::from_slice(&record.get("run.json").ok_or("run")?.2)?;
    assert_eq!(
        run.pointer("/selection/parameters/destination"),
        Some(&json!("chosen.toml"))
    );
    Ok(())
}

/// An explicit timing is a product of its own: the metrics, a set and its members are the same bytes with and
/// without a record, and hold no clock value; `regen-timing.json` holds the timings.
#[test]
fn timings_are_their_own_product() -> Fallible<()> {
    let directory = Directory::new()?;
    directory.write("input.json", &c01())?;
    directory.write(
        "cases.json",
        br#"{"format":"regen.measure-cases/1","title":"Timed","cases":[{"id":"one","input":"input.json"}]}"#,
    )?;
    for (command, products) in [
        (
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input.json",
                "--time",
                "2",
            ][..],
            &["regen-metrics.json"][..],
        ),
        (
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--cases",
                "cases.json",
                "--time",
                "2",
            ],
            &["regen-metrics-set.json", "members/one.metrics.json"],
        ),
    ] {
        let mut seen: Option<Vec<Vec<u8>>> = None;
        for level in ["none", "complete"] {
            let out = format!("out-{level}-{}", command.len());
            let mut options = command.to_vec();
            options.extend(["--output", &out, "--evidence", level]);
            let output = directory.run(None, &options)?;
            assert_eq!(output.status.code(), Some(0), "{}", text(&output));
            let timing: Value =
                serde_json::from_slice(&directory.read(&format!("{out}/regen-timing.json"))?)?;
            assert_eq!(timing.get("format"), Some(&json!("regen.timing/1")));
            assert!(
                timing.pointer("/timings/0/nanos_median").is_some(),
                "{timing}"
            );
            let mut bytes = Vec::new();
            for product in products {
                let data = directory.read(&format!("{out}/{product}"))?;
                assert!(
                    !String::from_utf8_lossy(&data).contains("nanos"),
                    "{product}"
                );
                bytes.push(data);
            }
            match &seen {
                Some(first) => assert_eq!(first, &bytes, "{command:?}"),
                None => seen = Some(bytes),
            }
        }
    }
    Ok(())
}
