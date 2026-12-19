// SPDX-License-Identifier: Apache-2.0
#![cfg(all(feature = "evidence-zip", feature = "toml"))]
use serde_json::Value;
use std::{path::Path, process::Command};
type Fallible<T> = Result<T, Box<dyn std::error::Error>>;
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
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(())
}

#[test]
fn the_option_wins_over_the_environment_and_the_environment_over_the_default() -> Fallible<()> {
    let directory =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("levels-{}", std::process::id()));
    std::fs::create_dir_all(&directory)?;
    std::fs::write(directory.join("input.json"), b"{\"a\":1}\n")?;
    let run = |environment: Option<&str>, options: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_regen"));
        command
            .current_dir(&directory)
            .args(options)
            .env_remove("REGEN_EVIDENCE");
        if let Some(value) = environment {
            command.env("REGEN_EVIDENCE", value);
        }
        command.output()
    };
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
        let output = run(environment, &options)?;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(
            (
                result.pointer("/evidence/level").and_then(Value::as_str),
                result.pointer("/evidence/origin").and_then(Value::as_str)
            ),
            (Some(level), Some(origin))
        );
    }
    let output = run(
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
    std::fs::remove_dir_all(&directory)?;
    Ok(())
}
