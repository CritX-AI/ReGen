// SPDX-License-Identifier: Apache-2.0
//! Check the compact carriers written by the installed command.
#![cfg(all(feature = "toml", feature = "evidence-zip"))]
use serde_json::Value;
use std::{fs, path::PathBuf, process::Command};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

#[test]
fn the_fixture_conversion_writes_the_compact_fixtures() -> Fallible<()> {
    // The fixtures of the carriers (`regen-core/contracts/fixtures/compact`) are the records of this conversion.
    // The host admitted them against the carrier schemas when the run completed; the records that name no build
    // (the two unit tables and the dispositions) are the fixture bytes, and the provenance differs from its
    // fixture only in the digests of the build that wrote it.
    let directory =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("compact-{}", std::process::id()));
    fs::create_dir_all(&directory)?;
    fs::copy(
        format!("{ROOT}/examples/transformations/inputs/toml-compatible.json"),
        directory.join("input.json"),
    )?;
    let written = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&directory)
        .args([
            "convert",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "input.json",
            "--output",
            "out",
            "--evidence",
            "complete",
            "--json",
        ])
        .output()?;
    assert!(
        written.status.success(),
        "{}",
        String::from_utf8_lossy(&written.stderr)
    );
    let mut archive = regen_core::evidence::read::Archive::open(fs::File::open(
        directory.join("out/regen-evidence.zip"),
    )?)?;
    let mut member = |path: &str| -> Fallible<Vec<u8>> {
        let mut bytes = Vec::new();
        archive.read(path, &mut bytes)?;
        Ok(bytes)
    };
    let fixture = |name: &str| {
        fs::read(format!(
            "{ROOT}/crates/regen-core/contracts/fixtures/compact/{name}"
        ))
    };
    for (file, name) in [
        ("format-source-units.json", "example.source-units.json"),
        ("format-output-units.json", "example.output-units.json"),
        ("format-dispositions.json", "example.dispositions.json"),
    ] {
        assert!(member(file)? == fixture(name)?, "{name}");
    }
    let (written, expected): (Vec<Value>, Vec<Value>) = (
        serde_json::from_slice(&member("format-provenance.json")?)?,
        serde_json::from_slice(&fixture("example.provenance.json")?)?,
    );
    drop(archive);
    fs::remove_dir_all(&directory)?;
    assert_eq!(written.len(), expected.len());
    for (at, (row, fixed)) in written.iter().zip(&expected).enumerate() {
        // Row 2 is the invocation digest and row 5 the operation with its implementation: both name the build.
        if at != 2 && at != 5 {
            assert_eq!(row, fixed, "provenance row {at}");
        }
    }
    assert_eq!(
        (&written[5][0]["operation"], &written[5][0]["profile"]),
        (&expected[5][0]["operation"], &expected[5][0]["profile"])
    );
    Ok(())
}
