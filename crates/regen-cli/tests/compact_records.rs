// SPDX-License-Identifier: Apache-2.0
//! The two forms of a conversion's records through the built binary: the per-unit form and the compact
//! form (`regen_formats::records`). The compact form says what the per-unit form says: `regen measure`
//! gives the same numbers, links and ends from either. `convert` and `normalize` keep their records only in a
//! complete run record (`--evidence complete`), always in the compact form; the tests below read them from that
//! record through the library's reader. That the compact rows of the whole example corpus expand to the
//! per-unit records 2.0 installed is shown by `format_cli::evidence_tests` in the binary's own tests.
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
#[cfg(feature = "evidence-zip")]
fn limits() -> regen_core::contracts::Limits {
    regen_core::capacity::SiteCapacity::LargeV1.limits()
}
/// The members of the complete record that a run kept in `out`, read through the library's reader and
/// written as files to `{out}-record/`.
#[cfg(feature = "evidence-zip")]
fn keep_record(directory: &Directory, out: &str) -> Fallible<()> {
    let mut archive = regen_core::evidence::read::Archive::open(fs::File::open(
        directory.0.join(out).join("regen-evidence.zip"),
    )?)?;
    let kept = directory.0.join(format!("{out}-record"));
    fs::create_dir_all(&kept)?;
    let names: Vec<String> = archive.members().iter().map(|m| m.path.clone()).collect();
    for name in names {
        let mut bytes = Vec::new();
        archive.read(&name, &mut bytes)?;
        fs::write(kept.join(name), bytes)?;
    }
    Ok(())
}
type Fallible<T> = Result<T, Box<dyn std::error::Error>>;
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

