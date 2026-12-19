// SPDX-License-Identifier: Apache-2.0
//! Compare the actual CLI and MCP stdio transports on a malformed source.
#![cfg(feature = "mcp")]
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn run(args: &[&str], input: &[u8]) -> std::io::Result<std::process::Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_regen"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or_else(|| std::io::Error::other("stdin"))?
        .write_all(input)?;
    child.wait_with_output()
}

#[test]
fn malformed_source_on_both_stdio_transports() -> Result<(), Box<dyn std::error::Error>> {
    let cli = run(&["source-index", "--format", "json", "--json"], b"{")?;
    assert_eq!(cli.status.code(), Some(2));
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"regen_source_index",
        "arguments":{"format":"json","source":{"content":"{"}},
        "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}});
    let server = run(&["mcp"], format!("{request}\n").as_bytes())?;
    assert!(server.status.success());
    let response: Value = serde_json::from_slice(&server.stdout)?;
    assert_eq!(
        response.pointer("/result/isError"),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        response.pointer("/result/structuredContent"),
        Some(&serde_json::from_slice(&cli.stdout)?)
    );
    Ok(())
}
