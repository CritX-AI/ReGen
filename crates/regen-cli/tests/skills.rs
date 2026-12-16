// SPDX-License-Identifier: Apache-2.0
//! The five portable skills, the Logo Studio example's local skill and the
//! agent page `docs/agents/interfaces.md`, held to the built binary.
//!
//! 1. Shape: frontmatter, name, description limit, body budget, the fixed
//!    first and last sections, the handover rule in one wording, no link that
//!    leaves the skill directory, no host syntax, the package's size bound.
//! 2. Interfaces: every row of every `| Operation | Command | Tool |` table
//!    names a command of the capability record and that operation's tool, or
//!    says `None:` with the reason. A command outside `regen` names files of
//!    the source tree and has no tool.
//! 3. Commands: every command of `examples/commands.json` runs with the built
//!    binary and gives the stated exit code, members, text and files.
//! 4. Calls: every call of `examples/calls.json` goes to the built server and
//!    returns the bytes its command printed or installed.
//! 5. The page: its table of operations is the capability record, and each of
//!    its examples gives the same bytes through the command and the tool.
//!
//! `examples/commands.json`, format `regen-skill-commands/1`:
//!
//! ```json
//! {"format": "regen-skill-commands/1",
//!  "commands": [{"id": "trace", "arguments": ["trace", "--from", "json", "--to", "toml", "--input", "examples/transformations/inputs/toml-compatible.json"],
//!                "run_in": ".", "exit": 0, "expect": {"/format": "regen.element-trace/1"}}],
//!  "not_run": {"regen.serve": "it serves a loopback listener until a person presses Enter"}}
//! ```
//!
//! - `stdin` (optional) names a file in the command directory to read on standard input.
//! - `arguments` follow `regen`.
//! - Exactly one of `run_in` and `scratch` says where the command runs.
//!   `run_in` is a directory under the source root; such a command writes
//!   nothing. `scratch` names a new directory the skill's commands of the same
//!   name share, in order; `copy` maps a key to a file under the source root,
//!   copied under that key before the command runs.
//! - `features` (optional) lists the features of `regen-cli` the command needs.
//!   It runs only in a build the capability record says has them all; a
//!   command that names a format of a feature outside the default build lists
//!   that feature.
//! - `expect` maps a JSON pointer to the value the printed record holds there;
//!   `prints` lists text standard output holds; `writes` lists files that exist
//!   afterwards under the scratch directory; at least one of the three.
//! - `record` (optional, with `scratch`) is the installed file a call returns.
//! - `not_run` maps an operation the skill names and no command runs (its id,
//!   or for a command outside `regen` the operation's text) to the reason.
//!
//! `examples/calls.json`, format `regen-skill-calls/1`:
//!
//! ```json
//! {"format": "regen-skill-calls/1",
//!  "calls": [{"id": "rooted-trace", "tool": "regen_trace", "server": "rooted",
//!             "arguments": {"from": "json", "to": "toml", "source": {"file": "examples/transformations/inputs/toml-compatible.json"}, "detail": "full"},
//!             "equals": "trace"}],
//!  "not_called": {}}
//! ```
//!
//! - `server` is `rooted` (started with `--root` on the directory the command
//!   ran in) or `supplied` (started without arguments; each `{"file": PATH}` is
//!   sent as `{"content": TEXT}` read from that directory).
//! - `equals` is the `id` of a command of the same skill. `regen_convert`
//!   returns the output the command installed, byte for byte, and the evidence
//!   companion it installed by length and digest. A command with `record` is
//!   compared with that file, any other with its standard output without the
//!   final newline. `isError` is set exactly when the exit code is 2 or more.
//! - `not_called` maps a tool the skill names and no call here sends to the
//!   reason.
#![cfg(feature = "mcp")]
#[cfg(windows)]
#[path = "support/command_path.rs"]
mod command_path;
#[path = "support/levels.rs"]
mod levels;
#[path = "support/sets.rs"]
mod sets;

use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const SKILLS: [&str; 6] = [
    "regen-convert",
    "regen-diagrams",
    "regen-documentation",
    "regen-adapter-engineering",
    "regen-transformation-verification",
    "regen-logo-studio",
];
const DESCRIPTION_CHARACTERS: usize = 300;
/// 2,500 tokens at four bytes a token, and 200 lines.
const BODY_BYTES: usize = 10_000;
const BODY_LINES: usize = 200;
/// Files admitted in one bundled skill directory.
const PACKAGE_FILES: usize = 64;
const PACKAGE_BYTES: u64 = 2 << 20;
const TABLE: &str = "| Operation | Command | Tool |";
/// The handover rule, in the one wording every skill that names a tool carries.
const HANDOVER: &str = "Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.";
static NEXT: AtomicU64 = AtomicU64::new(0);