#[test]
fn measure_gives_the_same_answers_from_either_form() -> Fallible<()> {
    let mut measured = 0;
    for case in corpus() {
        // `measure` names its conversion by its two formats.
        let (from, to) = match case.options.as_slice() {
            ["normalize", "--format", format, ..] => (*format, *format),
            ["convert", "--from", from, "--to", to, ..] => (*from, *to),
            _ => return Err(format!("unknown conversion: {:?}", case.options).into()),
        };
        let directory = Directory::new();
        directory.write("input", &fs::read(format!("{ROOT}/{}", case.input))?);
        for beside in &case.beside {
            directory.write(
                beside.rsplit('/').next().ok_or("missing fixture name")?,
                &fs::read(format!("{ROOT}/{beside}"))?,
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
                "--evidence",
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
        // Compare live decisions with retained compact rows, or with the summary tally
        // when this build cannot retain rows. Request complete evidence in either build.
        let per = run("none", "per");
        let complete = run("complete", "complete");
        let (other, out, companion) = if cfg!(feature = "evidence-zip") {
            (complete, "complete", "regen-evidence.zip")
        } else {
            assert_eq!(
                complete.status.code(),
                Some(3),
                "{name}: {}",
                text(&complete)
            );
            let refusal: Value = serde_json::from_slice(&complete.stdout)?;
            assert_eq!(
                refusal
                    .pointer("/diagnostics/0/code")
                    .and_then(Value::as_str),
                Some("evidence_zip_unavailable"),
                "{name}: {refusal}"
            );
            assert!(!directory.exists("complete"), "{name}");
            (run("summary", "summary"), "summary", "regen-summary.json")
        };
        assert_eq!(
            per.status.code(),
            other.status.code(),
            "{name}\n{}\n{}",
            text(&per),
            text(&other)
        );
        let traced = directory.exists("per/regen-trace.json");
        assert_eq!(
            traced,
            directory.exists(&format!("{out}/regen-trace.json")),
            "{name}"
        );
        if !traced {
            continue;
        }
        assert!(
            directory.exists(&format!("{out}/{companion}"))
                && !directory.exists("per/format-source-units.json")
                && !directory.exists(&format!("{out}/format-source-units.json")),
            "{name}"
        );
        for record in ["regen-metrics.json", "regen-trace.json"] {
            let read = |output: &str| {
                serde_json::from_slice::<Value>(&directory.read(&format!("{output}/{record}")))
            };
            assert_eq!(read("per")?, read(out)?, "{name}: {record}");
        }
        measured += 1;
    }
    assert!(
        measured >= MIN_COMPARED,
        "measured {measured} conversions at both supported levels"
    );
    Ok(())
}

#[cfg(feature = "evidence-zip")]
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
#[cfg(feature = "evidence-zip")]
#[test]
fn a_source_above_the_per_unit_size_gets_compact_grouped_records_by_default() -> Fallible<()> {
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
        "--evidence",
        "complete",
        "--json",
    ]);
    assert!(output.status.success(), "{}", text(&output));
    let report: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(
        report.pointer("/evidence/level"),
        Some(&serde_json::json!("complete"))
    );
    keep_record(&directory, "out")?;
    let (source, target) = (
        directory.read("out-record/format-source-units.json"),
        directory.read("out-record/format-output-units.json"),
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
        &directory.read("out-record/format-dispositions.json"),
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
    )?;
    assert_eq!(rows, tables.source.len() as u64, "one row a source unit");
    assert!(
        typed > 1000 && kept == typed,
        "{kept} of {typed} typed values are carried"
    );
    let mut expanded = Vec::new();
    records::expand_provenance(
        &directory.read("out-record/format-provenance.json"),
        &tables,
        &limits,
        &mut expanded,
    )?;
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
    Ok(())
}
/// A conversion at `--evidence LEVEL` into `out`: its output.
#[cfg(feature = "evidence-zip")]
fn at_level(directory: &Directory, options: &[&str], level: &str, out: &str) -> Output {
    directory.run(&[options, &["--output", out, "--evidence", level, "--json"]].concat())
}
/// The names of the files directly in `out`.
#[cfg(feature = "evidence-zip")]
fn names(directory: &Directory, out: &str) -> Fallible<Vec<String>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory.0.join(out))? {
        found.push(entry?.file_name().to_string_lossy().into_owned());
    }
    found.sort();
    Ok(found)
}
/// A dense source that 2.0 recorded per unit until its records overflowed: at both capacities `none` installs
/// the result alone, and `complete` keeps compact rows in its record. The removed `--records` names its
/// replacement.
#[cfg(feature = "evidence-zip")]
#[test]
fn dense_records_are_compact_in_the_complete_record_at_both_capacities() -> Fallible<()> {
    let directory = Directory::new();
    let input = json_of(48_000);
    assert!(input.len() > 10_000 && input.len() <= records::PER_UNIT_SOURCE_BYTES);
    directory.write("input.json", &input);
    let options = ["normalize", "--format", "json", "--input", "input.json"];
    for capacity in ["bounded", "large"] {
        let options = [&options[..], &["--capacity", capacity]].concat();
        let none = at_level(&directory, &options, "none", &format!("none-{capacity}"));
        assert!(none.status.success(), "{capacity}: {}", text(&none));
        assert_eq!(
            names(&directory, &format!("none-{capacity}"))?,
            ["result.json"]
        );
        let out = format!("complete-{capacity}");
        let complete = at_level(&directory, &options, "complete", &out);
        assert!(complete.status.success(), "{capacity}: {}", text(&complete));
        keep_record(&directory, &out)?;
        assert!(records::is_compact(
            &directory.read(&format!("{out}-record/format-dispositions.json"))
        ));
        assert_eq!(
            directory.read(&format!("none-{capacity}/result.json")),
            directory.read(&format!("{out}/result.json"))
        );
    }
    let removed = directory.run(
        &[
            &options[..],
            &["--output", "removed", "--records", "per-unit"],
        ]
        .concat(),
    );
    assert!(
        removed.status.code() == Some(2)
            && text(&removed).contains("--records was removed")
            && text(&removed).contains("--evidence complete"),
        "{}",
        text(&removed)
    );
    Ok(())
}

