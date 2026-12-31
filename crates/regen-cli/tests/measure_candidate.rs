// SPDX-License-Identifier: Apache-2.0
//! `regen measure` on a supplied pair, through the built binary: two formats
//! this build reads but does not convert, and a format it cannot read, measured
//! from the caller's own element list. The INI files are the worked example of
//! `examples/transformations`; the numbers expected of them were counted by
//! hand from `service.ini` and `limits.ini`.
#![cfg(all(feature = "yaml", feature = "toml"))]
#[path = "../../regen-core/tests/support/measure_check.rs"]
mod check;
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const NAMES: [&str; 11] = [
    "service.ini",
    "service.json",
    "service.elements.json",
    "service.rule-trace.json",
    "service.reference.json",
    "limits.ini",
    "limits.json",
    "limits.elements.json",
    "limits.rule-trace.json",
    "ini.model.json",
    "ini-to-json.rules.json",
];
static NEXT: AtomicU64 = AtomicU64::new(0);
/// A directory holding the example's files under their own names.
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-measure-candidate-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let directory = Self(path);
        for name in NAMES {
            directory.write(
                name,
                &fs::read(format!("{ROOT}/examples/transformations/inputs/ini/{name}")).unwrap(),
            );
        }
        directory
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        fs::write(self.0.join(name), bytes).unwrap();
    }
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
    }
    fn json(&self, name: &str) -> Value {
        serde_json::from_slice(&self.read(name)).unwrap()
    }
    fn exists(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
    fn run(&self, command: &str, options: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .arg(command)
            .args(options)
            .output()
            .unwrap()
    }
    /// `regen measure --from ini --to json` on the service pair with further options; the installed record, held to its contract.
    fn ini(&self, output: &str, options: &[&str]) -> Value {
        success(
            self.run(
                "measure",
                &[
                    &[
                        "--from",
                        "ini",
                        "--to",
                        "json",
                        "--input",
                        "service.ini",
                        "--candidate",
                        "service.json",
                        "--input-elements",
                        "service.elements.json",
                        "--output",
                        output,
                        "--json",
                    ],
                    options,
                ]
                .concat(),
            ),
        );
        holds(self.json(&format!("{output}/regen-metrics.json")))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn success(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
fn failure(output: Output, code: i32, diagnostic: &str) -> String {
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(code), "{text}");
    assert!(text.contains(diagnostic), "expected {diagnostic} in {text}");
    text
}
fn named<'a>(items: &'a Value, key: &str, id: &str) -> &'a Value {
    items
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item[key] == id)
        .unwrap_or_else(|| panic!("no {key} {id}"))
}
fn share(record: &Value, id: &str) -> (u64, u64) {
    let metric = named(&record["metrics"], "id", id);
    (
        metric["value"].as_u64().unwrap(),
        metric["of"].as_u64().unwrap(),
    )
}
fn holds(record: Value) -> Value {
    check::conforms(
        &serde_json::from_slice(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES).unwrap(),
        &record,
    )
    .unwrap();
    check::metrics_document_holds(&record).unwrap();
    record
}