fn root() -> PathBuf {
    Path::new(ROOT).canonicalize().unwrap()
}
fn skill_directory(skill: &str) -> PathBuf {
    let base = if skill == "regen-logo-studio" {
        root().join("examples/logo-studio")
    } else {
        root()
    };
    base.join("skills").join(skill)
}
fn regen() -> Command {
    Command::new(env!("CARGO_BIN_EXE_regen"))
}
#[cfg(windows)]
fn run_regen_in(directory: &Path, arguments: &[String]) -> std::process::Output {
    let directory = command_path::windows_command_path(directory);
    regen()
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap()
}
/// A path without `.` and `..`, resolved by name only.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}
/// `SKILL.md` as its frontmatter lines and its body.
fn skill_text(skill: &str) -> (String, String) {
    let text = std::fs::read_to_string(skill_directory(skill).join("SKILL.md")).unwrap();
    let rest = text
        .strip_prefix("---\n")
        .unwrap_or_else(|| panic!("{skill}: SKILL.md starts with frontmatter"));
    let (front, body) = rest
        .split_once("\n---\n")
        .unwrap_or_else(|| panic!("{skill}: the frontmatter is closed"));
    (front.to_owned(), body.to_owned())
}
fn front_value<'a>(front: &'a str, key: &str) -> Option<&'a str> {
    front.lines().find_map(|line| {
        line.strip_prefix(key)
            .and_then(|rest| rest.strip_prefix(": "))
    })
}
fn markdown_files(directory: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut entries: Vec<_> = entries.map(Result::unwrap).collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            markdown_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            out.push(path);
        }
    }
}
fn files(directory: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(directory).unwrap().map(Result::unwrap) {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            out.push(path);
        }
    }
    out
}
fn link_targets(text: &str) -> Vec<&str> {
    text.split("](")
        .skip(1)
        .filter_map(|rest| rest.split_once(')').map(|(target, _)| target))
        .collect()
}
fn code_spans(cell: &str) -> Vec<&str> {
    cell.split('`').skip(1).step_by(2).collect()
}
/// The level-two headings of a body with the lines beneath each, outside fenced blocks.
fn sections(body: &str) -> Vec<(&str, Vec<&str>)> {
    let (mut out, mut fenced): (Vec<(&str, Vec<&str>)>, bool) = (Vec::new(), false);
    for line in body.lines() {
        if line.starts_with("```") {
            fenced = !fenced;
        }
        if let Some(heading) = line.strip_prefix("## ").filter(|_| !fenced) {
            out.push((heading, Vec::new()));
        } else if let Some((_, lines)) = out.last_mut() {
            lines.push(line);
        }
    }
    out
}
/// The cells of a Markdown table row, with `\|` kept inside its cell.
fn cells(row: &str) -> Vec<String> {
    let inner = row.trim().trim_start_matches('|').trim_end_matches('|');
    let (mut out, mut cell, mut escaped) = (Vec::new(), String::new(), false);
    for character in inner.chars() {
        match character {
            '|' if !escaped => {
                out.push(cell.trim().replace("\\|", "|"));
                cell = String::new();
            }
            _ => cell.push(character),
        }
        escaped = character == '\\';
    }
    out.push(cell.trim().replace("\\|", "|"));
    out
}

/// One operation of the capability record.
#[derive(Debug)]
struct Capability {
    id: String,
    commands: Vec<Vec<String>>,
    tool: Option<String>,
    available: bool,
    requires: Option<String>,
}
fn record() -> Value {
    let output = regen().arg("capabilities").output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}
/// "regen a|b --c" lists "regen a --c" and "regen b --c".
fn alternatives(command: &str) -> Vec<Vec<String>> {
    let words: Vec<&str> = command.split(' ').collect();
    words[1]
        .split('|')
        .map(|name| {
            [words[0], name]
                .into_iter()
                .chain(words[2..].iter().copied())
                .map(str::to_owned)
                .collect()
        })
        .collect()
}
fn capabilities(record: &Value) -> Vec<Capability> {
    record["operations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| Capability {
            id: row["id"].as_str().unwrap().to_owned(),
            commands: alternatives(row["cli"].as_str().unwrap()),
            tool: row["mcp"].as_str().map(str::to_owned),
            available: row["available"] != false,
            requires: row["requires"]
                .as_str()
                .map(|requires| requires.trim_start_matches("feature ").to_owned()),
        })
        .collect()
}
/// The operation a command line belongs to: of the record's commands whose name it starts with and whose every
/// further word it holds, the longest.
fn operation_of<'a>(capabilities: &'a [Capability], line: &str) -> Option<&'a Capability> {
    let words: Vec<&str> = line.split_whitespace().collect();
    capabilities
        .iter()
        .flat_map(|capability| {
            capability
                .commands
                .iter()
                .map(move |command| (capability, command))
        })
        .filter(|(_, command)| {
            words.len() >= 2
                && words[..2] == [command[0].as_str(), command[1].as_str()]
                && command[2..]
                    .iter()
                    .all(|word| words.contains(&word.as_str()))
        })
        .max_by_key(|(_, command)| command.len())
        .map(|(capability, _)| capability)
}

/// What the Interfaces tables of one skill name.
#[derive(Debug, Default)]
struct Named {
    operations: BTreeSet<String>,
    outside: BTreeSet<String>,
    tools: BTreeSet<String>,
    rows: usize,
}
fn interfaces(skill: &str, capabilities: &[Capability]) -> Named {
    let directory = skill_directory(skill);
    let mut files = vec![directory.join("SKILL.md")];
    markdown_files(&directory.join("references"), &mut files);
    let mut out = Named::default();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let place = file.strip_prefix(root()).unwrap().display().to_string();
        let (mut lines, mut tables) = (text.lines(), 0);
        while let Some(line) = lines.next() {
            if line.trim() != TABLE {
                continue;
            }
            tables += 1;
            let rows: Vec<&str> = lines
                .by_ref()
                .skip(1)
                .take_while(|row| row.starts_with('|'))
                .collect();
            assert!(!rows.is_empty(), "{place}: an Interfaces table has rows");
            for row in rows {
                out.rows += 1;
                let [operation, command, tool] = <[String; 3]>::try_from(cells(row))
                    .unwrap_or_else(|_| panic!("{place}: a row has three cells: {row}"));
                assert!(!operation.is_empty(), "{place}: {row}");
                let &[line] = code_spans(&command).as_slice() else {
                    panic!("{place}: a row names one command: {row}")
                };
                if !line.starts_with("regen ") {
                    // A command outside regen: no tool reaches it, and the files it names are in the source tree.
                    assert!(
                        tool.starts_with("None: "),
                        "{place}: a command outside regen has no tool and says why: {row}"
                    );
                    for word in line.split_whitespace().filter(|word| {
                        ["examples/", "crates/", "scripts/", "skills/", "docs/"]
                            .iter()
                            .any(|prefix| word.starts_with(prefix))
                    }) {
                        assert!(
                            root().join(word).exists(),
                            "{place}: {word} is no file of the source tree"
                        );
                    }
                    out.outside.insert(operation.clone());
                    continue;
                }
                let capability = operation_of(capabilities, line).unwrap_or_else(|| {
                    panic!("{place}: {line} is no command of the capability record")
                });
                out.operations.insert(capability.id.clone());
                if let Some(reason) = tool.strip_prefix("None: ") {
                    assert!(
                        !reason.is_empty() && capability.tool.is_none(),
                        "{place}: {} has the tool {:?}: {row}",
                        capability.id,
                        capability.tool
                    );
                    continue;
                }
                let tools: Vec<&str> = code_spans(&tool)
                    .into_iter()
                    .filter(|span| span.starts_with("regen_"))
                    .collect();
                assert!(
                    !tools.is_empty(),
                    "{place}: a row names a tool or says None: {row}"
                );
                for name in tools {
                    assert_eq!(
                        capability.tool.as_deref(),
                        Some(name),
                        "{place}: {name} is not the tool of {}",
                        capability.id
                    );
                    out.tools.insert(name.to_owned());
                }
            }
        }
        if file.ends_with("SKILL.md") {
            assert_eq!(tables, 1, "{place}: one Interfaces table");
        }
    }
    out
}

