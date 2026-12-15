// SPDX-License-Identifier: Apache-2.0
use regen_build::host::{HostRoot, InstallHooks, InstallPoint};
use regen_core::{BindingStorage, OutputSink, capacity::SiteCapacity};
use serde_json::Value;
use std::{fs, path::PathBuf, process::Command};

type Test = Result<(), Box<dyn std::error::Error>>;

struct Directory(PathBuf);

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Interrupt;

impl InstallHooks for Interrupt {
    fn at(&self, point: InstallPoint) -> std::io::Result<()> {
        if point == InstallPoint::AfterOldRename {
            Err(std::io::Error::other(
                "test interruption after the old rename",
            ))
        } else {
            Ok(())
        }
    }
}

#[test]
fn v2_installation_recovers_and_verifies_above_legacy_file_count() -> Test {
    let limits = SiteCapacity::BoundedV2.limits();
    let profile = BindingStorage::new("test.site-page/1", "1.0.0", "0".repeat(64))?;
    let declarations = (0..1025)
        .map(|n| {
            regen_build::DeclarationStorage::new(
                &format!("p{n:x}"),
                "page",
                "text/html",
                profile.clone(),
                32,
            )
        })
        .collect::<regen_core::Result<Vec<_>>>()?;
    let sink_error = |error| format!("stage site page: {error:?}");
    for (action, outcome) in [("finish-new", "new"), ("restore-old", "old")] {
        let mut sink = regen_build::StagingSink::new(&declarations, &limits)?;
        let mut destinations = Vec::new();
        for (n, declaration) in declarations.iter().enumerate() {
            let id = format!("p{n:x}");
            let stream = declaration
                .with_view(|d| sink.begin(d))
                .map_err(sink_error)?;
            sink.write(stream, id.as_bytes()).map_err(sink_error)?;
            sink.end(stream).map_err(sink_error)?;
            destinations.push((id.clone(), id));
        }
        let generation = sink.finish("site-v2-recovery")?;
        let directory = Directory(std::env::temp_dir().join(format!(
            "regen-cli-site-recovery-{}-{action}",
            std::process::id()
        )));
        fs::create_dir(&directory.0)?;
        let run = |command: &str, args: &[&str]| -> Result<_, Box<dyn std::error::Error>> {
            let output = Command::new(env!("CARGO_BIN_EXE_regen"))
                .args([command, "--root"])
                .arg(&directory.0)
                .arg("--json")
                .args(args)
                .output()?;
            let record = serde_json::from_slice::<Value>(&output.stdout).map_err(|error| {
                format!(
                    "{command}: {error}: {}",
                    String::from_utf8_lossy(&output.stderr)
                )
            })?;
            Ok((output.status.code(), record))
        };
        fs::create_dir(directory.0.join("o"))?;
        for (_, name) in &destinations {
            fs::write(directory.0.join("o").join(name), b"old")?;
        }
        let stopped = HostRoot::authorize(&directory.0)?.install_with(
            &generation,
            &destinations,
            "o",
            &limits,
            &Interrupt,
        )?;
        assert!(stopped.cleanup_pending && !stopped.synchronized);
        assert!(!directory.0.join("o").exists());
        let journal = directory.0.join(".regen-recovery-o.json");
        let before = fs::read(&journal)?;
        let (code, observed) = run("recover", &["--output", "o"])?;
        assert_eq!(code, Some(8), "{observed}");
        assert_eq!(
            observed
                .pointer("/installation/cleanup_pending")
                .and_then(Value::as_bool),
            Some(true),
        );
        assert_eq!(fs::read(&journal)?, before);
        assert!(!directory.0.join("o").exists());

        let (code, recovered) = run(
            "recover",
            &["--output", "o", "--action", action, "--capacity", "large"],
        )?;
        assert_eq!(code, Some(0), "{recovered}");
        assert_eq!(
            recovered
                .pointer("/installation/outcome")
                .and_then(Value::as_str),
            Some(outcome),
        );
        let (code, cleaned) = run(
            "recover",
            &[
                "--output",
                "o",
                "--action",
                "cleanup",
                "--capacity",
                "bounded",
            ],
        )?;
        assert_eq!(code, Some(0), "{cleaned}");
        assert!(!journal.exists());
        assert!(!directory.0.join(".regen-old-o").exists());
        assert!(!directory.0.join(".regen-stage-o").exists());
        assert_eq!(
            fs::read_dir(directory.0.join("o"))?.count(),
            destinations.len()
        );
        if outcome == "new" {
            fs::write(
                directory.0.join("inventory.json"),
                generation.inventory_json()?,
            )?;
            let sources: Vec<_> = destinations
                .iter()
                .map(|(id, name)| format!("{id}=o/{name}"))
                .collect();
            let mut args = vec!["--inventory", "inventory.json"];
            for binding in &sources {
                args.extend(["--source", binding]);
            }
            let verify = |args: &[&str]| -> Test {
                let (code, verified) = run("verify-inventory", args)?;
                assert_eq!(code, Some(0), "{verified}");
                assert_eq!(
                    verified
                        .pointer("/verification/artifacts")
                        .and_then(Value::as_array)
                        .map(Vec::len),
                    Some(destinations.len()),
                );
                Ok(())
            };
            verify(&args)?;
            args.extend(["--capacity", "large"]);
            verify(&args)?;
            let assert_refused = |expected| -> Test {
                let (code, changed) = run("verify-inventory", &args)?;
                assert_eq!(code, Some(2), "{changed}");
                assert_eq!(
                    changed
                        .pointer("/diagnostics/0/code")
                        .and_then(Value::as_str),
                    Some(expected),
                );
                Ok(())
            };
            let tampered = directory.0.join("o/p400");
            fs::write(&tampered, b"bad!")?;
            assert_refused("inventory_digest")?;
            fs::write(&tampered, b"bad")?;
            assert_refused("source_type")?;
            fs::remove_file(&tampered)?;
            fs::create_dir(&tampered)?;
            assert_refused("source_type")?;
        } else {
            for (_, name) in &destinations {
                assert_eq!(fs::read(directory.0.join("o").join(name))?, b"old");
            }
        }
    }
    Ok(())
}
