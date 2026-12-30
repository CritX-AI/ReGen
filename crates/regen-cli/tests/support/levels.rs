// SPDX-License-Identifier: Apache-2.0
//! An example's measuring command at the three evidence levels.
//!
//! A command of `measure`, `roundtrip` or `trace` that a page or a skill shows runs again once per level, each
//! time into an output directory of its own under a scratch directory, with any `--evidence` and `--output` of
//! the example replaced. Supported levels give the same exit and product: the same files under the
//! output directory apart from the companion, byte for byte, and for `trace` the same standard output. The
//! companion is the level's own: none at `none`, `regen-summary.json` at `summary`, `regen-evidence.zip` at
//! `complete`, and none where the command was refused. `regen-timing.json` holds clock values and is compared by
//! presence only. Without `evidence-zip`, `complete` must refuse the command before installing any file.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

const LEVELS: [&str; 3] = ["none", "summary", "complete"];
const COMPANIONS: [&str; 2] = ["regen-summary.json", "regen-evidence.zip"];
const CLOCKED: &str = "regen-timing.json";

/// Whether the arguments after `regen` are a measuring command.
pub(crate) fn measuring<S: AsRef<str>>(arguments: &[S]) -> bool {
    matches!(
        arguments.first().map(AsRef::as_ref),
        Some("measure" | "roundtrip" | "trace")
    )
}

/// Admission checks the evidence level before the formats, then the optional explorer.
/// The INI examples supply their own elements and need no compiled INI reader.
pub(crate) fn unavailable(arguments: &[String], level: &str) -> Option<&'static str> {
    use regen_formats::Profile;
    if level == "complete" && !cfg!(feature = "evidence-zip") {
        return Some("evidence_zip_unavailable");
    }
    // This projection needs the CLI comparison even if another package
    // selected the TOML reader for the whole workspace.
    let has = |flag: &str, value: &str| arguments.windows(2).any(|pair| pair == [flag, value]);
    if !cfg!(any(
        feature = "toml",
        feature = "frontmatter",
        feature = "rst"
    )) && arguments.first().is_some_and(|verb| verb == "roundtrip")
        && has("--from", "toml")
        && has("--via", "json")
        && has("--relation", "toml-values")
    {
        return Some("format_feature");
    }
    for pair in arguments.windows(2) {
        if let [flag, format] = pair
            && matches!(flag.as_str(), "--from" | "--to" | "--via")
            && match format.as_str() {
                "toml" => !Profile::Toml.available(),
                "yaml" => !Profile::Yaml.available(),
                _ => false,
            }
        {
            return Some("format_feature");
        }
    }
    (!cfg!(feature = "diagram") && arguments.iter().any(|arg| arg == "--explore"))
        .then_some("explore_unavailable")
}

pub(crate) fn check_refusal(ran: &std::process::Output, expected: &str) -> Result<(), String> {
    let stderr = String::from_utf8_lossy(&ran.stderr);
    let diagnosed = if ran.stdout.is_empty() {
        stderr.starts_with(&format!("regen: {expected}:"))
    } else {
        serde_json::from_slice::<serde_json::Value>(&ran.stdout).is_ok_and(|report| {
            report
                .pointer("/diagnostics/0/code")
                .and_then(serde_json::Value::as_str)
                == Some(expected)
        })
    };
    if ran.status.code() != Some(3) || !diagnosed {
        return Err(format!(
            "expected {expected} (exit 3), got {}: {}{stderr}",
            ran.status,
            String::from_utf8_lossy(&ran.stdout)
        ));
    }
    Ok(())
}

/// The measuring commands of a shell block, in order, each with its words, the lines joined at a trailing
/// backslash and the words after a redirection, a pipe or a list operator left out. A command after `cd` in the
/// same block is left out, since it runs elsewhere; so is one with a quote or an expansion, which no example has.
pub(crate) fn commands(block: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    for line in block.replace("\\\n", " ").lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first() == Some(&"cd") {
            break;
        }
        if words.first() != Some(&"regen") {
            continue;
        }
        let words: Vec<String> = words
            .iter()
            .skip(1)
            .take_while(|word| !matches!(**word, ">" | ">>" | "|" | "&&" | "||" | ";" | "2>&1"))
            .map(|word| (*word).to_owned())
            .collect();
        if measuring(&words)
            && !words
                .iter()
                .any(|word| word.contains(['\'', '"', '$', '`', '*']))
        {
            found.push(words);
        }
    }
    found
}

/// The files under `directory`, by their path relative to it.
fn files(
    directory: &Path,
    under: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Ok(());
    };
    for entry in entries {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.is_dir() {
            files(&path, under, out)?;
        } else {
            let name = path
                .strip_prefix(under)
                .map_err(|error| error.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = std::fs::read(&path).map_err(|error| format!("{name}: {error}"))?;
            out.insert(name, bytes);
        }
    }
    Ok(())
}