/// 1. Shape.
#[test]
fn each_skill_has_the_shape_a_host_can_load() {
    let capabilities = capabilities(&record());
    for skill in SKILLS {
        let directory = skill_directory(skill);
        let (front, body) = skill_text(skill);
        assert_eq!(
            front_value(&front, "name"),
            Some(skill),
            "{skill}: the name is the directory's"
        );
        assert_eq!(
            front_value(&front, "license"),
            Some("Apache-2.0"),
            "{skill}"
        );
        let description =
            front_value(&front, "description").unwrap_or_else(|| panic!("{skill}: a description"));
        assert!(
            description.chars().count() <= DESCRIPTION_CHARACTERS
                && description.contains("Use for \""),
            "{skill}: the description says what the skill is for, then the phrases a user says, in at most 300 characters ({})",
            description.chars().count()
        );
        assert!(
            body.len() < BODY_BYTES && body.lines().count() < BODY_LINES,
            "{skill}: the body has {} bytes and {} lines",
            body.len(),
            body.lines().count()
        );
        // What must survive a cut comes first; the siblings come last.
        let parts = sections(&body);
        let headings: Vec<&str> = parts.iter().map(|(heading, _)| *heading).collect();
        assert_eq!(
            headings.get(..2),
            Some(&["Interfaces", "Fail closed"][..]),
            "{skill}: {headings:?}"
        );
        let (last, related) = parts.last().unwrap();
        assert_eq!(*last, "Related skills", "{skill}");
        let related: Vec<&str> = related
            .iter()
            .copied()
            .filter(|line| !line.trim().is_empty())
            .collect();
        assert!(
            (1..=3).contains(&related.len()),
            "{skill}: {} related lines",
            related.len()
        );
        for line in &related {
            assert!(
                line.starts_with("- `")
                    && line
                        .rsplit(' ')
                        .next()
                        .is_some_and(|address| address.starts_with("https://")),
                "{skill}: a related line names a skill, the reason and the public address: {line}"
            );
            assert!(
                !code_spans(line).contains(&skill),
                "{skill}: a skill does not relate to itself"
            );
        }
        if !interfaces(skill, &capabilities).tools.is_empty() {
            assert!(
                body.contains(HANDOVER),
                "{skill}: the handover rule has one wording in every skill that names a tool"
            );
        }
        let mut markdown = Vec::new();
        markdown_files(&directory, &mut markdown);
        for file in &markdown {
            let text = std::fs::read_to_string(file).unwrap();
            for host in [
                "/skill:",
                "$ARGUMENTS",
                "allowed-tools",
                "mcp__",
                "WTFPL",
                "ReGen 1.",
            ] {
                assert!(!text.contains(host), "{}: {host:?}", file.display());
            }
            for target in link_targets(&text) {
                if target.starts_with("https://") || target.starts_with('#') {
                    continue;
                }
                let resolved = lexical(
                    &file
                        .parent()
                        .unwrap()
                        .join(target.split('#').next().unwrap()),
                );
                assert!(
                    resolved.starts_with(&directory) && resolved.exists(),
                    "{}: the link {target} leaves the skill directory or names no file",
                    file.display()
                );
            }
        }
        // A reference the body names is there.
        for named in body
            .split(['`', '(', ')', ' ', ',', ';'])
            .filter(|word| word.starts_with("references/"))
        {
            assert!(
                directory.join(named.trim_end_matches('.')).is_file(),
                "{skill}: {named} is named and absent"
            );
        }
        for example in ["commands.json", "calls.json"] {
            assert!(
                directory.join("examples").join(example).is_file(),
                "{skill}: examples/{example}"
            );
        }
        // The package carries the whole directory within its bounds.
        let all = files(&directory);
        let bytes: u64 = all.iter().map(|file| file.metadata().unwrap().len()).sum();
        assert!(
            all.len() <= PACKAGE_FILES && bytes <= PACKAGE_BYTES,
            "{skill}: {} files, {bytes} bytes",
            all.len()
        );
    }
}

/// 2. Interfaces.
#[test]
fn every_interfaces_row_is_in_the_capability_record() {
    let capabilities = capabilities(&record());
    let (mut rows, mut operations, mut tools) = (0, BTreeSet::new(), BTreeSet::new());
    for skill in SKILLS {
        let named = interfaces(skill, &capabilities);
        assert!(
            !named.operations.is_empty() || !named.outside.is_empty(),
            "{skill} names no operation"
        );
        rows += named.rows;
        operations.extend(named.operations);
        tools.extend(named.tools);
    }
    println!(
        "skills: {rows} Interfaces rows name {} operations of {} and {} tools",
        operations.len(),
        capabilities.len(),
        tools.len()
    );
    // Every tool of the server, and the command of every operation a tool reaches, has a home in a skill.
    for capability in capabilities
        .iter()
        .filter(|capability| capability.tool.is_some())
    {
        assert!(
            operations.contains(&capability.id),
            "{} has a tool and no skill names it",
            capability.id
        );
    }
}

