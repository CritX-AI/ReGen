// SPDX-License-Identifier: Apache-2.0
//! The two forms of a conversion's records through the built binary: the per-unit form and the compact
//! form (`regen_formats::records`). The compact form says what the per-unit form says: over the whole
//! example corpus the compact records expand to the per-unit records byte for byte, and `regen measure`
//! gives the same numbers, links and ends from either.
//!
//! Two digests name the invocation, not what happened to a unit, and so differ between a per-unit run and
//! a compact run of the same input: `invocation_sha256` (the invocation names the outputs the run declares)
//! and `operation.implementation.descriptor_sha256` (the descriptor names the result schema). The
//! provenance comparison takes both from the compact run; every other byte is compared as written.
use regen_formats::records;
use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-compact-records-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        fs::write(self.0.join(name), bytes).unwrap();
    }
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
    }
    fn exists(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
    fn run(&self, options: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .args(options)
            .output()
            .unwrap()
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn limits() -> regen_core::contracts::Limits {
    regen_core::capacity::SiteCapacity::LargeV1.limits()
}
fn text(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// One conversion of one example: the input, the command options that select it, and the files it reads beside it.
struct Case {
    input: &'static str,
    options: Vec<&'static str>,
    beside: Vec<&'static str>,
}
/// Every tracked example input, with each conversion this build runs on it: the same profile, and the declared
/// conversions of its format. A requirements example is listed where its feature is compiled.
fn corpus() -> Vec<Case> {
    let mut cases = Vec::new();
    let inputs = format!("{ROOT}/examples/transformations/inputs");
    let mut names: Vec<String> = fs::read_dir(&inputs)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    for name in names {
        let path: &'static str =
            Box::leak(format!("examples/transformations/inputs/{name}").into_boxed_str());
        let (format, further): (&str, &[&str]) = match name.rsplit('.').next() {
            Some("json") if cfg!(feature = "toml") => ("json", &["toml"]),
            Some("json") => ("json", &[]),
            Some("yaml") if cfg!(feature = "yaml") => ("yaml", &["json"]),
            Some("toml") if cfg!(feature = "toml") => ("toml", &["json"]),
            Some("jsonl") if cfg!(feature = "jsonl") => ("jsonl", &[]),
            _ => continue,
        };
        cases.push(Case {
            input: path,
            options: vec!["normalize", "--format", format],
            beside: Vec::new(),
        });
        for target in further {
            cases.push(Case {
                input: path,
                options: vec!["convert", "--from", format, "--to", target],
                beside: Vec::new(),
            });
        }
    }
    cases.push(Case {
        input: "examples/documentation/showcase/deployment.json",
        options: vec!["normalize", "--format", "json"],
        beside: Vec::new(),
    });
    #[cfg(feature = "toml")]
    cases.push(Case {
        input: "examples/documentation/showcase/deployment.json",
        options: vec!["convert", "--from", "json", "--to", "toml"],
        beside: Vec::new(),
    });
    let requirements = "examples/transformations/inputs/requirements";
    let lock = |name: &str| -> &'static str {
        Box::leak(format!("{requirements}/{name}").into_boxed_str())
    };
    if cfg!(feature = "reqif") {
        cases.push(Case {
            input: lock("lock.reqif"),
            options: vec!["normalize", "--format", "reqif"],
            beside: Vec::new(),
        });
    }
    if cfg!(feature = "sysml") {
        cases.push(Case {
            input: lock("lock.sysml"),
            options: vec!["normalize", "--format", "sysml"],
            beside: Vec::new(),
        });
    }
    if cfg!(feature = "rst") {
        cases.push(Case {
            input: lock("lock.rst"),
            options: vec![
                "normalize",
                "--format",
                "rst-needs",
                "--needs-config",
                "ubproject.toml",
            ],
            beside: vec![lock("ubproject.toml")],
        });
        cases.push(Case {
            input: lock("lock.needs.json"),
            options: vec!["normalize", "--format", "needs-json"],
            beside: Vec::new(),
        });
    }
    if cfg!(all(feature = "reqif", feature = "rst")) {
        cases.push(Case {
            input: lock("lock.reqif"),
            options: vec![
                "convert",
                "--from",
                "reqif",
                "--to",
                "rst-needs",
                "--needs-config",
                "ubproject.toml",
            ],
            beside: vec![lock("ubproject.toml")],
        });
        cases.push(Case {
            input: lock("lock.rst"),
            options: vec![
                "convert",
                "--from",
                "rst-needs",
                "--to",
                "reqif",
                "--needs-config",
                "ubproject.toml",
            ],
            beside: vec![lock("ubproject.toml")],
        });
    }
    if cfg!(all(feature = "reqif", feature = "sysml")) {
        cases.push(Case {
            input: lock("lock.reqif"),
            options: vec!["convert", "--from", "reqif", "--to", "sysml"],
            beside: Vec::new(),
        });
    }
    cases
}
// Lower bounds from the tracked inputs: the JSON normalizations, then the additional
// successes for each optional format. A full build still compares at least 30.
const MIN_COMPARED: usize = 19
    + 6 * cfg!(feature = "toml") as usize
    + 4 * cfg!(feature = "yaml") as usize
    + cfg!(feature = "jsonl") as usize;
/// Run one case in the selected form; the directory holds `per` or `compact` afterwards where it completed.
fn convert(directory: &Directory, case: &Case, form: Option<&str>, output: &str) -> Output {
    directory.write(
        "input",
        &fs::read(format!("{ROOT}/{}", case.input)).unwrap(),
    );
    for beside in &case.beside {
        directory.write(
            beside.rsplit('/').next().unwrap(),
            &fs::read(format!("{ROOT}/{beside}")).unwrap(),
        );
    }
    let mut options = case.options.clone();
    options.extend([
        "--input",
        "input",
        "--output",
        output,
        "--capacity",
        "large",
        "--json",
    ]);
    if let Some(form) = form {
        options.extend(["--records", form]);
    }
    directory.run(&options)
}
/// The value of the first `"name":"<64 hex>"` member in a record.
fn digest_member<'a>(record: &'a str, name: &str) -> &'a str {
    let at = record
        .find(&format!("\"{name}\":\""))
        .unwrap_or_else(|| panic!("{name}"))
        + name.len()
        + 4;
    &record[at..at + 64]
}