#[test]
fn a_format_this_build_cannot_read_is_measured_from_its_list() {
    let directory = Directory::new();
    let record = directory.ini("pair", &[]);
    assert_eq!(
        (
            share(&record, "coverage.typed_values"),
            share(&record, "coverage.scalars"),
            share(&record, "fidelity.value"),
            share(&record, "fidelity.lexeme")
        ),
        ((14, 16), (4, 5), (10, 10), (2, 10))
    );
    assert_eq!(
        (
            &record["conversion"],
            &record["implementation"],
            &record["measured"]["denominators"],
            record["inputs"][0]["profile"].as_str(),
            record["output"]["id"].as_str()
        ),
        (
            &Value::Null,
            &Value::Null,
            &json!("supplied"),
            Some("ini"),
            Some("result.json")
        )
    );
    assert_eq!(
        record["evidence"][0],
        json!({"role":"source_elements","id":"source-elements","bytes":directory.read("service.elements.json").len(),"sha256":regen_core::sha256(&directory.read("service.elements.json")),"supplied_by":"examples/transformations/candidate/ini_to_json.py"})
    );
    // Nothing that rests on the list is worded as the host's: not in the record, not in the line a person reads.
    assert!(
        record["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|metric| metric["from"]
                .as_array()
                .is_some_and(|from| from.contains(&json!("source_elements")))
                && metric["id"] != "accounting.reconciled")
            .all(|metric| metric["checked_by"] != "host")
    );
    let line = directory.run(
        "measure",
        &[
            "--from",
            "ini",
            "--to",
            "json",
            "--input",
            "service.ini",
            "--candidate",
            "service.json",
            "--input-elements",
            "service.elements.json",
            "--output",
            "line",
        ],
    );
    assert!(String::from_utf8_lossy(&line.stdout).contains("elements as listed by examples/transformations/candidate/ini_to_json.py, not read by this build"), "{}", String::from_utf8_lossy(&line.stdout));
    // Only the records are installed: the candidate is the caller's own file.
    assert!(
        directory.exists("pair/regen-metrics.json")
            && !directory.exists("pair/result.json")
            && !directory.exists("pair/format-dispositions.json")
    );

    // The candidate's table, trace and model: 10 of 11 rules by the trace; without the trace rule exercise is unsupported.
    let record = directory.ini(
        "rules",
        &[
            "--rules",
            "ini-to-json.rules.json",
            "--rule-trace",
            "service.rule-trace.json",
            "--source-model",
            "ini.model.json",
            "--trace",
        ],
    );
    assert_eq!(
        (
            share(&record, "exercise.rules"),
            named(&record["metrics"], "id", "exercise.rules")["checked_by"].as_str(),
            share(&record, "table.source_kinds"),
            share(&record, "table.target_kinds"),
            record["conversion"].as_str()
        ),
        (
            (10, 11),
            Some("producer"),
            (10, 10),
            (6, 8),
            Some("ini-to-json-candidate")
        )
    );
    let trace = directory.json("rules/regen-trace.json");
    check::conforms(
        &serde_json::from_slice(regen_core::ELEMENT_TRACE_SCHEMA_BYTES).unwrap(),
        &trace,
    )
    .unwrap();
    check::trace_holds(&trace).unwrap();
    assert_eq!(
        (
            trace["layers"][0]["label"].as_str(),
            trace["steps"][0]["adapter"].as_str(),
            trace["steps"][0]["ends"].as_array().map(Vec::len)
        ),
        (
            Some("Input: elements supplied by examples/transformations/candidate/ini_to_json.py"),
            Some("ini-to-json-candidate"),
            Some(2)
        )
    );
    let record = directory.ini(
        "table",
        &[
            "--rules",
            "ini-to-json.rules.json",
            "--source-model",
            "ini.model.json",
        ],
    );
    assert_eq!(
        (
            named(&record["metrics"], "id", "exercise.rules")["state"].as_str(),
            named(&record["metrics"], "id", "table.rules")["value"].as_u64(),
            named(&record["metrics"], "id", "exercise.undeclared")["value"].as_u64()
        ),
        (Some("unsupported"), Some(11), Some(0))
    );
    // An authored reference is read by the host and disagrees where the candidate's own table excludes.
    let record = directory.ini(
        "reference",
        &[
            "--reference",
            "service.reference.json",
            "--reference-origin",
            "authored",
        ],
    );
    assert_eq!(
        (
            share(&record, "agreement.elements"),
            share(&record, "agreement.values"),
            named(&record["metrics"], "id", "agreement.elements")["checked_by"].as_str()
        ),
        ((14, 16), (0, 1), Some("host"))
    );
    // The candidate's own reconstruction: restored where the bytes are, unknown where they differ; no grade is invented.
    let record = directory.ini("back", &["--inverse-candidate", "service.ini"]);
    let restored = named(&record["metrics"], "id", "roundtrip.source_restored");
    assert_eq!(
        (
            restored["state"].as_str(),
            restored["relation"].as_str(),
            named(&record["metrics"], "id", "roundtrip.grade")["grade"].as_str(),
            record["inputs"][1]["role"].as_str()
        ),
        (
            Some("pass"),
            Some("bytes"),
            Some("bytes"),
            Some("side_input")
        )
    );
    assert!(
        restored["reason"]
            .as_str()
            .unwrap()
            .starts_with("The reconstruction was supplied")
    );
    let record = directory.ini("other", &["--inverse-candidate", "limits.ini"]);
    assert_eq!(
        (
            named(&record["metrics"], "id", "roundtrip.source_restored")["state"].as_str(),
            record["metrics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|metric| metric["id"] == "roundtrip.grade")
        ),
        (Some("unknown"), false)
    );
}

#[test]
fn a_candidate_in_a_format_this_build_cannot_read_is_measured_from_its_list() {
    // The other direction: JSON, which the host reads, into INI, which the candidate lists.
    let directory = Directory::new();
    success(directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "ini",
            "--input",
            "service.json",
            "--candidate",
            "service.ini",
            "--candidate-elements",
            "service.elements.json",
            "--reference",
            "limits.ini",
            "--reference-origin",
            "authored",
            "--output",
            "out",
            "--trace",
            "--json",
        ],
    ));
    let record = holds(directory.json("out/regen-metrics.json"));
    // The host counted the 14 JSON elements itself; where they went rests on the list, which also names two elements no source element corresponds to.
    assert_eq!(
        (
            share(&record, "coverage.typed_values"),
            share(&record, "fidelity.value"),
            share(&record, "fidelity.order"),
            record["measured"]["denominators"].as_str(),
            record["output"]["profile"].as_str(),
            record["output"]["id"].as_str()
        ),
        (
            (14, 14),
            (10, 10),
            (3, 3),
            Some("supplied"),
            Some("ini"),
            Some("result.ini")
        )
    );
    // No adapter of this build ran and no reader of this build read the reference: nothing is said of its independence.
    assert_eq!(
        (
            record["reference"]["independence"].as_str(),
            record["measured"]["oracle"].as_str()
        ),
        (Some("not_stated"), Some("none"))
    );
    let coverage = named(&record["metrics"], "id", "coverage.typed_values");
    assert_eq!(
        (
            coverage["checked_by"].as_str(),
            &coverage["from"],
            record["evidence"][0]["role"].as_str()
        ),
        (
            Some("declared"),
            &json!(["source_bytes", "output_elements"]),
            Some("output_elements")
        )
    );
    let reconciled = named(&record["metrics"], "id", "accounting.reconciled");
    assert_eq!(
        (
            reconciled["state"].as_str(),
            named(
                &reconciled["parts"],
                "key",
                "output: typed values no source element corresponds to"
            )["value"]
                .as_u64(),
            named(
                &reconciled["parts"],
                "key",
                "output list: artifact bytes inside a listed leaf"
            )["value"]
                .as_u64()
        ),
        (Some("unknown"), Some(2), Some(59))
    );
    // A reference in that format is compared in bytes; nothing more is claimed.
    assert_eq!(
        (
            share(&record, "agreement.bytes"),
            named(&record["metrics"], "id", "agreement.values")["state"].as_str(),
            named(&record["metrics"], "id", "agreement.elements")["state"].as_str()
        ),
        ((0, 1), Some("unsupported"), Some("unsupported"))
    );
    let trace = directory.json("out/regen-trace.json");
    check::trace_holds(&trace).unwrap();
    assert_eq!(
        (
            trace["layers"][1]["label"].as_str(),
            trace["layers"][1]["totals"]["elements"].as_u64()
        ),
        (
            Some("Output: elements supplied by examples/transformations/candidate/ini_to_json.py"),
            Some(16)
        )
    );
}

