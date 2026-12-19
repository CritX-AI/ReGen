// SPDX-License-Identifier: Apache-2.0
//! Exercise option handling and feature availability at the stdio boundary.
#[cfg(not(feature = "mcp"))]
#[test]
fn a_build_without_the_feature_has_no_server() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_regen"))
        .arg("mcp")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert_eq!((output.status.code(), output.stdout.len()), (Some(3), 0));
    assert!(String::from_utf8_lossy(&output.stderr).contains("mcp_unavailable"));
}

#[cfg(feature = "mcp")]
#[test]
fn invalid_server_options_do_not_start_stdio() -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    // The command takes a root its operator fixes, absolute and existing, and nothing else.
    for options in [
        &["--root", "."][..],
        &["--root", "/nonexistent/regen-mcp-root"],
        &["--output", "out"],
        &["--json"],
    ] {
        let refused = Command::new(env!("CARGO_BIN_EXE_regen"))
            .arg("mcp")
            .args(options)
            .stdin(Stdio::null())
            .output()?;
        // Nothing is served: standard output is empty, or with --json the failure document of the command line.
        assert!(
            matches!(refused.status.code(), Some(2 | 7))
                && (refused.stdout.is_empty()
                    || options == ["--json"]
                        && String::from_utf8_lossy(&refused.stdout)
                            .starts_with("{\"disposition\":\"invalid_input\"")),
            "{options:?}"
        );
    }
    Ok(())
}