fn document(skill: &str, name: &str, format: &str) -> Value {
    let path = skill_directory(skill).join("examples").join(name);
    let document: Value = serde_json::from_slice(&std::fs::read(&path).unwrap())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    assert_eq!(document["format"], format, "{}", path.display());
    document
}
fn only(object: &Value, allowed: &[&str], place: &str) {
    for name in object
        .as_object()
        .unwrap_or_else(|| panic!("{place}: an object"))
        .keys()
    {
        assert!(
            allowed.contains(&name.as_str()),
            "{place}: unknown member {name}"
        );
    }
}
fn texts(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}
/// The features of the default build, from the manifest of `regen-cli`.
fn default_features() -> BTreeSet<&'static str> {
    let graph: BTreeMap<_, _> = include_str!("../Cargo.toml")
        .lines()
        .filter_map(|line| line.split_once(" = ["))
        .filter_map(|(key, list)| Some((key, list.strip_suffix(']')?)))
        .collect();
    let mut pending = vec!["default"];
    let mut features = BTreeSet::new();
    while let Some(key) = pending.pop() {
        if let Some(list) = graph.get(key) {
            for name in list.split(',').map(|name| name.trim().trim_matches('"')) {
                if graph.contains_key(name) && features.insert(name) {
                    pending.push(name);
                }
            }
        }
    }
    features
}

/// The options table covers all format names. The build names the enabling feature for
/// unreadable formats; readable ones have a profile instead of a `requires` member.
fn format_features(record: &Value) -> BTreeMap<&str, (&str, bool)> {
    let page = include_str!("../../../skills/regen-convert/references/options.md");
    let rows = page
        .lines()
        .skip_while(|line| !line.starts_with("| Name | Feature |"))
        .skip(2);
    let mut features = BTreeMap::new();
    for row in rows.take_while(|line| line.starts_with('|')) {
        let mut columns = row.trim_matches('|').split('|').map(str::trim);
        let names = columns.next().unwrap_or_default();
        let feature = columns.next().unwrap_or_default().trim_matches('`');
        let default = columns.next().unwrap_or_default() == "Yes";
        for name in code_spans(names) {
            assert!(
                features.insert(name, (feature, default)).is_none(),
                "duplicate format: {name}"
            );
        }
    }
    // The SQL preview keeps the default capability listing unchanged.
    if !cfg!(feature = "sql") {
        features.retain(|_, (feature, _)| *feature != "sql");
    }
    let formats = record
        .get("formats")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    assert_eq!(formats.clone().count(), features.len());
    let defaults = default_features();
    let built = record.get("features").map(texts).unwrap_or_default();
    let default_build = built.iter().all(|feature| defaults.contains(feature))
        && include_str!("../Cargo.toml")
            .lines()
            .find_map(|line| line.strip_prefix("default = ["))
            .is_some_and(|line| {
                line.trim_end_matches(']')
                    .split(',')
                    .all(|feature| built.contains(&feature.trim().trim_matches('"')))
            });
    formats
        .map(|format| {
            let name = format
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let documented = features.get(name).copied();
            assert!(documented.is_some(), "options table omits {name}");
            let (feature, default) = documented.unwrap_or_default();
            if default_build {
                assert_eq!(
                    Some(default),
                    format.get("read").and_then(Value::as_bool),
                    "{name}"
                );
            }
            let required = format
                .get("requires")
                .and_then(Value::as_str)
                .and_then(|s| s.strip_prefix("feature "))
                .unwrap_or(feature);
            assert_eq!(required, feature, "{name}");
            (name, (required, default))
        })
        .collect()
}

/// A directory the commands of a skill write under, removed at the end.
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-skills-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A command that ran: standard output without its final newline, the exit code, the directory, its arguments and the installed record.
struct Ran {
    stdout: Vec<u8>,
    exit: i32,
    directory: PathBuf,
    arguments: Vec<String>,
    record: Option<String>,
}
/// The outcome of a skill's commands: each one that ran, or `None` where this build lacks what it needs.
struct Commands {
    ran: BTreeMap<String, Option<Ran>>,
    _scratch: BTreeMap<String, Scratch>,
}

const CAN_UNPACK: bool = cfg!(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple"
));

/// Compare the unpacked files with individual reads. Where unpack is unavailable,
/// use the reads to supply the same files to the subsequent inventory command.
fn read_example_members(
    directory: &Path,
    arguments: &[String],
    writes: &[&str],
) -> std::io::Result<()> {
    let [_, _, archive, flag, destination] = arguments else {
        return Err(std::io::Error::other(
            "expected evidence unpack FILE --output DIR",
        ));
    };
    assert_eq!(flag, "--output");
    if !CAN_UNPACK {
        assert!(!directory.join(destination).try_exists()?);
    }
    for written in writes {
        let member = written
            .strip_prefix(destination.as_str())
            .and_then(|path| path.strip_prefix('/'))
            .ok_or_else(|| std::io::Error::other(format!("{written} is outside {destination}")))?;
        let read = regen()
            .current_dir(directory)
            .args(["evidence", "read", archive, member])
            .output()?;
        assert!(
            read.status.success(),
            "{member}: {}",
            String::from_utf8_lossy(&read.stderr)
        );
        assert!(read.stderr.is_empty(), "{member}");
        let path = directory.join(written);
        if CAN_UNPACK {
            assert!(
                std::fs::read(path)? == read.stdout,
                "{member}: unpack and read differ"
            );
        } else {
            std::fs::create_dir_all(
                path.parent()
                    .ok_or_else(|| std::io::Error::other("missing output parent"))?,
            )?;
            std::fs::write(path, read.stdout)?;
        }
    }
    Ok(())
}