/// C01's shape, 1,000 integer fields: 2.0.0 refused its per-unit records at the bounded capacity. Every level
/// converts at both capacities with the same result, the complete record keeps its output unit table, and a
/// measurement still reads the same metrics from either record form; a set member keeps its 2.0 refusal.
#[cfg(all(feature = "toml", feature = "evidence-zip"))]
#[test]
fn dense_json_to_toml_keeps_every_compact_byte_and_set_member_refusal() -> Fallible<()> {
    let directory = Directory::new();
    let fields = (0..1000)
        .map(|i| format!("\"field_{i:04}\":{i}"))
        .collect::<Vec<_>>()
        .join(",");
    directory.write("input", format!("{{{fields}}}\n").as_bytes());
    let options = [
        "convert", "--from", "json", "--to", "toml", "--input", "input",
    ];
    for capacity in ["bounded", "large"] {
        let options = [&options[..], &["--capacity", capacity]].concat();
        for level in ["none", "complete"] {
            let out = format!("{level}-{capacity}");
            let output = at_level(&directory, &options, level, &out);
            assert!(output.status.success(), "{out}: {}", text(&output));
        }
        assert_eq!(
            directory.read(&format!("none-{capacity}/result.toml")),
            directory.read(&format!("complete-{capacity}/result.toml"))
        );
        keep_record(&directory, &format!("complete-{capacity}"))?;
        assert!(directory.exists(&format!(
            "complete-{capacity}-record/format-output-units.json"
        )));
    }
    assert_eq!(
        directory.read("none-bounded/result.toml"),
        directory.read("none-large/result.toml")
    );
    // The same product with and without a retained record.
    for (name, level) in [("inverse", "none"), ("inverse-complete", "complete")] {
        let output = directory.run(&[
            "measure",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "input",
            "--output",
            name,
            "--inverse",
            "--evidence",
            level,
        ]);
        assert!(output.status.success(), "{}", text(&output));
    }
    assert_eq!(
        directory.read("inverse/regen-metrics.json"),
        directory.read("inverse-complete/regen-metrics.json")
    );
    directory.write("cases.json", br#"{"format":"regen.measure-cases/1","title":"Dense","cases":[{"id":"dense","input":"input"}]}"#);
    let set = directory.run(&[
        "measure",
        "--from",
        "json",
        "--to",
        "toml",
        "--cases",
        "cases.json",
        "--output",
        "set",
    ]);
    assert!(set.status.success(), "{}", text(&set));
    // 2.0 refused this member at its per-unit record limit; read from compact rows it completes.
    let member: Value = serde_json::from_slice(&directory.read("set/members/dense.metrics.json"))?;
    assert_eq!(
        member.get("disposition"),
        Some(&serde_json::json!("completed"))
    );
    Ok(())
}

/// Around the size at which 2.0 switched to compact records: `none` installs the result alone, and the complete
/// record keeps both unit tables, at every size.
#[cfg(feature = "evidence-zip")]
#[test]
fn sources_around_the_former_size_cutoff_keep_compact_rows_in_the_record() -> Fallible<()> {
    let directory = Directory::new();
    let cutoff = records::PER_UNIT_SOURCE_BYTES;
    for bytes in [cutoff - 1, cutoff, cutoff + 1] {
        let mut input = Vec::from(b"{}".as_slice());
        input.resize(bytes, b' ');
        directory.write("input", &input);
        let options = ["normalize", "--format", "json", "--input", "input"];
        let none = at_level(&directory, &options, "none", &format!("none-{bytes}"));
        assert!(none.status.success(), "{}", text(&none));
        assert_eq!(
            names(&directory, &format!("none-{bytes}"))?,
            ["result.json"]
        );
        let out = format!("complete-{bytes}");
        let complete = at_level(&directory, &options, "complete", &out);
        assert!(complete.status.success(), "{}", text(&complete));
        keep_record(&directory, &out)?;
        for table in ["format-source-units.json", "format-output-units.json"] {
            assert!(
                directory.exists(&format!("{out}-record/{table}")),
                "{bytes}: {table}"
            );
        }
    }
    Ok(())
}

/// A dense requirements file at the default capacity: the complete record keeps its compact rows.
#[cfg(all(feature = "sysml", feature = "evidence-zip"))]
#[test]
fn dense_requirements_keep_the_compact_records_at_default_capacity() -> Fallible<()> {
    use std::fmt::Write as _;
    let directory = Directory::new();
    let mut input = String::from("package P {\n");
    for i in 0..3800 {
        writeln!(input, "requirement R{i} {{ doc /* x */ }}")?;
    }
    input.push_str("}\n");
    assert!(input.len() <= records::PER_UNIT_SOURCE_BYTES);
    directory.write("input", input.as_bytes());
    let run = at_level(
        &directory,
        &["normalize", "--format", "sysml", "--input", "input"],
        "complete",
        "out",
    );
    assert!(run.status.success(), "{}", text(&run));
    keep_record(&directory, "out")?;
    assert!(records::is_compact(
        &directory.read("out-record/format-dispositions.json")
    ));
    assert!(directory.exists("out-record/format-source-units.json"));
    Ok(())
}

/// A dense CommonMark source whose 2.0 per-unit records exceeded the record limit: it converts at every level,
/// and `none` installs the result alone.
#[cfg(all(feature = "markdown", feature = "evidence-zip"))]
#[test]
fn a_dense_unaddressed_input_converts_at_every_level() -> Fallible<()> {
    let directory = Directory::new();
    directory.write("input", &vec![b'a'; 30_000]);
    for level in ["none", "summary", "complete"] {
        let output = at_level(
            &directory,
            &["normalize", "--format", "commonmark", "--input", "input"],
            level,
            level,
        );
        assert_eq!(output.status.code(), Some(0), "{level}: {}", text(&output));
        assert_eq!(
            names(&directory, level)?.len(),
            1 + usize::from(level != "none")
        );
    }
    assert_eq!(names(&directory, "none")?, ["result.md"]);
    Ok(())
}
/// CommonMark has no typed-value address model. Its complete record states its rows by occurrence, and the
/// dispositions expand to the bytes 2.0 wrote per unit for the same source: no row names an invented unit.
#[cfg(all(feature = "markdown", feature = "evidence-zip"))]
#[test]
fn a_profile_without_an_address_model_expands_to_its_per_unit_records_at_any_size() -> Fallible<()>
{
    let directory = Directory::new();
    let mut input = String::from("# Lock\n\nThe controller shall engage the lock.\n\n");
    // A run of spaces is one lexical unit: a large source with few units.
    for _ in 0..200 {
        input.push_str(&" ".repeat(1000));
        input.push('\n');
    }
    assert!(input.len() > records::PER_UNIT_SOURCE_BYTES);
    directory.write("input.md", input.as_bytes());
    let written = at_level(
        &directory,
        &[
            "normalize",
            "--format",
            "commonmark",
            "--input",
            "input.md",
            "--capacity",
            "large",
        ],
        "complete",
        "out",
    );
    assert!(written.status.success(), "{}", text(&written));
    let mut archive = regen_core::evidence::read::Archive::open(fs::File::open(
        directory.0.join("out/regen-evidence.zip"),
    )?)?;
    let mut raw = Vec::new();
    archive.read("format-dispositions.json", &mut raw)?;
    assert!(records::is_compact(&raw));
    let mut dispositions = Vec::new();
    archive.expand("format-dispositions.json", &mut dispositions)?;
    assert_eq!(
        regen_core::sha256(&dispositions),
        MARKDOWN_DISPOSITIONS_SHA256,
        "{} bytes",
        dispositions.len()
    );
    Ok(())
}
#[cfg(feature = "markdown")]
const MARKDOWN_DISPOSITIONS_SHA256: &str =
    "62397625a57d0ce74b963b26ace3052a61d5b149ad68acac3864afa6094a208f";

/// The syntax groups of a unit table: type path and stated count.
#[cfg(feature = "evidence-zip")]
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
#[cfg(feature = "evidence-zip")]
#[test]
fn a_long_array_is_one_group_of_numbered_units_with_its_exact_count() -> Fallible<()> {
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
            "--evidence",
            "complete",
            "--json",
        ]);
        assert!(
            written.status.success(),
            "{name}: {}",
            crate::text(&written)
        );
        keep_record(&directory, "out")?;
        let (source, output) = (
            directory.read("out-record/format-source-units.json"),
            directory.read("out-record/format-output-units.json"),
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
    Ok(())
}

