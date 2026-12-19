// SPDX-License-Identifier: Apache-2.0
//! `regen trace`: the element trace on standard output. One transformation
//! gives the trace `regen measure --trace` installs; a chain named by a
//! `regen.trace-steps/1` file gives one trace whose steps are those the
//! command measures one by one. Nothing is installed.
use serde_json::Value;
#[cfg(feature = "toml")]
use serde_json::json;
use std::process::{Command, Output};
use std::{fs, path::PathBuf};

#[cfg(feature = "toml")]
#[path = "../../regen-core/tests/support/measure_check.rs"]
mod check;
#[cfg(feature = "toml")]
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
struct Directory(PathBuf);
impl Directory {
    fn new(case: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("regen-trace-chain-{case}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        fs::write(self.0.join(name), bytes).unwrap();
    }
    #[cfg(feature = "toml")]
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .args(arguments)
            .output()
            .unwrap()
    }
    #[cfg(feature = "toml")]
    fn printed(&self, arguments: &[&str]) -> Vec<u8> {
        let output = self.run(arguments);
        assert!(
            output.status.success(),
            "{arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout[..output.stdout.len() - 1].to_vec()
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[cfg(feature = "toml")]
fn traced(bytes: &[u8]) -> Value {
    let trace: Value = serde_json::from_slice(bytes).unwrap();
    check::conforms(
        &serde_json::from_slice(regen_core::ELEMENT_TRACE_SCHEMA_BYTES).unwrap(),
        &trace,
    )
    .unwrap();
    check::trace_holds(&trace).unwrap();
    trace
}

#[cfg(feature = "toml")]
#[test]
fn a_chain_is_one_trace_of_the_steps_the_command_measures() {
    let directory = Directory::new("chain");
    directory.write(
        "input.json",
        &fs::read(format!(
            "{ROOT}/examples/documentation/showcase/deployment.json"
        ))
        .unwrap(),
    );
    directory.write(
        "null.json",
        &fs::read(format!("{ROOT}/examples/transformations/inputs/null.json")).unwrap(),
    );
    assert!(
        directory
            .run(&[
                "normalize",
                "--format",
                "json",
                "--input",
                "input.json",
                "--output",
                "format"
            ])
            .status
            .success()
    );
    // One transformation: the trace the measuring command installs, byte for byte, and nothing is written.
    assert!(
        directory
            .run(&[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "format/result.json",
                "--output",
                "run",
                "--inverse",
                "--trace"
            ])
            .status
            .success()
    );
    // A measurement installs its metrics and trace; the converted file is `regen convert`'s.
    assert!(
        directory
            .run(&[
                "convert",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "format/result.json",
                "--output",
                "converted",
            ])
            .status
            .success()
    );
    directory.write("run/result.toml", &directory.read("converted/result.toml"));
    let before = fs::read_dir(&directory.0).unwrap().count();
    let single = directory.printed(&[
        "trace",
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "format/result.json",
        "--inverse",
    ]);
    assert_eq!(single, directory.read("run/regen-trace.json"));
    assert!(
        directory
            .run(&[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "format/result.json",
                "--output",
                "small",
                "--trace",
                "--max-elements",
                "28"
            ])
            .status
            .success()
    );
    assert_eq!(
        directory.printed(&[
            "trace",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "format/result.json",
            "--max-elements",
            "28"
        ]),
        directory.read("small/regen-trace.json")
    );
    // A chain: format, convert, convert back. Its steps are the command's steps on the same bytes, member for member.
    directory.write("steps.json", br#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"json","input":"input.json"},{"from":"json","to":"toml","input":"format/result.json"},{"from":"toml","to":"json"}]}"#);
    let printed = directory.printed(&["trace", "--steps", "steps.json"]);
    assert_eq!(
        printed,
        directory.printed(&["trace", "--steps", "steps.json"]),
        "the same bytes each time"
    );
    let (chain, command) = (traced(&printed), traced(&single));
    assert_eq!(
        (
            chain["layers"].as_array().unwrap().len(),
            chain["steps"].as_array().unwrap().len(),
            chain["listing"]["mode"].as_str(),
            chain["steps"][0]["id"].as_str(),
            chain["layers"][3]["id"].as_str()
        ),
        (4, 3, Some("complete"), Some("step-1"), Some("output-3"))
    );
    for (step, wanted) in [
        (&chain["steps"][1], &command["steps"][0]),
        (&chain["steps"][2], &command["steps"][1]),
    ] {
        for member in [
            "links",
            "ends",
            "starts",
            "rules",
            "totals",
            "scope",
            "adapter",
            "disposition",
        ] {
            assert_eq!(step[member], wanted[member], "{member}");
        }
    }
    for (layer, wanted) in chain["layers"].as_array().unwrap()[1..]
        .iter()
        .zip(command["layers"].as_array().unwrap())
    {
        for member in ["elements", "groups", "totals", "universe", "unit"] {
            assert_eq!(layer[member], wanted[member], "{member}");
        }
        assert_eq!(layer["artifact"]["sha256"], wanted["artifact"]["sha256"]);
    }
    // A step may take its output as supplied; then nothing runs for it.
    directory.write("pair.json", br#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"toml","input":"format/result.json","candidate":"run/result.toml"}]}"#);
    assert_eq!(
        traced(&directory.printed(&["trace", "--steps", "pair.json"]))["steps"][0]["links"],
        command["steps"][0]["links"]
    );
    // Views are the views of any trace.
    let summary: Value = serde_json::from_slice(&directory.printed(&[
        "trace",
        "--steps",
        "steps.json",
        "--detail",
        "summary",
    ]))
    .unwrap();
    assert_eq!(
        (
            &summary["cite"]["operation"],
            summary["cite"]["record"]["sha256"].as_str(),
            summary["record"]["steps"].as_array().map(Vec::len)
        ),
        (
            &json!("regen.trace"),
            Some(regen_core::sha256(&printed).as_str()),
            Some(3)
        )
    );
    assert_eq!(
        fs::read_dir(&directory.0).unwrap().count(),
        before + 3,
        "the command wrote nothing; the test added two files and one measurement"
    );
}

#[cfg(feature = "html-convert")]
#[test]
fn commonmark_normalization_step_uses_the_standalone_inventory() {
    let directory = Directory::new("commonmark");
    directory.write("input", b"*one* and **two**\n");
    directory.write("steps.json", br#"{"format":"regen.trace-steps/1","steps":[{"from":"commonmark","to":"commonmark","input":"input"}]}"#);
    // Standalone CommonMark has a grammar inventory but no typed-value address model.
    for args in [
        &[
            "trace",
            "--from",
            "commonmark",
            "--to",
            "commonmark",
            "--input",
            "input",
        ][..],
        &["trace", "--steps", "steps.json"],
    ] {
        let output = directory.run(args);
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(output.stderr, b"regen: measure_profile: commonmark0312 has no typed-value address model; its elements cannot be measured\n");
    }
}

#[cfg(feature = "markdown")]
#[test]
fn standalone_commonmark_model_has_no_declaration() {
    let output = Directory::new("model").run(&["model", "--format", "commonmark"]);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        output.stderr,
        b"regen: format_model_undeclared: no format model is declared for commonmark0312\n"
    );
    assert!(output.stdout.is_empty());
    let directory = Directory::new("supplied-model");
    directory.write("input", b"x");
    directory.write("model", br#"{"format":"regen.format-model/2","profile":"commonmark0312","kinds":[{"kind":"document","class":"document","universe":"typed_values"}]}"#);
    let supplied = directory.run(&[
        "measure",
        "--from",
        "commonmark",
        "--to",
        "commonmark",
        "--input",
        "input",
        "--candidate",
        "input",
        "--source-model",
        "model",
        "--output",
        "out",
    ]);
    assert_eq!(supplied.status.code(), Some(3));
    assert!(supplied.stderr.starts_with(b"regen: measure_profile:"));
}

#[cfg(feature = "toml")]
#[test]
fn json_to_toml_accepts_the_declared_name_of_its_pair() -> serde_json::Result<()> {
    let directory = Directory::new("named");
    directory.write("input", b"{}");
    let output = directory.run(&[
        "measure",
        "--from",
        "json",
        "--to",
        "toml",
        "--conversion",
        "json-to-toml-checked",
        "--input",
        "input",
        "--output",
        "out",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let record: Value = serde_json::from_slice(&directory.read("out/regen-metrics.json"))?;
    assert_eq!(
        record.get("conversion").and_then(Value::as_str),
        Some("json-to-toml-checked")
    );
    Ok(())
}

#[test]
fn trace_refuses_invalid_steps_and_usage_without_installing() {
    let directory = Directory::new("refusals");
    directory.write("input.json", b"{}");
    directory.write("null.json", b"null");
    directory.write("steps.json", br#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"json","input":"input.json"}]}"#);
    // Refused, each with the failure document under --json: a chain that is not one, a step that does not read the step before, a step that stops.
    for (name, steps, code, exit) in [
        (
            "open.json",
            r#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"json","input":"input.json","output":"PRIVATE"}]}"#,
            "trace_steps",
            2,
        ),
        (
            "none.json",
            r#"{"format":"regen.trace-steps/1","steps":[]}"#,
            "trace_steps",
            2,
        ),
        (
            "first.json",
            r#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"json"}]}"#,
            "invalid_arguments",
            2,
        ),
        #[cfg(feature = "toml")]
        (
            "broken.json",
            r#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"toml","input":"input.json"},{"from":"json","to":"json"}]}"#,
            "chain_broken",
            2,
        ),
        (
            "other.json",
            r#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"json","input":"input.json"},{"from":"json","to":"json","input":"null.json"}]}"#,
            "chain_broken",
            2,
        ),
        #[cfg(feature = "toml")]
        (
            "stops.json",
            r#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"toml","input":"null.json"}]}"#,
            "provider_operation",
            3,
        ),
        (
            "unknown.json",
            r#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"no-such-format","input":"input.json"}]}"#,
            "usage",
            2,
        ),
    ] {
        directory.write(name, steps.as_bytes());
        let output = directory.run(&["trace", "--steps", name, "--json"]);
        let failure: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{name}: {}", String::from_utf8_lossy(&output.stderr)));
        assert_eq!(
            (
                output.status.code(),
                failure["diagnostics"][0]["code"].as_str(),
                failure["next"]["action"].is_string()
            ),
            (Some(exit), Some(code), true),
            "{name}"
        );
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains("PRIVATE")
                && output.stderr.is_empty()
        );
        // Without --json the refusal is on standard error alone.
        let plain = directory.run(&["trace", "--steps", name]);
        assert_eq!(
            (plain.status.code(), plain.stdout.len()),
            (Some(exit), 0),
            "{name}"
        );
    }
    for arguments in [
        &["trace", "--steps", "steps.json", "--from", "json"][..],
        &["trace", "--steps", "absent.json"],
        &["trace", "--from", "json", "--to", "json"],
        &["trace", "--steps", "steps.json", "--max-elements", "8"],
        &["trace", "--steps", "steps.json", "--evidence", "partial"],
    ] {
        assert!(
            directory
                .run(arguments)
                .status
                .code()
                .is_some_and(|code| code >= 2),
            "{arguments:?}"
        );
    }
    assert!(!directory.0.join("out").exists());
}

#[test]
fn companion_directory_is_checked_before_the_source() -> std::io::Result<()> {
    let dir = Directory::new("preflight");
    dir.write("regen-summary.json", b"keep");
    for (out, message) in [
        ("absent", "not an existing directory"),
        (".", "regen-summary.json"),
    ] {
        let result = dir.run(&[
            "trace",
            "--from",
            "json",
            "--to",
            "json",
            "--input",
            "missing.json",
            "--evidence",
            "summary",
            "--output",
            out,
            "--json",
        ]);
        let text = format!(
            "{} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(text.contains(message), "{text}");
    }
    assert_eq!(fs::read(dir.0.join("regen-summary.json"))?, b"keep");
    Ok(())
}

#[cfg(feature = "evidence-zip")]
#[test]
fn temporary_directory_is_checked_before_a_complete_conversion() -> std::io::Result<()> {
    let dir = Directory::new("temp");
    let missing = dir.0.join("no-temporary-space");
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&dir.0)
        .env("TMPDIR", &missing)
        .env("TEMP", &missing)
        .env("TMP", &missing)
        .args([
            "normalize",
            "--format",
            "json",
            "--input",
            "missing.json",
            "--output",
            "out",
            "--evidence",
            "complete",
            "--json",
        ])
        .output()?;
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("TMPDIR") && text.contains("no-temporary-space"),
        "{text}"
    );
    assert!(!dir.0.join("out").exists());
    Ok(())
}