#[test]
fn supplied_material_is_held_before_anything_is_counted() {
    let directory = Directory::new();
    let ini = [
        "--from",
        "ini",
        "--to",
        "json",
        "--input",
        "service.ini",
        "--candidate",
        "service.json",
    ];
    let with = |more: &[&str]| {
        directory.run(
            "measure",
            &[&ini[..], more, &["--output", "out", "--json"]].concat(),
        )
    };
    // A format this build cannot read needs its list; one it reads takes none.
    failure(with(&[]), 3, "format_unreadable");
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "json",
                "--input",
                "service.json",
                "--candidate",
                "service.json",
                "--input-elements",
                "service.elements.json",
                "--output",
                "out",
                "--json",
            ],
        ),
        2,
        "this build reads json-rfc8259-unique-utf8 itself",
    );
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "ini",
                "--to",
                "json",
                "--input",
                "service.ini",
                "--output",
                "out",
                "--json",
            ],
        ),
        2,
        "unknown explicit format",
    );
    // The list names its artifact and its format; a trace names its table; nothing of the candidate's goes with the compiled conversion.
    failure(
        with(&["--input-elements", "limits.elements.json"]),
        2,
        "element_list",
    );
    directory.write(
        "renamed.json",
        String::from_utf8(directory.read("service.elements.json"))
            .unwrap()
            .replace("\"profile\": \"ini\"", "\"profile\": \"cfg\"")
            .as_bytes(),
    );
    failure(
        with(&["--input-elements", "renamed.json"]),
        2,
        "the list describes cfg",
    );
    failure(
        with(&[
            "--input-elements",
            "service.elements.json",
            "--rule-trace",
            "service.rule-trace.json",
        ]),
        2,
        "--rule-trace names rules of the table --rules supplies",
    );
    directory.write(
        "other.rules.json",
        String::from_utf8(directory.read("ini-to-json.rules.json"))
            .unwrap()
            .replace("ini-to-json-candidate", "another-table")
            .as_bytes(),
    );
    failure(
        with(&[
            "--input-elements",
            "service.elements.json",
            "--rules",
            "other.rules.json",
            "--rule-trace",
            "service.rule-trace.json",
        ]),
        2,
        "rule_trace",
    );
    failure(
        with(&[
            "--input-elements",
            "service.elements.json",
            "--target-model",
            "ini.model.json",
        ]),
        2,
        "format_model",
    );
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "service.json",
                "--rules",
                "ini-to-json.rules.json",
                "--output",
                "out",
                "--json",
            ],
        ),
        2,
        "--rules belongs to a supplied --candidate",
    );
    assert!(
        !directory.exists("out"),
        "nothing is installed for material that does not hold"
    );
    // A candidate its own format rejects is a counted outcome: the failure carries the record, over the listed elements.
    directory.write("broken.json", b"{\"server\":");
    let stopped = directory.run(
        "measure",
        &[
            "--from",
            "ini",
            "--to",
            "json",
            "--input",
            "service.ini",
            "--candidate",
            "broken.json",
            "--input-elements",
            "service.elements.json",
            "--output",
            "out",
            "--json",
        ],
    );
    assert_eq!(stopped.status.code(), Some(2));
    let record =
        holds(serde_json::from_slice::<Value>(&stopped.stdout).unwrap()["metrics"].clone());
    assert_eq!(
        (
            record["disposition"].as_str(),
            share(&record, "coverage.typed_values"),
            record["measured"]["denominators"].as_str(),
            named(&record["metrics"], "id", "coverage.typed_values")["checked_by"].as_str()
        ),
        (
            Some("invalid_input"),
            (0, 16),
            Some("supplied"),
            Some("declared")
        )
    );
    assert!(
        !directory.exists("out")
            && record["caveats"]
                .as_array()
                .unwrap()
                .contains(&json!("supplied_elements"))
    );
}

