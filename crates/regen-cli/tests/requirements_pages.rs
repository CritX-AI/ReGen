// SPDX-License-Identifier: Apache-2.0
//! The pages on the requirements formats, held to the built binary: every command they show runs, and what each
//! one prints is what the page quotes.
//!
//! - `docs/requirements.md`, the reader's page: every `sh` block, in order, from the root of a copy of the source
//!   tree's requirements inputs; the page copies project set D and works in the copy.
//! - `docs/agents/formats.md`, section "Requirements formats": every `sh` block, in order, from
//!   `examples/transformations/inputs/requirements/` of the same kind of copy.
//! - `docs/model.md`, the model and specification example: every `sh` block, in order, like the reader's page;
//!   it copies project set C. `README.md` and the landing template restate its counts, and
//!   `the_model_example_is_stated_with_the_counts_its_page_measures` holds them to what that page quotes.
//!
//! A block runs in `sh` with the built `regen` first on `PATH`; a `cd` carries to the next block of the page.
//! A `text` block that follows a `sh` block is what the commands print, standard output then standard error,
//! line for line with the ends of each line trimmed. `…` stands for any text within a line, and a line that is
//! `…` alone for any number of lines. A block whose quoted output holds a line starting `regen: ` shows a
//! refusal and must exit with a code other than 0; every other block must exit 0, and one without a quote must
//! print nothing. For missing optional features, check each refusal directly.
//! A downstream pipe or comparison can hide the command's exit code.
#![cfg(any(unix, windows))]
#[path = "support/command_path.rs"]
mod command_path;
#[cfg(unix)]
#[path = "support/levels.rs"]
mod levels;

use command_path::ordinary_windows_path;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// What the pages read: the requirements inputs, copied under the same path.
#[cfg(unix)]
const INPUTS: &str = "examples/transformations/inputs/requirements";
/// Each page, the section whose commands run (the whole page where none), the directory of the copy
/// the first block runs in, and the fewest blocks it must hold.
#[cfg(unix)]
const PAGES: [(&str, Option<&str>, &str, usize); 6] = [
    ("docs/requirements.md", None, ".", 11),
    (
        "docs/agents/formats.md",
        Some("Requirements formats"),
        INPUTS,
        9,
    ),
    ("docs/model.md", None, ".", 6),
    ("docs/formats.md", Some("CSV and TSV tables"), ".", 1),
    ("docs/formats.md", Some("XML and XHTML"), ".", 1),
    ("docs/formats.md", Some("HTML fragments"), ".", 1),
];
/// The model and specification example: the page whose commands measure it, and the pages that restate its counts.
const MODEL_PAGE: &str = "docs/model.md";
const MODEL_RESTATED: [&str; 2] = ["README.md", "libraries/regen-docs/templates/landing.html"];
static NEXT: AtomicU64 = AtomicU64::new(0);

/// A directory the commands of one page write under, removed at the end.
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "regen-requirements-pages-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&directory).unwrap();
        Self(directory.canonicalize().unwrap())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            copy_tree(&entry.path(), &to.join(entry.file_name()));
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}
/// Keep nested examples, but stop before the next peer or parent section.
fn section<'a>(page: &'a str, heading: &str) -> &'a str {
    let (level, rest) = ["##", "###"]
        .into_iter()
        .find_map(|level| {
            let (_, rest) = page.split_once(&format!("\n{level} {heading}\n"))?;
            Some((level, rest))
        })
        .unwrap_or_else(|| panic!("the page has a section {heading}"));
    let body = rest.split_once("\n## ").map_or(rest, |(part, _)| part);
    if level == "###" {
        body.split_once("\n### ").map_or(body, |(part, _)| part)
    } else {
        body
    }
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
/// One quoted line against one printed line: equal once trimmed, where `…` stands for any text.
fn line_matches(quoted: &str, printed: &str) -> bool {
    let (quoted, printed) = (quoted.trim(), printed.trim());
    let parts: Vec<&str> = quoted.split('…').map(str::trim).collect();
    if parts.len() == 1 {
        return quoted == printed;
    }
    let Some(mut rest) = printed.strip_prefix(parts[0]) else {
        return false;
    };
    for middle in &parts[1..parts.len() - 1] {
        let Some(at) = rest.find(middle) else {
            return false;
        };
        rest = &rest[at + middle.len()..];
    }
    rest.ends_with(parts[parts.len() - 1])
}
/// The quoted lines against the printed ones, a line `…` standing for any number of lines.
fn lines_match(quoted: &[&str], printed: &[&str]) -> bool {
    match quoted.split_first() {
        None => printed.is_empty(),
        Some((first, rest)) if first.trim() == "…" => {
            (0..=printed.len()).any(|skip| lines_match(rest, &printed[skip..]))
        }
        Some((first, rest)) => printed
            .split_first()
            .is_some_and(|(line, others)| line_matches(first, line) && lines_match(rest, others)),
    }
}

#[cfg(unix)]
fn page_path() -> Result<std::ffi::OsString, std::env::JoinPathsError> {
    let bin = Path::new(env!("CARGO_BIN_EXE_regen")).with_file_name("");
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&path)))
}

fn windows_symlink_privilege_missing(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(1314) // ERROR_PRIVILEGE_NOT_HELD
}

