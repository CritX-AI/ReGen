// SPDX-License-Identifier: Apache-2.0
//! Observe the package of the actual CLI through its descriptor command.
use serde_json::Value;
use std::{fs, process::Command};
#[test]
fn site_capability_is_explicit_and_descriptor_bytes_are_observed()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("descriptor-{}", std::process::id()));
    fs::create_dir_all(&directory)?;
    fs::copy(env!("CARGO_BIN_EXE_regen"), directory.join("package.bin"))?;
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .args(["site-descriptor", "--root"])
        .arg(&directory)
        .args(["--package", "package.bin", "--json"])
        .output()?;
    fs::remove_dir_all(&directory)?;
    let result: Value = serde_json::from_slice(&output.stdout)?;
    #[cfg(feature = "site")]
    {
        assert!(output.status.success(), "{}", result);
        let descriptor = result.get("descriptor").ok_or("descriptor")?;
        assert_eq!(
            descriptor.get("id").and_then(Value::as_str),
            Some("regen-site")
        );
        assert_eq!(
            result.get("qualification").and_then(Value::as_str),
            Some("not_run")
        );
        let schema = result
            .get("config_schema_utf8")
            .and_then(Value::as_str)
            .ok_or("schema")?
            .as_bytes();
        assert_eq!(
            descriptor
                .pointer("/operations/0/config_schema/sha256")
                .and_then(Value::as_str),
            Some(regen_core::sha256(schema).as_str())
        );
        assert_eq!(schema, regen_render::site::CONFIG_SCHEMA);
        let exact = result
            .get("descriptor_utf8")
            .and_then(Value::as_str)
            .ok_or("descriptor text")?;
        assert_eq!(
            result.get("descriptor_sha256").and_then(Value::as_str),
            Some(regen_core::sha256(exact.as_bytes()).as_str())
        );
        let decoded: Value = serde_json::from_str(exact)?;
        assert_eq!(&decoded, descriptor);
    }
    #[cfg(not(feature = "site"))]
    {
        assert!(!output.status.success());
        assert_eq!(
            result
                .pointer("/diagnostics/0/code")
                .and_then(Value::as_str),
            Some("site_unavailable")
        );
    }
    Ok(())
}