#[test]
fn supplied_output_is_measured_independently_of_the_checked_conversion()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    directory.write(
        "s.yaml",
        b"server:\n  host: example.org\n  port: 8080\n  debug: true\ntags: [a, b]\n",
    );
    directory.write(
        "s.toml",
        b"tags = [\"a\", \"b\"]\n\n[server]\nhost = \"example.org\"\nport = 8081\n",
    );
    // An unavailable pair cannot run. With a candidate, an available table is a comparison basis, not an implementation claim.
    failure(
        directory.run(
            "measure",
            &[
                "--from", "yaml", "--to", "jsonl", "--input", "s.yaml", "--output", "run", "--json",
            ],
        ),
        3,
        "conversion_profile",
    );
    let report = success(directory.run(
        "measure",
        &[
            "--from",
            "yaml",
            "--to",
            "toml",
            "--input",
            "s.yaml",
            "--candidate",
            "s.toml",
            "--output",
            "pair",
            "--trace",
            "--json",
        ],
    ));
    let record = holds(directory.json("pair/regen-metrics.json"));
    assert_eq!(
        (
            report.get("conversion"),
            report.get("mode").and_then(Value::as_str),
            record.get("implementation"),
            record.get("conversion"),
            record
                .pointer("/measured/denominators")
                .and_then(Value::as_str)
        ),
        (
            Some(&json!("yaml-to-toml-checked")),
            Some("pair"),
            None,
            Some(&json!("yaml-to-toml-checked")),
            Some("independent")
        )
    );
    assert_eq!(
        (
            share(&record, "coverage.typed_values"),
            share(&record, "fidelity.value"),
            share(&record, "fidelity.order"),
            named(
                record.get("metrics").ok_or("missing metrics")?,
                "id",
                "fidelity.value"
            )
            .get("relation")
            .and_then(Value::as_str)
        ),
        ((12, 14), (7, 8), (2, 3), Some("canonical-text"))
    );
    assert_eq!(
        (share(&record, "exercise.rules"), record.get("caveats")),
        (
            (6, 19),
            Some(&json!([
                "single_input",
                "correlated_parser",
                "no_independent_oracle"
            ]))
        )
    );
    check::trace_holds(&directory.json("pair/regen-trace.json"))?;
    // The declared inverse runs on the changed candidate, not the forward writer's output.
    success(directory.run(
        "measure",
        &[
            "--from",
            "yaml",
            "--to",
            "toml",
            "--input",
            "s.yaml",
            "--candidate",
            "s.toml",
            "--inverse",
            "--output",
            "inverse",
            "--json",
        ],
    ));
    let record = holds(directory.json("inverse/regen-metrics.json"));
    let restored = named(
        record.get("metrics").ok_or("missing metrics")?,
        "id",
        "roundtrip.source_restored",
    );
    assert_eq!(restored["relation"], "yaml-values");
    assert_eq!(restored["state"], "fail");
    directory.write(
        "back.yaml",
        b"server: {host: example.org, port: 8080, debug: true}\ntags: [a, b]\n",
    );
    success(directory.run(
        "measure",
        &[
            "--from",
            "yaml",
            "--to",
            "toml",
            "--input",
            "s.yaml",
            "--candidate",
            "s.toml",
            "--inverse-candidate",
            "back.yaml",
            "--output",
            "back",
            "--json",
        ],
    ));
    let record = holds(directory.json("back/regen-metrics.json"));
    let restored = named(
        record.get("metrics").ok_or("missing metrics")?,
        "id",
        "roundtrip.source_restored",
    );
    assert_eq!(
        (
            restored.get("state").and_then(Value::as_str),
            restored.get("relation").and_then(Value::as_str),
            named(
                record.get("metrics").ok_or("missing metrics")?,
                "id",
                "roundtrip.grade"
            )
            .get("grade")
            .and_then(Value::as_str)
        ),
        (Some("pass"), Some("yaml-values"), Some("values"))
    );
    Ok(())
}