/// 3. Run every command of one skill.
fn run_commands(
    skill: &str,
    capabilities: &[Capability],
    record: &Value,
) -> std::io::Result<Commands> {
    let document = document(skill, "commands.json", "regen-skill-commands/1");
    only(&document, &["format", "commands", "not_run"], skill);
    let named = interfaces(skill, capabilities);
    let built: Vec<&str> = texts(&record["features"]);
    let format_features = format_features(record);
    let (mut ran, mut scratch, mut exercised) = (
        BTreeMap::new(),
        BTreeMap::<String, Scratch>::new(),
        BTreeSet::new(),
    );
    for command in document["commands"].as_array().unwrap() {
        let id = command["id"].as_str().unwrap();
        let place = format!("{skill} command {id}");
        only(
            command,
            &[
                "id",
                "arguments",
                "run_in",
                "stdin",
                "scratch",
                "copy",
                "features",
                "exit",
                "expect",
                "prints",
                "writes",
                "record",
            ],
            &place,
        );
        assert!(!ran.contains_key(id), "{place}: the id is used twice");
        let arguments: Vec<String> = texts(&command["arguments"])
            .into_iter()
            .map(str::to_owned)
            .collect();
        let line = format!("regen {}", arguments.join(" "));
        let capability = operation_of(capabilities, &line)
            .unwrap_or_else(|| panic!("{place}: {line} is no command of the capability record"));
        assert!(
            named.operations.contains(&capability.id),
            "{place}: the skill's Interfaces do not name {}",
            capability.id
        );
        exercised.insert(capability.id.clone());
        let features: Vec<&str> = texts(&command["features"]);
        // A format outside the default build is named with its feature.
        for (at, word) in arguments.iter().enumerate() {
            if !["--from", "--to", "--format", "--via"].contains(&word.as_str()) {
                continue;
            }
            if let Some((feature, default)) = arguments
                .get(at + 1)
                .and_then(|name| format_features.get(name.as_str()))
            {
                assert!(
                    *default || features.contains(feature),
                    "{place}: names a format of the feature {feature}, outside the default build, and does not list it"
                );
            }
        }
        if let Some(requires) = capability.requires.as_deref() {
            assert!(
                features.contains(&requires),
                "{place}: {} needs the feature {requires}",
                capability.id
            );
        }
        if !capability.available || !features.iter().all(|feature| built.contains(feature)) {
            println!("{place}: skipped, this build lacks {features:?}");
            ran.insert(id.to_owned(), None);
            continue;
        }
        assert!(
            command["run_in"].is_string() != command["scratch"].is_string(),
            "{place}: exactly one of run_in and scratch"
        );
        assert!(
            command["copy"].is_null() || command["scratch"].is_string(),
            "{place}: copy fills a scratch directory"
        );
        let directory = match command["scratch"].as_str() {
            Some(name) => {
                let directory = scratch
                    .entry(name.to_owned())
                    .or_insert_with(Scratch::new)
                    .0
                    .clone();
                for (key, source) in command["copy"].as_object().into_iter().flatten() {
                    let target = directory.join(key);
                    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
                    std::fs::copy(root().join(source.as_str().unwrap()), target)
                        .unwrap_or_else(|error| panic!("{place}: {source}: {error}"));
                }
                directory
            }
            None => {
                let directory = lexical(&root().join(command["run_in"].as_str().unwrap()));
                assert!(
                    directory.starts_with(root()) && directory.is_dir(),
                    "{place}: run_in is a directory under the source root"
                );
                directory
            }
        };
        if skill == "regen-adapter-engineering" && id == "set" {
            let recipe =
                include_str!("../../../skills/regen-adapter-engineering/examples/worked.md")
                    .split_once("## The frozen set")
                    .and_then(|(_, section)| section.split_once("```sh\n"))
                    .and_then(|(_, block)| block.split_once("\n```"))
                    .map_or("", |(commands, _)| commands);
            let recipe = recipe.replace("\\\n", " ");
            let mut steps = recipe.lines();
            let copy: Vec<_> = steps
                .next()
                .unwrap_or_default()
                .split_whitespace()
                .collect();
            assert!(
                matches!(copy.as_slice(), ["cp", _, _]),
                "{place}: copy the manifest first"
            );
            if let ["cp", source, dest] = copy.as_slice() {
                for path in [source, dest] {
                    assert!(
                        Path::new(path)
                            .components()
                            .all(|c| matches!(c, Component::Normal(_)))
                    );
                }
                assert!(std::fs::copy(directory.join(source), directory.join(dest)).is_ok());
            }
            assert!(
                steps
                    .next()
                    .unwrap_or_default()
                    .split_whitespace()
                    .eq(line.split_whitespace())
            );
            assert_eq!(steps.next(), None);
        }
        let mut process = regen();
        #[cfg(windows)]
        let command_path = command_path::windows_command_path(&directory);
        #[cfg(windows)]
        let working = command_path.as_ref();
        #[cfg(not(windows))]
        let working = directory.as_path();
        process.current_dir(working);
        if let Some(path) = command["stdin"].as_str() {
            process.stdin(std::fs::File::open(directory.join(path))?);
        }
        let output = process.args(&arguments).output()?;
        let exit = output
            .status
            .code()
            .ok_or_else(|| std::io::Error::other(format!("{place}: no exit code")))?;
        let mut stdout = output.stdout;
        let expected = command
            .get("exit")
            .and_then(Value::as_i64)
            .ok_or_else(|| std::io::Error::other(format!("{place}: missing exit code")))?;
        let unpack = capability.id == "regen.evidence-unpack" && expected == 0;
        assert_eq!(
            i64::from(exit),
            if unpack && !CAN_UNPACK { 3 } else { expected },
            "{place}: {}{}",
            String::from_utf8_lossy(stdout.get(..600).unwrap_or(&stdout)),
            String::from_utf8_lossy(&output.stderr)
        );
        if unpack && !CAN_UNPACK {
            assert!(stdout.is_empty(), "{place}");
            assert!(
                output.stderr.starts_with(b"regen: unpack_unavailable: "),
                "{place}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        if stdout.last() == Some(&b'\n') {
            stdout.pop();
        }
        let (expect, prints, writes) = (
            command["expect"].as_object(),
            texts(&command["prints"]),
            texts(&command["writes"]),
        );
        assert!(
            expect.is_some_and(|expect| !expect.is_empty())
                || !prints.is_empty()
                || !writes.is_empty(),
            "{place}: says what the command gives"
        );
        if let Some(expected) = expect {
            let printed: Value = serde_json::from_slice(&stdout)
                .unwrap_or_else(|_| panic!("{place}: prints a record"));
            for (pointer, value) in expected {
                assert_eq!(printed.pointer(pointer), Some(value), "{place}: {pointer}");
            }
        }
        let text = String::from_utf8_lossy(&stdout);
        for part in prints {
            assert!(text.contains(part), "{place}: prints {part:?}: {text}");
        }
        assert!(
            writes.is_empty() || command["scratch"].is_string(),
            "{place}: only a command in a scratch directory writes"
        );
        if unpack {
            read_example_members(working, &arguments, &writes)?;
        }
        for written in &writes {
            assert!(
                directory.join(written).exists(),
                "{place}: {written} was not written"
            );
        }
        // Every measuring example runs at the three levels too and delivers the same product at each.
        if levels::measuring(&arguments) {
            let replays = Scratch::new();
            let stdin = command
                .get("stdin")
                .and_then(Value::as_str)
                .map(|path| directory.join(path));
            levels::replay(
                Path::new(env!("CARGO_BIN_EXE_regen")),
                working,
                &arguments,
                stdin.as_deref(),
                &replays.0,
                i32::try_from(expected).ok(),
            )
            .map_err(|error| std::io::Error::other(format!("{place}: {error}")))?;
        }
        let installed = command["record"].as_str().map(str::to_owned);
        assert!(
            installed
                .as_ref()
                .is_none_or(|file| directory.join(file).is_file()),
            "{place}: the record is installed"
        );
        ran.insert(
            id.to_owned(),
            Some(Ran {
                stdout,
                exit,
                directory,
                arguments,
                record: installed,
            }),
        );
    }
    // Every operation the skill names is run here or has its reason.
    let not_run = document["not_run"]
        .as_object()
        .unwrap_or_else(|| panic!("{skill}: not_run"));
    for (operation, reason) in not_run {
        assert!(
            (named.operations.contains(operation) || named.outside.contains(operation))
                && !exercised.contains(operation)
                && reason.as_str().is_some_and(|reason| !reason.is_empty()),
            "{skill}: not_run {operation} is named, not run, and has a reason"
        );
    }
    for operation in named.operations.iter().chain(&named.outside) {
        assert!(
            exercised.contains(operation) || not_run.contains_key(operation),
            "{skill}: {operation} is named and neither run nor listed in not_run"
        );
    }
    Ok(Commands {
        ran,
        _scratch: scratch,
    })
}

/// Every measuring command a skill's pages show is one of its listed commands, which run at the three levels.
#[test]
fn every_measuring_command_a_skill_shows_is_listed() -> std::io::Result<()> {
    let mut shown = 0;
    for skill in SKILLS {
        let document = document(skill, "commands.json", "regen-skill-commands/1");
        let listed: Vec<Vec<&str>> = document
            .get("commands")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|command| texts(command.get("arguments").unwrap_or(&Value::Null)))
            .collect();
        let mut pages = Vec::new();
        markdown_files(&skill_directory(skill), &mut pages);
        for page in pages {
            let text = std::fs::read_to_string(&page)?;
            for (_, block) in blocks(&text).iter().filter(|(info, _)| *info == "sh") {
                for arguments in levels::commands(block) {
                    assert!(
                        listed.iter().any(|words| words.iter().eq(arguments.iter())),
                        "{}: regen {} is not a listed command",
                        page.display(),
                        arguments.join(" ")
                    );
                    shown += 1;
                }
            }
        }
    }
    assert!(shown > 0, "the skills show measuring commands");
    Ok(())
}