#[test]
fn only_windows_privilege_not_held_allows_a_launcher_copy() {
    use std::io::Error;

    assert!(windows_symlink_privilege_missing(
        &Error::from_raw_os_error(1314)
    ));
    assert!(!windows_symlink_privilege_missing(
        &Error::from_raw_os_error(5)
    ));
    assert!(!windows_symlink_privilege_missing(&Error::from(
        std::io::ErrorKind::PermissionDenied
    )));
}

#[test]
fn windows_command_paths_use_ordinary_spelling() {
    for (input, expected) in [
        (r"C:\target\debug", Some(r"C:\target\debug")),
        (r"\\server\share\bin", Some(r"\\server\share\bin")),
        (r"\\?\c:\build output\debug", Some(r"c:\build output\debug")),
        (r"\\?\D:\", Some(r"D:\")),
        (r"\\?\UNC\server\share\bin", Some(r"\\server\share\bin")),
        (r"\\?\Volume{1234}\bin", None),
        (r"\\?\C:bin", None),
        (r"\\?\UNC\server\", None),
    ] {
        assert_eq!(ordinary_windows_path(input).as_deref(), expected, "{input}");
    }
}

#[test]
fn the_page_shell_runs_the_package_it_names() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file as symlink;

    let executable = Path::new(env!("CARGO_BIN_EXE_regen"));
    let bin = executable.parent().ok_or("missing bin directory")?;
    let name = executable.file_name().ok_or("missing executable name")?;
    let package = regen_build::host::HostRoot::authorize(bin)?.observe_package(
        name.to_str().ok_or("invalid executable name")?,
        regen_core::contracts::Limits::bounded().stream_bytes,
        &regen_core::NeverCancel,
    )?;
    let scratch = Scratch::new();
    let launcher_dir = scratch.0.join("bin");
    std::fs::create_dir(&launcher_dir)?;
    let launcher = launcher_dir.join(name);
    match symlink(executable, &launcher) {
        Ok(()) => {}
        #[cfg(windows)]
        Err(error) if windows_symlink_privilege_missing(&error) => {
            eprintln!(
                "Symbolic-link launcher variant did not run: {error}; using an executable copy instead"
            );
            std::fs::copy(executable, launcher)?;
        }
        Err(error) => return Err(error.into()),
    }
    let working_dir = &scratch.0;
    #[cfg(windows)]
    let working_dir = command_path::windows_command_path(working_dir);
    let working_dir: &Path = working_dir.as_ref();
    for directory in [bin, &launcher_dir] {
        #[cfg(unix)]
        let mut shell = Command::new("/bin/sh");
        #[cfg(unix)]
        shell.args(["-c", "regen capabilities --json"]);
        #[cfg(windows)]
        let mut shell = Command::new("cmd.exe");
        #[cfg(windows)]
        shell.args(["/d", "/c", "regen.exe", "capabilities", "--json"]);
        #[cfg(windows)]
        let directory = command_path::windows_command_path(directory);
        let output = shell
            .current_dir(working_dir)
            .env("PATH", directory.as_os_str())
            .output()?;
        assert!(
            output.status.success(),
            "{}: {}",
            directory.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        let record: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(
            record
                .get("package_sha256")
                .and_then(serde_json::Value::as_str),
            Some(package.sha256())
        );
    }
    Ok(())
}

#[test]
#[cfg_attr(
    not(all(feature = "reqif", feature = "rst", feature = "sysml")),
    ignore = "requires the requirements formats"
)]
fn set_d_measurement_matches_the_guide_record() -> Result<(), Box<dyn std::error::Error>> {
    let project =
        Path::new(ROOT).join("examples/transformations/inputs/requirements/projects/set-d");
    let retained = project.join("measure/document/regen-metrics.json");
    let scratch = Scratch::new();
    for name in ["set-d.reqif", "ubproject.toml", "mapping.json", "loss.json"] {
        std::fs::copy(project.join(name), scratch.0.join(name))?;
    }
    let run = Command::new(env!("CARGO_BIN_EXE_regen"))
        .args([
            "measure",
            "--from",
            "reqif",
            "--to",
            "rst-needs",
            "--input",
            "set-d.reqif",
            "--output",
            "document",
            "--destination",
            "requirements.rst",
            "--trace",
            "--inverse",
            "--needs-config",
            "ubproject.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "loss.json",
        ])
        .current_dir(&scratch.0)
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let actual = std::fs::read(scratch.0.join("document/regen-metrics.json"))?;
    assert_eq!(
        actual,
        std::fs::read(&retained)?,
        "regenerate {}",
        retained.display()
    );
    Ok(())
}

