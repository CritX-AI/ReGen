// SPDX-License-Identifier: Apache-2.0
//! The two frontends held together, row by row: the command router and
//! the MCP server run the same operation on the same bytes, and the bytes they
//! return are compared. A row is a command, the tool call that states the same
//! request, and where the command leaves its record (standard output, or an
//! installed file). Records are compared in each view; refusals are compared
//! as the failure document `--json` prints. The server runs twice: with the
//! bytes supplied in the request, and started with a root and given paths.
//!
//! What differs by necessity is not a row: the transport's own limits and the
//! refusals of the argument schema exist in the server only (`tests/mcp.rs`).
#![cfg(feature = "mcp")]
use crate::testing::sets;

use crate::testing::in_process::InProcess;
use crate::testing::mcp_connection::Connection;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::process::Command;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
static NEXT: AtomicU64 = AtomicU64::new(0);
fn shipped(path: &str) -> Vec<u8> {
    fs::read(format!("{ROOT}/{path}")).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// A directory the command reads and installs under, and the root of the rooted server.
struct Directory(PathBuf);
impl Directory {
    fn new(files: &[(&str, Vec<u8>)]) -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-parity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        for (name, bytes) in files {
            fs::create_dir_all(path.join(name).parent().unwrap()).unwrap();
            fs::write(path.join(name), bytes).unwrap();
        }
        Self(path)
    }
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Server {
    connection: Connection,
    next: u64,
}
impl Server {
    fn start(root: Option<&Directory>) -> Self {
        Self {
            connection: Connection::open(root.map(|directory| directory.0.as_path()), true)
                .unwrap(),
            next: 0,
        }
    }
    /// [`Server::call`] and the resource that follows the text item: a conversion's companion.
    fn call_with(&mut self, tool: &str, arguments: &Value) -> (Vec<u8>, bool, Option<Value>) {
        self.next += 1;
        let request = json!({"jsonrpc":"2.0","id":self.next,"method":"tools/call","params":{"name":tool,"arguments":arguments,
            "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}});
        let sent = self.connection.input.as_mut().map(|input| {
            input
                .write_all(
                    &[
                        serde_json::to_vec(&request).unwrap_or_default(),
                        b"\n".to_vec(),
                    ]
                    .concat(),
                )
                .and_then(|()| input.flush())
        });
        assert!(
            sent.is_some_and(|sent| sent.is_ok()),
            "{tool}: the request was not sent"
        );
        let mut line = String::new();
        assert!(
            self.connection
                .output
                .read_line(&mut line)
                .is_ok_and(|read| read > 0),
            "the server closed its output"
        );
        let answer: Value = serde_json::from_str(&line).unwrap_or_default();
        let text = answer
            .pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let error = answer.pointer("/result/isError") == Some(&json!(true));
        assert!(
            line.trim_end().ends_with(&format!(
                "\"structuredContent\":{text},\"isError\":{error}}}}}"
            )),
            "{tool}: the structured content is the text's own bytes"
        );
        (
            text.as_bytes().to_vec(),
            error,
            answer.pointer("/result/content/1").cloned(),
        )
    }
    /// One call of the stateless revision. The bytes of the structured content exactly as sent, and whether the result is an error.
    fn call(&mut self, tool: &str, arguments: &Value) -> (Vec<u8>, bool) {
        self.next += 1;
        let request = json!({"jsonrpc":"2.0","id":self.next,"method":"tools/call","params":{"name":tool,"arguments":arguments,
            "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}});
        let input = self.connection.input.as_mut().unwrap();
        input
            .write_all(&[serde_json::to_vec(&request).unwrap(), b"\n".to_vec()].concat())
            .unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        assert!(
            self.connection.output.read_line(&mut line).unwrap() > 0,
            "the server closed its output"
        );
        let answer: Value = serde_json::from_str(&line).unwrap();
        let (text, error) = (
            answer["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or_else(|| panic!("{tool}: {}", &line[..line.len().min(300)])),
            answer["result"]["isError"].as_bool().unwrap(),
        );
        assert!(
            line.trim_end().ends_with(&format!(
                "\"structuredContent\":{text},\"isError\":{error}}}}}"
            )),
            "{tool}: the structured content is the text's own bytes"
        );
        (text.as_bytes().to_vec(), error)
    }
}

#[cfg(all(feature = "yaml", feature = "jsonl"))]
#[test]
fn chain_steps_and_refusals_match_files_and_inline() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new(&[]);
    let mut servers = [Server::start(None), Server::start(Some(&dir))];
    for (input, via, status) in [
        ("- count: 9007199254740993\n", "json", 0),
        ("- count: 9007199254740993\n", "auto", 0),
        ("bad: [", "json", 2),
        ("not: a-sequence\n", "auto", 3),
        ("[1]", "json,json", 2),
        ("[1]", "json,", 2),
        ("[1]", "yaml", 2),
        ("[1]", "jsonl", 2),
    ] {
        fs::write(dir.0.join("in"), input)?;
        let out = Command::new(crate::testing::binary())
            .current_dir(&dir.0)
            .env_remove("REGEN_EVIDENCE")
            .args([
                "convert", "--from", "yaml", "--via", via, "--to", "jsonl", "--input", "in",
                "--output", "out", "--json",
            ])
            .invoke()?;
        let cli: Value = serde_json::from_slice(&out.stdout)?;
        assert_eq!(out.status.code(), Some(status), "{cli}");
        if matches!(input, "bad: [" | "not: a-sequence\n") {
            let (prefix, artifact) = if status == 2 {
                ("step 1 (yaml to json, yaml-to-json-checked):", "input")
            } else {
                ("step 2 (json to jsonl, json-to-jsonl-checked):", "layer-1")
            };
            assert!(
                cli.pointer("/diagnostics/0/message")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.starts_with(prefix)),
                "{cli}"
            );
            assert_eq!(
                cli.pointer("/provider_diagnostics/0/diagnostics/0/spans/0/artifact_id"),
                Some(&json!(artifact))
            );
        }
        for (server, source) in servers
            .iter_mut()
            .zip([json!({"content":input}), json!({"file":"in"})])
        {
            let (response, failed, attachment) = server.call_with(
                "regen_convert",
                &json!({
                    "from":"yaml","via":via,"to":"jsonl","source":source,"detail":"full"
                }),
            );
            let mcp: Value = serde_json::from_slice(&response)?;
            assert_eq!(failed, status != 0, "{mcp}");
            assert!(attachment.is_none());
            if failed {
                assert_eq!(mcp, cli);
            } else {
                assert_eq!(mcp.get("chain"), cli.get("chain"));
                assert_eq!(
                    mcp.pointer("/output/content"),
                    Some(&json!("{\"count\":9007199254740993}\n"))
                );
                assert_eq!(
                    mcp.pointer("/output/sha256"),
                    Some(&json!(regen_core::sha256(&dir.read("out/result.jsonl"))))
                );
            }
        }
    }
    Ok(())
}

#[cfg(all(feature = "html-convert", feature = "xhtml"))]
#[test]
fn chain_markup_supplies_the_inner_html_reader_on_both_transports()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new(&[]);
    let mut servers = [Server::start(None), Server::start(Some(&dir))];
    for (from, to, via, input, destination) in [
        (
            "commonmark",
            "xml",
            "html,xhtml",
            "A **clock**.\n",
            "out/result.xml",
        ),
        (
            "xml",
            "commonmark",
            "xhtml,html",
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p><strong>clock</strong></p></body></html>",
            "out/result.md",
        ),
    ] {
        fs::write(dir.0.join("in"), input)?;
        let out = Command::new(crate::testing::binary())
            .current_dir(&dir.0)
            .env_remove("REGEN_EVIDENCE")
            .args([
                "convert", "--from", from, "--to", to, "--via", via, "--input", "in", "--output",
                "out", "--json",
            ])
            .invoke()?;
        let cli: Value = serde_json::from_slice(&out.stdout)?;
        assert!(out.status.success(), "{cli}");
        let bytes = dir.read(destination);
        let text = std::str::from_utf8(&bytes)?;
        if to == "xml" {
            assert!(
                text.contains("<strong>clock</strong>")
                    && text.contains("http://www.w3.org/1999/xhtml"),
                "{text}"
            );
        } else {
            assert_eq!(text.trim(), "**clock**");
        }
        for (server, source) in servers
            .iter_mut()
            .zip([json!({"content":input}), json!({"file":"in"})])
        {
            let (response, failed, attachment) = server.call_with(
                "regen_convert",
                &json!({"from":from,"to":to,"via":"auto","source":source,"detail":"full"}),
            );
            let mcp: Value = serde_json::from_slice(&response)?;
            assert!(!failed && attachment.is_none(), "{mcp}");
            assert_eq!(mcp.get("chain"), cli.get("chain"));
            assert_eq!(
                mcp.pointer("/output/content").and_then(Value::as_str),
                Some(text)
            );
        }
    }
    Ok(())
}

#[cfg(all(feature = "yaml", feature = "jsonl"))]
#[test]
fn chain_mcp_schema_limits_and_missing_direct_guidance() -> Result<(), Box<dyn std::error::Error>> {
    let mut server = Server::start(None);
    let base = json!({"from":"yaml","to":"jsonl","source":{"content":"[1]"}});
    for (args, has_chain) in [
        (
            json!({"from":"yaml","to":"json","source":{"content":"[1]"}}),
            false,
        ),
        (
            json!({"from":"yaml","to":"jsonl","source":{"content":"[1]"},"via":"auto"}),
            true,
        ),
    ] {
        let (bytes, failed) = server.call("regen_convert", &args);
        let reply: Value = serde_json::from_slice(&bytes)?;
        assert!(!failed, "{reply}");
        let selectors = reply
            .pointer("/more/select")
            .and_then(Value::as_array)
            .ok_or("selectors")?;
        assert_eq!(selectors.contains(&json!("chain")), has_chain);
    }
    for (extra, code) in [
        (json!({}), "conversion_profile"),
        (json!({"via":["json"]}), "invalid_arguments"),
        (
            json!({"via":"auto","conversion":"yaml-to-json-checked"}),
            "usage",
        ),
        (json!({"via":"auto","evidence":"summary"}), "chain_evidence"),
        (json!({"via":"json","mapping":{"content":"{}"}}), "usage"),
        (
            json!({"via":"auto","source":{"content":format!("[\"{}\"]","x".repeat(65536))}}),
            "inline_limit",
        ),
    ] {
        let mut args = base.clone();
        args.as_object_mut()
            .ok_or("arguments")?
            .extend(extra.as_object().ok_or("extra")?.clone());
        let (bytes, failed) = server.call("regen_convert", &args);
        let reply: Value = serde_json::from_slice(&bytes)?;
        assert!(failed, "{reply}");
        assert_eq!(
            reply.pointer("/diagnostics/0/code"),
            Some(&json!(code)),
            "{reply}"
        );
        if code == "conversion_profile" {
            assert_eq!(reply.pointer("/next/via"), Some(&json!("auto")));
        }
    }
    let (bytes, failed) = server.call("regen_convert",&json!({"from":"yaml","to":"jsonl","via":"json","source":{"content_base64":"WzFd"},"select":["chain"]}));
    let selected: Value = serde_json::from_slice(&bytes)?;
    assert!(!failed, "{selected}");
    assert_eq!(
        selected.pointer("/selected/chain/layers/2/bytes"),
        Some(&json!(2))
    );
    Ok(())
}

#[cfg(all(feature = "yaml", feature = "sysml"))]
#[test]
fn chain_sysml_wrong_view_is_bound_to_step_two() -> Result<(), Box<dyn std::error::Error>> {
    let mut server = Server::start(None);
    for (input, invalid) in [
        (
            "items:\n  R17: {type: requirement, title: Timer}\ndocuments:\n  - {id: T, title: Clock, outline: [{item: R17}]}\n",
            false,
        ),
        (r#"{"records":[{"title":"not a view"}]}"#, true),
    ] {
        let (bytes, failed) = server.call(
            "regen_convert",
            &json!({
                "from":"yaml","to":"sysml","source":{"content":input},"via":"auto","detail":"full"
            }),
        );
        let record: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(failed, invalid, "{record}");
        if invalid {
            assert_eq!(record.pointer("/where/step"), Some(&json!(2)));
            assert!(
                record
                    .pointer("/diagnostics/0/message")
                    .and_then(Value::as_str)
                    .is_some_and(
                        |s| s.starts_with("step 2 (json to sysml, json-to-sysml-checked):")
                    )
            );
            assert_eq!(
                record.pointer("/provider_diagnostics/0/diagnostics/0/code"),
                Some(&json!("json_sysml_shape"))
            );
            assert_eq!(
                record.pointer("/provider_diagnostics/0/diagnostics/0/spans"),
                Some(&json!([{"artifact_id":"layer-1","start":11,"end":11}]))
            );
        } else {
            assert!(
                record
                    .pointer("/output/content")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.contains("requirement <'R17'> 'Timer'"))
            );
        }
    }
    Ok(())
}

#[cfg(all(feature = "reqif", feature = "toml"))]
#[test]
fn chain_auto_only_suggests_an_enabled_config_export() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new(&[]);
    let output = Command::new(crate::testing::binary())
        .current_dir(&dir.0)
        .env_remove("REGEN_EVIDENCE")
        .args([
            "convert", "--from", "reqif", "--to", "toml", "--via", "auto", "--input", "absent",
            "--output", "out", "--json",
        ])
        .invoke()?;
    let cli: Value = serde_json::from_slice(&output.stdout)?;
    let (bytes, failed) = Server::start(None).call(
        "regen_convert",
        &json!({"from":"reqif","to":"toml","via":"auto","source":{"content":"invalid"}}),
    );
    assert!(failed);
    assert_eq!(serde_json::from_slice::<Value>(&bytes)?, cli);
    let enabled = cfg!(feature = "rst");
    let (status, code) = if enabled {
        (2, "usage")
    } else {
        (3, "conversion_profile")
    };
    assert_eq!(output.status.code(), Some(status), "{cli}");
    assert_eq!(cli.pointer("/diagnostics/0/code"), Some(&json!(code)));
    assert_eq!(
        cli.pointer("/diagnostics/0/message")
            .and_then(Value::as_str)
            .ok_or("message")?
            .contains("omit --via"),
        enabled
    );
    Ok(())
}

#[cfg(all(feature = "rst", feature = "sysml", feature = "yaml"))]
#[test]
fn chain_needs_resources_bind_the_same_selection_on_both_transports()
-> Result<(), Box<dyn std::error::Error>> {
    let source = r#"{"current_version":"1","versions":{"1":{"needs":{"TIME17":{"id":"TIME17","type":"req","title":"Timer","content":"Read the clock."}}}}}"#;
    let config =
        "[needs]\nid_regex='^[A-Z0-9]+$'\n[needs.types.req]\ntitle='Requirement'\nprefix='R_'\n";
    let mapping =
        r#"{"format":"regen.requirements-mapping/1","sysml":{"types":{"req":"requirement"}}}"#;
    let dir = Directory::new(&[
        ("in", source.into()),
        ("config", config.into()),
        ("mapping", mapping.into()),
    ]);
    let mut server = Server::start(None);
    for (target, via, with_mapping) in [
        ("sysml", "rst-needs", true),
        ("yaml", "rst-needs,json", false),
    ] {
        let mut cli = Command::new(crate::testing::binary());
        cli.current_dir(&dir.0).env_remove("REGEN_EVIDENCE").args([
            "convert",
            "--from",
            "needs-json",
            "--to",
            target,
            "--via",
            via,
            "--input",
            "in",
            "--output",
            "out",
            "--destination",
            "converted",
            "--needs-config",
            "config",
            "--json",
        ]);
        let mut args = json!({"from":"needs-json","to":target,"via":via,"source":{"content":source},"needs_config":{"content":config},"detail":"full"});
        if with_mapping {
            cli.args(["--mapping", "mapping"]);
            args.as_object_mut()
                .ok_or("args")?
                .insert("mapping".into(), json!({"content":mapping}));
        }
        let output = cli.invoke()?;
        let report: Value = serde_json::from_slice(&output.stdout)?;
        assert!(output.status.success(), "{report}");
        let (bytes, failed) = server.call("regen_convert", &args);
        let reply: Value = serde_json::from_slice(&bytes)?;
        assert!(!failed, "{reply}");
        assert_eq!(report.get("chain"), reply.get("chain"));
        assert_eq!(
            reply.pointer("/chain/resources/0/sha256"),
            Some(&json!(regen_core::sha256(config.as_bytes())))
        );
        let content = reply
            .pointer("/output/content")
            .and_then(Value::as_str)
            .ok_or("product")?;
        assert_eq!(content.as_bytes(), dir.read("out/converted"));
        assert!(content.contains("TIME17") && content.contains("Read the clock."));
        if with_mapping {
            assert!(content.contains("requirement"));
            assert_eq!(
                reply.pointer("/chain/resources/1/sha256"),
                Some(&json!(regen_core::sha256(mapping.as_bytes())))
            );
        }
    }
    Ok(())
}

#[cfg(feature = "sql")]
#[test]
fn sql_integer_declarations_follow_the_mode() -> Result<(), Box<dyn std::error::Error>> {
    let mut server = Server::start(None);
    let source = "CREATE TABLE t(id bigint PRIMARY KEY, s smallint, i integer, b boolean);";
    for (mode, integer) in [
        ("sql-pg-to-sqlite", "INTEGER"),
        ("sql-pg-to-sqlite-explicit-keys", "INT"),
    ] {
        let args = json!({"from":"sql-pg","to":"sql-sqlite","conversion":mode,
                          "source":{"content":source},"select":["output"]});
        let (bytes, failed) = server.call("regen_convert", &args);
        let reply: Value = serde_json::from_slice(&bytes)?;
        assert!(!failed, "{reply}");
        let sql = reply
            .pointer("/selected/output/content")
            .and_then(Value::as_str)
            .ok_or("missing SQLite dump")?;
        for column in ["id", "s", "i"] {
            assert!(sql.contains(&format!(r#""{column}" "{integer}""#)), "{sql}");
        }
        assert!(sql.contains(r#""b" "INT""#), "{sql}");
    }
    Ok(())
}

#[cfg(feature = "sql")]
#[test]
fn sql_mapped_rows_and_strict_omissions() -> serde_json::Result<()> {
    let mut server = Server::start(None);
    let call = |server: &mut Server, args| {
        let (bytes, error) = server.call("regen_convert", &args);
        serde_json::from_slice::<Value>(&bytes).map(|v| (v, error))
    };
    let (result, error) = call(
        &mut server,
        json!({"from":"json","to":"sql-sqlite","conversion":"json-rows-to-sql","source":{"content":"{\"t\":[{\"x\":\"007\"}]}"},"mapping":{"content":"[[tables]]\nname='t'\n[[tables.columns]]\nname='x'\ntype='TEXT'\nnullable=false\n"},"select":["output","sql"]}),
    )?;
    assert!(!error, "{result}");
    assert_eq!(
        result.pointer("/selected/sql/rules/text"),
        Some(&json!(1)),
        "{result}"
    );
    assert!(
        result
            .pointer("/selected/output/content")
            .and_then(Value::as_str)
            .is_some_and(|sql| sql.contains("'007'")),
        "{result}"
    );
    let (failure, error) = call(
        &mut server,
        json!({"from":"sql-pg","to":"json","source":{"content":"-- not carried\nCREATE TABLE t(x text);"},"strict":true}),
    )?;
    assert!(
        error && failure.to_string().contains("comment"),
        "{failure}"
    );
    Ok(())
}
/// A build without the SQL dump formats refuses their members as any absent feature does.
#[cfg(not(feature = "sql"))]
#[test]
fn default_build_refuses_sql_members() -> serde_json::Result<()> {
    let mut server = Server::start(None);
    for args in [
        json!({"from":"json","to":"json","source":{"content":"{}"},"strict":true}),
        json!({"from":"json","to":"yaml","source":{"content":"{}"},"select":["output","sql"]}),
        json!({"from":"json","to":"yaml","source":{"content":"{}"},"conversion":"sql-to-json-rows"}),
    ] {
        let (bytes, error) = server.call("regen_convert", &args);
        let refusal: Value = serde_json::from_slice(&bytes)?;
        assert!(error, "{refusal}");
        assert_eq!(
            refusal.get("disposition"),
            Some(&json!("unsupported")),
            "{refusal}"
        );
        assert_eq!(
            refusal.get("next"),
            Some(&json!({"action":"needs_feature","feature":"sql"})),
            "{refusal}"
        );
    }
    Ok(())
}

#[test]
fn json_depth_boundary_keeps_the_same_remedy_on_cli_and_mcp()
-> Result<(), Box<dyn std::error::Error>> {
    const GUIDE: &str = "https://regen.critx.ai/guide/workload-size/";
    let dir = Directory::new(&[]);
    let mut server = Server::start(None);
    for depth in [64, 65] {
        let input = format!("{}0{}", "[".repeat(depth), "]".repeat(depth));
        fs::write(dir.0.join("in.json"), &input)?;
        let cli = Command::new(crate::testing::binary())
            .current_dir(&dir.0)
            .env_remove("REGEN_EVIDENCE")
            .args([
                "normalize",
                "--format",
                "json",
                "--input",
                "in.json",
                "--output",
                "out",
                "--json",
            ])
            .invoke()?;
        assert!(cli.stderr.is_empty());
        let (bytes, failed) = server.call(
            "regen_convert",
            &json!({"from":"json","to":"json","source":{"content":input}}),
        );
        let document: Value = serde_json::from_slice(&cli.stdout)?;
        assert_eq!(failed, depth > 64);
        assert_eq!(cli.status.code(), Some(if failed { 5 } else { 0 }));
        if failed {
            assert_eq!(serde_json::from_slice::<Value>(&bytes)?, document);
            let message = document
                .pointer("/diagnostics/0/message")
                .and_then(Value::as_str)
                .ok_or("no size diagnostic")?;
            assert!(message.contains("64 levels allowed") && !message.contains("--capacity large"));
            assert_eq!(document.to_string().matches(GUIDE).count(), 1);
            assert_eq!(document.pointer("/next/action"), Some(&json!("fix_input")));
        } else {
            assert!(!document.to_string().contains(GUIDE));
            assert!(!std::str::from_utf8(&bytes)?.contains(GUIDE));
        }
    }
    Ok(())
}

/// One request, stated to each frontend.
struct Row {
    label: &'static str,
    command: Vec<&'static str>,
    installed: Option<&'static str>,
    tool: &'static str,
    arguments: Value,
    rooted_only: bool,
}
fn row(
    label: &'static str,
    command: &[&'static str],
    installed: Option<&'static str>,
    tool: &'static str,
    arguments: Value,
) -> Row {
    Row {
        label,
        command: command.to_vec(),
        installed,
        tool,
        arguments,
        rooted_only: false,
    }
}
/// RFC 4648 base64 without line breaks, as a resource's blob carries it.
fn decoded(text: &str) -> Option<Vec<u8>> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in text.bytes().filter(|byte| *byte != b'=') {
        let value = ALPHABET.iter().position(|known| *known == byte)?;
        buffer = (buffer << 6) | u32::try_from(value).ok()?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((buffer >> bits) & 0xff).ok()?);
        }
    }
    Some(out)
}
fn file(path: &str) -> Value {
    json!({"file":path})
}
/// The arguments with every named file replaced by its bytes, for a server that has no root.
fn supplied(arguments: &Value, directory: &Directory) -> Value {
    match arguments {
        Value::Object(members)
            if members.len() == 1 && members.get("file").is_some_and(Value::is_string) =>
        {
            let bytes = directory.read(members["file"].as_str().unwrap());
            match String::from_utf8(bytes) {
                Ok(text) => json!({"content":text}),
                Err(_) => panic!("fixtures are text"),
            }
        }
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(name, member)| (name.clone(), supplied(member, directory)))
                .collect(),
        ),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| supplied(item, directory)).collect())
        }
        other => other.clone(),
    }
}
/// Run the command of a row with the options of a view. Its record (standard output without the final newline, or the installed file) and its exit code.
fn commanded(directory: &Directory, row: &Row, options: &[String]) -> (Vec<u8>, i32) {
    let output = format!("out-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let mut words: Vec<String> = row.command.iter().map(|word| (*word).to_owned()).collect();
    if matches!(row.command[0], "measure" | "convert" | "normalize") {
        words.extend(["--output".to_owned(), output.clone()]);
    }
    words.extend(options.iter().cloned());
    let ran = Command::new(crate::testing::binary())
        .current_dir(&directory.0)
        .args(&words)
        .invoke()
        .unwrap();
    let code = ran.status.code().unwrap();
    match row.installed.filter(|_| options.is_empty()) {
        // The set with a missing case is returned with its members' results, as the command installs them.
        Some(name @ "regen-metrics-set.json") => {
            assert_eq!(
                code,
                4,
                "{}: {}",
                row.label,
                String::from_utf8_lossy(&ran.stderr)
            );
            let installed = sets::measured_set(&directory.0.join(&output).join(name));
            assert!(
                installed.is_ok(),
                "installed set and member records: {installed:?}"
            );
            (installed.unwrap_or_default(), code)
        }
        Some(name) => {
            assert_eq!(
                code,
                0,
                "{}: {}",
                row.label,
                String::from_utf8_lossy(&ran.stderr)
            );
            (directory.read(&format!("{output}/{name}")), code)
        }
        None => {
            let mut printed = ran.stdout;
            assert_eq!(
                printed.pop(),
                Some(b'\n'),
                "{}: {}",
                row.label,
                String::from_utf8_lossy(&ran.stderr)
            );
            (printed, code)
        }
    }
}
/// Hold one row in one view: the command's record is the tool's structured content, byte for byte, from both servers, and an exit code of 2 or more is an error result.
fn hold(
    directory: &Directory,
    servers: &mut [(Server, bool)],
    row: &Row,
    options: &[String],
    view: &Value,
    held: &mut Vec<String>,
) {
    let (record, code) = commanded(directory, row, options);
    let mut arguments = row.arguments.clone();
    for (name, member) in view.as_object().unwrap() {
        arguments[name.as_str()] = member.clone();
    }
    arguments["max_result_bytes"] = json!(8 << 20);
    for (server, rooted) in servers.iter_mut() {
        if row.rooted_only && !*rooted {
            continue;
        }
        let (returned, error) = server.call(
            row.tool,
            &if *rooted {
                arguments.clone()
            } else {
                supplied(&arguments, directory)
            },
        );
        let mode = if *rooted { "root" } else { "bytes" };
        assert!(
            returned == record,
            "{} {view} ({mode}): the command gave {} bytes and the tool {}\n{}\n{}",
            row.label,
            record.len(),
            returned.len(),
            String::from_utf8_lossy(&record[..record.len().min(600)]),
            String::from_utf8_lossy(&returned[..returned.len().min(600)])
        );
        assert_eq!(
            error,
            code >= 2,
            "{} {view} ({mode}): exit {code}",
            row.label
        );
        held.push(format!(
            "{} {view} {mode} {} bytes",
            row.label,
            record.len()
        ));
    }
}
fn options(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

#[test]
fn every_tool_returns_its_commands_bytes_in_each_view_and_refuses_as_it_does() {
    let ini = |name: &str| shipped(&format!("examples/transformations/inputs/ini/{name}"));
    let (source, null) = (
        shipped("examples/transformations/inputs/toml-compatible.json"),
        shipped("examples/transformations/inputs/null.json"),
    );
    // A source above the size up to which a run writes its records per unit: few values, long ones.
    let large = serde_json::to_vec(&json!({"values":(0..regen_formats::records::PER_UNIT_SOURCE_BYTES / 100 + 50).map(|index| format!("{index:0>100}")).collect::<Vec<_>>()})).unwrap();
    assert!(large.len() > regen_formats::records::PER_UNIT_SOURCE_BYTES);
    // The compiled conversion's own table, as a candidate; and the same table with a member removed and with one unknown.
    // A member name of 6,018 characters, stated twice: the parser's message quotes it.
    let key = "k".repeat(6018);
    let duplicate = format!("{{\"{key}\":1,\"{key}\":2}}").into_bytes();
    let directory = Directory::new(&[
        ("array", b"[{}, [], null]".to_vec()),
        ("lines", b"1\nnull\n".to_vec()),
        #[cfg(all(feature = "rst", feature = "jsonl"))]
        ("rows", b"{\"Key\":\"R\"}\n".to_vec()),
        #[cfg(all(feature = "rst", feature = "jsonl"))]
        ("columns", br#"{"format":"regen.records-mapping/2","sets":[{"records":"","type":"req","id":"Key"}]}"#.to_vec()),
        ("mapping", b"a: 1".to_vec()),
        ("table", b"a = 1".to_vec()),("input", source.clone()), ("large", large), ("null", null.clone()), ("broken", b"{\"a\":".to_vec()), ("duplicate", duplicate), ("cases/a/input", source.clone()), ("cases/refused/input", null.clone()), ("bad.toml", b"= 1\n".to_vec()),
        #[cfg(feature = "html-convert")]
        ("article", b"# Article\n".to_vec()),
        #[cfg(feature = "html-convert")]
        ("fragment", b"<h1>Article</h1>\n".to_vec()),
        #[cfg(feature = "sysml-json")]
        ("elements", shipped("examples/transformations/inputs/requirements/sysml-json/elements.json")),
        #[cfg(any(feature = "reqif", feature = "rst", feature = "sysml"))]
        ("records", shipped("examples/transformations/inputs/requirements/witness/records.json")),
        #[cfg(any(feature = "reqif", feature = "rst", feature = "sysml"))]
        ("records-mapping", shipped("examples/transformations/inputs/requirements/witness/records-mapping.json")),
        ("cases.json", br#"{"format":"regen.measure-cases/1","title":"json to toml","cases":[{"id":"a","input":"cases/a/input"},{"id":"refused","input":"cases/refused/input"},{"id":"gone","input":"cases/gone/input"}]}"#.to_vec()),
        ("steps.json", br#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"json","input":"input"},{"from":"json","to":"toml"},{"from":"toml","to":"json"}]}"#.to_vec()),
        ("broken-steps.json", br#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"toml","input":"input"},{"from":"json","to":"json"}]}"#.to_vec())]);
    let table: Value = serde_json::from_slice::<Value>(
        &Command::new(crate::testing::binary())
            .args(["rules", "--from", "json", "--to", "toml"])
            .invoke()
            .unwrap()
            .stdout,
    )
    .unwrap()["tables"][0]["table"]
        .clone();
    let (mut removed, mut unknown, mut conflicting) = (table.clone(), table.clone(), table.clone());
    removed.as_object_mut().unwrap().remove("id");
    unknown["extra"] = json!(1);
    {
        let rules = conflicting["rules"].as_array_mut().unwrap();
        rules.push(rules[5].clone());
    }
    for (name, document) in [
        ("candidate", &table),
        ("removed", &removed),
        ("unknown", &unknown),
    ] {
        fs::write(
            directory.0.join(name),
            serde_json::to_vec(document).unwrap(),
        )
        .unwrap();
    }
    // A table whose rules conflict, and the INI candidate's own table with its model, each under the name the server gives a checked table.
    let conflict = Directory::new(&[("candidate", serde_json::to_vec(&conflicting).unwrap())]);
    let checked = Directory::new(&[
        ("candidate", ini("ini-to-json.rules.json")),
        ("source_model", ini("ini.model.json")),
    ]);
    // The worked INI example under the names the server gives its roles.
    let pair = Directory::new(&[
        ("input", ini("service.ini")),
        ("candidate", ini("service.json")),
        ("input-elements", ini("service.elements.json")),
        ("rules", ini("ini-to-json.rules.json")),
        ("rule-trace", ini("service.rule-trace.json")),
        ("source-model", ini("ini.model.json")),
        ("reference", ini("service.reference.json")),
        ("model", ini("ini.model.json")),
        ("elements", ini("service.elements.json")),
    ]);
    let mut held = Vec::new();
    let measure = json!({"from":"json","to":"toml","source":file("input"),"inverse":true});
    let material = json!({"from":"ini","to":"json","source":file("input"),"candidate":file("candidate"),"source_elements":file("input-elements"),"rules":file("rules"),"rule_trace":file("rule-trace"),"source_model":file("source-model"),
        "reference":file("reference"),"reference_origin":"authored"});
    let pair_command = [
        "measure",
        "--from",
        "ini",
        "--to",
        "json",
        "--input",
        "input",
        "--candidate",
        "candidate",
        "--input-elements",
        "input-elements",
        "--rules",
        "rules",
        "--rule-trace",
        "rule-trace",
        "--source-model",
        "source-model",
        "--reference",
        "reference",
        "--reference-origin",
        "authored",
    ];
    let with = |mut arguments: Value, extra: Value| {
        for (name, member) in extra.as_object().unwrap() {
            arguments[name.as_str()] = member.clone();
        }
        arguments
    };
    // Records, each with the views it has: (row, selections).
    let records: Vec<(&Directory, Row, Vec<&str>)> = vec![
        (
            &directory,
            row(
                "capabilities",
                &["capabilities"],
                None,
                "regen_capabilities",
                json!({}),
            ),
            vec!["formats", "conversions", "chains"],
        ),
        (
            &directory,
            row("rules", &["rules"], None, "regen_rules", json!({})),
            vec!["table:json-to-toml-checked", "without_table"],
        ),
        (
            &directory,
            row(
                "rules of one conversion",
                &["rules", "--from", "json", "--to", "toml"],
                None,
                "regen_rules",
                json!({"from":"json","to":"toml"}),
            ),
            vec!["tables"],
        ),
        (
            &directory,
            row(
                "rules of a candidate",
                &["rules", "--check", "candidate"],
                None,
                "regen_rules",
                json!({"candidate":file("candidate")}),
            ),
            vec![],
        ),
        (
            &conflict,
            row(
                "rules of a conflicting candidate",
                &["rules", "--check", "candidate"],
                None,
                "regen_rules",
                json!({"candidate":file("candidate")}),
            ),
            vec![],
        ),
        (
            &checked,
            row(
                "rules of the INI candidate",
                &[
                    "rules",
                    "--check",
                    "candidate",
                    "--source-model",
                    "source_model",
                ],
                None,
                "regen_rules",
                json!({"candidate":file("candidate"),"source_model":file("source_model")}),
            ),
            vec![],
        ),
        (
            &directory,
            row(
                "measure",
                &[
                    "measure",
                    "--from",
                    "json",
                    "--to",
                    "toml",
                    "--input",
                    "input",
                    "--inverse",
                ],
                Some("regen-metrics.json"),
                "regen_measure",
                measure.clone(),
            ),
            vec!["metric:coverage.", "kinds", "rules"],
        ),
        (
            &directory,
            row(
                "measure under the large capacity",
                &[
                    "measure",
                    "--from",
                    "json",
                    "--to",
                    "toml",
                    "--input",
                    "input",
                    "--capacity",
                    "large",
                ],
                Some("regen-metrics.json"),
                "regen_measure",
                json!({"from":"json","to":"toml","source":file("input"),"capacity":"large"}),
            ),
            vec![],
        ),
        (
            &directory,
            row(
                "measure with its trace",
                &[
                    "measure",
                    "--from",
                    "json",
                    "--to",
                    "toml",
                    "--input",
                    "input",
                    "--inverse",
                    "--trace",
                ],
                None,
                "regen_measure",
                with(measure.clone(), json!({"trace":true})),
            ),
            vec![],
        ),
        (
            &pair,
            row(
                "measure a supplied pair",
                &pair_command,
                Some("regen-metrics.json"),
                "regen_measure",
                material.clone(),
            ),
            vec!["metric:agreement.elements", "evidence"],
        ),
        (
            &directory,
            row(
                "measure a set",
                &[
                    "measure",
                    "--from",
                    "json",
                    "--to",
                    "toml",
                    "--cases",
                    "cases.json",
                ],
                Some("regen-metrics-set.json"),
                "regen_measure_set",
                json!({"from":"json","to":"toml","cases":[{"id":"a","source":file("cases/a/input")},{"id":"refused","source":file("cases/refused/input")},{"id":"gone"}]}),
            ),
            vec!["member:refused", "population"],
        ),
        (
            &directory,
            row(
                "trace",
                &[
                    "trace",
                    "--from",
                    "json",
                    "--to",
                    "toml",
                    "--input",
                    "input",
                    "--inverse",
                ],
                None,
                "regen_trace",
                measure.clone(),
            ),
            vec!["address:/", "kind:json/string", "ended", "listing"],
        ),
        (
            &directory,
            row(
                "trace a chain",
                &["trace", "--steps", "steps.json"],
                None,
                "regen_trace",
                json!({"steps":[{"from":"json","to":"json","source":file("input")},{"from":"json","to":"toml"},{"from":"toml","to":"json"}]}),
            ),
            vec!["ended"],
        ),
    ];
    // For each directory a server given the bytes and a server started with the directory as its root.
    let servers = |root: &Directory| {
        [
            (Server::start(None), false),
            (Server::start(Some(root)), true),
        ]
    };
    let (mut plain, mut paired, mut conflicted, mut tabled) = (
        servers(&directory),
        servers(&pair),
        servers(&conflict),
        servers(&checked),
    );
    #[cfg(feature = "csv")]
    for (name, format, path) in [
        (
            "CSV inverse",
            "csv",
            "examples/transformations/inputs/test-records.csv",
        ),
        (
            "TSV inverse",
            "tsv",
            "examples/transformations/inputs/test-records.tsv",
        ),
    ] {
        let root = Directory::new(&[("input", shipped(path))]);
        let mut table_servers = servers(&root);
        let measure = row(
            name,
            &[
                "measure",
                "--from",
                format,
                "--to",
                "jsonl",
                "--input",
                "input",
                "--inverse",
            ],
            Some("regen-metrics.json"),
            "regen_measure",
            json!({"from":format,"to":"jsonl","source":file("input"),"inverse":true}),
        );
        hold(
            &root,
            &mut table_servers,
            &measure,
            &[],
            &json!({"detail":"full"}),
            &mut held,
        );
    }
    for (at, row, selections) in &records {
        let servers = if std::ptr::eq(*at, &directory) {
            &mut plain
        } else if std::ptr::eq(*at, &pair) {
            &mut paired
        } else if std::ptr::eq(*at, &conflict) {
            &mut conflicted
        } else {
            &mut tabled
        };
        let viewed = row.arguments.get("trace").is_none();
        // Without a view `regen measure` prints a message and installs its record; a row without an installed record has none to compare there.
        if row.command[0] != "measure" || row.installed.is_some() {
            hold(at, servers, row, &[], &json!({"detail":"full"}), &mut held);
        }
        hold(
            at,
            servers,
            row,
            &options(&["--detail", "full"]),
            &json!({"detail":"full"}),
            &mut held,
        );
        hold(
            at,
            servers,
            row,
            &options(&["--detail", "summary"]),
            &json!({}),
            &mut held,
        );
        for selector in selections.iter().filter(|_| viewed) {
            hold(
                at,
                servers,
                row,
                &options(&["--select", selector]),
                &json!({"select":[selector]}),
                &mut held,
            );
        }
    }
    // A model has no views: its record is what both return.
    hold(
        &directory,
        &mut plain,
        &row(
            "model",
            &["model", "--format", "toml"],
            None,
            "regen_model",
            json!({"format":"toml"}),
        ),
        &[],
        &json!({}),
        &mut held,
    );
    hold(
        &pair,
        &mut paired,
        &row(
            "model check with a list",
            &[
                "model",
                "--check",
                "model",
                "--elements",
                "elements",
                "--input",
                "input",
            ],
            None,
            "regen_model",
            json!({"candidate":file("model"),"elements":file("elements"),"source":file("input")}),
        ),
        &[],
        &json!({}),
        &mut held,
    );

    // Above that size both frontends write compact records and measure from them.
    let compact = row(
        "measure a source with compact records",
        &[
            "measure", "--from", "json", "--to", "toml", "--input", "large",
        ],
        Some("regen-metrics.json"),
        "regen_measure",
        json!({"from":"json","to":"toml","source":file("large")}),
    );
    hold(
        &directory,
        &mut plain,
        &compact,
        &[],
        &json!({"detail":"full"}),
        &mut held,
    );
    hold(
        &directory,
        &mut plain,
        &compact,
        &options(&["--detail", "summary"]),
        &json!({}),
        &mut held,
    );

    // Conversion and normalization at each evidence level: the result the command installs is the output the
    // tool returns, and the companion the command installs beside it is the resource the tool returns beside it.
    // A named conversion between one format runs as `convert` on both transports, and its records say so.
    for (label, command, arguments) in [
        #[cfg(any(feature = "reqif", feature = "rst", feature = "sysml"))]
        (
            "records to requirements, one format",
            &[
                "convert",
                "--from",
                "json",
                "--to",
                "json",
                "--conversion",
                "json-records-to-requirements",
                "--input",
                "records",
                "--mapping",
                "records-mapping",
            ][..],
            json!({"from":"json","to":"json","conversion":"json-records-to-requirements",
                "source":file("records"),"mapping":file("records-mapping")}),
        ),
        #[cfg(feature = "html-convert")]
        (
            "render CommonMark",
            &[
                "convert",
                "--from",
                "commonmark",
                "--to",
                "html",
                "--input",
                "article",
            ][..],
            json!({"from":"commonmark","to":"html","source":file("article")}),
        ),
        #[cfg(feature = "html-convert")]
        (
            "read HTML",
            &[
                "convert",
                "--from",
                "html",
                "--to",
                "commonmark",
                "--input",
                "fragment",
            ][..],
            json!({"from":"html","to":"commonmark","source":file("fragment")}),
        ),
        #[cfg(feature = "sysml-json")]
        (
            "sysml-json view",
            &[
                "convert",
                "--from",
                "sysml-json",
                "--to",
                "json",
                "--input",
                "elements",
            ][..],
            json!({"from":"sysml-json","to":"json","source":file("elements")}),
        ),
        (
            "convert",
            &[
                "convert", "--from", "json", "--to", "toml", "--input", "input",
            ][..],
            json!({"from":"json","to":"toml","source":file("input")}),
        ),
        (
            "json to yaml",
            &[
                "convert", "--from", "json", "--to", "yaml", "--input", "input",
            ],
            json!({"from":"json","to":"yaml","source":file("input")}),
        ),
        (
            "yaml to toml",
            &[
                "convert", "--from", "yaml", "--to", "toml", "--input", "mapping",
            ],
            json!({"from":"yaml","to":"toml","source":file("mapping")}),
        ),
        (
            "toml to yaml",
            &[
                "convert", "--from", "toml", "--to", "yaml", "--input", "table",
            ],
            json!({"from":"toml","to":"yaml","source":file("table")}),
        ),
        (
            "jsonl to json",
            &[
                "convert", "--from", "jsonl", "--to", "json", "--input", "lines",
            ],
            json!({"from":"jsonl","to":"json","source":file("lines")}),
        ),
        #[cfg(all(feature = "rst", feature = "jsonl"))]
        (
            "jsonl table to requirements",
            &[
                "convert",
                "--from",
                "jsonl",
                "--to",
                "json",
                "--input",
                "rows",
                "--conversion",
                "jsonl-table-to-requirements",
                "--mapping",
                "columns",
            ],
            json!({"from":"jsonl","to":"json","conversion":"jsonl-table-to-requirements",
                "source":file("rows"),"mapping":file("columns")}),
        ),
        (
            "json to jsonl",
            &[
                "convert", "--from", "json", "--to", "jsonl", "--input", "array",
            ],
            json!({"from":"json","to":"jsonl","source":file("array")}),
        ),
        (
            "normalize",
            &["normalize", "--format", "json", "--input", "input"],
            json!({"from":"json","to":"json","source":file("input")}),
        ),
    ] {
        for level in ["none", "summary", "complete"] {
            let output = format!("out-{}", NEXT.fetch_add(1, Ordering::Relaxed));
            assert!(
                Command::new(crate::testing::binary())
                    .current_dir(&directory.0)
                    .env_remove("REGEN_EVIDENCE")
                    .args(command)
                    .args(["--output", &output, "--evidence", level])
                    .invoke()
                    .is_ok_and(|output| output.status.success()),
                "{label} {level}"
            );
            for (server, rooted) in plain.iter_mut() {
                let stated = if *rooted {
                    arguments.clone()
                } else {
                    supplied(&arguments, &directory)
                };
                let stated = with(stated, json!({"evidence":level}));
                let (summary, error, attachment) = server.call_with("regen_convert", &stated);
                let summary: Value = serde_json::from_slice(&summary).unwrap_or_default();
                let name = summary
                    .pointer("/record/output/id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let installed = directory.read(&format!("{output}/{name}"));
                assert_eq!(
                    (
                        error,
                        summary
                            .pointer("/record/output/content")
                            .and_then(Value::as_str)
                            .map(str::as_bytes),
                        summary
                            .pointer("/record/output/sha256")
                            .and_then(Value::as_str)
                    ),
                    (
                        false,
                        Some(installed.as_slice()),
                        Some(regen_core::sha256(&installed).as_str())
                    ),
                    "{label} {level}"
                );
                let (full, _, _) = server.call_with(
                    "regen_convert",
                    &with(
                        stated.clone(),
                        json!({"detail":"full","max_result_bytes":8 << 20}),
                    ),
                );
                assert_eq!(
                    summary.pointer("/cite/record/sha256"),
                    Some(&json!(regen_core::sha256(&full))),
                    "{label} {level}"
                );
                let companion = match level {
                    "summary" => Some("regen-summary.json"),
                    "complete" => Some("regen-evidence.zip"),
                    _ => None,
                };
                let mut files: Vec<String> = fs::read_dir(directory.0.join(&output))
                    .map(|entries| {
                        entries
                            .filter_map(|entry| entry.ok())
                            .map(|entry| entry.file_name().to_string_lossy().into_owned())
                            .collect()
                    })
                    .unwrap_or_default();
                files.sort();
                let mut expected = vec![name.to_owned()];
                expected.extend(companion.map(str::to_owned));
                expected.sort();
                assert_eq!(files, expected, "{label} {level}");
                match (companion, attachment) {
                    (None, None) => (),
                    (Some(file), Some(item)) => {
                        let installed = directory.read(&format!("{output}/{file}"));
                        let resource = item.get("resource").cloned().unwrap_or_default();
                        let returned = match resource.get("text").and_then(Value::as_str) {
                            Some(text) => Some(text.as_bytes().to_vec()),
                            None => resource
                                .get("blob")
                                .and_then(Value::as_str)
                                .and_then(decoded),
                        };
                        assert!(
                            returned.as_deref() == Some(installed.as_slice()),
                            "{label} {level}: the companion is returned as the bytes the command installs"
                        );
                        assert_eq!(
                            summary.pointer("/record/evidence/companion"),
                            Some(
                                &json!({"id":file,"media_type":if file.ends_with(".zip") { "application/zip" } else { "application/json" },
                                "bytes":installed.len(),"sha256":regen_core::sha256(&installed)})
                            ),
                            "{label} {level}"
                        );
                        held.push(format!(
                            "{label} {level} {} {} bytes",
                            if *rooted { "root" } else { "bytes" },
                            installed.len()
                        ));
                    }
                    (expected, found) => {
                        assert_eq!(expected.is_some(), found.is_some(), "{label} {level}");
                    }
                }
            }
        }
    }

    // Refusals: the failure document `--json` prints is the tool's structured content, with what to do next.
    let mut refusals = vec![
        row(
            "a source that is not JSON",
            &[
                "measure", "--from", "json", "--to", "toml", "--input", "broken", "--json",
            ],
            None,
            "regen_measure",
            json!({"from":"json","to":"toml","source":file("broken")}),
        ),
        row(
            "a value the conversion refuses",
            &[
                "measure", "--from", "json", "--to", "toml", "--input", "null", "--json",
            ],
            None,
            "regen_measure",
            json!({"from":"json","to":"toml","source":file("null")}),
        ),
        row(
            "a candidate its format rejects",
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input",
                "--candidate",
                "bad.toml",
                "--json",
            ],
            None,
            "regen_measure",
            json!({"from":"json","to":"toml","source":file("input"),"candidate":file("bad.toml")}),
        ),
        row(
            "a control document with a member removed",
            &["rules", "--check", "removed", "--json"],
            None,
            "regen_rules",
            json!({"candidate":file("removed")}),
        ),
        row(
            "a control document with an unknown member",
            &["rules", "--check", "unknown", "--json"],
            None,
            "regen_rules",
            json!({"candidate":file("unknown")}),
        ),
        row(
            "an unknown format",
            &["model", "--format", "no-such-format", "--json"],
            None,
            "regen_model",
            json!({"format":"no-such-format"}),
        ),
        row(
            "a conversion this build does not have",
            &[
                "measure", "--from", "jsonl", "--to", "yaml", "--input", "input", "--json",
            ],
            None,
            "regen_measure",
            json!({"from":"jsonl","to":"yaml","source":file("input")}),
        ),
        row(
            "an inverse that is not declared",
            &[
                "measure",
                "--from",
                "toml",
                "--to",
                "json",
                "--input",
                "bad.toml",
                "--inverse",
                "--json",
            ],
            None,
            "regen_measure",
            json!({"from":"toml","to":"json","source":file("bad.toml"),"inverse":true}),
        ),
        row(
            "a conversion named that this build does not declare",
            &[
                "convert",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input",
                "--conversion",
                "nothing-declared",
                "--json",
            ],
            None,
            "regen_convert",
            json!({"from":"json","to":"toml","source":file("input"),"conversion":"nothing-declared"}),
        ),
        row(
            "a measurement of a conversion named that this build does not declare",
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input",
                "--conversion",
                "nothing-declared",
                "--json",
            ],
            None,
            "regen_measure",
            json!({"from":"json","to":"toml","source":file("input"),"conversion":"nothing-declared"}),
        ),
        row(
            "a trace of a transformation that stops",
            &[
                "trace", "--from", "json", "--to", "toml", "--input", "null", "--json",
            ],
            None,
            "regen_trace",
            json!({"from":"json","to":"toml","source":file("null")}),
        ),
        row(
            "a chain whose step does not read the step before",
            &["trace", "--steps", "broken-steps.json", "--json"],
            None,
            "regen_trace",
            json!({"steps":[{"from":"json","to":"toml","source":file("input")},{"from":"json","to":"json"}]}),
        ),
        row(
            "a member name of 6018 characters stated twice",
            &[
                "convert",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "duplicate",
                "--json",
            ],
            None,
            "regen_convert",
            json!({"from":"json","to":"toml","source":file("duplicate")}),
        ),
        row(
            "a selector the record does not answer",
            &["rules", "--select", "nothing:here", "--json"],
            None,
            "regen_rules",
            json!({"select":["nothing:here"]}),
        ),
        Row {
            rooted_only: true,
            ..row(
                "an entry that is absent",
                &[
                    "measure", "--from", "json", "--to", "toml", "--input", "absent", "--json",
                ],
                None,
                "regen_measure",
                json!({"from":"json","to":"toml","source":file("absent")}),
            )
        },
        Row {
            rooted_only: true,
            ..row(
                "a bound file that is absent",
                &[
                    "measure",
                    "--from",
                    "json",
                    "--to",
                    "toml",
                    "--input",
                    "input",
                    "--reference",
                    "absent",
                    "--json",
                ],
                None,
                "regen_measure",
                json!({"from":"json","to":"toml","source":file("input"),"reference":file("absent")}),
            )
        },
        Row {
            rooted_only: true,
            ..row(
                "a path that leaves the root",
                &[
                    "measure", "--from", "json", "--to", "toml", "--input", "../input", "--json",
                ],
                None,
                "regen_measure",
                json!({"from":"json","to":"toml","source":file("../input")}),
            )
        },
    ];
    // A format whose feature this build lacks: refused with the feature's name. With the feature compiled in there is nothing to refuse.
    let capabilities: Value = serde_json::from_slice(
        &Command::new(crate::testing::binary())
            .arg("capabilities")
            .invoke()
            .unwrap()
            .stdout,
    )
    .unwrap();
    if capabilities["formats"]
        .as_array()
        .unwrap()
        .iter()
        .any(|format| format["name"] == "reqif" && format["read"] == false)
    {
        refusals.push(row(
            "a format whose feature is absent",
            &["rules", "--from", "reqif", "--to", "json", "--json"],
            None,
            "regen_rules",
            json!({"from":"reqif","to":"json"}),
        ));
        #[cfg(feature = "imports")]
        refusals.push(row(
            "import without reqif",
            &[
                "requirement-set",
                "--format",
                "reqif",
                "--input",
                "input",
                "--json",
            ],
            None,
            "regen_requirement_set",
            json!({"format":"reqif","source":file("input")}),
        ));
    }
    let before = held.len();
    for refusal in &refusals {
        hold(&directory, &mut plain, refusal, &[], &json!({}), &mut held);
        let (document, code) = commanded(&directory, refusal, &[]);
        let document: Value = serde_json::from_slice(&document).unwrap();
        assert!(
            code >= 2
                && document["diagnostics"][0]["message"].is_string()
                && document["next"]["action"].is_string(),
            "{}: {document}",
            refusal.label
        );
        // The document is the command's, its messages included, so both frontends say the same. It holds nothing of the host: not the root.
        assert!(
            !document.to_string().contains(directory.0.to_str().unwrap()),
            "{}: {document}",
            refusal.label
        );
    }
    let refused = |label: &str| -> Value {
        let found = refusals
            .iter()
            .find(|refusal| refusal.label == label)
            .unwrap();
        serde_json::from_slice(&commanded(&directory, found, &[]).0).unwrap()
    };
    let null = refused("a value the conversion refuses");
    assert_eq!(
        (
            &null["provider_diagnostics"][0]["diagnostics"][0]["code"],
            &null["provider_diagnostics"][0]["diagnostics"][0]["spans"][0]["artifact_id"],
            &null["next"],
            null["metrics"]["disposition"].as_str()
        ),
        (
            &json!("json_toml_null"),
            &json!("input"),
            &json!({"action":"fix_input"}),
            Some("unsupported")
        )
    );
    assert_eq!(
        refused("a conversion this build does not have")["next"],
        json!({"action":"supply_artifact","artifact":"candidate"})
    );
    // Both frontends keep the plain parser's bounded key preview, its original byte length and its location.
    let long = refused("a member name of 6018 characters stated twice");
    let messages: Vec<&str> = long["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .chain(
            long["provider_diagnostics"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|record| record["diagnostics"].as_array().unwrap()),
        )
        .filter_map(|diagnostic| diagnostic["message"].as_str())
        .collect();
    assert!(
        messages
            .iter()
            .all(|message| message.chars().count() <= 400)
            && messages
                .iter()
                .any(|message| message.ends_with("(6018 bytes)")),
        "{messages:?}"
    );
    assert!(
        long["provider_diagnostics"][0]["diagnostics"][0]["spans"][0]["start"].is_u64()
            || long["byte_offset"].is_u64(),
        "{long}"
    );
    if refusals
        .iter()
        .any(|refusal| refusal.label == "a format whose feature is absent")
    {
        assert_eq!(
            refused("a format whose feature is absent")["next"],
            json!({"action":"needs_feature","feature":"reqif"})
        );
        #[cfg(feature = "imports")]
        assert_eq!(
            refused("import without reqif").get("next"),
            Some(&json!({"action":"needs_feature","feature":"reqif"}))
        );
    }
    println!(
        "held {} rows: {} records and views, {} refusals",
        held.len(),
        before,
        held.len() - before
    );
    for line in &held {
        println!("  {line}");
    }
    assert!(
        before >= 100 && held.len() - before >= 2 * 13 + 3,
        "{} rows",
        held.len()
    );
}

#[test]
fn source_index_matches_raw_stdin_and_its_refusals() -> std::io::Result<()> {
    let directory = Directory::new(&[
        ("json", b"{\"n\":1}\r\n".to_vec()),
        ("csv", b"name\r\nAda\r\n".to_vec()),
        ("tsv", "id\tname\r\n007\tÅsa, Li\r\n".as_bytes().to_vec()),
        ("broken", b"{".to_vec()),
        ("large", vec![b' '; (8 << 20) + 1]),
    ]);
    let mut servers = [
        (Server::start(None), false),
        (Server::start(Some(&directory)), true),
    ];
    for (format, path, exit) in [
        ("json", "json", 0),
        ("csv", "csv", if cfg!(feature = "csv") { 0 } else { 3 }),
        ("tsv", "tsv", if cfg!(feature = "csv") { 0 } else { 3 }),
        ("json", "broken", 2),
        ("json", "large", 5),
    ] {
        let output = Command::new(crate::testing::binary())
            .args(["source-index", "--format", format, "--json"])
            .stdin(fs::File::open(directory.0.join(path))?)
            .output()?;
        assert_eq!(output.status.code(), Some(exit), "{path}");
        let mut record = output.stdout;
        assert_eq!(record.pop(), Some(b'\n'));
        for (server, rooted) in &mut servers {
            // Above the 8 MiB stdin limit, only a rooted call can reach the reader.
            if path == "large" && !*rooted {
                continue;
            }
            let args = json!({"format":format,"source":file(path)});
            let args = if *rooted {
                args
            } else {
                supplied(&args, &directory)
            };
            let (returned, error) = server.call("regen_source_index", &args);
            assert_eq!(error, exit != 0, "{path}");
            assert_eq!(returned, record, "{path}");
        }
        if exit == 3 {
            let document: Value = serde_json::from_slice(&record).unwrap_or_default();
            assert_eq!(
                document.get("next"),
                Some(&json!({"action":"needs_feature","feature":"csv"}))
            );
        }
    }
    // Four MiB plus one UTF-8 byte still fits the string's character bound, not the supplied artifact bound.
    let (refusal, error) = servers[0].0.call(
        "regen_source_index",
        &json!({"format":"json","source":{"content":"é".repeat(2 << 20) + " "}}),
    );
    let document: Value = serde_json::from_slice(&refusal).unwrap_or_default();
    assert!(error);
    assert_eq!(
        document.pointer("/diagnostics/0/code"),
        Some(&json!("artifact_limit"))
    );
    Ok(())
}

#[cfg(all(feature = "html-convert", feature = "xhtml"))]
#[test]
fn body_conversions_match_files_and_inline() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new(&[]);
    let mut servers = [Server::start(None), Server::start(Some(&dir))];
    let html = "<h1 id=\"top\" title=\"A &amp; B\">Über</h1>\n<p>A &amp; B<br>尾</p><p></p>";
    let xhtml = "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><h1 id=\"top\" title=\"A &amp; B\">Über</h1>\n<p>A &amp; B<br/>尾</p><p/></body></html>\n";
    for (from, to, input, expected, bad, diagnostic) in [
        (
            "html",
            "xhtml",
            "<h1 title='A &amp; B' id='top'>Über</h1>\n<p>A &amp; B<br>尾</p><p></p>",
            xhtml,
            "<script>x</script>",
            "html_xhtml_element",
        ),
        (
            "xhtml",
            "html",
            xhtml,
            html,
            "<html xmlns='http://www.w3.org/1999/xhtml'><head><title>x</title></head><body/></html>",
            "html_xhtml_envelope",
        ),
        (
            "xhtml",
            "html",
            "<html xmlns='http://www.w3.org/1999/xhtml'><body/></html>",
            "",
            "<html xmlns='http://www.w3.org/1999/xhtml'><body><p><div/></p></body></html>",
            "html_xhtml_relation",
        ),
    ] {
        let mode = format!("{from}-to-{to}-checked");
        for (capacity, level) in [
            ("bounded", "none"),
            ("large", "summary"),
            ("bounded", "complete"),
        ] {
            if level == "complete" && !cfg!(feature = "evidence-zip") {
                continue;
            }
            let product = format!("out/result.{to}");
            for (text, status) in [(input, 0), (bad, 3)] {
                fs::write(dir.0.join("in"), text)?;
                let out = Command::new(crate::testing::binary())
                    .current_dir(&dir.0)
                    .args([
                        "convert",
                        "--from",
                        from,
                        "--to",
                        to,
                        "--conversion",
                        &mode,
                        "--capacity",
                        capacity,
                        "--evidence",
                        level,
                        "--input",
                        "in",
                        "--output",
                        "out",
                        "--json",
                    ])
                    .invoke()?;
                let cli: Value = serde_json::from_slice(&out.stdout)?;
                assert_eq!(out.status.code(), Some(status), "{cli}");
                assert!(out.stderr.is_empty());
                assert_eq!(dir.read(&product), expected.as_bytes());
                let check_refusal = |record: &Value| {
                    let diagnostic_at = "/provider_diagnostics/0/diagnostics/0";
                    let found = record.pointer(diagnostic_at).unwrap_or(&Value::Null);
                    assert_eq!(found.get("code"), Some(&json!(diagnostic)), "{record}");
                    if diagnostic == "html_xhtml_relation" {
                        assert_eq!(found.get("phase"), Some(&json!("comparison")));
                        assert_eq!(found.get("spans"), Some(&json!([])));
                    }
                };
                if status == 0 {
                    assert_eq!(cli.pointer("/convenience/conversion"), Some(&json!(mode)));
                    assert_eq!(
                        cli.pointer("/convenience/configuration/final_newline"),
                        Some(&json!(to != "html"))
                    );
                } else {
                    check_refusal(&cli);
                }
                for (server, source) in servers
                    .iter_mut()
                    .zip([json!({"content": text}), json!({"file":"in"})])
                {
                    let (bytes, failed, attachment) = server.call_with("regen_convert", &json!({
                        "from":from,"to":to,"source":source,"capacity":capacity,"evidence":level,"detail":"full"
                    }));
                    let reply: Value = serde_json::from_slice(&bytes)?;
                    assert_eq!(failed, status != 0, "{reply}");
                    assert_eq!(attachment.is_some(), !failed && level != "none");
                    if failed {
                        check_refusal(&reply);
                        assert_eq!(reply.get("disposition"), cli.get("disposition"));
                    } else {
                        assert_eq!(reply.get("conversion"), Some(&json!(mode)));
                        assert_eq!(reply.pointer("/output/content"), Some(&json!(expected)));
                        assert_eq!(
                            reply.pointer("/output/sha256"),
                            Some(&json!(regen_core::sha256(expected.as_bytes())))
                        );
                        assert_eq!(reply.pointer("/evidence/level"), Some(&json!(level)));
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(not(all(feature = "html-convert", feature = "xhtml")))]
#[test]
fn missing_body_reader_names_the_feature() -> Result<(), Box<dyn std::error::Error>> {
    let mut server = Server::start(None);
    let absent = if cfg!(feature = "html-convert") {
        "xhtml"
    } else {
        "html-convert"
    };
    let (bytes, failed) = server.call(
        "regen_convert",
        &json!({"from":"html", "to":"xhtml", "source":{"content":"<p>x</p>"}}),
    );
    let reply: Value = serde_json::from_slice(&bytes)?;
    assert!(failed, "{reply}");
    assert_eq!(reply.pointer("/next/action"), Some(&json!("needs_feature")));
    assert_eq!(reply.pointer("/next/feature"), Some(&json!(absent)));
    Ok(())
}

#[cfg(feature = "xhtml")]
#[test]
fn document_profiles_match_on_both_transports() {
    let directory =
        Directory::new(&[("input", shipped("examples/transformations/inputs/note.xml"))]);
    let mut servers = [
        (Server::start(None), false),
        (Server::start(Some(&directory)), true),
    ];
    let mut held = Vec::new();
    for example in [
        row(
            "XML tree rules",
            &["rules", "--from", "xml", "--to", "json"],
            None,
            "regen_rules",
            json!({"from":"xml","to":"json"}),
        ),
        row(
            "XHTML element model",
            &["model", "--format", "xhtml"],
            None,
            "regen_model",
            json!({"format":"xhtml"}),
        ),
        row(
            "XML element outcomes",
            &[
                "measure", "--from", "xml", "--to", "json", "--input", "input",
            ],
            Some("regen-metrics.json"),
            "regen_measure",
            json!({"from":"xml","to":"json","source":file("input")}),
        ),
        row(
            "XHTML root refusal",
            &[
                "convert", "--from", "xml", "--to", "xhtml", "--input", "input", "--json",
            ],
            None,
            "regen_convert",
            json!({"from":"xml","to":"xhtml","source":file("input")}),
        ),
    ] {
        let view = if example.tool == "regen_model" {
            json!({})
        } else {
            json!({"detail":"full"})
        };
        hold(&directory, &mut servers, &example, &[], &view, &mut held);
    }
}
#[test]
fn a_render_refusal_keeps_the_validation_binding_out_of_the_message()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new(&[
        ("data.json", b"{\"a\": 1,, }".to_vec()),
        ("page.html", b"<p>{{ a }}</p>\n".to_vec()),
    ]);
    let run = |operation: &str, extra: &[&str]| {
        Command::new(crate::testing::binary())
            .current_dir(&directory.0)
            .args([
                operation,
                "--input",
                "data.json",
                "--template",
                "page.html",
                "--output",
                "out",
            ])
            .args(extra)
            .invoke()
    };
    let ran = run("render", &["--json"])?;
    assert_eq!(ran.status.code(), Some(2));
    let document: Value = serde_json::from_slice(&ran.stdout)?;
    let message = document
        .pointer("/diagnostics/0/message")
        .and_then(Value::as_str)
        .ok_or("missing validation message")?;
    assert_eq!(
        document
            .pointer("/diagnostics/0/code")
            .and_then(Value::as_str),
        Some("original_format_validity"),
        "{document}"
    );
    assert!(
        message.chars().count() <= 400
            && message.contains("check render source \"data.json\": validation failed")
            && !message.contains("invocation_sha256")
            && document
                .pointer("/host_validation/invocation_sha256")
                .and_then(Value::as_str)
                .is_some_and(|s| s.len() == 64)
            && document
                .pointer("/host_validation/artifact/sha256")
                .and_then(Value::as_str)
                .is_some_and(|s| s.len() == 64),
        "{document}"
    );
    check_validation_span(&document, b"{\"a\": 1,, }")?;
    let check_text = |operation, flags: &[&str]| -> Result<(), Box<dyn std::error::Error>> {
        let failed = run(operation, flags)?;
        let stderr = std::str::from_utf8(&failed.stderr)?;
        assert_eq!(failed.status.code(), Some(2), "{stderr}");
        assert!(
            stderr.contains(message)
                && !stderr.contains("invocation_sha256")
                && !stderr.contains("more characters)"),
            "{stderr}"
        );
        Ok(())
    };
    check_text("render", &[])?;
    #[cfg(feature = "watch")]
    check_text("watch", &["--ticks", "1"])?;
    Ok(())
}

fn check_validation_span(document: &Value, bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let id = document
        .pointer("/host_validation/artifact/id")
        .and_then(Value::as_str)
        .ok_or("missing artifact id")?;
    let digest = regen_core::sha256(bytes);
    assert_eq!(
        document.pointer("/host_validation/artifact/sha256"),
        Some(&json!(digest))
    );
    assert_eq!(
        document.pointer("/diagnostics/0/related_ids"),
        Some(&json!([id]))
    );
    assert_eq!(
        document.pointer("/diagnostics/0/spans"),
        Some(&json!([{
            "artifact_id":id, "start":0, "end":bytes.len(), "sha256":digest
        }]))
    );
    Ok(())
}

#[cfg(feature = "evidence-zip")]
#[test]
fn recorded_population_failure_preserves_guidance_and_binding_across_transports()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new(&[]);
    let input = format!("[{}0]", "0,".repeat(1_000_000));
    fs::write(dir.0.join("in.json"), &input)?;
    let cli = Command::new(crate::testing::binary())
        .current_dir(&dir.0)
        .args([
            "normalize",
            "--format",
            "json",
            "--input",
            "in.json",
            "--output",
            "out",
            "--evidence",
            "summary",
            "--json",
        ])
        .invoke()?;
    assert_eq!(cli.status.code(), Some(5));
    assert!(cli.stderr.is_empty() && !dir.0.join("out").exists());
    let mut server = Server::start(None);
    let (bytes, failed) = server.call(
        "regen_convert",
        &json!({
            "from":"json","to":"json","source":{"content":input},"evidence":"summary"
        }),
    );
    assert!(failed);
    let document: Value = serde_json::from_slice(&cli.stdout)?;
    assert_eq!(document, serde_json::from_slice::<Value>(&bytes)?);
    check_validation_span(&document, input.as_bytes())?;
    let message = document
        .pointer("/diagnostics/0/message")
        .and_then(Value::as_str)
        .ok_or("missing message")?;
    assert!(message.contains("--capacity large") && message.contains("--evidence none"));
    assert!(!message.contains("more characters)") && !message.contains("invocation_sha256"));
    Ok(())
}

#[cfg(all(feature = "rst", feature = "markdown"))]
#[test]
fn plain_rst_markup_keeps_the_same_product_on_both_transports()
-> Result<(), Box<dyn std::error::Error>> {
    let source = "Mühle\n=====\n\nRead *time*.\n";
    let dir = Directory::new(&[("in", source.into())]);
    let mut server = Server::start(None);
    for (target, via) in [
        ("commonmark", None),
        ("asciidoc", Some("commonmark")),
        #[cfg(feature = "html-convert")]
        ("html", None),
        #[cfg(all(feature = "html-convert", feature = "xhtml"))]
        ("xhtml", Some("html")),
    ] {
        let mut cli = Command::new(crate::testing::binary());
        cli.current_dir(&dir.0).env_remove("REGEN_EVIDENCE").args([
            "convert",
            "--from",
            "rst",
            "--to",
            target,
            "--input",
            "in",
            "--output",
            "out",
            "--destination",
            "converted",
            "--evidence",
            "none",
            "--json",
        ]);
        let mut args =
            json!({"from":"rst","to":target,"source":{"content":source},"detail":"full"});
        if let Some(hop) = via {
            cli.args(["--via", hop]);
            args["via"] = json!(hop);
        }
        let output = cli.invoke()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        let (bytes, failed) = server.call("regen_convert", &args);
        let reply: Value = serde_json::from_slice(&bytes)?;
        assert!(!failed, "{reply}");
        assert_eq!(
            reply["output"]["content"]
                .as_str()
                .ok_or("product")?
                .as_bytes(),
            dir.read("out/converted")
        );
    }
    Ok(())
}
