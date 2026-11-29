// SPDX-License-Identifier: Apache-2.0
//! The two frontends held together, row by row: the built command line and the
//! built server run the same operation on the same bytes, and the bytes they
//! return are compared. A row is a command, the tool call that states the same
//! request, and where the command leaves its record (standard output, or an
//! installed file). Records are compared in each view; refusals are compared
//! as the failure document `--json` prints. The server runs twice: with the
//! bytes supplied in the request, and started with a root and given paths.
//!
//! What differs by necessity is not a row: the transport's own limits and the
//! refusals of the argument schema exist in the server only (`tests/mcp.rs`).
#![cfg(feature = "mcp")]
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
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
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    next: u64,
}
impl Server {
    fn start(root: Option<&Directory>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_regen"));
        command.arg("mcp");
        if let Some(root) = root {
            command.args(["--root", root.0.to_str().unwrap()]);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let (input, output) = (
            child.stdin.take(),
            BufReader::new(child.stdout.take().unwrap()),
        );
        Self {
            child,
            input,
            output,
            next: 0,
        }
    }
    /// One call of the stateless revision. The bytes of the structured content exactly as sent, and whether the result is an error.
    fn call(&mut self, tool: &str, arguments: &Value) -> (Vec<u8>, bool) {
        self.next += 1;
        let request = json!({"jsonrpc":"2.0","id":self.next,"method":"tools/call","params":{"name":tool,"arguments":arguments,
            "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}});
        let input = self.input.as_mut().unwrap();
        input
            .write_all(&[serde_json::to_vec(&request).unwrap(), b"\n".to_vec()].concat())
            .unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        assert!(
            self.output.read_line(&mut line).unwrap() > 0,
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
impl Drop for Server {
    fn drop(&mut self) {
        drop(self.input.take());
        let _ = self.child.wait();
    }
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
    let ran = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&directory.0)
        .args(&words)
        .output()
        .unwrap();
    let code = ran.status.code().unwrap();
    match row.installed.filter(|_| options.is_empty()) {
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
        ("mapping", b"a: 1".to_vec()),
        ("table", b"a = 1".to_vec()),("input", source.clone()), ("large", large), ("null", null.clone()), ("broken", b"{\"a\":".to_vec()), ("duplicate", duplicate), ("cases/a/input", source.clone()), ("cases/refused/input", null.clone()), ("bad.toml", b"= 1\n".to_vec()),
        #[cfg(feature = "html-convert")]
        ("article", b"# Article\n".to_vec()),
        #[cfg(feature = "html-convert")]
        ("fragment", b"<h1>Article</h1>\n".to_vec()),
        #[cfg(feature = "sysml-json")]
        ("elements", shipped("examples/transformations/inputs/requirements/sysml-json/elements.json")),
        ("cases.json", br#"{"format":"regen.measure-cases/1","title":"json to toml","cases":[{"id":"a","input":"cases/a/input"},{"id":"refused","input":"cases/refused/input"},{"id":"gone","input":"cases/gone/input"}]}"#.to_vec()),
        ("steps.json", br#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"json","input":"input"},{"from":"json","to":"toml"},{"from":"toml","to":"json"}]}"#.to_vec()),
        ("broken-steps.json", br#"{"format":"regen.trace-steps/1","steps":[{"from":"json","to":"toml","input":"input"},{"from":"json","to":"json"}]}"#.to_vec())]);
    let table: Value = serde_json::from_slice::<Value>(
        &Command::new(env!("CARGO_BIN_EXE_regen"))
            .args(["rules", "--from", "json", "--to", "toml"])
            .output()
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
            vec!["formats", "conversions"],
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
    {
        let root = Directory::new(&[(
            "input",
            shipped("examples/transformations/inputs/test-records.csv"),
        )]);
        let mut csv_servers = servers(&root);
        let measure = row(
            "CSV inverse",
            &[
                "measure",
                "--from",
                "csv",
                "--to",
                "jsonl",
                "--input",
                "input",
                "--inverse",
            ],
            Some("regen-metrics.json"),
            "regen_measure",
            json!({"from":"csv","to":"jsonl","source":file("input"),"inverse":true}),
        );
        hold(
            &root,
            &mut csv_servers,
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

    // Conversion and normalization: the output and the format records the command installs are the bytes the tool returns;
    // a run with compact records installs and returns its two unit tables too.
    for (label, command, arguments) in [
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
        (
            "json to jsonl",
            &[
                "convert", "--from", "json", "--to", "jsonl", "--input", "array",
            ],
            json!({"from":"json","to":"jsonl","source":file("array")}),
        ),
        (
            "convert with compact records",
            &[
                "convert",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input",
                "--records",
                "compact",
            ],
            json!({"from":"json","to":"toml","source":file("input"),"records":"compact"}),
        ),
        (
            "normalize",
            &["normalize", "--format", "json", "--input", "input"],
            json!({"from":"json","to":"json","source":file("input")}),
        ),
    ] {
        let output = format!("out-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        assert!(
            Command::new(env!("CARGO_BIN_EXE_regen"))
                .current_dir(&directory.0)
                .args(command)
                .args(["--output", &output])
                .status()
                .unwrap()
                .success(),
            "{label}"
        );
        for (server, rooted) in plain.iter_mut() {
            let stated = if *rooted {
                arguments.clone()
            } else {
                supplied(&arguments, &directory)
            };
            let (summary, error) = server.call("regen_convert", &stated);
            let summary: Value = serde_json::from_slice(&summary).unwrap();
            let name = summary["record"]["output"]["id"].as_str().unwrap();
            assert_eq!(
                (
                    error,
                    summary["record"]["output"]["content"]
                        .as_str()
                        .map(str::as_bytes),
                    summary["record"]["output"]["sha256"].as_str()
                ),
                (
                    false,
                    Some(directory.read(&format!("{output}/{name}")).as_slice()),
                    Some(regen_core::sha256(&directory.read(&format!("{output}/{name}"))).as_str())
                ),
                "{label}"
            );
            let (full, _) = server.call(
                "regen_convert",
                &with(
                    stated.clone(),
                    json!({"detail":"full","max_result_bytes":8 << 20}),
                ),
            );
            assert_eq!(
                summary["cite"]["record"]["sha256"],
                regen_core::sha256(&full),
                "{label}"
            );
            for (member, name) in [
                ("inventory", "format-inventory.json"),
                ("dispositions", "format-dispositions.json"),
                ("provenance", "format-provenance.json"),
                ("source_units", "format-source-units.json"),
                ("output_units", "format-output-units.json"),
            ] {
                // The unit tables exist exactly where the records are compact, in the installed directory and in the tool's record.
                let tabled = directory.0.join(format!("{output}/{name}")).exists();
                assert_eq!(
                    (tabled, summary["record"]["records"].get(member).is_some()),
                    (
                        !member.ends_with("_units") || label.contains("compact"),
                        tabled
                    ),
                    "{label} {member}"
                );
                if !tabled {
                    continue;
                }
                let installed = directory.read(&format!("{output}/{name}"));
                assert_eq!(
                    summary["record"]["records"][member],
                    json!({"id":name,"bytes":installed.len(),"sha256":regen_core::sha256(&installed)}),
                    "{label} {member}"
                );
                let (selected, _) = server.call(
                    "regen_convert",
                    &with(
                        stated.clone(),
                        json!({"select":[member],"max_result_bytes":8 << 20}),
                    ),
                );
                let prefix = format!(
                    "\"selected\":{{\"{member}\":{{\"id\":\"{name}\",\"bytes\":{},\"sha256\":\"{}\",\"record\":",
                    installed.len(),
                    regen_core::sha256(&installed)
                );
                let text = String::from_utf8(selected).unwrap();
                assert!(
                    text.ends_with(&format!(
                        "{prefix}{}}}}}}}",
                        String::from_utf8_lossy(&installed)
                    )),
                    "{label} {member}: the record is returned as the bytes the command installs"
                );
                held.push(format!(
                    "{label} {member} {} {} bytes",
                    if *rooted { "root" } else { "bytes" },
                    installed.len()
                ));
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
        &Command::new(env!("CARGO_BIN_EXE_regen"))
            .arg("capabilities")
            .output()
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
    // A message that quotes its input is bounded where the failure document is formed, the same for both frontends: cut with the
    // number of characters left out, its location kept beside it.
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
                .any(|message| message.contains("more characters)")),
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
        ("json", "broken", 2),
        ("json", "large", 5),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_regen"))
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
fn a_render_refusal_bounds_the_validation_failure_its_message_quotes() {
    // The host's validation failure is a serialized document of over 500 characters; the failure document keeps it whole
    // under `host_validation` and its message within the bound, with the count of what was left out.
    let directory = Directory::new(&[
        ("data.json", b"{\"a\": 1,, }".to_vec()),
        ("page.html", b"<p>{{ a }}</p>\n".to_vec()),
    ]);
    let ran = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&directory.0)
        .args([
            "render",
            "--input",
            "data.json",
            "--template",
            "page.html",
            "--output",
            "out",
            "--json",
        ])
        .output()
        .unwrap();
    let document: Value = serde_json::from_slice(&ran.stdout).unwrap();
    let message = document["diagnostics"][0]["message"].as_str().unwrap();
    assert_eq!(
        document["diagnostics"][0]["code"], "original_format_validity",
        "{document}"
    );
    assert!(
        message.chars().count() <= 400
            && message.contains("more characters)")
            && document["host_validation"]["artifact"]["sha256"].is_string(),
        "{document}"
    );
}