#[test]
fn a_set_of_candidate_cases_freezes_each_supplied_list() -> serde_json::Result<()> {
    let directory = Directory::new();
    directory.write("cases.json", br#"{"format":"regen.measure-cases/2","title":"INI to JSON","reference_origin":"authored","cases":[
        {"id":"service","input":"service.ini","candidate":"service.json","input_elements":"service.elements.json","rule_trace":"service.rule-trace.json","reference":"service.reference.json","expect":{"outcome":"completed"}},
        {"id":"limits","input":"limits.ini","candidate":"limits.json","input_elements":"limits.elements.json","rule_trace":"limits.rule-trace.json","expect":{"outcome":"completed"}},
        {"id":"gone","input":"gone.ini","candidate":"limits.json","input_elements":"limits.elements.json","expect":{"outcome":"completed"}}]}"#);
    let options = [
        "--from",
        "ini",
        "--to",
        "json",
        "--cases",
        "cases.json",
        "--rules",
        "ini-to-json.rules.json",
        "--source-model",
        "ini.model.json",
        "--json",
    ];
    let incomplete = |output: Output| -> serde_json::Result<()> {
        assert_eq!(output.status.code(), Some(4), "{output:?}");
        let receipt: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(receipt.get("expectations_held"), Some(&json!(false)));
        assert_eq!(receipt.pointer("/population/missing"), Some(&json!(1)));
        Ok(())
    };
    incomplete(directory.run("measure", &[&options[..], &["--output", "set"]].concat()))?;
    let set = holds(directory.json("set/regen-metrics-set.json"));
    // Counted by hand: the two inputs fire all 11 rules between them; the missing case stays in every denominator.
    assert_eq!(
        (
            share(&set, "acceptance.inputs"),
            share(&set, "refusal.expected"),
            share(&set, "agreement.elements"),
            set["population"]["missing"].as_u64()
        ),
        ((2, 3), (2, 3), (14, 16), Some(1))
    );
    let adapter = &set["adapters"][0];
    let exercise = named(&adapter["metrics"], "id", "exercise.rules");
    assert_eq!(
        (
            adapter["id"].as_str(),
            exercise["value"].as_u64(),
            exercise["of"].as_u64(),
            exercise["checked_by"].as_str(),
            exercise["scope"].as_str()
        ),
        (
            Some("ini-to-json-candidate"),
            Some(11),
            Some(11),
            Some("producer"),
            Some("set")
        )
    );
    assert!(
        set["caveats"]
            .as_array()
            .unwrap()
            .contains(&json!("supplied_elements"))
    );
    assert_eq!(
        holds(directory.json("set/members/limits.metrics.json"))["evidence"][0]["role"],
        "source_elements"
    );
    // The population digest holds each list: the same set is accepted, and a list changed afterwards is refused before anything is measured.
    let population = set["population"]["manifest_sha256"]
        .as_str()
        .unwrap()
        .to_owned();
    incomplete(
        directory.run(
            "measure",
            &[
                &options[..],
                &["--output", "again", "--expect-population", &population],
            ]
            .concat(),
        ),
    )?;
    assert_eq!(
        directory.read("again/regen-metrics-set.json"),
        directory.read("set/regen-metrics-set.json")
    );
    let mut list = directory.json("limits.elements.json");
    list["supplied_by"] = json!("someone else");
    directory.write("limits.elements.json", &serde_json::to_vec(&list).unwrap());
    failure(
        directory.run(
            "measure",
            &[
                &options[..],
                &["--output", "changed", "--expect-population", &population],
            ]
            .concat(),
        ),
        2,
        "population_changed",
    );
    assert!(!directory.exists("changed"));
    // Without a trace on any case the set says that rule exercise is unsupported, not that no rule fired.
    directory.write("plain.json", br#"{"format":"regen.measure-cases/2","title":"INI to JSON","cases":[{"id":"service","input":"service.ini","candidate":"service.json","input_elements":"service.elements.json"}]}"#);
    success(directory.run(
        "measure",
        &[
            "--from",
            "ini",
            "--to",
            "json",
            "--cases",
            "plain.json",
            "--rules",
            "ini-to-json.rules.json",
            "--source-model",
            "ini.model.json",
            "--output",
            "plain",
            "--json",
        ],
    ));
    assert_eq!(
        named(
            &holds(directory.json("plain/regen-metrics-set.json"))["adapters"][0]["metrics"],
            "id",
            "exercise.rules"
        )["state"],
        "unsupported"
    );
    // A case of a format this build cannot read names its candidate and its list.
    directory.write("bare.json", br#"{"format":"regen.measure-cases/2","title":"INI to JSON","cases":[{"id":"service","input":"service.ini"}]}"#);
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "ini",
                "--to",
                "json",
                "--cases",
                "bare.json",
                "--output",
                "bare",
                "--json",
            ],
        ),
        2,
        "measure_cases",
    );
    directory.write("unlisted.json", br#"{"format":"regen.measure-cases/2","title":"INI to JSON","cases":[{"id":"service","input":"service.ini","candidate":"service.json"}]}"#);
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "ini",
                "--to",
                "json",
                "--cases",
                "unlisted.json",
                "--output",
                "unlisted",
                "--json",
            ],
        ),
        3,
        "format_unreadable",
    );
    Ok(())
}

