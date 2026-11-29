// SPDX-License-Identifier: Apache-2.0
//! The harness of the reference-engine agreement tests. Include it with
//! `#[path = "common/engine.rs"] mod engine;` and mark every test that runs an engine
//! `#[ignore = engine::PREPARED]`: the engines are pinned, not installed, and a plain `cargo test` runs none.
//!
//! `run` executes one prepared engine through `scripts/reference_engines.py run` on a file and returns the
//! reference artifact with its record. The record's `origin` is what a measurement states as
//! `--reference-origin`; the engine's independence from ReGen's own reader is stated per engine in
//! `docs/agents/qualification.md`.
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::process::Command;

/// The stated reason of every ignored engine test: the command that prepares the engines.
pub const PREPARED: &str = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored";

pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
/// A synthetic fixture of the requirements formats.
pub fn fixture(name: &str) -> PathBuf {
    repository()
        .join("examples/transformations/inputs/requirements")
        .join(name)
}

/// One reference artifact: the engine's output and the record written beside it.
pub struct Reference {
    pub bytes: Vec<u8>,
    pub record: serde_json::Value,
}
impl Reference {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.bytes).expect("the engine wrote JSON")
    }
    pub fn text(&self) -> &str {
        std::str::from_utf8(&self.bytes).expect("the engine wrote UTF-8")
    }
    /// `engine:NAME VERSION`, as `regen measure --reference-origin` takes it.
    pub fn origin(&self) -> &str {
        self.record["origin"].as_str().expect("a recorded origin")
    }
}
/// Run a prepared engine on `input` with further arguments of `scripts/reference_engines.py run`
/// (`--needs-config FILE`, `--show NAME`). Panics with the command's own refusal where the engine is not
/// prepared or wrote no reference.
pub fn run(engine: &str, input: &Path, arguments: &[&str]) -> Reference {
    let directory = std::env::temp_dir().join(format!(
        "regen-engine-test-{}-{engine}-{}",
        std::process::id(),
        input.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let result = directory.join("reference");
    let python = std::env::var("REGEN_ENGINE_PYTHON").unwrap_or_else(|_| "python3".to_owned());
    let done = Command::new(python)
        .arg(repository().join("scripts/reference_engines.py"))
        .args(["run", engine])
        .arg(input)
        .arg("--result")
        .arg(&result)
        .args(arguments)
        .output()
        .expect("python3 runs the engine command");
    assert!(
        done.status.success(),
        "{engine}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
    let reference = Reference {
        bytes: std::fs::read(&result).unwrap(),
        record: serde_json::from_slice(
            &std::fs::read(directory.join("reference.engine.json")).unwrap(),
        )
        .unwrap(),
    };
    let _ = std::fs::remove_dir_all(&directory);
    assert_eq!(reference.record["engine"], engine);
    reference
}
/// A changed copy of a fixture, for a case the engine must answer differently.
pub fn changed(name: &str, change: impl FnOnce(String) -> String) -> PathBuf {
    // A fixture in a subdirectory (`sysml/lock.sysml`) keeps its file name and extension.
    let path = std::env::temp_dir().join(format!(
        "regen-engine-test-{}-{}",
        std::process::id(),
        name.replace('/', "-")
    ));
    std::fs::write(
        &path,
        change(std::fs::read_to_string(fixture(name)).unwrap()),
    )
    .unwrap();
    path
}