/// What one level delivered: the exit code, the product files and standard output where it is the product.
type Delivered = (Option<i32>, BTreeMap<String, Vec<u8>>, Vec<u8>);

/// Run `arguments` (after `regen`) in `directory` at each level and compare what they deliver; each run exits
/// with `exit` where it is given. `stdin`, where given, is read on standard input. `measure` and `roundtrip` take
/// a portable `--output` only, so theirs is a new directory beside the command's, removed afterwards; `trace`'s
/// is under `scratch`. Returns the number of runs.
pub(crate) fn replay(
    regen: &Path,
    directory: &Path,
    arguments: &[String],
    stdin: Option<&Path>,
    scratch: &Path,
    exit: Option<i32>,
) -> Result<usize, String> {
    let place = format!("regen {}", arguments.join(" "));
    let mut kept = Vec::new();
    let mut skip = false;
    for word in arguments {
        if skip {
            skip = false;
            continue;
        }
        if matches!(word.as_str(), "--evidence" | "--output") {
            skip = true;
            continue;
        }
        if word.starts_with("--evidence=") || word.starts_with("--output=") {
            continue;
        }
        kept.push(word.clone());
    }
    let mut delivered: Vec<(&str, Delivered)> = Vec::new();
    for level in LEVELS {
        let tracing = arguments.first().map(String::as_str) == Some("trace");
        let named = format!(
            "levels-replay-{}-{}-{level}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let output: PathBuf = if tracing {
            scratch.join(&named)
        } else {
            directory.join(&named)
        };
        // `trace` installs its companion into an existing directory.
        if tracing {
            std::fs::create_dir_all(&output).map_err(|error| error.to_string())?;
        }
        let mut process = Command::new(regen);
        process
            .current_dir(directory)
            .args(&kept)
            .args(["--evidence", level, "--output"])
            .env_remove("REGEN_EVIDENCE");
        if tracing {
            process.arg(&output);
        } else {
            process.arg(&named);
        }
        if let Some(path) = stdin {
            process.stdin(std::fs::File::open(path).map_err(|error| error.to_string())?);
        }
        let ran = process.output().map_err(|error| error.to_string())?;
        let mut installed = BTreeMap::new();
        files(&output, &output, &mut installed)?;
        if output.exists() {
            std::fs::remove_dir_all(&output).map_err(|error| error.to_string())?;
        }
        let code = ran.status.code();
        if let Some(reason) = unavailable(arguments, level) {
            check_refusal(&ran, reason).map_err(|error| format!("{place} at {level}: {error}"))?;
            if !installed.is_empty() {
                return Err(format!(
                    "{place} at {level}: installed files despite {reason}"
                ));
            }
            if reason == "evidence_zip_unavailable" {
                continue;
            }
        }
        if exit.is_some_and(|exit| code != Some(exit)) {
            return Err(format!(
                "{place} at {level}: exit {code:?}, expected {exit:?}: {}",
                String::from_utf8_lossy(&ran.stderr)
            ));
        }
        let present: Vec<&str> = COMPANIONS
            .into_iter()
            .filter(|name| installed.contains_key(*name))
            .collect();
        let expected: &[&str] = match (code, level) {
            (Some(0), "summary") => &["regen-summary.json"],
            (Some(0), "complete") => &["regen-evidence.zip"],
            _ => &[],
        };
        if present != expected {
            return Err(format!(
                "{place} at {level}: companions {present:?}, expected {expected:?}; {}",
                String::from_utf8_lossy(&ran.stderr)
            ));
        }
        for name in COMPANIONS {
            installed.remove(name);
        }
        if let Some(timing) = installed.get_mut(CLOCKED) {
            timing.clear();
        }
        let stdout = if arguments.first().map(String::as_str) == Some("trace") {
            ran.stdout
        } else {
            Vec::new()
        };
        delivered.push((level, (code, installed, stdout)));
    }
    let mut runs = delivered.iter();
    if let Some((_, first)) = runs.next() {
        for (level, other) in runs {
            if other.0 != first.0 {
                return Err(format!(
                    "{place}: exit {:?} at {level}, {:?} at none",
                    other.0, first.0
                ));
            }
            if other.1 != first.1 {
                let names = |of: &Delivered| of.1.keys().cloned().collect::<Vec<_>>();
                let differing: Vec<&String> = first
                    .1
                    .iter()
                    .filter(|(name, bytes)| other.1.get(*name) != Some(*bytes))
                    .map(|(name, _)| name)
                    .collect();
                return Err(format!(
                    "{place}: the products at {level} differ from those at none: {:?} against {:?}, differing {differing:?}",
                    names(other),
                    names(first)
                ));
            }
            if other.2 != first.2 {
                return Err(format!(
                    "{place}: standard output at {level} differs from that at none"
                ));
            }
        }
    }
    Ok(LEVELS.len())
}