/// Check omitted features on the commands that need them. A reduced build
/// cannot feed a missing ZIP member to grep or cmp.
#[cfg(unix)]
fn unavailable_block(
    block: &str,
    directory: &Path,
    scratch: &Path,
) -> Result<Option<usize>, Box<dyn std::error::Error>> {
    if cfg!(all(feature = "evidence-zip", feature = "sysml-json")) {
        return Ok(None);
    }
    let regen = Path::new(env!("CARGO_BIN_EXE_regen"));
    let mut refused = false;
    let mut other = false;
    for line in block.replace("\\\n", " ").lines() {
        let Some(command) = line.strip_prefix("regen ") else {
            continue;
        };
        let args: Vec<_> = command
            .split_whitespace()
            .take_while(|word| !matches!(*word, ">" | "|"))
            .collect();
        if !cfg!(feature = "evidence-zip")
            && (args.starts_with(&["evidence", "read"])
                || args.windows(2).any(|p| p == ["--evidence", "complete"]))
        {
            unavailable_command(directory, &args, "evidence_zip_unavailable")?;
        } else if !cfg!(feature = "sysml-json")
            && args.windows(2).any(|p| p == ["--to", "sysml-json"])
        {
            unavailable_command(directory, &args, "format_feature")?;
        } else {
            other = true;
            continue;
        }
        refused = true;
    }
    if !refused {
        return Ok(None);
    }
    assert!(!other, "unchecked command in a refusal block: {block}");
    let measuring = levels::commands(block);
    for args in &measuring {
        levels::replay(regen, directory, args, None, scratch, Some(0))?;
    }
    Ok(Some(measuring.len()))
}

#[cfg(unix)]
fn check_page_output(place: &str, quoted: Option<&str>, output: &std::process::Output) {
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let printed: Vec<&str> = printed.lines().collect();
    let quoted: Vec<&str> = quoted
        .map(|quoted| quoted.lines().collect())
        .unwrap_or_default();
    let refusal = quoted.iter().any(|line| line.starts_with("regen: "));
    assert_eq!(
        output.status.code() != Some(0),
        refusal,
        "{place}: exit {:?}; it printed:\n{}",
        output.status.code(),
        printed.join("\n")
    );
    assert!(
        lines_match(&quoted, &printed),
        "{place}: the page quotes\n{}\nand the commands print\n{}",
        quoted.join("\n"),
        printed.join("\n")
    );
}

#[cfg(unix)]
#[cfg_attr(
    not(all(feature = "reqif", feature = "rst", feature = "sysml")),
    ignore = "requires the requirements formats"
)]
#[test]
fn the_requirements_pages_print_what_their_commands_print() -> Result<(), Box<dyn std::error::Error>>
{
    let search = page_path()?;
    let root = Path::new(ROOT).canonicalize()?;
    for (name, heading, start, fewest) in PAGES {
        if heading == Some("CSV and TSV tables") && !cfg!(feature = "csv")
            || heading == Some("XML and XHTML") && !cfg!(feature = "xml")
            || heading == Some("HTML fragments") && !cfg!(feature = "html-convert")
        {
            continue;
        }
        let text = std::fs::read_to_string(root.join(name))?;
        let part = heading.map_or(text.as_str(), |heading| section(&text, heading));
        let scratch = Scratch::new();
        let tree = scratch.0.join("tree");
        copy_tree(&root.join(INPUTS), &tree.join(INPUTS));
        if name == "docs/formats.md" {
            for file in ["test-records.csv", "note.xml", "article.md"] {
                let path = Path::new("examples/transformations/inputs").join(file);
                std::fs::copy(root.join(&path), tree.join(&path))?;
            }
        }
        let marker = scratch.0.join("directory");
        let mut directory = tree.join(start);
        let found = blocks(part);
        let (mut ran, mut replayed) = (0, 0);
        for (index, (info, content)) in found.iter().enumerate() {
            if *info != "sh" {
                continue;
            }
            if let Some(count) = unavailable_block(content, &directory, &scratch.0)? {
                replayed += count;
                ran += 1;
                continue;
            }
            let quoted = found
                .get(index + 1)
                .filter(|(info, _)| *info == "text")
                .map(|(_, quoted)| quoted.as_str());
            let place = format!("{name}: {}", content.lines().next().unwrap_or_default());
            let script = format!(
                "{}\nstatus=$?\npwd > \"$REGEN_PAGE_DIRECTORY\"\nexit $status\n",
                content.replace("\\\n", " ")
            );
            let output = Command::new("sh")
                .arg("-c")
                .arg(&script)
                .current_dir(&directory)
                .env("PATH", &search)
                .env("REGEN_PAGE_DIRECTORY", &marker)
                .env("LC_ALL", "C")
                .output()?;
            // Every measuring command of the block runs again at the three levels, from where the block started.
            let measuring = levels::commands(content);
            for arguments in &measuring {
                let replays = scratch.0.join(format!("levels-{ran}"));
                std::fs::create_dir_all(&replays)?;
                levels::replay(
                    Path::new(env!("CARGO_BIN_EXE_regen")),
                    &directory,
                    arguments,
                    None,
                    &replays,
                    (output.status.code() == Some(0)).then_some(0),
                )
                .map_err(|error| format!("{place}: {error}"))?;
            }
            replayed += measuring.len();
            directory = PathBuf::from(std::fs::read_to_string(&marker)?.trim_end());
            assert!(
                directory.starts_with(&tree),
                "{place}: the commands left the copy"
            );
            check_page_output(&place, quoted, &output);
            ran += 1;
        }
        assert!(
            ran >= fewest,
            "{name}: {ran} blocks ran, fewer than {fewest}"
        );
        println!(
            "{name}: {ran} blocks checked against quoted output or unavailable features; {replayed} measuring commands checked at all three levels"
        );
    }
    Ok(())
}