/// The server of one start mode.
struct Server {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    next: u64,
}
impl Server {
    fn start(root: Option<&Path>) -> Self {
        let mut command = regen();
        command.arg("mcp");
        if let Some(root) = root {
            command.arg("--root").arg(root);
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
    /// One call of the stateless revision: the bytes of the structured content, and whether the result is an error.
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
        let text = answer["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{tool}: {}", &line[..line.len().min(400)]));
        (
            text.as_bytes().to_vec(),
            answer["result"]["isError"].as_bool().unwrap(),
        )
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        drop(self.input.take());
        let _ = self.child.wait();
    }
}
/// The servers of a run: one given bytes, and one for each root a call names.
#[derive(Default)]
struct Servers {
    supplied: Option<Server>,
    rooted: BTreeMap<PathBuf, Server>,
}
impl Servers {
    fn get(&mut self, root: Option<&Path>) -> &mut Server {
        match root {
            None => self.supplied.get_or_insert_with(|| Server::start(None)),
            Some(root) => self
                .rooted
                .entry(root.to_owned())
                .or_insert_with(|| Server::start(Some(root))),
        }
    }
}
/// The arguments with every named file replaced by its text, for a server that has no root.
fn supplied(arguments: &Value, directory: &Path) -> Value {
    match arguments {
        Value::Object(members)
            if members.len() == 1 && members.get("file").is_some_and(Value::is_string) =>
        {
            json!({"content": std::fs::read_to_string(directory.join(members["file"].as_str().unwrap())).unwrap()})
        }
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(name, member)| (name.clone(), supplied(member, directory)))
                .collect::<Map<String, Value>>(),
        ),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| supplied(item, directory)).collect())
        }
        other => other.clone(),
    }
}
fn option<'a>(arguments: &'a [String], flag: &str) -> Option<&'a str> {
    arguments
        .iter()
        .position(|word| word == flag)
        .and_then(|at| arguments.get(at + 1))
        .map(String::as_str)
}
/// Hold a tool's answer to the command it states: the output and the format records `regen convert` installed, or
/// the bytes the command printed or installed. A refusal is an error result exactly where the command exits 2 or more.
fn hold(place: &str, tool: &str, (returned, error): (Vec<u8>, bool), command: &Ran) {
    assert_eq!(
        error,
        command.exit >= 2,
        "{place}: isError is exactly an exit of 2 or more: {}",
        String::from_utf8_lossy(&returned[..returned.len().min(600)])
    );
    if tool == "regen_convert" && !error {
        let returned: Value = serde_json::from_slice(&returned).unwrap();
        let record = if returned["format"] == "regen.view/1" {
            &returned["record"]
        } else {
            &returned
        };
        let output = command.directory.join(
            option(&command.arguments, "--output")
                .unwrap_or_else(|| panic!("{place}: the command installs")),
        );
        let content = record["output"]["content"]
            .as_str()
            .map(|text| text.as_bytes().to_vec())
            .unwrap_or_else(|| panic!("{place}: the output is text"));
        assert_eq!(
            content,
            std::fs::read(output.join(record["output"]["id"].as_str().unwrap())).unwrap(),
            "{place}: the output is the installed result"
        );
        // The evidence the call kept is the evidence the command installed: no companion at `none`, the
        // installed file's length and digest at `summary` and `complete`.
        let mut installed: Vec<String> = std::fs::read_dir(&output)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|name| name.starts_with("regen-"))
                    .collect()
            })
            .unwrap_or_default();
        installed.sort();
        let companion = record.pointer("/evidence/companion");
        let name = companion
            .and_then(|companion| companion.get("id"))
            .and_then(Value::as_str);
        assert_eq!(
            installed,
            name.map(str::to_owned).into_iter().collect::<Vec<_>>(),
            "{place}: the companion is the one the command installed"
        );
        if let Some(name) = name {
            let installed = std::fs::read(output.join(name)).unwrap_or_default();
            assert_eq!(
                (
                    companion
                        .and_then(|kept| kept.get("bytes"))
                        .and_then(Value::as_u64),
                    companion
                        .and_then(|kept| kept.get("sha256"))
                        .and_then(Value::as_str)
                ),
                (
                    u64::try_from(installed.len()).ok(),
                    Some(regen_core::sha256(&installed).as_str())
                ),
                "{place}: {name} is the installed file"
            );
        }
        return;
    }
    let expected = match &command.record {
        // A set's reply is the installed set and every member's installed result, in the set's order.
        Some(file) if tool == "regen_measure_set" && !error => {
            sets::measured_set(&command.directory.join(file)).unwrap_or_default()
        }
        Some(file) => std::fs::read(command.directory.join(file)).unwrap(),
        None => command.stdout.clone(),
    };
    assert!(
        returned == expected,
        "{place}: the command gave {} bytes and the tool {}\n{}\n{}",
        expected.len(),
        returned.len(),
        String::from_utf8_lossy(&expected[..expected.len().min(600)]),
        String::from_utf8_lossy(&returned[..returned.len().min(600)])
    );
}