#[cfg(all(feature = "toml", feature = "evidence-zip"))]
#[test]
fn the_fixture_conversion_writes_the_compact_fixtures() -> Fallible<()> {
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
        "--evidence",
        "complete",
        "--json",
    ]);
    assert!(written.status.success(), "{}", text(&written));
    keep_record(&directory, "out")?;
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
            directory.read(&format!("out-record/{file}")) == fixture(name),
            "{name}"
        );
    }
    let (written, expected): (Vec<Value>, Vec<Value>) = (
        serde_json::from_slice(&directory.read("out-record/format-provenance.json"))?,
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
    Ok(())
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

/// Compact conversions packaged in complete run records and read back: every case of the
/// corpus (with the requirements formats where their features are compiled), the grouped
/// nested source and a grouped long array above the per-unit size. Every case has a result:
/// both grouped cases round-trip, and every other case round-trips or is refused by the
/// conversion for the reason `REFUSED` names.
///
/// Unset `REGEN_COMPACT_WRITER` to use this checkout's build. A 2.0 external writer
/// does not supply the native receipt needed to package a measurement stage.
/// `REGEN_ROUNDTRIP_TABLE` names a file that receives one row per case.
#[cfg(feature = "evidence-zip")]
mod complete {
    use super::*;
    use regen_core::evidence::{
        Binding, Complete, Inputs, Member, Parameters, Producer, Record, Recording, Run, Selection,
        read::Archive, record_if_requested,
    };
    use std::{
        ffi::{OsStr, OsString},
        path::Path,
    };
    type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

    /// Run one case in compact form with the given `regen` executable: an earlier release with
    /// `--records compact`, this build with `--evidence complete`, whose record's five format members are
    /// then written beside the result as that release installed them.
    fn convert_with(
        regen: &OsStr,
        earlier: bool,
        directory: &Directory,
        case: &Case,
    ) -> Fallible<Output> {
        fs::write(
            directory.0.join("input"),
            fs::read(format!("{ROOT}/{}", case.input))?,
        )?;
        for beside in &case.beside {
            let name = beside.rsplit('/').next().ok_or("name")?;
            fs::write(
                directory.0.join(name),
                fs::read(format!("{ROOT}/{beside}"))?,
            )?;
        }
        let mut options = case.options.clone();
        options.extend([
            "--input",
            "input",
            "--output",
            "compact",
            "--capacity",
            "large",
            "--json",
        ]);
        options.extend(if earlier {
            ["--records", "compact"]
        } else {
            ["--evidence", "complete"]
        });
        let output = Command::new(regen)
            .current_dir(&directory.0)
            .args(&options)
            .output()?;
        if output.status.success() && !earlier {
            beside_result(directory)?;
        }
        Ok(output)
    }
    /// Write the five format members of `compact/regen-evidence.zip` beside the result, and remove the record.
    fn beside_result(directory: &Directory) -> Fallible<()> {
        let out = directory.0.join("compact");
        let record = out.join("regen-evidence.zip");
        let mut archive = Archive::open(fs::File::open(&record)?)?;
        let names: Vec<String> = archive
            .members()
            .iter()
            .map(|m| m.path.clone())
            .filter(|path| {
                path.starts_with("format-")
                    || path == "native-observation.json"
                    || path == "run.json"
            })
            .collect();
        for name in names {
            let mut bytes = Vec::new();
            archive.read(&name, &mut bytes)?;
            fs::write(out.join(name), bytes)?;
        }
        fs::remove_file(record)?;
        Ok(())
    }

    /// The bindings a compact stage needs: its two unit tables' artifacts and its invocation, and each
    /// retained member under its role (the five format records in `out`, and the metrics `{}`).
    fn bindings(inputs: &Inputs, provenance: &Value, out: &Path) -> Fallible<Vec<Binding>> {
        let text = |v: &Value, at: &str| -> Fallible<String> {
            Ok(v.pointer(at)
                .and_then(Value::as_str)
                .ok_or(at.to_owned())?
                .to_owned())
        };
        let mut bindings = Vec::new();
        for at in ["/3/0", "/4/0"] {
            let artifact = provenance.pointer(at).ok_or("artifact dictionary")?;
            bindings.push(Binding::new(
                inputs,
                text(artifact, "/role")?,
                text(artifact, "/id")?,
                artifact.get("bytes").and_then(Value::as_u64),
                text(artifact, "/sha256")?,
            ));
        }
        bindings.push(Binding::new(
            inputs,
            "invocation".into(),
            "serialize".into(),
            None,
            text(provenance, "/2")?,
        ));
        for (path, role) in [
            ("format-dispositions.json", "dispositions"),
            ("format-inventory.json", "output-inventory"),
            ("format-output-units.json", "output-unit-table"),
            ("format-provenance.json", "provenance"),
            ("format-source-units.json", "source-unit-table"),
        ] {
            let bytes = fs::read(out.join(path))?;
            bindings.push(Binding::new(
                inputs,
                role.into(),
                path.into(),
                Some(bytes.len() as u64),
                regen_core::sha256(&bytes),
            ));
        }
        bindings.push(Binding::new(
            inputs,
            "metrics".into(),
            "regen-metrics.json".into(),
            Some(2),
            regen_core::sha256(b"{}"),
        ));
        bindings.sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
        Ok(bindings)
    }

    /// The bindings of the conversion's own run, and the metrics `{}`.
    fn own_bindings(inputs: &Inputs, conversion: &Value) -> Fallible<Vec<Binding>> {
        let text = |v: &Value, at: &str| -> Fallible<String> {
            Ok(v.pointer(at)
                .and_then(Value::as_str)
                .ok_or(at.to_owned())?
                .to_owned())
        };
        let mut bindings = Vec::new();
        for binding in conversion
            .get("bindings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            bindings.push(Binding::new(
                inputs,
                text(binding, "/role")?,
                text(binding, "/key")?,
                binding.get("bytes").and_then(Value::as_u64),
                text(binding, "/sha256")?,
            ));
        }
        bindings.push(Binding::new(
            inputs,
            "metrics".into(),
            "regen-metrics.json".into(),
            Some(2),
            regen_core::sha256(b"{}"),
        ));
        bindings.sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
        Ok(bindings)
    }

    /// Package one compact conversion as the format stage of a measurement, write it, open it
    /// and expand its four compact members.
    fn round_trip(writer: Complete, inputs: &Inputs, out: &Path) -> Fallible<()> {
        let result = fs::read_dir(out)?
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .find(|file| {
                !file.starts_with("format-")
                    && file != "native-observation.json"
                    && file != "run.json"
            })
            .ok_or("no result")?;
        let provenance: Value =
            serde_json::from_slice(&fs::read(out.join("format-provenance.json"))?)?;
        // A conversion of this build keeps its receipt, which names where the result was written: the stage then
        // carries the conversion's own bindings and checks with it.
        let conversion: Option<Value> = fs::read(out.join("run.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let (bindings, checks, selected) = match &conversion {
            Some(conversion) => (
                own_bindings(inputs, conversion)?,
                serde_json::from_value(conversion.get("checks").cloned().unwrap_or_default())?,
                serde_json::from_value(
                    conversion
                        .pointer("/selection/checks")
                        .cloned()
                        .unwrap_or_default(),
                )?,
            ),
            None => (bindings(inputs, &provenance, out)?, Vec::new(), Vec::new()),
        };
        let run = Run::new(
            inputs,
            "regen.measure".into(),
            Selection {
                capacity: "large".into(),
                checks: selected,
                evidence: "complete".into(),
                origin: "explicit".into(),
                parameters: Parameters::default(),
                site_capacity: None,
            },
            bindings,
            checks,
        );
        let producer = Producer {
            sha256: regen_core::sha256(b"round trip"),
            version: "2.1.0".into(),
        };
        let record = Record::new(inputs, &producer, "regen.measure", &[], &[]);
        let mut members: Vec<(String, &str)> = [
            ("format-dispositions.json", "dispositions"),
            ("format-inventory.json", "output-inventory"),
            ("format-output-units.json", "output-unit-table"),
            ("format-provenance.json", "provenance"),
            ("format-source-units.json", "source-unit-table"),
            ("regen-metrics.json", "metrics"),
            ("run.json", "run"),
        ]
        .into_iter()
        .map(|(path, role)| (path.to_owned(), role))
        .collect();
        members.push((result, "converted-output"));
        if conversion.is_some() {
            members.push(("native-observation.json".to_owned(), "native-observation"));
        }
        members.sort();
        let layout: Vec<_> = members
            .iter()
            .map(|(path, role)| Member {
                path,
                role,
                stage: "main",
                bytes: None,
            })
            .collect();
        let dest = out.with_file_name("record.zip");
        writer
            .write(&dest, record, &run, &layout, |m| {
                Ok(std::io::Cursor::new(if m.role == "metrics" {
                    b"{}".to_vec()
                } else {
                    fs::read(out.join(m.path)).unwrap_or_default()
                }))
            })
            .map_err(|e| format!("write: {e}"))?;
        let mut archive =
            Archive::open(fs::File::open(&dest)?).map_err(|e| format!("open: {e}"))?;
        for name in [
            "format-source-units.json",
            "format-output-units.json",
            "format-dispositions.json",
            "format-provenance.json",
        ] {
            archive
                .expand(name, &mut std::io::sink())
                .map_err(|e| format!("expand {name}: {e}"))?;
        }
        Ok(())
    }

    /// One table row for a conversion in `directory/compact`, and whether it round-tripped.
    fn row(
        writer: Complete,
        inputs: &Inputs,
        name: &str,
        directory: &Directory,
    ) -> Fallible<(String, Option<String>)> {
        let out = directory.0.join("compact");
        let count = |file: &str| -> Fallible<usize> {
            let rows: Vec<Value> = serde_json::from_slice(&fs::read(out.join(file))?)?;
            Ok(rows.len().saturating_sub(3))
        };
        let covering = String::from_utf8_lossy(&fs::read(out.join("format-provenance.json"))?)
            .contains("lie below the containers");
        let result = round_trip(writer, inputs, &out);
        let failure = result.as_ref().err().map(|e| format!("{name}: {e}"));
        Ok((
            format!(
                "{}\t{}\t{}\t{}",
                count("format-source-units.json")?,
                count("format-output-units.json")?,
                if covering { "yes" } else { "no" },
                result.map_or_else(
                    |e| format!("refused: {e}"),
                    |()| "written, opened, expanded".to_owned()
                )
            ),
            failure,
        ))
    }

    /// Cases the conversion itself refuses in compact form, with the reason it gives (the code
    /// of its first provider diagnostic, else of its first diagnostic).
    const REFUSED: &[(&str, &str)] = &[
        (
            "convert --from json --to toml examples/transformations/inputs/annotation.json",
            "json_toml_root",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/batch-a.json",
            "json_toml_root",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/batch-b.json",
            "json_toml_root",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/catalog.json",
            "json_toml_null",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/compound-rank.json",
            "json_toml_root",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/multikey.json",
            "json_toml_root",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/nested.json",
            "json_toml_root",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/null.json",
            "json_toml_null",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/order-edges.json",
            "json_toml_root",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/out-of-range.json",
            "json_toml_integer",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/overflow.json",
            "json_toml_float",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/pointers.json",
            "json_toml_null",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/rename-swap.json",
            "json_toml_null",
        ),
        (
            "convert --from json --to toml examples/transformations/inputs/root-array.json",
            "json_toml_root",
        ),
        (
            "convert --from reqif --to rst-needs --needs-config ubproject.toml examples/transformations/inputs/requirements/lock.reqif",
            "req_loss_unselected",
        ),
        (
            "convert --from reqif --to sysml examples/transformations/inputs/requirements/lock.reqif",
            "req_loss_unselected",
        ),
        (
            "convert --from rst-needs --to reqif --needs-config ubproject.toml examples/transformations/inputs/requirements/lock.rst",
            "req_reqif_timestamp",
        ),
        (
            "convert --from toml --to json examples/transformations/inputs/datetime.toml",
            "toml_json_datetime",
        ),
        (
            "convert --from toml --to json examples/transformations/inputs/nonfinite.toml",
            "toml_json_nonfinite",
        ),
        (
            "convert --from yaml --to json examples/transformations/inputs/duplicate.yaml",
            "duplicate_key",
        ),
        (
            "convert --from yaml --to json examples/transformations/inputs/nonfinite.yaml",
            "yaml_json_nonfinite",
        ),
        (
            "normalize --format jsonl examples/transformations/inputs/blank-record.jsonl",
            "jsonl_blank_line",
        ),
        (
            "normalize --format jsonl examples/transformations/inputs/bom-record.jsonl",
            "bom",
        ),
        (
            "normalize --format jsonl examples/transformations/inputs/multiline-record.jsonl",
            "json_syntax",
        ),
        (
            "normalize --format yaml examples/transformations/inputs/duplicate.yaml",
            "duplicate_key",
        ),
    ];
    /// The reason a failed conversion gives.
    fn refusal(output: &Output) -> String {
        let document: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
        [
            "/provider_diagnostics/0/diagnostics/0/code",
            "/diagnostics/0/code",
        ]
        .iter()
        .find_map(|at| document.pointer(at).and_then(Value::as_str))
        .map_or_else(
            || format!("exit {}", output.status.code().unwrap_or_default()),
            str::to_owned,
        )
    }

    #[test]
    fn every_compact_conversion_round_trips_through_a_complete_record() -> Fallible<()> {
        let chosen = std::env::var_os("REGEN_COMPACT_WRITER");
        let regen: OsString = chosen
            .clone()
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_regen").into());
        let writer_name = if chosen.is_some() {
            String::from_utf8_lossy(&Command::new(&regen).arg("--version").output()?.stdout)
                .trim()
                .to_owned()
        } else {
            "this build".to_owned()
        };
        let array = format!(
            "[{}]\n",
            (0..5000)
                .map(|n| format!("\"The controller shall report state {n} once per cycle.\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        let grouped = [
            (
                "grouped nested requirements, 300 kB",
                "nested.json",
                json_of(300_000),
            ),
            (
                "grouped long array, 5000 items",
                "array.json",
                array.into_bytes(),
            ),
        ];
        let mut rows = vec![
            "case\twriter\tinput bytes\tsource units\toutput units\tcovering edge\tresult"
                .to_owned(),
        ];
        let mut failed = Vec::new();
        let level = Recording::parse("complete")?;
        record_if_requested(level, |level, inputs| -> Fallible<()> {
            let Recording::Complete(writer) = level else {
                return Err("not the complete level".into());
            };
            for case in corpus() {
                let name = format!("{} {}", case.options.join(" "), case.input);
                let directory = Directory::new();
                let input = fs::read(format!("{ROOT}/{}", case.input))?.len();
                let output = convert_with(&regen, chosen.is_some(), &directory, &case)?;
                let named = REFUSED
                    .iter()
                    .find(|(case, _)| *case == name)
                    .map(|(_, reason)| *reason);
                if output.status.success() {
                    if let Some(reason) = named {
                        failed.push(format!("{name}: converted, but the table names {reason}"));
                    }
                    let (cells, failure) = row(writer, inputs, &name, &directory)?;
                    rows.push(format!("{name}\t{writer_name}\t{input}\t{cells}"));
                    failed.extend(failure);
                } else {
                    let reason = refusal(&output);
                    if named != Some(reason.as_str()) {
                        failed.push(format!("        (\"{name}\", \"{reason}\"),"));
                    }
                    rows.push(format!(
                        "{name}\t{writer_name}\t{input}\t\t\t\tconversion refused: {reason}"
                    ));
                }
            }
            for (name, file, bytes) in &grouped {
                let directory = Directory::new();
                directory.write(file, bytes);
                let output = Command::new(&regen)
                    .current_dir(&directory.0)
                    .args([
                        "normalize",
                        "--format",
                        "json",
                        "--input",
                        file,
                        "--output",
                        "compact",
                        "--capacity",
                        "large",
                        "--json",
                    ])
                    .args(if chosen.is_some() {
                        &[][..]
                    } else {
                        &["--evidence", "complete"][..]
                    })
                    .output()?;
                if !output.status.success() {
                    failed.push(format!("{name}: refused: {}", refusal(&output)));
                    continue;
                }
                if chosen.is_none() {
                    beside_result(&directory)?;
                }
                let (cells, failure) = row(writer, inputs, name, &directory)?;
                rows.push(format!("{name}\t{writer_name}\t{}\t{cells}", bytes.len()));
                failed.extend(failure);
            }
            Ok(())
        })
        .ok_or("no level")??;
        if let Some(path) = std::env::var_os("REGEN_ROUNDTRIP_TABLE") {
            fs::write(path, rows.join("\n") + "\n")?;
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
        for (name, _, _) in &grouped {
            assert!(
                rows.iter()
                    .any(|r| r.starts_with(name) && r.ends_with("written, opened, expanded")),
                "{name}"
            );
        }
        Ok(())
    }
}