#[test]
fn the_requirements_record_explains_only_figures_its_commands_print() {
    fn figures(text: &str) -> impl Iterator<Item = &str> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit()))
    }
    let record = section(
        include_str!("../../../docs/requirements.md"),
        "Read what the record says",
    );
    let quotes = blocks(record);
    let measured: std::collections::BTreeSet<_> = quotes
        .iter()
        .filter(|(info, _)| *info == "text")
        .flat_map(|(_, text)| figures(text))
        .collect();
    // The unfenced text includes the Convert table and the explanation of the policy counts.
    // Identifiers in paths (e.g. SAT-R01) are not figures.
    for count in record.split("```").step_by(2).flat_map(figures) {
        assert!(
            measured.contains(count),
            "requirements page: {count} appears in no quoted output"
        );
    }
}

#[cfg(feature = "imports")]
#[test]
fn the_import_figures_keep_the_records_the_page_commands_print() -> std::io::Result<()> {
    for (args, record) in [
        (
            vec![
                "map",
                "--root",
                "examples/report-mapping",
                "--mapping",
                "clippy-jsonl.toml",
                "--input",
                "diagnostics.jsonl",
            ],
            "examples/report-mapping/findings.json",
        ),
        (
            vec![
                "requirement-set",
                "--root",
                "examples/specification",
                "--input",
                "entries.md",
                "--format",
                "markdown",
            ],
            "examples/specification/entries-import.json",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(ROOT)
            .args(args)
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, std::fs::read(Path::new(ROOT).join(record))?);
    }
    Ok(())
}

#[test]
fn the_guide_showcases_agree_with_the_measurements_and_printed_shares()
-> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(ROOT);
    for (project, page) in [
        ("inputs/requirements/projects/set-c", MODEL_PAGE),
        ("inputs/requirements/projects/set-d", "docs/requirements.md"),
        ("showcases/csv", "docs/formats.md"),
        ("showcases/html", "docs/formats.md"),
        ("showcases/xml", "docs/formats.md"),
    ] {
        let directory = root.join("examples/transformations").join(project);
        let read = |name: &str| -> Result<serde_json::Value, Box<dyn std::error::Error>> {
            Ok(serde_json::from_slice(&std::fs::read(
                directory.join(name),
            )?)?)
        };
        let model = read("showcase.json")?;
        let trace = read("showcase-trace.json")?;
        let page = std::fs::read_to_string(root.join(page))?;
        for check in model
            .get("relations")
            .and_then(serde_json::Value::as_array)
            .ok_or("relations")?
            .iter()
            .filter_map(|relation| relation.get("check"))
        {
            let file = model
                .get("artifacts")
                .and_then(serde_json::Value::as_array)
                .ok_or("artifacts")?
                .iter()
                .find(|a| a.get("id") == check.get("evidence"))
                .ok_or("measurement")?;
            let path = file
                .get("href")
                .and_then(serde_json::Value::as_str)
                .ok_or("measurement path")?;
            let record = read(path)?;
            let metrics = record
                .get("metrics")
                .and_then(serde_json::Value::as_array)
                .ok_or("metrics")?;
            let metric = |id: &str| metrics.iter().find(|m| m["id"] == id).ok_or("metric");
            let typed = metric("coverage.typed_values")?;
            let measure = check.get("measure").ok_or("measure")?;
            for (shown, metric) in [("covered", "value"), ("total", "of"), ("unit", "unit")] {
                assert_eq!(
                    measure.get(shown).ok_or("share")?,
                    typed.get(metric).ok_or("typed coverage")?
                );
            }
            let grade = metrics.iter().find(|m| m["id"] == "roundtrip.grade");
            assert_eq!(
                check["reversible"],
                grade.map_or("none", |m| m["grade"].as_str().unwrap_or(""))
            );
            let step = trace
                .get("steps")
                .and_then(serde_json::Value::as_array)
                .ok_or("steps")?
                .iter()
                .find(|s| s["id"] == check["view"])
                .ok_or("step")?;
            let mut counts = std::collections::BTreeMap::new();
            let mut named = true;
            let mut unnamed = 0;
            for end in step["ends"].as_array().ok_or("ends")? {
                let label = match end["state"].as_str() {
                    Some("excluded") => end["policy"].as_str().ok_or("exclusion policy")?,
                    Some("failed") => "Comparison failed",
                    Some("unknown") => "No match established",
                    _ => return Err("unexpected trace end".into()),
                };
                named &= end["state"] == "excluded";
                if end["policy"].is_null() {
                    unnamed += end["count"].as_u64().ok_or("end count")?;
                }
                *counts.entry(label).or_insert(0_u64) += end["count"].as_u64().ok_or("count")?;
            }
            let policies = counts
                .keys()
                .filter(|label| !matches!(**label, "Comparison failed" | "No match established"))
                .count();
            let parts = check["parts"].as_array().ok_or("parts")?;
            assert_eq!(parts.len(), counts.len());
            for (label, n) in counts {
                assert!(
                    parts
                        .iter()
                        .any(|p| p["part"] == label && p["detail"] == format!("{n} units"))
                );
            }
            let reconciled = metric("accounting.reconciled")?["state"] == "pass";
            let undeclared = &metric("exercise.undeclared")?["value"];
            let inverse_held = record
                .pointer("/measured/relation")
                .ok_or("relation")?
                .is_null()
                || ["roundtrip.source_restored", "roundtrip.target_restored"]
                    .iter()
                    .all(|id| metric(id).is_ok_and(|m| m["state"] == "pass"));
            assert_eq!(
                check["outcome"],
                if reconciled && named && undeclared == 0 && inverse_held {
                    "held"
                } else {
                    "failed"
                }
            );
            let typed_total = typed["of"].as_u64().ok_or("total")?;
            let typed_left = typed_total - typed["value"].as_u64().ok_or("carried")?;
            let spelling = metric("size.units")?["value"].as_u64().ok_or("units")? - typed_total;
            let left = metric("loss.units")?["value"].as_u64().ok_or("loss")? - unnamed;
            let noun = if policies == 1 { "policy" } else { "policies" };
            let tail = if unnamed == 0 {
                String::new()
            } else {
                format!("; {unnamed} without a named policy")
            };
            assert_eq!(
                check["summary"].as_str().ok_or("summary")?.replace(',', ""),
                format!(
                    "{} of {typed_total} typed values carried; {typed_left} typed values and {spelling} spelling units left out. {left} under {policies} named {noun}{tail}.",
                    typed["value"]
                )
            );
            let facts = check["facts"].as_array().ok_or("facts")?;
            for (label, id) in [
                ("Values carried", "coverage.scalars"),
                ("Names carried", "coverage.names"),
                ("Containers carried", "coverage.containers"),
                ("Same value", "fidelity.value"),
                ("Rules exercised", "exercise.rules"),
                ("Undeclared kind pairs", "exercise.undeclared"),
            ] {
                let m = metric(id)?;
                let expected = match m.get("of") {
                    Some(of) => format!("{} of {of}", m["value"]),
                    None => m["value"].to_string(),
                };
                assert!(facts.iter().any(|f| {
                    f["label"] == label
                        && f["value"]
                            .as_str()
                            .is_some_and(|v| v.replace(',', "") == expected)
                }));
            }
            if path.starts_with("measure/") {
                let share = metric("coverage.scalars")?;
                let (value, total) = (&share["value"], &share["of"]);
                assert!(page.contains(&format!("Convert: {value} of {total} values")));
            }
        }
    }
    Ok(())
}

