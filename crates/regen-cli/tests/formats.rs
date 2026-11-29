// SPDX-License-Identifier: Apache-2.0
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
    assert_eq!(
        retained.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "format-dispositions.json",
            "format-inventory.json",
            "format-provenance.json",
            "result.json"
        ]
    );
    let inventory: Value = serde_json::from_slice(&retained["format-inventory.json"]).unwrap();
    assert!(
        inventory
            .to_string()
            .contains(&regen_core::sha256(&retained["result.json"]))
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
    assert_eq!(output.stdout, b"Installed out/data/value.json\n");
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
        let manifest = json!({"format": "regen.measure-cases/1", "title": "overlap",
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
fn unavailable_format_rejects_before_opening_a_root() {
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
    assert_eq!(result.status.code(), Some(3));
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "format_feature");
    assert!(!directory.0.join("out").exists());
}