#[test]
fn a_table_requires_matching_models_and_explicit_sources() -> serde_json::Result<()> {
    let directory = Directory::new();
    directory.write(
        "other.model",
        br#"{"format":"regen.format-model/2","profile":"other","kinds":[{"kind":"document","class":"document","universe":"typed_values"}]}"#,
    );
    for flag in ["--source-model", "--target-model"] {
        let diagnostic = failure(
            directory.run(
                "rules",
                &["--check", "ini-to-json.rules.json", flag, "other.model"],
            ),
            2,
            "format_model",
        );
        assert!(diagnostic.contains(flag));
    }
    let check = |first: Value| -> serde_json::Result<Output> {
        let table = json!({"format":"regen.adapter-rules/2","id":"partial",
        "source":"ini","target":"json-rfc8259-unique-utf8","rules":[
            first,
            {"universe":"typed_values","source":["ini","key"],"effect":{"kind":"mapped","target":["json","string"]}},
            {"universe":"syntax","source":["quote"],"effect":{"kind":"mapped","target":["json","string"]}},
            {"universe":"syntax","source":["separator"],"effect":{"kind":"mapped","target":["json","null"]}}
        ]});
        directory.write("partial.rules", &serde_json::to_vec(&table)?);
        Ok(directory.run(
            "rules",
            &[
                "--check",
                "partial.rules",
                "--source-model",
                "ini.model.json",
            ],
        ))
    };
    let effect = json!({"kind":"mapped","target":["json","boolean"]});
    failure(
        check(json!({"universe":"typed_values","effect":effect}))?,
        2,
        "rule_table",
    );
    failure(
        check(json!({"universe":"typed_values","source":null,
            "effect":{"kind":"mapped","target":["json","boolean"],"value":null}}))?,
        2,
        "rule_table",
    );
    for alias in [json!(["ini/key"]), json!(["document"])] {
        failure(
            check(json!({"universe":"typed_values","source":alias,"effect":effect}))?,
            2,
            "rule_table",
        );
    }
    // A wildcard writes a typed target but names no source kind. Syntax writes neither.
    let result = success(check(
        json!({"universe":"typed_values","source":null,"effect":effect}),
    )?);
    let table = result.pointer("/tables/0").unwrap_or(&Value::Null);
    assert_eq!(share(table, "table.source_kinds"), (1, 10));
    assert_eq!(share(table, "table.target_kinds"), (2, 8));
    let metrics = table.get("metrics").unwrap_or(&Value::Null);
    let targets = named(metrics, "id", "table.target_kinds");
    let parts = targets.get("parts").unwrap_or(&Value::Null);
    assert_eq!(
        named(parts, "key", "json/boolean").get("note"),
        Some(&json!("carried"))
    );
    assert_eq!(
        named(parts, "key", "json/null").get("note"),
        Some(&json!("unreachable"))
    );
    assert_eq!(
        named(metrics, "id", "table.kind_collapses").get("value"),
        Some(&json!(0))
    );
    Ok(())
}