/// The counts a quoted `Convert:` line states: values carried as `N of M values` and the units not carried.
fn convert_counts(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix("Convert: ")?;
    let values = rest.split(',').next()?.trim().strip_suffix(" values")?;
    let ended = rest
        .split("; ")
        .find_map(|part| part.strip_suffix(" units not carried"))?;
    Some((format!("{values} values"), ended.to_owned()))
}

#[test]
fn the_model_example_is_stated_with_the_counts_its_page_measures() {
    // The page's quotes are what a fresh run prints (the test above); every other statement of the
    // example must use those counts, so none can drift from a fresh regen measure and regen trace.
    let root = Path::new(ROOT).canonicalize().unwrap();
    let page = std::fs::read_to_string(root.join(MODEL_PAGE)).unwrap();
    let quoted = blocks(&page)
        .into_iter()
        .filter(|(info, _)| *info == "text")
        .map(|(_, text)| text)
        .collect::<Vec<_>>();
    let steps = quoted
        .iter()
        .flat_map(|text| text.lines().filter_map(convert_counts).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    assert_eq!(
        steps.len(),
        2,
        "{MODEL_PAGE} quotes the export and the model step"
    );
    let totals = quoted
        .iter()
        .flat_map(|text| {
            text.lines()
                .filter_map(|line| line.trim().strip_prefix("\"totals\":{\"elements\":"))
                .filter_map(|rest| rest.split(',').next().map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        totals.len(),
        3,
        "{MODEL_PAGE} quotes the three files of the chain trace"
    );
    let grouped = |count: &str| {
        if count.len() > 3 {
            format!(
                "{},{}",
                &count[..count.len() - 3],
                &count[count.len() - 3..]
            )
        } else {
            count.to_owned()
        }
    };
    for name in MODEL_RESTATED {
        let text = std::fs::read_to_string(root.join(name)).unwrap();
        for (values, _) in &steps {
            assert!(
                text.contains(values.as_str()),
                "{name} states {values}, as {MODEL_PAGE} measures"
            );
        }
        // The model step's units not carried, each under a named policy.
        let ended = &steps[1].1;
        assert!(
            text.contains(&format!("{ended} units not carried")),
            "{name} states the {ended} units the model step does not carry"
        );
        assert!(
            text.contains("restored: bytes") || text.contains("byte for byte"),
            "{name} states that the export restores the specification"
        );
        if name == "README.md" {
            for total in &totals {
                assert!(
                    text.contains(&grouped(total)),
                    "{name} states the trace's {total} typed values"
                );
            }
        }
    }
}

#[test]
fn a_quote_is_matched_line_for_line() {
    assert!(line_matches(
        "Convert: … 735 units not carried; … rules exercised.",
        "Convert: 74 of 319 values; 735 units not carried; 44 of 64 rules exercised."
    ));
    assert!(!line_matches(
        "Convert: … 735 units not carried",
        "Convert: 736 units not carried"
    ));
    assert!(line_matches("   676 \"policy\"", "676 \"policy\""));
    assert!(lines_match(
        &["regen: … code …", "…"],
        &["regen: a code b", "regen: more", "regen: and more"]
    ));
    assert!(!lines_match(&["a"], &["a", "b"]));
    assert!(!lines_match(&["a", "b"], &["a"]));
    assert!(lines_match(&[], &[]));
    assert_eq!(
        convert_counts(
            "Convert: 110 of 392 values, 195 of 605 names; 848 units not carried; … rules exercised."
        ),
        Some(("110 of 392 values".to_owned(), "848".to_owned()))
    );
    assert_eq!(convert_counts("Installed model/result.sysml"), None);
}

#[cfg(all(feature = "sysml-json", feature = "reqif", feature = "rst"))]
#[test]
fn mapped_sysml_json_project_conversions() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = Scratch::new();
    let project =
        Path::new(ROOT).join("examples/transformations/inputs/requirements/projects/set-c");
    for file in [
        "ubproject.toml",
        "mapping.json",
        "loss.json",
        "delivery.reqif",
        "software-requirements.rst",
    ] {
        std::fs::copy(project.join(file), scratch.0.join(file))?;
    }
    for (format, input) in [
        ("reqif", "delivery.reqif"),
        ("rst-needs", "software-requirements.rst"),
    ] {
        let output = format!("api-{format}");
        let graph = format!("{output}/result.sysml.json");
        for (from, to, source, dest) in [
            (format, "sysml-json", input, output.as_str()),
            ("sysml-json", format, graph.as_str(), format),
        ] {
            let result = Command::new(env!("CARGO_BIN_EXE_regen"))
                .current_dir(&scratch.0)
                .args([
                    "convert",
                    "--from",
                    from,
                    "--to",
                    to,
                    "--input",
                    source,
                    "--output",
                    dest,
                    "--needs-config",
                    "ubproject.toml",
                    "--mapping",
                    "mapping.json",
                    "--loss",
                    "loss.json",
                ])
                .output()?;
            assert!(
                result.status.success(),
                "{from} -> {to}: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        let rows: Vec<serde_json::Value> =
            serde_json::from_slice(&std::fs::read(scratch.0.join(graph))?)?;
        assert!(
            rows.iter()
                .any(|row| row.get("@type").and_then(|v| v.as_str()) == Some("RequirementUsage"))
        );
    }
    std::fs::write(scratch.0.join("two-packages.rst"), b"Same\n====\n\n.. req:: Alpha\n   :id: RT-SW-001\n\nSame\n====\n\n.. req:: Beta\n   :id: RT-SW-002\n")?;
    let result = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&scratch.0)
        .args([
            "convert",
            "--from",
            "rst-needs",
            "--to",
            "sysml-json",
            "--input",
            "two-packages.rst",
            "--output",
            "refused",
            "--needs-config",
            "ubproject.toml",
            "--mapping",
            "mapping.json",
            "--loss",
            "loss.json",
            "--json",
        ])
        .output()?;
    assert_eq!(result.status.code(), Some(3));
    assert!(result.stderr.is_empty());
    let failure: serde_json::Value = serde_json::from_slice(&result.stdout)?;
    let cause = failure
        .pointer("/provider_diagnostics/0/diagnostics/0")
        .ok_or("missing conversion cause")?;
    assert_eq!(
        cause.get("code").and_then(|v| v.as_str()),
        Some("req_sysml_graph")
    );
    assert_eq!(
        cause.pointer("/spans/0/start").and_then(|v| v.as_u64()),
        Some(0)
    );
    Ok(())
}

#[cfg(feature = "sysml-json")]
#[test]
fn sysml_json_cli_refusals_identify_the_offending_input() -> Result<(), Box<dyn std::error::Error>>
{
    let scratch = Scratch::new();
    let fixtures = Path::new(ROOT).join("examples/transformations/inputs/requirements/sysml-json");
    for (source, target, input, code, spelling) in [
        ("sysml-json", "json", "page.json", "sysml_json_shape", "{"),
        (
            "sysml-json",
            "json",
            "negated-satisfaction.json",
            "sysml_json_opaque_requirement",
            "true",
        ),
        (
            "sysml-json",
            "json",
            "wrong-member.json",
            "sysml_json_member",
            "42",
        ),
        (
            "sysml-json",
            "json",
            "missing-reference.json",
            "sysml_json_reference",
            "\"absent\"",
        ),
        (
            "sysml-json",
            "json",
            "duplicate-id.json",
            "sysml_json_duplicate_id",
            "\"r\"",
        ),
        (
            "sysml-json",
            "json",
            "owning-cycle.json",
            "sysml_json_owning_cycle",
            "{",
        ),
        (
            "json",
            "sysml-json",
            "null-attribute.view.json",
            "json_sysml_json_null",
            "null",
        ),
        (
            "json",
            "sysml-json",
            "stale-view.json",
            "json_sysml_json_shape",
            "{",
        ),
        (
            "sysml-json",
            "sysml",
            "elements.json",
            "req_loss_unselected",
            "[",
        ),
    ] {
        let bytes = std::fs::read(fixtures.join(input))?;
        std::fs::write(scratch.0.join("input"), &bytes)?;
        let output = Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&scratch.0)
            .args([
                "convert", "--from", source, "--to", target, "--input", "input", "--output",
                "result", "--json",
            ])
            .output()?;
        assert_eq!(
            output.status.code(),
            Some(if code.starts_with("sysml_json_") {
                2
            } else {
                3
            }),
            "{input}"
        );
        assert!(output.stderr.is_empty());
        let failure: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        let diagnostic = failure
            .pointer("/provider_diagnostics/0/diagnostics/0")
            .ok_or("missing conversion cause")?;
        assert_eq!(
            diagnostic.get("code").and_then(|v| v.as_str()),
            Some(code),
            "{input}"
        );
        let start = usize::try_from(
            diagnostic
                .pointer("/spans/0/start")
                .and_then(|v| v.as_u64())
                .ok_or("no source position")?,
        )?;
        assert!(
            bytes
                .get(start..)
                .is_some_and(|s| s.starts_with(spelling.as_bytes())),
            "{input}: {start}"
        );
        assert!(!scratch.0.join("result").exists());
    }
    Ok(())
}

#[cfg(feature = "sysml-json")]
#[test]
fn sysml_json_command_surfaces() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = Scratch::new();
    let source = Path::new(ROOT)
        .join("examples/transformations/inputs/requirements/sysml-json/elements.json");
    std::fs::copy(source, scratch.0.join("model.json"))?;
    let run = |args: &[&str]| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let result = Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&scratch.0)
            .args(args)
            .output()?;
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(result.stdout)
    };
    run(&["rules", "--from", "sysml-json", "--to", "json"])?;
    run(&["model", "--format", "sysml-json"])?;
    run(&[
        "normalize",
        "--format",
        "sysml-json",
        "--input",
        "model.json",
        "--output",
        "normalized",
    ])?;
    run(&[
        "roundtrip",
        "--from",
        "sysml-json",
        "--via",
        "json",
        "--input",
        "model.json",
        "--output",
        "roundtrip",
    ])?;
    let mut measure = vec![
        "measure",
        "--from",
        "sysml-json",
        "--to",
        "json",
        "--input",
        "model.json",
        "--output",
        "measure",
        "--inverse",
        "--trace",
        "--explore",
    ];
    if !cfg!(feature = "diagram") {
        unavailable_command(&scratch.0, &measure, "explore_unavailable")?;
        assert!(!scratch.0.join("measure").exists());
        measure.pop();
    }
    run(&measure)?;
    check_sysml_restoration(&scratch.0)?;
    std::fs::write(scratch.0.join("steps.json"),br#"{"format":"regen.trace-steps/1","steps":[{"from":"sysml-json","to":"json","input":"model.json"},{"from":"json","to":"sysml-json"}]}"#)?;
    run(&["trace", "--steps", "steps.json"])?;
    std::fs::copy(
        Path::new(ROOT).join("examples/specification/lock.sysml"),
        scratch.0.join("lock.sysml"),
    )?;
    run(&[
        "convert",
        "--from",
        "sysml",
        "--to",
        "sysml-json",
        "--input",
        "lock.sysml",
        "--output",
        "api",
    ])?;
    let import = [
        "requirement-set",
        "--format",
        "sysml-json",
        "--input",
        "api/result.sysml.json",
    ];
    if !cfg!(feature = "imports") {
        return unavailable_command(&scratch.0, &import, "imports_unavailable");
    }
    run(&import)?;
    let bad = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(&scratch.0)
        .args([
            "requirement-set",
            "--format",
            "unknown",
            "--input",
            "model.json",
        ])
        .output()?;
    assert_eq!(bad.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&bad.stderr)
            .contains("use markdown, reqif, rst-needs, sysml or sysml-json")
    );
    Ok(())
}

