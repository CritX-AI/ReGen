// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "sql")]
use std::process::Command;

fn commands(case: &str) -> std::io::Result<()> {
    // The native suites' Windows runners name the interpreter python, not python3.
    let status = Command::new(if cfg!(windows) { "python" } else { "python3" })
        .args(["-I", "-B"])
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../extensions/regen-db/tests/dumps/commands.py"
        ))
        .args([env!("CARGO_BIN_EXE_regen"), case])
        .status()?;
    assert!(status.success(), "{case}: {status}");
    Ok(())
}
#[test]
fn dump_commands() -> std::io::Result<()> {
    commands("commands")
}
#[test]
fn realistic_dump_commands() -> std::io::Result<()> {
    commands("large")
}
#[test]
#[ignore = "requires PostgreSQL clients and server"]
fn postgres_command_capture() -> std::io::Result<()> {
    commands("postgres")
}
#[test]
#[ignore = "requires sqlite3"]
fn sqlite_command_capture() -> std::io::Result<()> {
    commands("sqlite")
}
/// The two retained counterexamples read back at both capacities; a refusal names its limit.
#[test]
fn written_artifacts_read_back_at_both_capacities() -> std::io::Result<()> {
    commands("capacity")
}
/// Each limit of the formats page that the command can reach, at exactly the limit and one
/// past it, by the routes the limits table names for it; where the table says so, the output
/// at the limit is also read back at the same capacity and its content compared.
#[test]
fn each_reachable_limit_at_and_one_past() -> std::io::Result<()> {
    commands("limits")
}
/// A row's decoded content is counted as it is decoded; peak resident memory is measured,
/// which this test does on Linux only (ru_maxrss in KiB from wait4).
#[cfg(target_os = "linux")]
#[test]
fn row_working_memory_is_charged_before_it_is_spent() -> std::io::Result<()> {
    commands("memory")
}
#[test]
fn missing_sort_directory_refuses_before_installation() -> std::io::Result<()> {
    let root = std::env::temp_dir().join(format!("regen-sort-test-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    std::fs::write(root.join("input.sql"), "CREATE TABLE t(v integer);")?;
    let missing = root.join("missing");
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&root)
        .env("TMPDIR", &missing)
        .env("TMP", &missing)
        .env("TEMP", &missing)
        .args([
            "convert",
            "--from",
            "sql-pg",
            "--to",
            "sql-sqlite",
            "--input",
            "input.sql",
            "--output",
            "out",
            "--json",
        ])
        .output()?;
    std::fs::remove_dir_all(root)?;
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    assert!(!output.status.success());
    assert_ne!(output.status.code(), Some(8), "{report}");
    assert_eq!(
        report.pointer("/diagnostics/0/code"),
        Some(&serde_json::json!("sort_directory")),
        "{report}"
    );
    assert!(report.get("provider_diagnostics").is_none(), "{report}");
    let message = report
        .pointer("/diagnostics/0/message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    assert!(
        message.contains("TMPDIR")
            && message.contains("TEMP")
            && message.contains(missing.to_string_lossy().as_ref()),
        "{report}"
    );
    assert_eq!(
        report.get("installation"),
        Some(&serde_json::json!("not_attempted"))
    );
    Ok(())
}

/// The command sorts in a private directory under TMPDIR; a killed run does not block the next.
#[test]
fn an_interrupted_sort_does_not_block_the_next_run() -> std::io::Result<()> {
    commands("interrupt")
}
#[test]
#[ignore = "requires PostgreSQL clients and server and sqlite3"]
fn application_types_convert_both_ways() -> std::io::Result<()> {
    commands("application")
}