#[test]
fn a_supplied_model_and_table_are_read_as_data() {
    let directory = Directory::new();
    // The model alone, then with a list held to it: every kind but the float is witnessed.
    let alone = success(directory.run("model", &["--check", "ini.model.json"]));
    assert_eq!(
        (
            alone["format"].as_str(),
            alone["accepted"].as_bool(),
            alone["model"]["kinds"].as_array().map(Vec::len),
            alone["sha256"].as_str().map(str::to_owned)
        ),
        (
            Some("regen.format-model-check/1"),
            Some(true),
            Some(10),
            Some(regen_core::sha256(&directory.read("ini.model.json")))
        )
    );
    let held = success(directory.run(
        "model",
        &[
            "--check",
            "ini.model.json",
            "--elements",
            "service.elements.json",
            "--input",
            "service.ini",
        ],
    ));
    assert_eq!(
        (
            held["accepted"].as_bool(),
            held["elements"]["listed"].as_u64(),
            &held["elements"]["unwitnessed"],
            &held["elements"]["undeclared"],
            named(&held["elements"]["kinds"], "kind", "ini/key")["elements"].as_u64()
        ),
        (
            Some(true),
            Some(16),
            &json!(["ini/float"]),
            &json!([]),
            Some(5)
        )
    );
    // A list that uses a kind the model does not declare, or with another class, is analysed and not accepted.
    directory.write(
        "other.elements.json",
        String::from_utf8(directory.read("service.elements.json"))
            .unwrap()
            .replace("ini/key", "ini/z")
            .replace("ini/integer", "ini/count")
            .replace(
                "\"kind\": \"ini/boolean\",\n   \"class\": \"boolean\"",
                "\"kind\": \"ini/boolean\",\n   \"class\": \"string\"",
            )
            .as_bytes(),
    );
    let other = directory.run(
        "model",
        &[
            "--check",
            "ini.model.json",
            "--elements",
            "other.elements.json",
            "--input",
            "service.ini",
        ],
    );
    assert_eq!(other.status.code(), Some(2));
    let other: Value = serde_json::from_slice(&other.stdout).unwrap();
    assert_eq!(
        (
            other["accepted"].as_bool(),
            other.pointer("/elements/undeclared"),
            other["elements"]["class_differs"][0]["kind"].as_str()
        ),
        (
            Some(false),
            Some(&json!([
                {"kind":"ini/z","class":"name","elements":5},
                {"kind":"ini/count","class":"number","elements":1}
            ])),
            Some("ini/boolean")
        )
    );
    failure(
        directory.run("model", &["--check", "ini.model.json", "--format", "json"]),
        2,
        "usage",
    );
    failure(
        directory.run(
            "model",
            &[
                "--check",
                "ini.model.json",
                "--elements",
                "service.elements.json",
            ],
        ),
        2,
        "usage",
    );
    failure(
        directory.run("model", &["--check", "ini-to-json.rules.json"]),
        2,
        "format_model",
    );
    // The table against the supplied source model and this build's own JSON model.
    let table = success(directory.run(
        "rules",
        &[
            "--check",
            "ini-to-json.rules.json",
            "--source-model",
            "ini.model.json",
        ],
    ));
    let metrics = &table["tables"][0]["metrics"];
    assert_eq!(
        (
            table["accepted"].as_bool(),
            named(metrics, "id", "table.rules")["value"].as_u64(),
            named(metrics, "id", "table.source_kinds")["of"].as_u64(),
            named(metrics, "id", "table.target_kinds")["value"].as_u64(),
            named(metrics, "id", "table.kind_collapses")["value"].as_u64()
        ),
        (Some(true), Some(11), Some(10), Some(6), Some(3))
    );
}