#[cfg(feature = "sysml-json")]
fn check_sysml_restoration(directory: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let report: serde_json::Value = serde_json::from_slice(&std::fs::read(
        directory.join("measure/regen-metrics.json"),
    )?)?;
    for id in ["roundtrip.source_restored", "roundtrip.target_restored"] {
        let value = report
            .get("metrics")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .find(|m| m.get("id").and_then(|v| v.as_str()) == Some(id));
        assert_eq!(
            value.and_then(|v| v.get("state")).and_then(|v| v.as_str()),
            Some("pass"),
            "{id}"
        );
    }
    Ok(())
}

#[cfg(any(unix, feature = "sysml-json"))]
fn unavailable_command(
    directory: &Path,
    args: &[&str],
    reason: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(directory)
        .args(args)
        .output()?;
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).starts_with(&format!("regen: {reason}:")));
    Ok(())
}

/// The pages whose measuring examples no other test runs, each with the directory its commands start in: a copy
/// of `examples/transformations/` under the same path, and beside it the guide's `input.json`.
#[cfg(unix)]
const MEASURING_PAGES: [(&str, &str); 8] = [
    ("README.md", "."),
    ("docs/metrics.md", "."),
    ("docs/verify.md", "."),
    ("docs/trace.md", "."),
    ("docs/reference.md", "."),
    ("docs/agents/cli.md", "."),
    ("docs/adapters.md", "examples/transformations"),
    ("docs/agents/metrics.md", "examples/transformations"),
];

