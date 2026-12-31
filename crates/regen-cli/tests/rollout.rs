// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "workload")]

use regen_core::sha256;
use regen_formats::rollout::MAX_INPUT_BYTES;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

const PLAN: &[u8] = include_bytes!("../../../examples/deployment/plan.json");
const OBSERVATIONS: &[u8] = include_bytes!("../../../examples/deployment/observations.json");
const PUBLIC: &[&str] = &["--public-data", "--ack-projection-only", "--json"];
static NEXT: AtomicU64 = AtomicU64::new(0);
type Test = Result<(), Box<dyn std::error::Error>>;

struct Directory(PathBuf);

impl Directory {
    fn new() -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "regen-rollout-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        let directory = Self(path);
        fs::write(directory.0.join("plan.json"), PLAN)?;
        fs::write(directory.0.join("observations.json"), OBSERVATIONS)?;
        Ok(directory)
    }

    fn workload(&self, arguments: &[&str], flags: &[&str]) -> std::io::Result<Output> {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .arg("workload")
            .args(arguments)
            .args(flags)
            .output()
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn report(output: &Output, code: i32) -> Result<Value, serde_json::Error> {
    assert_eq!(
        output.status.code(),
        Some(code),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout)
}

#[test]
fn rollout_proposes_and_checks_worked_inputs_without_writing_files() -> Test {
    let root = Directory::new()?;
    let proposed = report(&root.workload(&["--plan", "plan.json"], PUBLIC)?, 0)?;
    assert_eq!(proposed["format"], "critx.rollout-review/1");
    assert_eq!(proposed["status"], "proposal");
    assert_eq!(proposed["applied"], false);
    assert_eq!(proposed["input"]["sha256"], sha256(PLAN));
    assert_eq!(proposed["evidence"], Value::Null);
    assert_eq!(proposed["outstanding"], json!([2, 1]));
    assert_eq!(
        proposed["slots"],
        json!([
            {"key":["quadlet",8,1,1],"wave":0}, {"key":["quadlet",8,1,2],"wave":1}
        ])
    );
    let checked = report(
        &root.workload(
            &["--plan", "plan.json", "--observations", "observations.json"],
            PUBLIC,
        )?,
        0,
    )?;
    assert_eq!(checked["status"], "supported");
    assert_eq!(checked["applied"], false);
    assert_eq!(checked["evidence"]["sha256"], sha256(OBSERVATIONS));
    assert_eq!(checked["outstanding"], json!([]));
    assert_eq!(checked["diagram"]["format"], "regen.diagram/1");
    let view = &checked["diagram"]["views"][0];
    assert_eq!(
        view["edges"],
        json!([{
            "id":"edge-1","from":"quadlet-8-1-1","to":"quadlet-8-1-2","label":"ready","relation":"dependency"
        }])
    );
    #[cfg(feature = "diagram")]
    regen_render::diagram::decode(
        &serde_json::to_vec(&checked["diagram"])?,
        &regen_core::contracts::Limits::bounded(),
        &regen_core::NeverCancel,
    )?;
    let mut names = fs::read_dir(&root.0)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<std::io::Result<Vec<_>>>()?;
    names.sort();
    assert_eq!(
        names,
        ["observations.json", "plan.json"].map(std::ffi::OsString::from)
    );
    assert_eq!(fs::read(root.0.join("plan.json"))?, PLAN);
    assert_eq!(fs::read(root.0.join("observations.json"))?, OBSERVATIONS);
    Ok(())
}

#[test]
fn rollout_refuses_outputs_unattested_inputs_and_malformed_plans() -> Test {
    let root = Directory::new()?;
    for flag in ["--output", "--from", "--launch", "--candidate", "--verify"] {
        let refused = report(
            &root.workload(&["--plan", "plan.json", flag, "unused"], PUBLIC)?,
            2,
        )?;
        assert_eq!(refused["diagnostics"][0]["code"], "usage");
        assert!(!root.0.join("unused").exists());
    }
    let refused = report(
        &root.workload(&["--plan", "plan.json"], &["--public-data", "--json"])?,
        2,
    )?;
    assert_eq!(refused["diagnostics"][0]["code"], "workload_attestation");
    let refused = report(
        &root.workload(&["--observations", "observations.json"], PUBLIC)?,
        2,
    )?;
    assert_eq!(refused["diagnostics"][0]["code"], "usage");
    let non_json = root.workload(
        &["--plan", "plan.json"],
        &["--public-data", "--ack-projection-only"],
    )?;
    assert_eq!(non_json.status.code(), Some(2));
    assert!(non_json.stdout.is_empty());
    fs::write(
        root.0.join("malformed.json"),
        br#"{"generation":9,"do_not_echo":"sensitive-value"}"#,
    )?;
    let malformed = root.workload(
        &["--plan", "malformed.json", "--observations", "missing.json"],
        PUBLIC,
    )?;
    assert_eq!(
        report(&malformed, 2)?["diagnostics"][0]["code"],
        "rollout_plan_json"
    );
    let combined = [malformed.stdout, malformed.stderr].concat();
    let combined = str::from_utf8(&combined)?;
    assert!(!combined.contains("sensitive-value"));
    assert!(!combined.contains("do_not_echo"));
    fs::write(
        root.0.join("oversized.json"),
        vec![b' '; MAX_INPUT_BYTES + 1],
    )?;
    assert_eq!(
        report(&root.workload(&["--plan", "oversized.json"], PUBLIC)?, 2)?["diagnostics"][0]["code"],
        "rollout_plan_bytes"
    );
    Ok(())
}

#[test]
fn supplied_observations_can_be_unsupported_without_refusing_the_proposal() -> Test {
    let root = Directory::new()?;
    let mut changed: Value = serde_json::from_slice(OBSERVATIONS)?;
    changed[0]["passed"] = json!(false);
    let evidence = serde_json::to_vec(&changed)?;
    fs::write(root.0.join("negative.json"), &evidence)?;
    let checked = report(
        &root.workload(
            &["--plan", "plan.json", "--observations", "negative.json"],
            PUBLIC,
        )?,
        4,
    )?;
    assert_eq!(checked["status"], "unsupported");
    assert_eq!(checked["applied"], false);
    assert_eq!(checked["evidence"]["sha256"], sha256(&evidence));
    assert_eq!(checked["diagnostics"][0]["code"], "observation_negative");
    assert_eq!(checked["outstanding"], json!([2]));

    fs::write(
        root.0.join("oversized.json"),
        vec![b' '; MAX_INPUT_BYTES + 1],
    )?;
    for (name, code) in [
        ("unavailable.json", "observation_capture"),
        ("oversized.json", "observation_bytes"),
    ] {
        let checked = report(
            &root.workload(&["--plan", "plan.json", "--observations", name], PUBLIC)?,
            4,
        )?;
        assert_eq!(checked["status"], "unsupported");
        assert_eq!(checked["evidence"], Value::Null);
        assert_eq!(checked["diagnostics"][0]["code"], code);
        assert_eq!(checked["outstanding"], json!([2, 1]));
    }
    Ok(())
}