#[test]
fn every_example_expands_to_its_per_unit_records_byte_for_byte() {
    let (limits, mut compared, mut refused) = (limits(), 0, 0);
    for case in corpus() {
        let directory = Directory::new();
        let name = format!("{} {}", case.options.join(" "), case.input);
        let (per, compact) = (
            convert(&directory, &case, None, "per"),
            convert(&directory, &case, Some("compact"), "compact"),
        );
        // An example its format refuses is refused in either form, for the same cause.
        assert_eq!(
            per.status.code(),
            compact.status.code(),
            "{name}\n{}\n{}",
            text(&per),
            text(&compact)
        );
        if !per.status.success() {
            refused += 1;
            continue;
        }
        assert!(
            !directory.exists("per/format-source-units.json")
                && !records::is_compact(&directory.read("per/format-dispositions.json")),
            "{name}: a small source is recorded per unit by default"
        );
        let (source, output) = (
            directory.read("compact/format-source-units.json"),
            directory.read("compact/format-output-units.json"),
        );
        let tables = records::Tables::parse(&source, &output, &limits)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        // The same result, whatever the form of its records.
        let result = fs::read_dir(directory.0.join("per"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .find(|file| !file.starts_with("format-"))
            .unwrap();
        assert_eq!(
            directory.read(&format!("per/{result}")),
            directory.read(&format!("compact/{result}")),
            "{name}: result"
        );
        assert_eq!(
            directory.read("per/format-inventory.json").len(),
            directory.read("compact/format-inventory.json").len(),
            "{name}: inventory"
        );
        let dispositions = directory.read("compact/format-dispositions.json");
        assert!(records::is_compact(&dispositions), "{name}");
        let mut expanded = Vec::new();
        records::expand_dispositions(&dispositions, &tables, &limits, &mut expanded)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(
            expanded == directory.read("per/format-dispositions.json"),
            "{name}: the expanded dispositions differ from the per-unit record"
        );
        let mut expanded = Vec::new();
        records::expand_provenance(
            &directory.read("compact/format-provenance.json"),
            &tables,
            &limits,
            &mut expanded,
        )
        .unwrap_or_else(|error| panic!("{name}: {error}"));
        let (expanded, mut per_unit) = (
            String::from_utf8(expanded).unwrap(),
            String::from_utf8(directory.read("per/format-provenance.json")).unwrap(),
        );
        for member in ["invocation_sha256", "descriptor_sha256"] {
            let (from, to) = (
                digest_member(&per_unit, member).to_owned(),
                digest_member(&expanded, member).to_owned(),
            );
            assert_ne!(
                from, to,
                "{name}: {member} names the invocation of its own run"
            );
            per_unit = per_unit.replace(&from, &to);
        }
        assert!(
            expanded == per_unit,
            "{name}: the expanded provenance differs from the per-unit record"
        );
        // The compact form is smaller wherever a record has more than its header.
        assert!(
            dispositions.len() + source.len() + output.len()
                < directory.read("per/format-dispositions.json").len() + per_unit.len(),
            "{name}: size"
        );
        compared += 1;
    }
    let min_refused = if cfg!(any(feature = "toml", feature = "yaml", feature = "jsonl")) {
        3
    } else {
        0
    };
    assert!(
        compared >= MIN_COMPARED && refused >= min_refused,
        "the corpus: {compared} compared, {refused} refused in both forms"
    );
}

/// What may differ between the measurements of a per-unit and of a compact run, and nothing else: every
/// `evidence` list (the retained records by id, size and digest; a compact run retains its two unit tables as
/// well), and of the one metric that states the bytes of those records, `size.record_bytes`, its `value`, its
/// `from` and its `parts` (one part a record).
fn without_record_identity(mut document: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(object) => {
                object.remove("evidence");
                if object.get("id").and_then(Value::as_str) == Some("size.record_bytes") {
                    for member in ["value", "from", "parts"] {
                        object.remove(member);
                    }
                }
                object.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut document);
    document
}
#[test]
fn measure_gives_the_same_answers_from_either_form() {
    let mut measured = 0;
    for case in corpus() {
        // `measure` names its conversion by its two formats.
        let (from, to) = match case.options[0] {
            "normalize" => (case.options[2], case.options[2]),
            _ => (case.options[2], case.options[4]),
        };
        let directory = Directory::new();
        directory.write(
            "input",
            &fs::read(format!("{ROOT}/{}", case.input)).unwrap(),
        );
        for beside in &case.beside {
            directory.write(
                beside.rsplit('/').next().unwrap(),
                &fs::read(format!("{ROOT}/{beside}")).unwrap(),
            );
        }
        let run = |form: &str, output: &str| {
            let mut options = vec![
                "measure",
                "--from",
                from,
                "--to",
                to,
                "--input",
                "input",
                "--output",
                output,
                "--trace",
                "--json",
                "--records",
                form,
            ];
            options.extend(
                case.options
                    .iter()
                    .skip_while(|option| **option != "--needs-config"),
            );
            directory.run(&options)
        };
        let name = format!("{from} to {to} {}", case.input);
        let (per, compact) = (run("auto", "per"), run("compact", "compact"));
        assert_eq!(
            per.status.code(),
            compact.status.code(),
            "{name}\n{}\n{}",
            text(&per),
            text(&compact)
        );
        if !directory.exists("per/regen-trace.json") {
            continue;
        }
        assert!(
            directory.exists("compact/format-source-units.json")
                && !directory.exists("per/format-source-units.json"),
            "{name}"
        );
        for record in ["regen-metrics.json", "regen-trace.json"] {
            let read = |output: &str| -> Value {
                serde_json::from_slice(&directory.read(&format!("{output}/{record}"))).unwrap()
            };
            let (per, compact) = (read("per"), read("compact"));
            assert_eq!(
                without_record_identity(per.clone()),
                without_record_identity(compact.clone()),
                "{name}: {record}"
            );
            // What was set aside does differ, and is what it should be.
            if record == "regen-metrics.json" {
                let roles = |document: &Value| {
                    document["evidence"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|entry| entry["role"].as_str().unwrap().to_owned())
                        .collect::<Vec<_>>()
                };
                assert_eq!(
                    roles(&compact)
                        .iter()
                        .filter(|role| *role == "inventory")
                        .count(),
                    roles(&per)
                        .iter()
                        .filter(|role| *role == "inventory")
                        .count()
                        + 2,
                    "{name}: the two unit tables are retained records"
                );
            }
        }
        measured += 1;
    }
    assert!(
        measured >= MIN_COMPARED,
        "measured {measured} conversions in both forms"
    );
}

/// A JSON document of about `bytes` bytes: records of short members.
fn json_of(bytes: usize) -> Vec<u8> {
    let mut text = String::from("{\"requirements\":[");
    let mut number = 0;
    while text.len() < bytes {
        if number > 0 {
            text.push(',');
        }
        number += 1;
        text.push_str(&format!("{{\"id\":\"R{number:06}\",\"status\":\"approved\",\"priority\":{},\"text\":\"The controller shall report state {number} once per cycle.\"}}", number % 10));
    }
    text.push_str("]}\n");
    text.into_bytes()
}
#[test]
fn a_source_above_the_per_unit_size_gets_compact_grouped_records_by_default() {
    let (directory, limits) = (Directory::new(), limits());
    let input = json_of(300_000);
    assert!(input.len() > records::PER_UNIT_SOURCE_BYTES);
    directory.write("input.json", &input);
    let output = directory.run(&[
        "normalize",
        "--format",
        "json",
        "--input",
        "input.json",
        "--output",
        "out",
        "--capacity",
        "large",
        "--json",
    ]);
    assert!(output.status.success(), "{}", text(&output));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["convenience"]["records"], "compact");
    let (source, target) = (
        directory.read("out/format-source-units.json"),
        directory.read("out/format-output-units.json"),
    );
    let tables = records::Tables::parse(&source, &target, &limits).unwrap();
    // Grouped: a unit a typed value and a few groups, not a unit a character.
    assert!(
        tables.source.len() < input.len() / 8 && tables.source.len() > 1000,
        "{} units",
        tables.source.len()
    );
    let (mut typed, mut kept) = (0u64, 0u64);
    let rows = records::dispositions(
        &directory.read("out/format-dispositions.json"),
        Some(&tables),
        &limits,
        |row| {
            if row.unit.universe == regen_core::contracts::Universe::TypedValues {
                typed += 1;
                kept += u64::from(
                    matches!(row.disposition.as_str(), "mapped" | "passthrough")
                        && row.outputs.len() == 1,
                );
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(rows, tables.source.len() as u64, "one row a source unit");
    assert!(
        typed > 1000 && kept == typed,
        "{kept} of {typed} typed values are carried"
    );
    let mut expanded = Vec::new();
    records::expand_provenance(
        &directory.read("out/format-provenance.json"),
        &tables,
        &limits,
        &mut expanded,
    )
    .unwrap();
    let provenance: Value = serde_json::from_slice(&expanded).unwrap();
    assert_eq!(provenance["format"], "regen.provenance/1");
    // The same command names the next step where a limit refuses it: the bounded capacity holds 16 MiB a record.
    let reserved = directory.run(&[
        "normalize",
        "--format",
        "json",
        "--input",
        "input.json",
        "--output",
        "reserved",
        "--destination",
        "format-source-units.json",
        "--json",
    ]);
    assert_eq!(reserved.status.code(), Some(2), "{}", text(&reserved));
}
#[test]
fn a_small_source_whose_per_unit_records_do_not_fit_is_refused_with_the_next_step() {
    // Between 10 KB and the per-unit size a JSON source is recorded per unit by default, and a unit a character costs
    // more than either capacity holds a record. The form never depends on the capacity: the run is refused,
    // and the refusal names the compact form first (it keeps every record) and quick mode second.
    let directory = Directory::new();
    let input = json_of(48_000);
    assert!(input.len() > 10_000 && input.len() <= records::PER_UNIT_SOURCE_BYTES);
    directory.write("input.json", &input);
    for capacity in ["bounded", "large"] {
        let refused = directory.run(&[
            "normalize",
            "--format",
            "json",
            "--input",
            "input.json",
            "--output",
            &format!("auto-{capacity}"),
            "--capacity",
            capacity,
            "--json",
        ]);
        let said = text(&refused);
        assert_eq!(refused.status.code(), Some(5), "{capacity}: {said}");
        let (compact, quick) = (
            said.find("--records compact")
                .unwrap_or_else(|| panic!("{said}")),
            said.find("--mode quick")
                .unwrap_or_else(|| panic!("{said}")),
        );
        assert!(
            said.contains("limit_exceeded") && compact < quick,
            "{capacity}: {said}"
        );
        assert!(
            !directory.exists(&format!("auto-{capacity}")),
            "{capacity}: nothing is installed"
        );
        let written = directory.run(&[
            "normalize",
            "--format",
            "json",
            "--input",
            "input.json",
            "--output",
            &format!("compact-{capacity}"),
            "--capacity",
            capacity,
            "--records",
            "compact",
            "--json",
        ]);
        assert!(written.status.success(), "{capacity}: {}", text(&written));
        assert!(records::is_compact(
            &directory.read(&format!("compact-{capacity}/format-dispositions.json"))
        ));
    }
    let unknown = directory.run(&[
        "normalize",
        "--format",
        "json",
        "--input",
        "input.json",
        "--output",
        "unknown",
        "--records",
        "per-unit",
    ]);
    assert!(
        unknown.status.code() == Some(2)
            && text(&unknown).contains("--records requires auto or compact"),
        "{}",
        text(&unknown)
    );
}
#[cfg(feature = "markdown")]
#[test]
fn a_profile_without_an_address_model_keeps_its_per_unit_records_at_any_size() {
    // CommonMark has no typed-value address model. Under `auto` its records stay per unit above the size at
    // which an addressed profile becomes compact; only an explicit `--records compact` is refused.
    let directory = Directory::new();
    let mut input = String::from("# Lock\n\nThe controller shall engage the lock.\n\n");
    // A run of spaces is one lexical unit: a large source with few units, so its per-unit records fit.
    for _ in 0..200 {
        input.push_str(&" ".repeat(1000));
        input.push('\n');
    }
    assert!(input.len() > records::PER_UNIT_SOURCE_BYTES);
    directory.write("input.md", input.as_bytes());
    let written = directory.run(&[
        "normalize",
        "--format",
        "commonmark",
        "--input",
        "input.md",
        "--output",
        "out",
        "--capacity",
        "large",
        "--json",
    ]);
    assert!(written.status.success(), "{}", text(&written));
    let report: Value = serde_json::from_slice(&written.stdout).unwrap();
    assert!(
        report["convenience"].get("records").is_none()
            && !directory.exists("out/format-source-units.json")
    );
    let dispositions = directory.read("out/format-dispositions.json");
    assert!(!records::is_compact(&dispositions));
    // The per-unit dispositions name no invocation: their bytes are those every build writes for this source.
    assert_eq!(
        regen_core::sha256(&dispositions),
        MARKDOWN_DISPOSITIONS_SHA256,
        "{} bytes",
        dispositions.len()
    );
    let refused = directory.run(&[
        "normalize",
        "--format",
        "commonmark",
        "--input",
        "input.md",
        "--output",
        "compact",
        "--capacity",
        "large",
        "--records",
        "compact",
        "--json",
    ]);
    assert!(
        refused.status.code() == Some(3) && text(&refused).contains("compact_records"),
        "{}",
        text(&refused)
    );
}
#[cfg(feature = "markdown")]
const MARKDOWN_DISPOSITIONS_SHA256: &str =
    "62397625a57d0ce74b963b26ace3052a61d5b149ad68acac3864afa6094a208f";

/// The syntax groups of a unit table: type path and stated count.
fn syntax_groups(table: &records::UnitTable<'_>) -> Vec<(Vec<String>, u64)> {
    table
        .units()
        .map(Result::unwrap)
        .filter(|unit| {
            unit.universe == regen_core::contracts::Universe::Syntax
                && unit.path.len() >= 2
                && unit.path[unit.path.len() - 2] == "units"
        })
        .map(|unit| {
            (
                unit.path[..unit.path.len() - 2].to_vec(),
                unit.path.last().unwrap().parse().unwrap(),
            )
        })
        .collect()
}
#[test]
fn a_long_array_is_one_group_of_numbered_units_with_its_exact_count() {
    // A format numbers the items of an array, the tables of a table array and the records of a stream. Recorded
    // grouped, the units of one numbering role are one group whatever their number, so a regular input of any
    // length has a few dozen groups; the count a group states stays exact.
    const ITEMS: usize = 5000;
    let line =
        |number: usize| format!("The controller shall report state {number} once per cycle.");
    let text = &line;
    type Case = (
        &'static str,
        &'static str,
        String,
        Vec<(&'static [&'static str], u64)>,
    );
    let cases: &[Case] = &[
        (
            "json",
            "input.json",
            format!(
                "[{}]\n",
                (0..ITEMS)
                    .map(|n| format!("\"{}\"", text(n)))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            vec![(&["json", "ordinal"], ITEMS as u64)],
        ),
        #[cfg(feature = "toml")]
        (
            "toml",
            "input.toml",
            format!(
                "items = [{}]\n",
                (0..ITEMS)
                    .map(|n| format!("\"{}\"", text(n)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            vec![(&["toml", "ordinal"], ITEMS as u64)],
        ),
        #[cfg(feature = "toml")]
        (
            "toml",
            "tables.toml",
            (0..ITEMS)
                .map(|n| format!("[[item]]\ntext = \"{}\"\n", text(n)))
                .collect::<String>(),
            vec![(&["toml", "table-ordinal"], ITEMS as u64)],
        ),
        #[cfg(feature = "jsonl")]
        (
            "jsonl",
            "input.jsonl",
            (0..ITEMS)
                .map(|n| format!("{{\"text\":\"{}\"}}\n", text(n)))
                .collect::<String>(),
            vec![(&["jsonl", "record"], ITEMS as u64)],
        ),
        #[cfg(feature = "yaml")]
        (
            "yaml",
            "input.yaml",
            (0..ITEMS)
                .map(|n| format!("- {}\n", text(n)))
                .collect::<String>(),
            Vec::new(),
        ),
    ];
    let limits = limits();
    for (format, name, input, expected) in cases {
        assert!(input.len() > records::PER_UNIT_SOURCE_BYTES, "{name}");
        let directory = Directory::new();
        directory.write(name, input.as_bytes());
        let written = directory.run(&[
            "normalize",
            "--format",
            format,
            "--input",
            name,
            "--output",
            "out",
            "--capacity",
            "large",
            "--json",
        ]);
        assert!(
            written.status.success(),
            "{name}: {}",
            crate::text(&written)
        );
        let (source, output) = (
            directory.read("out/format-source-units.json"),
            directory.read("out/format-output-units.json"),
        );
        let tables = records::Tables::parse(&source, &output, &limits).unwrap();
        let groups = syntax_groups(&tables.source);
        assert!(groups.len() < 64, "{name}: {} syntax groups", groups.len());
        // No group lost a distinction: each type path is stated once.
        let mut paths: Vec<&Vec<String>> = groups.iter().map(|(path, _)| path).collect();
        paths.sort();
        paths.dedup();
        assert_eq!(paths.len(), groups.len(), "{name}");
        for (path, count) in expected {
            assert_eq!(
                groups
                    .iter()
                    .find(|(found, _)| found.iter().map(String::as_str).eq(path.iter().copied()))
                    .map(|(_, count)| *count),
                Some(*count),
                "{name}: {path:?} in {groups:?}"
            );
        }
        let typed = tables
            .source
            .units()
            .map(Result::unwrap)
            .filter(|unit| unit.universe == regen_core::contracts::Universe::TypedValues)
            .count();
        assert!(
            typed > ITEMS,
            "{name}: {typed} typed values stay one unit each"
        );
    }
}

#[cfg(feature = "toml")]
#[test]
fn the_fixture_conversion_writes_the_compact_fixtures() {
    // The fixtures of the carriers (`regen-core/contracts/fixtures/compact`) are the records of this conversion.
    // The host admitted them against the carrier schemas when the run completed; the records that name no build
    // (the two unit tables and the dispositions) are the fixture bytes, and the provenance differs from its
    // fixture only in the digests of the build that wrote it.
    let directory = Directory::new();
    directory.write(
        "input.json",
        &fs::read(format!(
            "{ROOT}/examples/transformations/inputs/toml-compatible.json"
        ))
        .unwrap(),
    );
    let written = directory.run(&[
        "convert",
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "input.json",
        "--output",
        "out",
        "--records",
        "compact",
        "--json",
    ]);
    assert!(written.status.success(), "{}", text(&written));
    let fixture = |name: &str| {
        fs::read(format!(
            "{ROOT}/crates/regen-core/contracts/fixtures/compact/{name}"
        ))
        .unwrap()
    };
    for (file, name) in [
        ("format-source-units.json", "example.source-units.json"),
        ("format-output-units.json", "example.output-units.json"),
        ("format-dispositions.json", "example.dispositions.json"),
    ] {
        assert!(
            directory.read(&format!("out/{file}")) == fixture(name),
            "{name}"
        );
    }
    let (written, expected): (Vec<Value>, Vec<Value>) = (
        serde_json::from_slice(&directory.read("out/format-provenance.json")).unwrap(),
        serde_json::from_slice(&fixture("example.provenance.json")).unwrap(),
    );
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
}

/// Every `--input` of a case of the example runner that converts, normalizes, round-trips or measures.
fn runner_inputs(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Array(items) => {
            let words: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
            if words.len() == items.len()
                && words
                    .iter()
                    .any(|word| ["convert", "normalize", "roundtrip", "measure"].contains(word))
            {
                found.extend(
                    words
                        .windows(2)
                        .filter(|pair| pair[0] == "--input")
                        .map(|pair| pair[1].to_owned()),
                );
            }
            items.iter().for_each(|item| runner_inputs(item, found));
        }
        Value::Object(members) => members
            .values()
            .for_each(|member| runner_inputs(member, found)),
        _ => {}
    }
}
#[test]
fn every_tracked_conversion_input_stays_per_unit_with_a_margin() {
    // The records of the tracked examples are bound by digest in their expectations, and a source above
    // `PER_UNIT_SOURCE_BYTES` gets the compact form. An example that grows towards that size is met here, before
    // its expectations change: keep it smaller, or raise the constant with its reason.
    const MARGIN: u64 = 16_384;
    let mut inputs: Vec<String> = corpus().iter().map(|case| case.input.to_owned()).collect();
    let cases: Value = serde_json::from_slice(
        &fs::read(format!("{ROOT}/examples/transformations/cases.json")).unwrap(),
    )
    .unwrap();
    let mut named = Vec::new();
    runner_inputs(&cases, &mut named);
    inputs.extend(
        named
            .into_iter()
            .map(|path| format!("examples/transformations/{path}")),
    );
    inputs.sort();
    inputs.dedup();
    let sizes: Vec<(u64, &String)> = inputs
        .iter()
        .filter_map(|path| {
            fs::metadata(format!("{ROOT}/{path}"))
                .ok()
                .map(|file| (file.len(), path))
        })
        .collect();
    // 36 inputs in a default build; `corpus()` adds four `lock.*` inputs with the requirements features.
    assert!(
        sizes.len() >= 30,
        "{} tracked conversion inputs were found",
        sizes.len()
    );
    let (largest, path) = sizes.iter().max().unwrap();
    assert!(
        largest + MARGIN <= records::PER_UNIT_SOURCE_BYTES as u64,
        "{path} has {largest} bytes: within {MARGIN} of the per-unit size {}",
        records::PER_UNIT_SOURCE_BYTES
    );
}