/// Run each example once, checking both the command and its matching calls.
#[test]
fn every_listed_call_returns_the_bytes_of_its_command() -> std::io::Result<()> {
    let record = record();
    let capabilities = capabilities(&record);
    let (mut servers, mut total) = (Servers::default(), 0);
    let (mut ran, mut skipped) = (0, 0);
    for skill in SKILLS {
        let named = interfaces(skill, &capabilities);
        let commands = run_commands(skill, &capabilities, &record)?;
        ran += commands.ran.values().flatten().count();
        skipped += commands.ran.values().filter(|ran| ran.is_none()).count();
        let document = document(skill, "calls.json", "regen-skill-calls/1");
        only(&document, &["format", "calls", "not_called"], skill);
        let (mut exercised, mut ids) = (BTreeSet::new(), BTreeSet::new());
        for call in document["calls"].as_array().unwrap() {
            let id = call["id"].as_str().unwrap();
            let place = format!("{skill} call {id}");
            only(
                call,
                &["id", "tool", "server", "arguments", "equals"],
                &place,
            );
            assert!(ids.insert(id.to_owned()), "{place}: the id is used twice");
            let tool = call["tool"].as_str().unwrap();
            assert!(
                named.tools.contains(tool),
                "{place}: the skill's Interfaces do not name {tool}"
            );
            exercised.insert(tool.to_owned());
            let equals = call["equals"].as_str().unwrap();
            let Some(command) = commands
                .ran
                .get(equals)
                .unwrap_or_else(|| panic!("{place}: no command {equals}"))
            else {
                println!("{place}: skipped with its command");
                continue;
            };
            // The command's operation is the tool's.
            let line = format!("regen {}", command.arguments.join(" "));
            assert_eq!(
                operation_of(&capabilities, &line)
                    .and_then(|capability| capability.tool.as_deref()),
                Some(tool),
                "{place}: {equals} is not an operation of {tool}"
            );
            let answer = match call["server"].as_str() {
                Some("rooted") => servers
                    .get(Some(&command.directory))
                    .call(tool, &call["arguments"]),
                Some("supplied") => servers
                    .get(None)
                    .call(tool, &supplied(&call["arguments"], &command.directory)),
                other => panic!("{place}: server {other:?}"),
            };
            hold(&place, tool, answer, command);
            total += 1;
        }
        // Every tool the skill names is called here or has its reason.
        let not_called = document["not_called"]
            .as_object()
            .unwrap_or_else(|| panic!("{skill}: not_called"));
        for (tool, reason) in not_called {
            assert!(
                named.tools.contains(tool)
                    && !exercised.contains(tool)
                    && reason.as_str().is_some_and(|reason| !reason.is_empty()),
                "{skill}: not_called {tool} is named, not called, and has a reason"
            );
        }
        for tool in &named.tools {
            assert!(
                exercised.contains(tool) || not_called.contains_key(tool),
                "{skill}: {tool} is named and neither called nor listed in not_called"
            );
        }
    }
    println!("skills: {ran} commands ran, {skipped} skipped for a feature this build lacks");
    assert!(ran >= 30, "{ran}");
    println!("skills: {total} calls returned the bytes of their command");
    assert!(total >= 15, "{total}");
    Ok(())
}