/// Check each measuring example at all three levels: the same product where supported, a specific refusal otherwise.
/// The page's `regen` commands run first, in order, so that a command finds what an earlier one wrote; a command
/// with a placeholder (a word in capitals, an option in brackets) is a synopsis and runs nowhere.
#[cfg(unix)]
#[test]
fn every_measuring_example_of_the_other_pages_runs_at_the_three_levels()
-> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(ROOT).canonicalize()?;
    let regen = Path::new(env!("CARGO_BIN_EXE_regen"));
    let mut replayed = 0;
    let mut supported = 0;
    for (name, start) in MEASURING_PAGES {
        let scratch = Scratch::new();
        let tree = scratch.0.join("tree");
        copy_tree(
            &root.join("examples/transformations"),
            &tree.join("examples/transformations"),
        );
        std::fs::copy(
            root.join("examples/transformations/inputs/toml-compatible.json"),
            tree.join("input.json"),
        )?;
        let directory = tree.join(start);
        if name == "docs/reference.md" {
            std::fs::write(
                directory.join("policy.toml"),
                "name = \"policy\"\nlimit = 4\n",
            )?;
        }
        if name == "docs/agents/metrics.md" {
            std::fs::write(directory.join("s.yaml"), "n: 1\n")?;
            std::fs::write(directory.join("s.toml"), "n = 1\n")?;
            std::fs::write(directory.join("cases.json"), br#"{"format":"regen.measure-cases/2","title":"Example","cases":[{"id":"one","input":"inputs/toml-compatible.json"}]}"#)?;
        }
        let text = std::fs::read_to_string(root.join(name))?;
        for (info, block) in blocks(&text) {
            if info != "sh" {
                continue;
            }
            for line in block.replace("\\\n", " ").lines() {
                let words: Vec<&str> = line.split_whitespace().collect();
                // The INI example measures this run's candidate, not the retained fixture.
                if words.starts_with(&["python3", "candidate/ini_to_json.py"]) {
                    std::fs::create_dir_all(directory.join("made"))?;
                    let generated = Command::new("python3")
                        .arg("-B")
                        .args(words.iter().skip(1))
                        .current_dir(&directory)
                        .output()?;
                    assert!(
                        generated.status.success(),
                        "{name}: {}",
                        String::from_utf8_lossy(&generated.stderr)
                    );
                }
                // Only the commands that write files a measurement can read run here, never a server.
                if words.first() != Some(&"regen")
                    || !matches!(
                        words.get(1).copied(),
                        Some(
                            "convert"
                                | "normalize"
                                | "measure"
                                | "roundtrip"
                                | "trace"
                                | "evidence"
                        )
                    )
                    || words.iter().any(|word| {
                        word.contains(['[', '|', '$', '\'', '"'])
                            || word.starts_with("CASES")
                            || (word.chars().any(|c| c.is_ascii_uppercase())
                                && word
                                    .chars()
                                    .all(|c| c.is_ascii_uppercase() || c == '.' || c == '_'))
                    })
                {
                    continue;
                }
                let arguments: Vec<String> = words
                    .iter()
                    .skip(1)
                    .take_while(|word| !matches!(**word, ">" | "&&" | ";"))
                    .map(|word| (*word).to_owned())
                    .collect();
                let redirected = words
                    .iter()
                    .position(|word| *word == ">")
                    .and_then(|at| words.get(at + 1));
                let ran = Command::new(regen)
                    .args(&arguments)
                    .current_dir(&directory)
                    .env_remove("REGEN_EVIDENCE")
                    .output()?;
                if let Some(file) = redirected {
                    std::fs::write(directory.join(file), &ran.stdout)?;
                }
                if !levels::measuring(&arguments) {
                    continue;
                }
                let level = arguments
                    .windows(2)
                    .find_map(|pair| match pair {
                        [flag, level] if flag == "--evidence" => Some(level.as_str()),
                        _ => None,
                    })
                    .unwrap_or("none");
                if let Some(reason) = levels::unavailable(&arguments, level) {
                    levels::check_refusal(&ran, reason).map_err(|error| {
                        format!("{name}: regen {}: {error}", arguments.join(" "))
                    })?;
                } else {
                    assert!(
                        ran.status.success(),
                        "{name}: regen {}: {}",
                        arguments.join(" "),
                        String::from_utf8_lossy(&ran.stderr)
                    );
                }
                // A page may request complete evidence even when its conversion works
                // only at none and summary in this build.
                let exit = if levels::unavailable(&arguments, "none").is_some() {
                    3
                } else {
                    0
                };
                let replays = scratch.0.join(format!("levels-{replayed}"));
                std::fs::create_dir_all(&replays)?;
                levels::replay(regen, &directory, &arguments, None, &replays, Some(exit))
                    .map_err(|error| format!("{name}: {error}"))?;
                replayed += 1;
                if exit == 0 {
                    supported += 1;
                }
            }
        }
    }
    println!(
        "{replayed} measuring examples checked at all three levels; {supported} compared across supported levels"
    );
    assert!(replayed >= 12, "{replayed} measuring examples");
    assert!(
        supported >= 2,
        "both supplied INI examples work in every build"
    );
    Ok(())
}
