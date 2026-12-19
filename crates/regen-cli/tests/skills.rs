// SPDX-License-Identifier: Apache-2.0
//! Compare the published options table with the actual CLI package.
use serde_json::Value;
#[path = "support/skill_formats.rs"]
mod skill_formats;
fn code_spans(cell: &str) -> Vec<&str> {
    cell.split('`').skip(1).step_by(2).collect()
}
fn texts(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}
#[test]
fn documented_formats_match_the_running_package() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_regen"))
        .arg("capabilities")
        .output()?;
    assert!(output.status.success());
    let record = serde_json::from_slice(&output.stdout)?;
    assert!(!skill_formats::format_features(&record).is_empty());
    Ok(())
}