/// The page's table of operations, as the capability record states it: one row an operation, in its order.
fn operations_table(record: &Value) -> String {
    let code = |text: &str| format!("`{}`", text.replace('|', "\\|"));
    let mut table = String::from(
        "| Operation | Class | Command | Tool | Records |\n| --- | --- | --- | --- | --- |\n",
    );
    for operation in record["operations"].as_array().unwrap() {
        let records: Vec<String> = texts(&operation["records"]).into_iter().map(code).collect();
        table.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            code(operation["id"].as_str().unwrap()),
            operation["class"].as_str().unwrap(),
            code(operation["cli"].as_str().unwrap()),
            operation["mcp"]
                .as_str()
                .map_or_else(|| "None".to_owned(), code),
            if records.is_empty() {
                "None".to_owned()
            } else {
                records.join(", ")
            }
        ));
    }
    table
}
/// The text of a page under one level-two heading.
fn section<'a>(page: &'a str, heading: &str) -> &'a str {
    let start = page
        .find(&format!("\n## {heading}\n"))
        .unwrap_or_else(|| panic!("the page has a section {heading}"));
    let rest = &page[start + heading.len() + 5..];
    rest.find("\n## ").map_or(rest, |end| &rest[..end])
}
/// The fenced blocks of a text: info string and content.
fn blocks(text: &str) -> Vec<(&str, String)> {
    let (mut out, mut open) = (Vec::<(&str, String)>::new(), None::<(&str, String)>);
    for line in text.lines() {
        match (&mut open, line.strip_prefix("```")) {
            (None, Some(info)) => open = Some((info, String::new())),
            (Some(_), Some("")) => out.push(open.take().unwrap()),
            (Some((_, content)), _) => {
                content.push_str(line);
                content.push('\n');
            }
            (None, None) => {}
        }
    }
    out
}
/// `expected` is part of `actual`: each member it states, at any depth, holds the same value there.
fn within(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::Object(members), Value::Object(found)) => members
            .iter()
            .all(|(name, member)| found.get(name).is_some_and(|value| within(member, value))),
        _ => expected == actual,
    }
}

/// 5. The page.
#[test]
fn the_interfaces_page_is_the_capability_record_and_its_examples_run_both_ways() {
    let record = record();
    let page = std::fs::read_to_string(root().join("docs/agents/interfaces.md")).unwrap();
    let expected = operations_table(&record);
    let operations = section(&page, "Operations");
    let start = operations
        .find("| Operation | Class |")
        .expect("the section holds the table");
    let table: String = operations[start..]
        .lines()
        .take_while(|line| line.starts_with('|'))
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(
        table == expected,
        "the table of operations is not the capability record's; it reads:\n{expected}"
    );
    let mut servers = Servers::default();
    let mut examples = 0;
    for example in section(&page, "Examples, both ways")
        .split("\n### ")
        .skip(1)
    {
        let title = example.lines().next().unwrap();
        let blocks = blocks(example);
        let line: String = blocks
            .iter()
            .find(|(info, _)| *info == "sh")
            .unwrap_or_else(|| panic!("{title}: a command"))
            .1
            .replace("\\\n", " ");
        let arguments: Vec<String> = line.split_whitespace().skip(1).map(str::to_owned).collect();
        assert!(line.starts_with("regen "), "{title}: {line}");
        let json: Vec<Value> = blocks
            .iter()
            .filter(|(info, _)| *info == "json")
            .map(|(_, content)| {
                serde_json::from_str(content).unwrap_or_else(|error| panic!("{title}: {error}"))
            })
            .collect();
        let call = json.first().unwrap_or_else(|| panic!("{title}: a call"));
        only(call, &["name", "arguments"], title);
        // The files the command names, and the files a named JSON document names, are copied under their names into a
        // new root; the command runs there and the server is started on it.
        let scratch = Scratch::new();
        let mut named: Vec<String> = arguments
            .iter()
            .filter(|word| !word.starts_with('-') && word.contains('/'))
            .cloned()
            .collect();
        while let Some(word) = named.pop() {
            let source = root().join(&word);
            if !source.is_file() || scratch.0.join(&word).exists() {
                continue;
            }
            std::fs::create_dir_all(scratch.0.join(&word).parent().unwrap()).unwrap();
            std::fs::copy(&source, scratch.0.join(&word)).unwrap();
            if let Ok(document) = serde_json::from_slice::<Value>(&std::fs::read(&source).unwrap())
            {
                let mut stack = vec![&document];
                while let Some(value) = stack.pop() {
                    match value {
                        Value::String(text) if text.contains('/') => named.push(text.clone()),
                        Value::Array(items) => stack.extend(items),
                        Value::Object(members) => stack.extend(members.values()),
                        _ => {}
                    }
                }
            }
        }
        #[cfg(windows)]
        let output = run_regen_in(&scratch.0, &arguments);
        #[cfg(not(windows))]
        let output = regen()
            .args(&arguments)
            .current_dir(&scratch.0)
            .output()
            .unwrap();
        let mut stdout = output.stdout;
        if levels::measuring(&arguments) {
            let replays = Scratch::new();
            #[cfg(windows)]
            let at = command_path::windows_command_path(&scratch.0);
            #[cfg(not(windows))]
            let at = scratch.0.clone();
            let replayed = levels::replay(
                Path::new(env!("CARGO_BIN_EXE_regen")),
                &at,
                &arguments,
                None,
                &replays.0,
                output.status.code(),
            );
            assert!(replayed.is_ok(), "{title}: {replayed:?}");
        }
        if stdout.last() == Some(&b'\n') {
            stdout.pop();
        }
        let viewed = arguments
            .iter()
            .any(|word| word == "--detail" || word == "--select" || word == "--json");
        let installed = (arguments[0] == "measure" && !viewed).then(|| {
            format!(
                "{}/{}",
                option(&arguments, "--output").unwrap(),
                if option(&arguments, "--cases").is_some() {
                    "regen-metrics-set.json"
                } else {
                    "regen-metrics.json"
                }
            )
        });
        let ran = Ran {
            stdout,
            exit: output.status.code().unwrap(),
            directory: scratch.0.clone(),
            arguments: arguments.clone(),
            record: installed,
        };
        let tool = call["name"].as_str().unwrap();
        let answer = servers.get(Some(&scratch.0)).call(tool, &call["arguments"]);
        let returned: Value = serde_json::from_slice(&answer.0).unwrap();
        hold(title, tool, answer, &ran);
        // The members the page shows are the record's.
        if let Some(shown) = json.get(1) {
            assert!(
                within(shown, &returned),
                "{title}: the page shows {shown} and the record is {returned}"
            );
        }
        examples += 1;
    }
    assert!(examples >= 5, "{examples} examples");
    println!(
        "interfaces page: {} operations, {examples} examples held both ways",
        record["operations"].as_array().unwrap().len()
    );
}
