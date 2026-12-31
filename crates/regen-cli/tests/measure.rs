// SPDX-License-Identifier: Apache-2.0
//! `regen rules`, `regen model` and `regen measure` through the built binary,
//! against the W0 fixtures (`regen-core/contracts/fixtures/measure`). The
//! fixtures were derived from the retained records of one landing generation
//! by a script that shares no code with the product; here the same inputs go
//! through the evaluator again and the installed records are compared member
//! by member. Every difference is named below with the decision that resolves
//! it. A fixture is never rewritten to make this pass.
#[path = "../../regen-core/tests/support/measure_check.rs"]
mod check;
#[path = "support/portable.rs"]
mod portable;
use serde_json::{Value, json};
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
            "regen-measure-cli-{}-{}",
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
    fn files(&self, directory: &str) -> Vec<String> {
        fn visit(root: &std::path::Path, path: &std::path::Path, found: &mut Vec<String>) {
            for entry in fs::read_dir(path).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(root, &path, found);
                } else {
                    found.push(portable::relative_name(path.strip_prefix(root).unwrap()));
                }
            }
        }
        let (root, mut found) = (self.0.join(directory), Vec::new());
        visit(&root, &root, &mut found);
        found.sort();
        found
    }
    /// Convert `input` into a directory of its own and return the file the conversion installs, by its name.
    fn convert_file(&self, from: &str, to: &str, input: &str, scratch: &str) -> (String, Vec<u8>) {
        let options: Vec<&str> = if from == to {
            vec!["--format", from, "--input", input, "--output", scratch]
        } else {
            vec![
                "--from", from, "--to", to, "--input", input, "--output", scratch,
            ]
        };
        let command = if from == to { "normalize" } else { "convert" };
        let result = success(self.run(command, &[&options[..], &["--json"]].concat()));
        let destination = result
            .pointer("/destinations/0/relative_path")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        assert!(!destination.is_empty(), "{result}");
        let bytes = self.read(&format!("{scratch}/{destination}"));
        assert!(fs::remove_dir_all(self.0.join(scratch)).is_ok());
        (destination, bytes)
    }
    /// Place the file a conversion writes for `input` at `path`: a measurement delivers its metrics, and the
    /// converted file is `regen convert`'s (or `normalize`'s) to install.
    fn converted(&self, from: &str, to: &str, input: &str, path: &str) {
        let (_, bytes) = self.convert_file(
            from,
            to,
            input,
            &format!("{}.converted", path.replace('/', "-")),
        );
        if let Some(parent) = std::path::Path::new(path).parent() {
            assert!(fs::create_dir_all(self.0.join(parent)).is_ok());
        }
        self.write(path, &bytes);
    }
    /// Convert `input` into `directory` as `regen convert` (or `normalize`) installs it there.
    #[cfg(any(feature = "xhtml", feature = "html-convert"))]
    fn convert_into(&self, from: &str, to: &str, input: &str, directory: &str) {
        let (destination, bytes) = self.convert_file(
            from,
            to,
            input,
            &format!("{}.converted", directory.replace('/', "-")),
        );
        self.write(&format!("{directory}/{destination}"), &bytes);
    }
    /// The expanded rows of a format record a complete run record retains, as `regen evidence read --expand`
    /// writes them.
    #[cfg(feature = "xhtml")]
    fn expanded(&self, record: &str, member: &str) -> Value {
        let output = self.run("evidence", &["read", record, member, "--expand"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap_or_default()
    }
    /// The first step of the landing chain needs only JSON.
    fn format_landing(&self) {
        self.write(
            "input.json",
            &file("examples/documentation/showcase/deployment.json"),
        );
        self.write(
            "null.json",
            &file("examples/transformations/inputs/null.json"),
        );
        success(self.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "json",
                "--input",
                "input.json",
                "--output",
                "format",
                "--json",
            ],
        ));
        self.converted("json", "json", "input.json", "format/result.json");
    }
    #[cfg(feature = "toml")]
    fn landing(&self) {
        self.format_landing();
        success(self.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "format/result.json",
                "--output",
                "convert",
                "--inverse",
                "--trace",
                "--json",
            ],
        ));
        self.converted("json", "toml", "format/result.json", "convert/result.toml");
        self.converted(
            "toml",
            "json",
            "convert/result.toml",
            "convert/inverse/result.json",
        );
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn file(path: &str) -> Vec<u8> {
    fs::read(format!("{ROOT}/{path}")).unwrap_or_else(|error| panic!("{path}: {error}"))
}
fn fixture(name: &str) -> Value {
    serde_json::from_slice(&file(&format!(
        "crates/regen-core/contracts/fixtures/measure/{name}"
    )))
    .unwrap()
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
/// A metric's breakdown; decision: the product omits an empty one, the fixtures write `[]`.
fn parts(metric: &Value) -> Option<&Value> {
    metric
        .get("parts")
        .filter(|parts| parts.as_array().is_some_and(|parts| !parts.is_empty()))
}
fn metrics_schema() -> Value {
    serde_json::from_slice(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES).unwrap()
}
fn trace_schema() -> Value {
    serde_json::from_slice(regen_core::ELEMENT_TRACE_SCHEMA_BYTES).unwrap()
}
fn holds(record: &Value) {
    check::conforms(&metrics_schema(), record).unwrap();
    check::metrics_document_holds(record).unwrap();
}
/// The law metrics: computed from a comparison record in the landing chain, from the two artifacts by the command.
const LAWS: [&str; 5] = [
    "fidelity.bytes",
    "normalize.idempotent",
    "roundtrip.source_restored",
    "roundtrip.target_restored",
    "roundtrip.grade",
];
/// Compare a record the product installed with the fixture's record of the same transformation.
/// `absent` names fixture metrics this command does not compute, each with its decision at the call.
fn equals_fixture(found: &Value, wanted: &Value, absent: &[&str]) {
    for metric in wanted["metrics"].as_array().unwrap() {
        let id = metric["id"].as_str().unwrap();
        // A 2.1 product leaves the retained size of the records it was computed from to the run's record.
        if absent.contains(&id) || id == "size.record_bytes" {
            assert!(
                found["metrics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|other| other["id"] != id),
                "{id} is now computed: compare it"
            );
            continue;
        }
        let product = named(&found["metrics"], "id", id);
        // Every value and declaration. Decisions: the anchor names this command's step and layers (the landing chain has its own ids);
        // a law's `from` is the two artifacts here and the producer's comparison record there.
        for member in [
            "form",
            "question",
            "value",
            "of",
            "unit",
            "state",
            "grade",
            "relation",
            "basis",
            "scope",
            "checked_by",
        ] {
            assert_eq!(product.get(member), metric.get(member), "{id}: {member}");
        }
        if !LAWS.contains(&id) {
            assert_eq!(product["from"], metric["from"], "{id}: from");
        }
        match id {
            // Decision: the fixture could not re-extract syntax units (state not_run); the product re-reads them with the profile's own extractor and says how many it found.
            "accounting.reconciled" => {
                assert_eq!(
                    product["parts"].as_array().unwrap()[..2],
                    metric["parts"].as_array().unwrap()[..2],
                    "{id}"
                );
                assert_eq!(
                    (
                        product["parts"][2]["key"].clone(),
                        product["parts"][2]["state"].as_str(),
                        metric["parts"][2]["state"].as_str()
                    ),
                    (
                        metric["parts"][2]["key"].clone(),
                        Some("pass"),
                        Some("not_run")
                    )
                );
                assert_eq!(product["parts"][2]["value"], product["parts"][2]["of"]);
            }
            // Decision: the landing chain compares the reconstruction with an earlier form of the input as well; one command has one input (the library takes the earlier form, see regen-formats/tests/measure.rs).
            "roundtrip.source_restored" => assert_eq!(
                product["parts"],
                json!([{"key":"input: bytes","state":"pass"},{"key":"input: json-values","state":"pass"}])
            ),
            _ => assert_eq!(parts(product), parts(metric), "{id}: parts"),
        }
    }
    assert_eq!(found["kinds"], wanted["kinds"]);
    assert_eq!(found["rules"], wanted["rules"]);
    assert_eq!(
        (
            &found["operation"],
            &found["disposition"],
            &found["conversion"],
            &found["measured"]
        ),
        (
            &wanted["operation"],
            &wanted["disposition"],
            &wanted["conversion"],
            &wanted["measured"]
        )
    );
    for (product, artifact) in [
        (&found["inputs"][0], &wanted["inputs"][0]),
        (&found["output"], &wanted["output"]),
    ] {
        for member in ["role", "profile", "media_type", "bytes", "sha256"] {
            assert_eq!(product.get(member), artifact.get(member), "{member}");
        }
    }
    // Decision: the product reads both artifacts with the adapter's own parser and says so on every record; the fixture's reader was independent.
    let mut caveats: Vec<Value> = wanted["caveats"].as_array().unwrap().clone();
    caveats.push(json!("correlated_parser"));
    for caveat in found["caveats"].as_array().unwrap() {
        assert!(
            caveats.contains(caveat) || caveat == "listing_grouped" || caveat == "listing_sampled",
            "{caveat}"
        );
    }
    assert_eq!(
        found["caveats"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|caveat| caveats.contains(caveat))
            .count(),
        caveats.len()
    );
    // Decision (2.1): the product is regen.transformation-metrics/2. The records the numbers were computed from, their
    // retained size and the executable that ran are the run's metadata, kept in a complete run record, not in the
    // product: the fixture's evidence entries and implementation have no counterpart here.
    assert_eq!(
        found.get("format"),
        Some(&json!("regen.transformation-metrics/2"))
    );
    assert!(found.get("implementation").is_none());
    let evidence = found.get("evidence").and_then(Value::as_array);
    assert!(
        evidence.is_some_and(|listed| listed.iter().all(|entry| {
            !["dispositions", "provenance", "inventory"].contains(
                &entry
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            )
        })),
        "{evidence:?}"
    );
}

#[test]
fn the_landing_normalization_equals_the_fixture() {
    let (directory, landing, trace) = (
        Directory::new(),
        fixture("example.landing.metrics-set.json"),
        fixture("example.landing.element-trace.json"),
    );
    directory.format_landing();
    let layer = |id: &str| named(&trace["layers"], "id", id);
    assert_eq!(
        json!(regen_core::sha256(&directory.read("format/result.json"))),
        layer("formatted")["artifact"]["sha256"]
    );
    // Format: every metric the fixture holds, with the laws of a same-profile step.
    let format = directory.json("format/regen-metrics.json");
    holds(&format);
    equals_fixture(&format, named(&landing["records"], "id", "format"), &[]);
    // The measurement installs its product alone; the converted file is `normalize`'s (placed here by the test).
    assert_eq!(
        directory.files("format"),
        ["regen-metrics.json", "result.json"]
    );
}
#[cfg(feature = "toml")]
#[test]
fn the_landing_conversions_equal_the_fixtures() {
    let (directory, landing, trace) = (
        Directory::new(),
        fixture("example.landing.metrics-set.json"),
        fixture("example.landing.element-trace.json"),
    );
    directory.landing();
    let layer = |id: &str| named(&trace["layers"], "id", id);
    assert_eq!(
        json!(regen_core::sha256(&directory.read("convert/result.toml"))),
        layer("toml")["artifact"]["sha256"]
    );
    assert_eq!(
        directory.read("convert/inverse/result.json"),
        directory.read("format/result.json")
    );
    // Convert with its declared inverse: the round-trip laws, and the element trace of both steps.
    let convert = directory.json("convert/regen-metrics.json");
    holds(&convert);
    equals_fixture(&convert, named(&landing["records"], "id", "convert"), &[]);
    assert_eq!(
        named(&convert["metrics"], "id", "normalize.canonical_output")["state"],
        "pass",
        "beyond the fixture: the adapter writes the TOML writer's own spelling"
    );
    assert_eq!(
        directory.files("convert"),
        [
            "inverse/result.json",
            "regen-metrics.json",
            "regen-trace.json",
            "result.toml"
        ]
    );
    let traced = directory.json("convert/regen-trace.json");
    check::conforms(&trace_schema(), &traced).unwrap();
    check::trace_holds(&traced).unwrap();
    assert_eq!(traced["listing"]["mode"], "complete");
    for (step, wanted, source, target) in [
        (&traced["steps"][0], "convert", "formatted", "toml"),
        (&traced["steps"][1], "reconstruct", "toml", "rebuilt"),
    ] {
        let expected = named(&trace["steps"], "id", wanted);
        // Links, ends, starts, rule counts and totals: what the disposition and provenance records state, element for element.
        for member in [
            "links",
            "ends",
            "starts",
            "rules",
            "totals",
            "scope",
            "adapter",
            "disposition",
        ] {
            assert_eq!(step[member], expected[member], "{wanted}: {member}");
        }
        for (product, id) in [
            (
                named(
                    &traced["layers"],
                    "id",
                    step["sources"][0].as_str().unwrap(),
                ),
                source,
            ),
            (
                named(&traced["layers"], "id", step["target"].as_str().unwrap()),
                target,
            ),
        ] {
            for member in ["elements", "groups", "totals", "universe", "unit"] {
                assert_eq!(
                    product[member],
                    layer(id)[member],
                    "{wanted}: layer {id}: {member}"
                );
            }
            assert_eq!(
                product["artifact"]["sha256"],
                layer(id)["artifact"]["sha256"]
            );
        }
    }
    // Reconstruct alone. Decision: toml-to-json-checked declares no inverse, so the command computes no round-trip law for it;
    // the landing chain attaches them through the library from its reconversion.
    success(directory.run(
        "measure",
        &[
            "--from",
            "toml",
            "--to",
            "json",
            "--input",
            "convert/result.toml",
            "--output",
            "reconstruct",
            "--json",
        ],
    ));
    let reconstruct = directory.json("reconstruct/regen-metrics.json");
    holds(&reconstruct);
    equals_fixture(
        &reconstruct,
        named(&landing["records"], "id", "reconstruct"),
        &["roundtrip.source_restored", "roundtrip.grade"],
    );
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "toml",
                "--to",
                "json",
                "--input",
                "convert/result.toml",
                "--output",
                "again",
                "--inverse",
                "--json",
            ],
        ),
        3,
        "inverse_undeclared",
    );
    // The result line states comparable parts as counts and installs through the ordinary installer.
    let human = directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "format/result.json",
            "--output",
            "line",
        ],
    );
    assert_eq!(
        String::from_utf8(human.stdout).unwrap(),
        "Convert: 12 of 12 values, 13 of 13 names, 6 of 6 containers carried; 25 of 25 same value, 32 of 32 same class, 32 of 32 same place, 6 of 6 in order, 25 of 25 same spelling; 299 units not carried; 11 of 16 rules exercised. Installed line/regen-metrics.json. Evidence none from the default: no record kept.\n"
    );
    // Without timing a record is reproducible to the byte.
    assert_eq!(directory.read("line/regen-metrics.json"), {
        success(directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "format/result.json",
                "--output",
                "line-again",
                "--json",
            ],
        ));
        directory.read("line-again/regen-metrics.json")
    });
}
#[cfg(feature = "toml")]
#[test]
fn a_refused_input_installs_nothing_and_its_failure_carries_the_record() {
    let (directory, landing) = (
        Directory::new(),
        fixture("example.landing.metrics-set.json"),
    );
    directory.landing();
    let before = directory.read("convert/regen-metrics.json");
    // As convert: exit 3, nothing installed, prior output kept.
    let refused = directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "null.json",
            "--output",
            "convert",
            "--json",
        ],
    );
    assert_eq!(
        refused.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert_eq!(directory.read("convert/regen-metrics.json"), before);
    let document: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(
        (
            document["disposition"].as_str(),
            document["installation"].as_str()
        ),
        (Some("unsupported"), Some("not_attempted"))
    );
    // The failure document carries the refusal's metrics record: the refused unit failed, the others unknown, nothing excluded.
    let (record, expected) = (
        &document["metrics"],
        named(&landing["records"], "id", "refuse-null"),
    );
    holds(record);
    for member in [
        "kinds",
        "rules",
        "disposition",
        "output",
        "measured",
        "conversion",
    ] {
        assert_eq!(record[member], expected[member], "{member}");
    }
    for metric in expected["metrics"].as_array().unwrap() {
        let product = named(&record["metrics"], "id", metric["id"].as_str().unwrap());
        // Decision: the anchor names this command's step id, not the landing chain's.
        for member in [
            "form",
            "value",
            "of",
            "unit",
            "state",
            "basis",
            "scope",
            "checked_by",
            "from",
        ] {
            assert_eq!(
                product.get(member),
                metric.get(member),
                "{}: {member}",
                metric["id"]
            );
        }
        assert_eq!(parts(product), parts(metric), "{}", metric["id"]);
    }
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "null.json",
                "--output",
                "fresh",
            ],
        ),
        3,
        "json_toml_null",
    );
    assert!(!directory.exists("fresh"));
}
#[test]
fn measure_usage_and_invalid_json_install_nothing() {
    let directory = Directory::new();
    directory.write("input.json", b"{}");
    let run = |option, value| {
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "json",
                "--input",
                "input.json",
                "--output",
                "none",
                option,
                value,
            ],
        )
    };
    failure(run("--time", "0"), 2, "--time");
    failure(run("--max-elements", "64"), 2, "--max-elements");
    failure(run("--score", "1"), 2, "unknown argument");
    directory.write("input.json", b"{\"a\":");
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "json",
                "--input",
                "input.json",
                "--output",
                "none",
                "--json",
            ],
        ),
        2,
        "\"disposition\":\"invalid_input\"",
    );
    assert!(!directory.exists("none"));
}
#[cfg(feature = "toml")]
#[test]
fn pair_mode_gives_the_links_of_run_mode_on_the_same_bytes() {
    let directory = Directory::new();
    directory.landing();
    let report = success(directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "format/result.json",
            "--candidate",
            "convert/result.toml",
            "--output",
            "pair",
            "--trace",
            "--json",
        ],
    ));
    assert_eq!(report["mode"], "pair");
    // No adapter ran: no output copy and no format records are installed, and the record names no implementation.
    assert_eq!(
        directory.files("pair"),
        ["regen-metrics.json", "regen-trace.json"]
    );
    let (pair, run) = (
        directory.json("pair/regen-trace.json"),
        directory.json("convert/regen-trace.json"),
    );
    check::conforms(&trace_schema(), &pair).unwrap();
    check::trace_holds(&pair).unwrap();
    assert_eq!(pair["steps"][0]["links"], run["steps"][0]["links"]);
    for index in 0..2 {
        assert_eq!(
            pair["layers"][index]["elements"],
            run["layers"][index]["elements"]
        );
    }
    let (record, ran) = (
        directory.json("pair/regen-metrics.json"),
        directory.json("convert/regen-metrics.json"),
    );
    holds(&record);
    assert_eq!(
        (
            record.get("implementation"),
            record["evidence"].as_array().unwrap().len()
        ),
        (None, 0)
    );
    for id in [
        "fidelity.value",
        "fidelity.type",
        "fidelity.structure",
        "fidelity.order",
        "fidelity.lexeme",
        "bytes.source_carried",
        "bytes.target_from_source",
    ] {
        let (found, wanted) = (
            named(&record["metrics"], "id", id),
            named(&ran["metrics"], "id", id),
        );
        assert_eq!(
            (&found["value"], &found["of"], found.get("parts")),
            (&wanted["value"], &wanted["of"], wanted.get("parts")),
            "{id}"
        );
    }
    assert!(
        record["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .all(|metric| metric["checked_by"] != "producer"),
        "nothing in pair mode is a producer's claim"
    );
    // A candidate that drops a member and changes a value is measured as that, by the host.
    let changed = String::from_utf8(directory.read("convert/result.toml"))
        .unwrap()
        .replace("8443", "8444")
        .replace("\"enabled\" = false\n", "");
    directory.write("changed.toml", changed.as_bytes());
    success(directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "format/result.json",
            "--candidate",
            "changed.toml",
            "--output",
            "changed",
            "--json",
        ],
    ));
    let record = directory.json("changed/regen-metrics.json");
    let share = |id: &str| {
        let metric = named(&record["metrics"], "id", id);
        (
            metric["value"].as_u64().unwrap(),
            metric["of"].as_u64().unwrap(),
        )
    };
    assert_eq!(
        (
            share("coverage.typed_values"),
            share("coverage.scalars"),
            share("coverage.names"),
            share("fidelity.value")
        ),
        ((30, 32), (11, 12), (12, 13), (22, 23))
    );
    // A candidate the target format rejects is invalid input; timing a candidate that is not run is a usage error.
    directory.write("broken.toml", b"= 1\n");
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "format/result.json",
                "--candidate",
                "broken.toml",
                "--output",
                "none",
                "--json",
            ],
        ),
        2,
        "invalid_input",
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
                "format/result.json",
                "--candidate",
                "convert/result.toml",
                "--output",
                "none",
                "--time",
                "2",
            ],
        ),
        2,
        "--time",
    );
    assert!(!directory.exists("none"));
}
#[cfg(feature = "toml")]
#[test]
fn cases_are_a_frozen_population_and_refusals_are_counted_outcomes() -> serde_json::Result<()> {
    let (directory, expected) = (Directory::new(), fixture("example.cases.metrics-set.json"));
    directory.landing();
    directory.write("cases.json", br#"{"format":"regen.measure-cases/2","title":"JSON to TOML: one accepted input, one refused","cases":[
        {"id":"convert","label":"Convert","input":"format/result.json","expect":{"outcome":"completed"}},
        {"id":"refuse-null","label":"Refuse null","input":"null.json","expect":{"outcome":"refused","code":"json_toml_null"}}]}"#);
    let population = expected["population"]["manifest_sha256"].as_str().unwrap();
    // The fixture's population digest is this manifest's: the same ids and the same input digests.
    let report = success(directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--cases",
            "cases.json",
            "--output",
            "set",
            "--inverse",
            "--expect-population",
            population,
            "--json",
        ],
    ));
    assert_eq!(report.get("expectations_held"), Some(&json!(true)));
    assert_eq!(report["population"], expected["population"]);
    assert_eq!(
        directory.files("set"),
        [
            "members/convert.metrics.json",
            "members/refuse-null.metrics.json",
            "regen-metrics-set.json"
        ]
    );
    let set = directory.json("set/regen-metrics-set.json");
    holds(&set);
    assert_eq!(set["population"], expected["population"]);
    assert_eq!(
        (&set["title"], set["members"].as_array().unwrap().len()),
        (&expected["title"], 2)
    );
    for (member, wanted) in set["members"]
        .as_array()
        .unwrap()
        .iter()
        .zip(expected["members"].as_array().unwrap())
    {
        for name in ["id", "label", "adapter", "disposition"] {
            assert_eq!(member[name], wanted[name]);
        }
        // Decision: the product states each record's digest; the fixture left it null. It is the digest of the installed member record.
        assert_eq!(
            member["record_sha256"],
            json!(regen_core::sha256(&directory.read(&format!(
                "set/members/{}.metrics.json",
                member["id"].as_str().unwrap()
            ))))
        );
        assert_eq!(
            member["headline"]
                .as_array()
                .unwrap()
                .iter()
                .map(|metric| metric["id"].clone())
                .collect::<Vec<_>>(),
            wanted["headline"]
                .as_array()
                .unwrap()
                .iter()
                .map(|metric| metric["id"].clone())
                .collect::<Vec<_>>()
        );
    }
    // The adapter: its table, and how the set exercised it (12 of 16 rules, the null refusal by one input).
    let (adapter, wanted) = (&set["adapters"][0], &expected["adapters"][0]);
    assert_eq!(
        (
            &adapter["id"],
            &adapter["rules"],
            &adapter["table"]["round_trip"],
            &adapter["table"]["held_by"]
        ),
        (
            &wanted["id"],
            &wanted["rules"],
            &wanted["table"]["round_trip"],
            &wanted["table"]["held_by"]
        )
    );
    for id in [
        "table.rules",
        "table.source_kinds",
        "table.kind_collapses",
        "exercise.rules",
    ] {
        let (mut found, mut expected) = (
            named(&adapter["metrics"], "id", id).clone(),
            named(&wanted["metrics"], "id", id).clone(),
        );
        for metric in [&mut found, &mut expected] {
            if parts(metric).is_none() {
                metric.as_object_mut().unwrap().remove("parts");
            }
        }
        assert_eq!(found, expected, "{id}");
    }
    // Decision: this build declares the TOML model, so the target kinds are a share (9 of 15) where the fixture could only count 9 with state unknown.
    let (written, counted) = (
        named(&adapter["metrics"], "id", "table.target_kinds"),
        named(&wanted["metrics"], "id", "table.target_kinds"),
    );
    assert_eq!(
        (
            written["value"].as_u64(),
            written["of"].as_u64(),
            counted["value"].as_u64(),
            counted["state"].as_str()
        ),
        (Some(9), Some(15), Some(9), Some("unknown"))
    );
    // Set metrics: the same values. Decisions: both cases state an expectation here (the fixture's unit counted the refusal alone);
    // the law verdicts carry this command's layers and sources.
    for metric in expected["metrics"].as_array().unwrap() {
        // A 2.1 set leaves the retained size of its members' records to the run's record.
        if metric.get("id") == Some(&json!("size.record_bytes")) {
            assert!(
                set.get("metrics")
                    .and_then(Value::as_array)
                    .is_some_and(|metrics| metrics
                        .iter()
                        .all(|m| m.get("id") != Some(&json!("size.record_bytes"))))
            );
            continue;
        }
        let (id, product) = (
            metric["id"].as_str().unwrap(),
            named(&set["metrics"], "id", metric["id"].as_str().unwrap()),
        );
        if id == "refusal.expected" {
            assert_eq!(
                (
                    product["value"].as_u64(),
                    product["of"].as_u64(),
                    metric["value"].as_u64(),
                    metric["of"].as_u64()
                ),
                (Some(2), Some(2), Some(1), Some(1))
            );
            continue;
        }
        for member in [
            "form",
            "value",
            "of",
            "state",
            "relation",
            "basis",
            "scope",
            "checked_by",
        ] {
            assert_eq!(product.get(member), metric.get(member), "{id}: {member}");
        }
        assert_eq!(parts(product), parts(metric), "{id}: parts");
    }
    assert_eq!(
        named(&set["metrics"], "id", "determinism.repeat")["state"],
        "pass"
    );
    assert_eq!(
        named(&set["metrics"], "id", "spec.constructs_tested")["state"],
        "unsupported"
    );
    // A changed population is refused before anything runs; a changed input is a different population.
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--cases",
                "cases.json",
                "--output",
                "other",
                "--expect-population",
                &"0".repeat(64),
                "--json",
            ],
        ),
        2,
        "population_changed",
    );
    directory.write("null.json", b"{\"nested\":[null,null]}\n");
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--cases",
                "cases.json",
                "--output",
                "other",
                "--expect-population",
                population,
                "--json",
            ],
        ),
        2,
        "population_changed",
    );
    assert!(!directory.exists("other"));
    // A missing input stays in the denominator; a held case runs and is counted as held.
    directory.write("more.json", br#"{"format":"regen.measure-cases/2","title":"Missing and held","cases":[
        {"id":"present","input":"format/result.json","expect":{"outcome":"completed"}},{"id":"gone","input":"absent.json","expect":{"outcome":"completed"}},
        {"id":"held","input":"null.json","hold":"expectation under review"}]}"#);
    let failed = directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--cases",
            "more.json",
            "--output",
            "more",
            "--json",
        ],
    );
    assert_eq!(failed.status.code(), Some(4));
    let receipt: Value = serde_json::from_slice(&failed.stdout)?;
    assert_eq!(receipt.get("expectations_held"), Some(&json!(false)));
    assert!(directory.exists("more/members/present.metrics.json"));
    directory.write("wrong.json",br#"{"format":"regen.measure-cases/2","title":"Wrong code","cases":[{"id":"wrong","input":"null.json","expect":{"outcome":"refused","code":"wrong_code"}}]}"#);
    let wrong = directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--cases",
            "wrong.json",
            "--output",
            "wrong",
            "--json",
        ],
    );
    assert_eq!(wrong.status.code(), Some(4));
    assert!(directory.exists("wrong/regen-metrics-set.json"));
    assert!(directory.exists("wrong/members/wrong.metrics.json"));
    let more = directory.json("more/regen-metrics-set.json");
    holds(&more);
    assert_eq!(
        more["population"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(name, _)| *name != "manifest_sha256")
            .map(|(name, count)| (name.as_str(), count.as_u64().unwrap()))
            .filter(|(_, count)| *count > 0)
            .collect::<std::collections::BTreeMap<_, _>>(),
        [("cases", 3), ("completed", 1), ("held", 1), ("missing", 1)]
            .into_iter()
            .collect()
    );
    let share = |id: &str| {
        let metric = named(&more["metrics"], "id", id);
        (
            metric["value"].as_u64().unwrap(),
            metric["of"].as_u64().unwrap(),
        )
    };
    assert_eq!(
        (share("acceptance.inputs"), share("refusal.expected")),
        ((1, 3), (1, 2))
    );
    // Closed manifests: duplicate ids, unknown members and oversize sets are refused.
    for (name, text) in [("twice.json", r#"{"format":"regen.measure-cases/2","title":"t","cases":[{"id":"a","input":"null.json"},{"id":"a","input":"null.json"}]}"#.to_owned()),
        ("extra.json", r#"{"format":"regen.measure-cases/2","title":"t","cases":[{"id":"a","input":"null.json","command":"sh"}]}"#.to_owned()),
        ("many.json", format!(r#"{{"format":"regen.measure-cases/2","title":"t","cases":[{}]}}"#, (0..257).map(|index| format!(r#"{{"id":"c{index}","input":"null.json"}}"#)).collect::<Vec<_>>().join(",")))] {
        directory.write(name, text.as_bytes());
        failure(directory.run("measure", &["--from", "json", "--to", "toml", "--cases", name, "--output", "other", "--json"]), 2, "measure_cases");
    }
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--cases",
                "cases.json",
                "--output",
                "other",
                "--trace",
                "--json",
            ],
        ),
        2,
        "usage",
    );
    Ok(())
}
#[cfg(feature = "toml")]
#[test]
fn a_reference_adds_agreement_and_is_never_the_candidate() {
    let directory = Directory::new();
    directory.landing();
    let respelled = String::from_utf8(directory.read("convert/result.toml"))
        .unwrap()
        .replace("\"title\" = ", "title = ");
    directory.write("reference.toml", respelled.as_bytes());
    let measure = |reference: &str, origin: Option<&str>, output: &str| {
        let mut options = vec![
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "format/result.json",
            "--reference",
            reference,
            "--output",
            output,
            "--json",
        ];
        if let Some(origin) = origin {
            options.extend(["--reference-origin", origin]);
        }
        directory.run("measure", &options)
    };
    success(measure(
        "reference.toml",
        Some("engine:tomlkit 0.13"),
        "agreed",
    ));
    let record = directory.json("agreed/regen-metrics.json");
    holds(&record);
    let share = |id: &str| {
        let metric = named(&record["metrics"], "id", id);
        (
            metric["value"].as_u64().unwrap(),
            metric["of"].as_u64().unwrap(),
        )
    };
    assert_eq!(
        (
            share("agreement.bytes"),
            share("agreement.values"),
            share("agreement.elements")
        ),
        ((0, 1), (1, 1), (32, 32))
    );
    // The adapter that wrote the output and the host that read the reference share this build's TOML reader: the record says so.
    assert_eq!(
        (&record["reference"], &record["measured"]["oracle"]),
        (
            &json!({"kind":"engine","origin":"tomlkit 0.13","independence":"correlated","cases":1}),
            &json!("correlated")
        )
    );
    assert_eq!(record["inputs"][1]["role"], "reference");
    // A reference whose stated origin is the candidate is refused; one that equals the output with no stated origin is flagged.
    failure(
        measure("convert/result.toml", Some("candidate"), "refused"),
        2,
        "reference_origin",
    );
    failure(
        measure("convert/result.toml", Some("engine:regen"), "refused"),
        2,
        "reference_origin",
    );
    assert!(!directory.exists("refused"));
    success(measure("convert/result.toml", None, "unstated"));
    let unstated = directory.json("unstated/regen-metrics.json");
    assert!(
        unstated["caveats"]
            .as_array()
            .unwrap()
            .contains(&json!("reference_origin_not_stated"))
            && unstated["reference"]["kind"] == "not_stated"
    );
    success(measure("convert/result.toml", Some("authored"), "authored"));
    assert!(
        !directory.json("authored/regen-metrics.json")["caveats"]
            .as_array()
            .unwrap()
            .contains(&json!("reference_origin_not_stated"))
    );
    // In a set: references regenerated from the output on every case, with no origin, are flagged; one differing reference lifts the flag.
    directory.write("copied.json", br#"{"format":"regen.measure-cases/2","title":"References","cases":[{"id":"one","input":"format/result.json","reference":"convert/result.toml"}]}"#);
    success(directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--cases",
            "copied.json",
            "--output",
            "copied",
            "--json",
        ],
    ));
    let copied = directory.json("copied/regen-metrics-set.json");
    holds(&copied);
    assert!(
        copied["caveats"]
            .as_array()
            .unwrap()
            .contains(&json!("reference_origin_not_stated"))
    );
    assert_eq!(
        (
            copied["reference"]["kind"].as_str(),
            named(&copied["metrics"], "id", "agreement.bytes")["value"].as_u64()
        ),
        (Some("not_stated"), Some(1))
    );
    directory.write("stated.json", br#"{"format":"regen.measure-cases/2","title":"References","reference_origin":"candidate","cases":[{"id":"one","input":"format/result.json","reference":"convert/result.toml"}]}"#);
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--cases",
                "stated.json",
                "--output",
                "stated",
                "--json",
            ],
        ),
        2,
        "reference_origin",
    );
}
#[cfg(feature = "xhtml")]
#[test]
fn xml_tables_agree_with_measured_values_and_inversion() {
    let d = Directory::new();
    let mut note = b"\xef\xbb\xbf".to_vec();
    let worked = file("examples/transformations/inputs/note.xml");
    note.extend(
        String::from_utf8_lossy(&worked)
            .replace("<note ", "<note xmlns='' ")
            .bytes(),
    );
    d.write("note", &note);
    d.write(
        "html",
        b"\xef\xbb\xbf<?xml version='1.0'?><!DOCTYPE html><html xmlns='http://www.w3.org/1999/xhtml' xmlns:xml='http://www.w3.org/XML/1998/namespace' title='&nbsp;'><!--c--><?p d?>&Alpha;</html>",
    );
    d.write("xml-html", b"\xef\xbb\xbf<?xml version='1.0'?><!DOCTYPE html><html xmlns='http://www.w3.org/1999/xhtml' xmlns:xml='http://www.w3.org/XML/1998/namespace' title='a'><!--c--><?p d?>a</html>");
    for (from, to, input) in [
        ("xml", "json", "note"),
        ("json", "xml", "xml-json/result.json"),
        ("xhtml", "xml", "html"),
        ("xml", "xhtml", "xml-html"),
        ("xml", "xml", "note"),
        ("xhtml", "xhtml", "html"),
    ] {
        let output = format!("{from}-{to}");
        let mut flags = vec![
            "--from",
            from,
            "--to",
            to,
            "--input",
            input,
            "--output",
            &output,
            "--json",
            "--evidence",
            "complete",
        ];
        if from != to {
            flags.push("--inverse");
        }
        flags.push("--trace");
        success(d.run("measure", &flags));
        assert_eq!(
            check::trace_holds(&d.json(&format!("{output}/regen-trace.json"))),
            Ok(()),
            "{output}"
        );
        d.convert_into(from, to, input, &output);
        let record = d.json(&format!("{output}/regen-metrics.json"));
        let metric = |id| named(record.get("metrics").unwrap_or(&Value::Null), "id", id);
        let losses = metric("loss.units").get("parts").unwrap_or(&Value::Null);
        let syntax = named(losses, "key", "spelling: syntax");
        assert_eq!(syntax.get("rule").is_some(), from == "json", "{output}");
        assert_eq!(
            metric("exercise.undeclared")
                .get("value")
                .and_then(Value::as_u64),
            Some(0),
            "{output}"
        );
        for rule in record
            .get("rules")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if rule.get("effect").and_then(Value::as_str) != Some("refused") {
                assert!(
                    rule.get("fired")
                        .and_then(Value::as_u64)
                        .is_some_and(|n| n > 0),
                    "{output}: {rule}"
                );
            }
        }
        let dispositions = d.expanded(
            &format!("{output}/regen-evidence.zip"),
            "forward/format-dispositions.json",
        );
        for row in dispositions.as_array().into_iter().flatten().filter(|r| {
            r.get("unit")
                .and_then(|u| u.get("universe"))
                .and_then(Value::as_str)
                == Some("typed_values")
        }) {
            assert!(
                matches!(
                    row.get("disposition").and_then(Value::as_str),
                    Some("mapped" | "excluded")
                ),
                "{output}: {row}"
            );
        }
        if from == "json" && to == "xml" {
            let typed = metric("coverage.typed_values");
            assert_eq!(
                (
                    typed.get("value").and_then(Value::as_u64),
                    typed.get("of").and_then(Value::as_u64)
                ),
                (Some(24), Some(71)),
                "JSON scaffolding stays in the source denominator"
            );
        }
        if from == "xml" && to == "json" {
            let typed = metric("coverage.typed_values");
            assert_eq!(typed.get("value"), typed.get("of"));
            assert_eq!(
                metric("roundtrip.source_restored")
                    .get("state")
                    .and_then(Value::as_str),
                Some("pass")
            );
        }
    }
}

#[cfg(all(feature = "sysml-json", feature = "reqif", feature = "rst"))]
#[test]
fn sysml_json_tables_agree_with_the_project_conversions() {
    let d = Directory::new();
    for name in [
        "delivery.reqif",
        "software-requirements.rst",
        "acquisition-gate.sysml",
        "mapping.json",
        "ubproject.toml",
        "loss.json",
    ] {
        d.write(
            name,
            &file(&format!(
                "examples/transformations/inputs/requirements/projects/set-c/{name}"
            )),
        );
    }
    for (from, to, input) in [
        ("reqif", "sysml-json", "delivery.reqif"),
        ("sysml-json", "reqif", "reqif-sysml-json/result.sysml.json"),
        ("rst-needs", "sysml-json", "software-requirements.rst"),
        (
            "sysml-json",
            "rst-needs",
            "rst-needs-sysml-json/result.sysml.json",
        ),
        ("sysml", "sysml-json", "acquisition-gate.sysml"),
        ("sysml-json", "sysml", "sysml-sysml-json/result.sysml.json"),
        ("sysml-json", "json", "sysml-sysml-json/result.sysml.json"),
        ("json", "sysml-json", "sysml-json-json/result.json"),
    ] {
        let output = format!("{from}-{to}");
        success(d.run(
            "measure",
            &[
                "--from",
                from,
                "--to",
                to,
                "--input",
                input,
                "--output",
                &output,
                "--mapping",
                "mapping.json",
                "--loss",
                "loss.json",
                "--needs-config",
                "ubproject.toml",
                "--json",
            ],
        ));
        let converted = format!("{output}.converted");
        success(d.run(
            "convert",
            &[
                "--from",
                from,
                "--to",
                to,
                "--input",
                input,
                "--output",
                &converted,
                "--mapping",
                "mapping.json",
                "--loss",
                "loss.json",
                "--needs-config",
                "ubproject.toml",
                "--json",
            ],
        ));
        for name in d.files(&converted) {
            d.write(
                &format!("{output}/{name}"),
                &d.read(&format!("{converted}/{name}")),
            );
        }
        let record = d.json(&format!("{output}/regen-metrics.json"));
        let undeclared = named(
            record.get("metrics").unwrap_or(&Value::Null),
            "id",
            "exercise.undeclared",
        );
        assert_eq!(
            undeclared.get("value").and_then(Value::as_u64),
            Some(0),
            "{output}"
        );
        assert!(
            record
                .get("kinds")
                .and_then(Value::as_array)
                .is_some_and(|kinds| !kinds.is_empty()
                    && kinds.iter().all(|k| ["failed", "unknown"]
                        .iter()
                        .all(|key| k.get(key).and_then(Value::as_u64) == Some(0)))),
            "{output}: {:?}",
            record.get("kinds")
        );
    }

    // This ReqIF model loses information in SysML but the named route must reach the same comparison.
    let options = [
        "--from",
        "reqif",
        "--via",
        "sysml-json",
        "--input",
        "delivery.reqif",
        "--output",
        "roundtrip",
        "--mapping",
        "mapping.json",
        "--loss",
        "loss.json",
        "--json",
    ];
    let unnamed = d.run("roundtrip", &options);
    let named = d.run(
        "roundtrip",
        &[&options[..], &["--conversion", "reqif-to-sysml-json"]].concat(),
    );
    assert_eq!(
        failure(named, 2, "roundtrip_relation_failed"),
        failure(unnamed, 2, "roundtrip_relation_failed"),
    );
}

#[cfg(all(feature = "html-convert", feature = "xhtml"))]
#[test]
fn body_values_have_only_their_own_counterparts() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let fragment = concat!(
        "<h1 title='A&amp;B' id='top'>same</h1>\n<p title='B'>same</p>",
        "<div><blockquote><pre><code>x</code></pre></blockquote></div>",
        "<ul><li><em>e</em><strong>s</strong></li></ul>",
        "<span><a title='x&amp;y' href='/q'>x</a><br><img alt='x'><b>b</b></span><hr><p></p>",
        "<table><tbody><tr><td>t</td></tr></tbody></table>"
    );
    dir.write("html", fragment.as_bytes());
    dir.write(
        "xhtml",
        format!(
            "<html xmlns='http://www.w3.org/1999/xhtml'>\n<head/>\n<body>{}</body></html>",
            fragment
                .replace("<br>", "<br/>")
                .replace("<hr>", "<hr/>")
                .replace("<img alt='x'>", "<img alt='x'/>")
        )
        .as_bytes(),
    );
    for (from, to, body) in [("html", "xhtml", "/0"), ("xhtml", "html", "/3")] {
        let mut args = vec![
            "--from", from, "--to", to, "--input", from, "--trace", "--output", "measured",
            "--json",
        ];
        if from == "html" {
            args.push("--inverse");
        }
        if cfg!(feature = "evidence-zip") {
            args.extend(["--evidence", "complete"]);
        }
        success(dir.run("measure", &args));
        let trace = dir.json("measured/regen-trace.json");
        assert_eq!(check::trace_holds(&trace), Ok(()));
        let mut pairs = std::collections::BTreeMap::new();
        for link in trace
            .pointer("/steps/0/links")
            .and_then(Value::as_array)
            .ok_or("links")?
        {
            let address = |layer: usize, side: &str| -> Option<&str> {
                let index = link.get(side).and_then(Value::as_u64)?;
                trace
                    .pointer(&format!("/layers/{layer}/elements/{index}/address"))?
                    .as_str()
            };
            let (left, right) = (
                address(0, "from").ok_or("from")?,
                address(1, "to").ok_or("to")?,
            );
            let (html, xml) = if from == "html" {
                (left, right)
            } else {
                (right, left)
            };
            assert!(
                html.starts_with("/node.0.") && xml.starts_with(&format!("{body}/")),
                "{html} - {xml}"
            );
            assert!(pairs.insert(html, xml).is_none());
        }
        for (html, suffix) in [
            ("0", "0/$name"),
            ("0@title", "0/title/$value"),
            ("0@id", "0/id/$value"),
            ("0.0", "0/0"),
            ("layout1", "1"),
            ("1", "2/$name"),
            ("1@title", "2/title/$value"),
            ("1.0", "2/0"),
        ] {
            let key = format!("/node.0.{html}");
            assert_eq!(
                pairs.get(key.as_str()).copied(),
                Some(format!("{body}/{suffix}").as_str()),
                "{from}: {pairs:?}"
            );
        }
        let metrics = dir.json("measured/regen-metrics.json");
        holds(&metrics);
        let metric = |id| named(metrics.get("metrics").unwrap_or(&Value::Null), "id", id);
        assert_eq!(metric("exercise.undeclared").get("value"), Some(&json!(0)));
        for rule in metrics
            .get("rules")
            .and_then(Value::as_array)
            .ok_or("rules")?
        {
            if rule.get("effect") == Some(&json!("mapped")) {
                assert!(
                    rule.get("fired")
                        .and_then(Value::as_u64)
                        .is_some_and(|n| n > 0),
                    "{from}: {rule}"
                );
            }
        }
        if from == "html" {
            for id in [
                "normalize.canonical_output",
                "roundtrip.source_restored",
                "roundtrip.target_restored",
            ] {
                assert_eq!(metric(id).get("state"), Some(&json!("pass")), "{id}");
            }
            assert_eq!(
                metric("roundtrip.source_restored").get("relation"),
                Some(&json!("document-values"))
            );
        }
    }
    let report = success(dir.run(
        "roundtrip",
        &[
            "--from", "html", "--via", "xhtml", "--input", "html", "--output", "back", "--json",
        ],
    ));
    assert_eq!(
        report.pointer("/relation/selected"),
        Some(&json!("document-values"))
    );
    let normalized = success(dir.run(
        "roundtrip",
        &[
            "--from",
            "html",
            "--via",
            "xhtml",
            "--preformat",
            "native",
            "--input",
            "html",
            "--output",
            "normalized",
            "--json",
        ],
    ));
    assert_eq!(
        normalized.pointer("/transformation/preformat"),
        Some(&json!("native"))
    );
    assert_eq!(
        normalized.pointer("/relation/verdict"),
        Some(&json!("pass"))
    );
    failure(
        dir.run(
            "measure",
            &[
                "--from",
                "xhtml",
                "--to",
                "html",
                "--inverse",
                "--input",
                "xhtml",
                "--output",
                "no",
                "--json",
            ],
        ),
        3,
        "inverse_undeclared",
    );
    failure(
        dir.run(
            "roundtrip",
            &[
                "--from",
                "xhtml",
                "--via",
                "html",
                "--conversion",
                "xhtml-to-html-checked",
                "--input",
                "xhtml",
                "--output",
                "no",
                "--json",
            ],
        ),
        3,
        "roundtrip_forward_only",
    );
    assert!(!dir.exists("no"));
    Ok(())
}

#[cfg(all(feature = "html-convert", feature = "xhtml"))]
#[test]
fn body_normal_form_survives_measurement_and_inversion() {
    for fragment in [
        "",
        "<p></p>",
        "<a title='x&amp;y' href='/q'>A</a>",
        " \t<pre>\n\n  &lt;&amp;&gt;</pre><p title='a&#9;b&#10;c' id='x'> &nbsp;&amp;nbsp;\r\n</p>\n",
    ] {
        let dir = Directory::new();
        dir.write("html", fragment.as_bytes());
        success(dir.run(
            "measure",
            &[
                "--from",
                "html",
                "--to",
                "xhtml",
                "--input",
                "html",
                "--inverse",
                "--output",
                "out",
                "--json",
            ],
        ));
        let report = dir.json("out/regen-metrics.json");
        for id in [
            "normalize.canonical_output",
            "roundtrip.source_restored",
            "roundtrip.target_restored",
        ] {
            let metric = named(report.get("metrics").unwrap_or(&Value::Null), "id", id);
            assert_eq!(
                metric.get("state"),
                Some(&json!("pass")),
                "{fragment:?}: {metric}"
            );
        }
    }
}

#[cfg(feature = "xml")]
#[test]
fn xml_comment_links_its_source_bytes_to_the_exchange_string() {
    let d = Directory::new();
    d.write("input.xml", b"<r><!--c--><?p d?></r>");
    success(d.run(
        "measure",
        &[
            "--from",
            "xml",
            "--to",
            "json",
            "--input",
            "input.xml",
            "--output",
            "out",
            "--trace",
            "--json",
        ],
    ));
    let trace = d.json("out/regen-trace.json");
    let links = trace.pointer("/steps/0/links").and_then(Value::as_array);
    assert!(links.into_iter().flatten().any(|link| {
        let element = |layer: usize, side: &str| {
            let id = link.get(side)?.as_u64()?;
            trace.pointer(&format!("/layers/{layer}/elements/{id}"))
        };
        let (Some(source), Some(target)) = (element(0, "from"), element(1, "to")) else {
            return false;
        };
        source.get("kind") == Some(&json!("comment"))
            && source.get("span") == Some(&json!({"start":3,"end":11}))
            && target.get("address") == Some(&json!("/children/0/children/0/comment"))
            && target.get("text") == Some(&json!("\"c\""))
    }));
}

#[test]
fn rules_and_model_print_what_this_build_declares() {
    let directory = Directory::new();
    let tables = success(directory.run("rules", &[]));
    // The base tables, then any requirements conversions compiled into this build.
    let listed: Vec<[&str; 3]> = tables["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            ["id", "source", "target"].map(|member| entry["table"][member].as_str().unwrap())
        })
        .collect();
    use Profile::{Csv, Json, Jsonl, Toml, Tsv, Yaml};
    use regen_formats::Profile;
    let mut expected: Vec<_> = [
        ("same-profile", Json, Json),
        ("json-to-toml-checked", Json, Toml),
        ("toml-to-json-checked", Toml, Json),
        ("json-to-yaml-checked", Json, Yaml),
        ("yaml-to-json-checked", Yaml, Json),
        ("toml-to-yaml-checked", Toml, Yaml),
        ("yaml-to-toml-checked", Yaml, Toml),
        ("json-to-jsonl-checked", Json, Jsonl),
        ("jsonl-to-json-checked", Jsonl, Json),
        ("same-profile", Jsonl, Jsonl),
        ("same-profile", Yaml, Yaml),
        ("same-profile", Toml, Toml),
        ("toml-to-jsonl-checked", Toml, Jsonl),
        ("jsonl-to-toml-checked", Jsonl, Toml),
        ("toml-to-csv-checked", Toml, Csv),
        ("csv-to-toml-checked", Csv, Toml),
        ("toml-to-tsv-checked", Toml, Tsv),
        ("tsv-to-toml-checked", Tsv, Toml),
        ("same-profile", Csv, Csv),
        ("csv-to-jsonl-checked", Csv, Jsonl),
        ("csv-to-json-checked", Csv, Json),
        ("json-to-csv-checked", Json, Csv),
        ("jsonl-to-csv-checked", Jsonl, Csv),
        ("same-profile", Tsv, Tsv),
        ("tsv-to-jsonl-checked", Tsv, Jsonl),
        ("tsv-to-json-checked", Tsv, Json),
        ("json-to-tsv-checked", Json, Tsv),
        ("jsonl-to-tsv-checked", Jsonl, Tsv),
        ("tsv-to-csv-checked", Tsv, Csv),
        ("csv-to-tsv-checked", Csv, Tsv),
        ("same-profile", Profile::AsciiDoc, Profile::AsciiDoc),
        (
            "asciidoc-to-commonmark-checked",
            Profile::AsciiDoc,
            Profile::CommonMark,
        ),
        (
            "commonmark-to-asciidoc-checked",
            Profile::CommonMark,
            Profile::AsciiDoc,
        ),
    ]
    .into_iter()
    .chain(
        cfg!(feature = "html-convert")
            .then_some([
                ("asciidoc-to-html-checked", Profile::AsciiDoc, Profile::Html),
                ("html-to-asciidoc-checked", Profile::Html, Profile::AsciiDoc),
            ])
            .into_iter()
            .flatten(),
    )
    .chain(
        regen_formats::MARKUP_CONVERSIONS
            .iter()
            .copied()
            .filter(|(_, a, b)| regen_formats::rst_markup_pair(*a, *b)),
    )
    .chain([
        (
            "yaml-frontmatter-to-toml-frontmatter",
            Profile::YamlFrontmatter,
            Profile::TomlFrontmatter,
        ),
        (
            "toml-frontmatter-to-yaml-frontmatter",
            Profile::TomlFrontmatter,
            Profile::YamlFrontmatter,
        ),
        (
            "yaml-frontmatter-to-json-checked",
            Profile::YamlFrontmatter,
            Json,
        ),
        (
            "json-to-yaml-frontmatter-checked",
            Json,
            Profile::YamlFrontmatter,
        ),
        (
            "toml-frontmatter-to-json-checked",
            Profile::TomlFrontmatter,
            Json,
        ),
        (
            "json-to-toml-frontmatter-checked",
            Json,
            Profile::TomlFrontmatter,
        ),
        (
            "commonmark-to-html-checked",
            Profile::CommonMark,
            Profile::Html,
        ),
        (
            "html-to-commonmark-checked",
            Profile::Html,
            Profile::CommonMark,
        ),
        ("same-profile", Profile::Html, Profile::Html),
        ("csv-to-html-checked", Csv, Profile::Html),
        ("html-to-csv-checked", Profile::Html, Csv),
        ("html-to-xhtml-checked", Profile::Html, Profile::Xhtml),
        ("xhtml-to-html-checked", Profile::Xhtml, Profile::Html),
        ("same-profile", Profile::Xml, Profile::Xml),
        ("xml-to-json-checked", Profile::Xml, Json),
        ("json-to-xml-checked", Json, Profile::Xml),
        ("same-profile", Profile::Xhtml, Profile::Xhtml),
        ("xhtml-to-xml-checked", Profile::Xhtml, Profile::Xml),
        ("xml-to-xhtml-checked", Profile::Xml, Profile::Xhtml),
    ])
    .filter(|(_, from, to)| from.available() && to.available())
    .map(|(mode, from, to)| [mode, from.id(), to.id()])
    .collect();
    #[cfg(feature = "sql")]
    expected.extend(
        [
            ("same-profile", Profile::SqlPg, Profile::SqlPg),
            ("same-profile", Profile::SqlSqlite, Profile::SqlSqlite),
        ]
        .iter()
        .chain(regen_formats::sql::PAIRS)
        .map(|&(mode, from, to)| [mode, from.id(), to.id()]),
    );
    #[cfg(feature = "workload")]
    expected.extend(
        [
            Profile::Compose,
            Profile::K8s,
            Profile::Pod,
            Profile::Nixos,
            Profile::Quadlet,
            Profile::Ansible,
            Profile::Terraform,
            Profile::Puppet,
            Profile::Chef,
            Profile::Salt,
        ]
        .into_iter()
        .map(|p| ("same-profile", p, p))
        .chain(regen_formats::WORKLOAD_CONVERSIONS.iter().copied())
        .filter(|(_, from, to)| from.available() && to.available())
        .map(|(mode, from, to)| [mode, from.id(), to.id()]),
    );
    expected.extend(
        regen_formats::rules::all()
            .iter()
            .filter(|t| {
                !regen_formats::is_foundation(t.source)
                    && !regen_formats::is_foundation(t.target)
                    && !regen_formats::is_cert(t.source)
                    && !regen_formats::is_cert(t.target)
                    && ((t.source == Profile::Rst && t.target == Profile::Rst)
                        || regen_formats::is_requirements(t.source)
                        || regen_formats::is_requirements(t.target)
                        || regen_formats::REQUIREMENTS_MODES.contains(&t.id))
            })
            .map(|t| [t.id, t.source.id(), t.target.id()]),
    );
    #[cfg(feature = "foundation")]
    expected.extend(
        regen_formats::FOUNDATION_PROFILES
            .iter()
            .map(|&p| ("same-profile", p, p))
            .chain(regen_formats::FOUNDATION_CONVERSIONS.iter().copied())
            .chain(
                regen_formats::CERT_PROFILES
                    .iter()
                    .map(|&p| ("same-profile", p, p)),
            )
            .chain(regen_formats::CERT_CONVERSIONS.iter().copied())
            .filter(|(_, a, b)| a.available() && b.available())
            .map(|(mode, a, b)| [mode, a.id(), b.id()]),
    );
    assert_eq!(listed, expected);
    let available = Profile::CommonMark.available();
    failure(
        directory.run("rules", &["--from", "commonmark", "--to", "commonmark"]),
        3,
        if available {
            "rule_table_undeclared"
        } else {
            "format_feature"
        },
    );
    failure(
        directory.run("model", &["--format", "commonmark"]),
        3,
        if available {
            "format_model_undeclared"
        } else {
            "format_feature"
        },
    );
    // Conversions without a rule table are listed: their rule metrics are unsupported. A build with the Markdown
    // profiles enabled lists their same-profile normalizations as well.
    let without: Vec<String> = tables["without_table"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            format!(
                "{} {}>{}",
                entry["conversion"].as_str().unwrap(),
                entry["from"].as_str().unwrap(),
                entry["to"].as_str().unwrap()
            )
        })
        .filter(|entry| !entry.contains("commonmark") && !entry.contains("frontmatter"))
        .collect();
    assert!(without.is_empty(), "{without:?}");
    assert!(
        tables["without_table"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["rule_metrics"] == "unsupported"
                && entry["reason"]
                    .as_str()
                    .is_some_and(|reason| reason.starts_with("no rule table is declared")))
    );
    let yaml_enabled = Yaml.available();
    let yaml_rules = directory.run("rules", &["--from", "yaml", "--to", "json"]);
    if yaml_enabled {
        success(yaml_rules);
    } else {
        failure(yaml_rules, 3, "format_feature");
    }
    failure(directory.run("rules", &["--from", "json"]), 2, "usage");
    directory.write("open.json", br#"{"format":"regen.adapter-rules/2","id":"x","source":"a","target":"b","rules":[{"universe":"syntax","source":null,"when":"","effect":{"kind":"excluded"}}],"run":"sh"}"#);
    failure(
        directory.run("rules", &["--check", "open.json"]),
        2,
        "rule_table",
    );
    // Models: the kinds with their classes and the checked conversions that read or write the format.
    if Tsv.available() {
        let tsv_model = success(directory.run("model", &["--format", "tsv"]));
        assert_eq!(
            tsv_model.pointer("/model/profile").and_then(Value::as_str),
            Some(Tsv.id())
        );
        assert!(
            tsv_model
                .pointer("/model/kinds")
                .and_then(Value::as_array)
                .is_some_and(|kinds| {
                    kinds.iter().any(|entry| {
                        entry.get("kind") == Some(&json!("tsv/field"))
                            && entry.get("class") == Some(&json!("string"))
                    })
                })
        );
    }
    let json_model = success(directory.run("model", &["--format", "json"]));
    // Requirements conversions are in addition to the base tables that read or write JSON.
    let of_json = json_model["conversions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|conversion| {
            !regen_formats::REQUIREMENTS_MODES.contains(&conversion["id"].as_str().unwrap())
        })
        .count();
    assert_eq!(
        (
            json_model["model"]["format"].as_str(),
            json_model["model"]["kinds"].as_array().unwrap().len(),
            of_json
        ),
        (
            Some("regen.format-model/2"),
            8,
            1 + regen_formats::data_conversions()
                .filter(|(_, a, b)| (*a == Json || *b == Json) && a.available() && b.available())
                .count()
        )
    );
    let yaml_model = directory.run("model", &["--format", "yaml"]);
    if yaml_enabled {
        success(yaml_model);
    } else {
        failure(yaml_model, 3, "format_feature");
    }
    failure(
        directory.run("model", &["--format", "json", "--output", "x"]),
        2,
        "usage",
    );
}
#[cfg(feature = "toml")]
#[test]
fn toml_rules_and_model_match_the_checked_conversion() {
    let directory = Directory::new();
    let one = success(directory.run("rules", &["--from", "json", "--to", "toml"]));
    let entry = &one["tables"][0];
    assert_eq!(
        (
            one["tables"].as_array().unwrap().len(),
            entry["table"]["format"].as_str(),
            entry["table"]["rules"].as_array().unwrap().len(),
            entry["conflicts"].as_array().unwrap().len()
        ),
        (1, Some("regen.adapter-rules/2"), 16, 0)
    );
    assert_eq!(
        entry["sha256"],
        json!(regen_core::sha256(
            &serde_json::to_vec(&entry["table"]).unwrap()
        )),
        "the digest is of the table as printed"
    );
    let metric = |id: &str| named(&entry["metrics"], "id", id);
    assert_eq!(
        (
            metric("table.rules")["value"].as_u64(),
            metric("table.source_kinds")["value"].as_u64(),
            metric("table.source_kinds")["of"].as_u64(),
            metric("table.kind_collapses")["value"].as_u64(),
            metric("spec.constructs_ruled")["state"].as_str()
        ),
        (Some(16), Some(8), Some(8), Some(0), Some("unsupported"))
    );
    assert!(
        entry["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .all(|metric| metric["scope"] == "adapter"
                && (metric["basis"] == "table" || metric["basis"] == "specification"))
    );
    // A candidate table: analysed against the declared models, refused when two carried rules share source and target.
    let mut candidate = entry["table"].clone();
    directory.write("table.json", &serde_json::to_vec(&candidate).unwrap());
    let checked = success(directory.run("rules", &["--check", "table.json"]));
    assert_eq!(
        (
            checked["accepted"].as_bool(),
            checked["tables"][0]["metrics"].clone()
        ),
        (Some(true), entry["metrics"].clone())
    );
    let rules = candidate["rules"].as_array_mut().unwrap();
    rules.push(rules[5].clone());
    directory.write("twice.json", &serde_json::to_vec(&candidate).unwrap());
    let refused = directory.run("rules", &["--check", "twice.json"]);
    let text = failure(refused, 2, "rule_conflict");
    assert!(
        text.contains("\"accepted\":false") && text.contains("duplicate_carried"),
        "{text}"
    );
    // Deleting the null refusal leaves json/null unaddressed: 7 of 8 source kinds.
    let mut pruned = entry["table"].clone();
    pruned["rules"]
        .as_array_mut()
        .unwrap()
        .retain(|rule| rule["effect"]["code"] != "json_toml_null");
    directory.write("pruned.json", &serde_json::to_vec(&pruned).unwrap());
    let kinds = named(
        &success(directory.run("rules", &["--check", "pruned.json"]))["tables"][0]["metrics"],
        "id",
        "table.source_kinds",
    )
    .clone();
    assert_eq!(
        (kinds["value"].as_u64(), kinds["of"].as_u64()),
        (Some(7), Some(8))
    );
    let json_model = success(directory.run("model", &["--format", "json"]));
    assert_eq!(
        named(&json_model["conversions"], "id", "json-to-toml-checked")["refusals"],
        json!([
            "json_toml_null",
            "json_toml_integer",
            "json_toml_float",
            "json_toml_root"
        ])
    );
    assert_eq!(
        success(directory.run("model", &["--format", "toml"]))["model"]["kinds"]
            .as_array()
            .unwrap()
            .len(),
        15
    );
}
#[cfg(feature = "toml")]
#[test]
fn timing_and_trace_budgets_are_explicit_extras() {
    let directory = Directory::new();
    directory.landing();
    // Timing: present only when asked, with its clock, span and repeats; the repeats also state determinism.
    assert!(
        directory
            .json("convert/regen-metrics.json")
            .get("timing")
            .is_none()
    );
    success(directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "format/result.json",
            "--output",
            "timed",
            "--time",
            "3",
            "--json",
        ],
    ));
    let timed = directory.json("timed/regen-metrics.json");
    holds(&timed);
    // The metrics hold no clock value; the timing is a product of its own beside them.
    assert!(timed.get("timing").is_none());
    let timing = directory.json("timed/regen-timing.json");
    let at = |pointer: &str| timing.pointer(&format!("/timings/0/{pointer}")).cloned();
    assert_eq!(timing.get("format"), Some(&json!("regen.timing/1")));
    assert_eq!(
        (at("id"), at("clock"), at("span"), at("repeats")),
        (
            timed.get("id").cloned(),
            Some(json!("monotonic")),
            Some(json!("evaluation")),
            Some(json!(3))
        )
    );
    let nanos = |name: &str| at(name).as_ref().and_then(Value::as_u64);
    assert!(
        nanos("nanos_min") <= nanos("nanos_median") && nanos("nanos_median") <= nanos("nanos_max")
    );
    let repeat = named(&timed["metrics"], "id", "determinism.repeat");
    assert_eq!(
        (repeat["state"].as_str(), repeat["value"].as_u64()),
        (Some("pass"), Some(3))
    );
    // Everything but timing equals the untimed record of the same input.
    let (mut left, mut right) = (timed.clone(), directory.json("convert/regen-metrics.json"));
    for record in [&mut left, &mut right] {
        record.as_object_mut().unwrap().remove("timing");
        record["metrics"].as_array_mut().unwrap().retain(|metric| {
            ![
                "determinism.repeat",
                "roundtrip.source_restored",
                "roundtrip.target_restored",
                "roundtrip.grade",
                "normalize.canonical_output",
            ]
            .contains(&metric["id"].as_str().unwrap())
        });
        record["caveats"] = json!([]);
        record["measured"]["relation"] = Value::Null;
    }
    assert_eq!(left, right);
    // A small listing budget: the trace is sampled by rule, its totals stay exact, and the record says the listing is sampled.
    success(directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "format/result.json",
            "--output",
            "small",
            "--trace",
            "--max-elements",
            "28",
            "--json",
        ],
    ));
    let (small, full) = (
        directory.json("small/regen-trace.json"),
        directory.json("convert/regen-trace.json"),
    );
    check::conforms(&trace_schema(), &small).unwrap();
    check::trace_holds(&small).unwrap();
    assert_eq!(
        (
            small["listing"]["mode"].as_str(),
            small["listing"]["per_stratum"].as_u64(),
            &small["steps"][0]["totals"]
        ),
        (Some("sampled"), Some(8), &full["steps"][0]["totals"])
    );
    assert!(
        small["layers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|layer| layer["elements"].as_array().unwrap().len() <= 28
                && layer["totals"]["elements"] == 32)
    );
    assert!(
        directory.json("small/regen-metrics.json")["caveats"]
            .as_array()
            .unwrap()
            .contains(&json!("listing_sampled"))
    );
    #[cfg(feature = "diagram")]
    {
        // --explore writes a self-contained page from the two records with the explorer's own renderer: the scene, its static tables, style and script, nothing fetched.
        success(directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "format/result.json",
                "--output",
                "explored",
                "--inverse",
                "--trace",
                "--explore",
                "--json",
            ],
        ));
        let page = String::from_utf8(directory.read("explored/explore.html")).unwrap();
        assert!(
            page.starts_with("<!doctype html>")
                && page.contains("data-rgx-scene")
                && page.contains("data-rgx-entry")
                && page.contains("Explore")
                && page.contains("12 of 12 scalar values"),
            "{}",
            &page[..400.min(page.len())]
        );
        assert!(
            !page.contains("src=\"")
                && !page.contains("<link")
                && page.contains("default-src 'none'"),
            "the page fetches nothing"
        );
        let read_scene = |page: &str| -> Value {
            serde_json::from_str(
                page.split_once("data-rgx-scene>")
                    .unwrap()
                    .1
                    .split_once("</script>")
                    .unwrap()
                    .0,
            )
            .unwrap()
        };
        let scene = read_scene(&page);
        let inverse = named(&scene["steps"], "id", "inverse");
        assert_eq!(inverse["outcome"], "held");
        assert_eq!(inverse["reversible"], "bytes");
        assert!(
            inverse["summary"]
                .as_str()
                .unwrap()
                .starts_with("Reconstruct: 12 of 12 values")
        );
        // The supplied TOML drops most of the input. Its own inverse still
        // carries its one value, but there was no byte comparison in that direction.
        directory.write("subset.toml", b"number = 123\n");
        success(directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "format/result.json",
                "--candidate",
                "subset.toml",
                "--output",
                "subset",
                "--inverse",
                "--trace",
                "--explore",
                "--json",
            ],
        ));
        let subset = read_scene(&String::from_utf8(directory.read("subset/explore.html")).unwrap());
        assert_eq!(
            named(&subset["steps"], "id", "convert")["outcome"],
            "failed"
        );
        let back = named(&subset["steps"], "id", "inverse");
        assert_eq!(back["outcome"], "held");
        assert!(back["reversible"].is_null());
        // Without a trace the page is the metrics-only explorer: one ribbon per rule and the tables; a set gets the same.
        success(directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "format/result.json",
                "--output",
                "ribbons",
                "--explore",
                "--json",
            ],
        ));
        assert!(
            String::from_utf8(directory.read("ribbons/explore.html"))
                .unwrap()
                .contains("data-rgx-scene")
                && !directory.exists("ribbons/regen-trace.json")
        );
    }
    failure(
        directory.run(
            "measure",
            &[
                "--from",
                "json",
                "--to",
                "commonmark",
                "--input",
                "format/result.json",
                "--output",
                "none",
            ],
        ),
        3,
        if regen_formats::Profile::CommonMark.available() {
            "conversion_profile"
        } else {
            "format_feature"
        },
    );
    assert!(!directory.exists("none"));
}
#[cfg(all(feature = "yaml", feature = "jsonl"))]
#[test]
fn missing_table_explains_unsupported_candidate_metrics() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = Directory::new();
    dir.write("s.yaml", b"a: 1");
    dir.write("s.jsonl", br#"{"a":1}"#);
    success(dir.run(
        "measure",
        &[
            "--from",
            "yaml",
            "--to",
            "jsonl",
            "--input",
            "s.yaml",
            "--candidate",
            "s.jsonl",
            "--output",
            "out",
            "--json",
        ],
    ));
    let record = dir.json("out/regen-metrics.json");
    for id in ["exercise.rules", "exercise.undeclared"] {
        let m = named(record.get("metrics").ok_or("missing metrics")?, "id", id);
        assert_eq!(m["state"], "unsupported");
        assert_eq!(
            m["reason"],
            "this build declares no conversion between the two formats and no rule table was supplied"
        );
    }
    if regen_formats::Profile::CommonMark.available() {
        dir.write("readme.md", b"# Heading");
        failure(
            dir.run(
                "measure",
                &[
                    "--from",
                    "commonmark",
                    "--to",
                    "commonmark",
                    "--input",
                    "readme.md",
                    "--output",
                    "md",
                    "--json",
                ],
            ),
            3,
            "measure_profile",
        );
    }
    Ok(())
}

#[cfg(feature = "yaml")]
#[test]
fn yaml_conversion_records_exercised_rules() -> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    // The table describes every observed mapping.
    directory.write("list.yaml", b"name: a\nitems:\n  - 1\n  - two\n");
    success(directory.run(
        "measure",
        &[
            "--from",
            "yaml",
            "--to",
            "json",
            "--input",
            "list.yaml",
            "--output",
            "yaml",
            "--trace",
            "--json",
        ],
    ));
    let yaml = directory.json("yaml/regen-metrics.json");
    holds(&yaml);
    let metrics = yaml.get("metrics").ok_or("missing metrics")?;
    let count = |id: &str, field: &str| named(metrics, "id", id).get(field).and_then(Value::as_u64);
    assert!(count("exercise.rules", "value").is_some_and(|n| n > 0));
    assert_eq!(count("exercise.undeclared", "value"), Some(0));
    assert_eq!(
        (
            count("coverage.scalars", "value"),
            count("coverage.scalars", "of")
        ),
        (Some(3), Some(3))
    );
    assert!(
        yaml.get("rules")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty())
    );
    check::trace_holds(&directory.json("yaml/regen-trace.json"))?;
    Ok(())
}
#[cfg(any(feature = "reqif", feature = "rst", feature = "sysml"))]
#[test]
fn a_conversion_named_between_documents_of_one_format_is_measured_as_a_conversion() {
    // The record conversions read and write JSON: named, the step converts and the record names the conversion.
    let directory = Directory::new();
    let project = "examples/transformations/inputs/requirements/projects/set-d";
    for name in ["records.json", "records-mapping.json"] {
        directory.write(name, &fs::read(format!("{ROOT}/{project}/{name}")).unwrap());
    }
    success(directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "json",
            "--conversion",
            "json-records-to-requirements",
            "--input",
            "records.json",
            "--mapping",
            "records-mapping.json",
            "--output",
            "records",
            "--json",
        ],
    ));
    let record = directory.json("records/regen-metrics.json");
    assert_eq!(
        (
            record["id"].as_str(),
            record["label"].as_str(),
            record["conversion"].as_str()
        ),
        (
            Some("convert"),
            Some("Convert"),
            Some("json-records-to-requirements")
        )
    );
    // Without a conversion named, one format's own normalization normalizes.
    directory.write("plain.json", b"{\"a\": 1}");
    success(directory.run(
        "measure",
        &[
            "--from",
            "json",
            "--to",
            "json",
            "--input",
            "plain.json",
            "--output",
            "plain",
            "--json",
        ],
    ));
    assert_eq!(
        directory.json("plain/regen-metrics.json")["label"].as_str(),
        Some("Normalize")
    );
}

#[cfg(feature = "csv")]
#[test]
fn csv_measurements_agree_with_the_tables_on_all_accepted_kinds()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    dir.write("table", b"\xef\xbb\xbfid,note\r\n001,\"read, write\"\r\n");
    dir.write("tabs", "\u{feff}id\tclé\r\n\"007\"\té,a\r\n".as_bytes());
    dir.write(
        "lines",
        b"{ \"id\": \"001\", \"note\": \"read, write\" }\r\n",
    );
    for (source, target, input) in [
        ("csv", "csv", "table"),
        ("csv", "jsonl", "table"),
        ("csv", "json", "table"),
        ("jsonl", "csv", "lines"),
        ("csv", "tsv", "table"),
        ("tsv", "tsv", "tabs"),
        ("tsv", "csv", "tabs"),
        ("tsv", "jsonl", "tabs"),
        ("tsv", "json", "tabs"),
        ("jsonl", "tsv", "lines"),
    ] {
        success(dir.run(
            "measure",
            &[
                "--from", source, "--to", target, "--input", input, "--output", "out", "--json",
                "--trace",
            ],
        ));
        let trace = dir.json("out/regen-trace.json");
        check::trace_holds(&trace)?;
        if source == "tsv" {
            assert_eq!(
                trace
                    .pointer("/layers/0/artifact/media_type")
                    .and_then(Value::as_str),
                Some("text/tab-separated-values")
            );
            let fields: Vec<_> = trace
                .pointer("/layers/0/elements")
                .and_then(Value::as_array)
                .ok_or("missing elements")?
                .iter()
                .filter(|e| e.get("kind") == Some(&json!("field")))
                .filter_map(|e| e.get("span"))
                .collect();
            assert_eq!(
                fields,
                [&json!({"start":12,"end":17}), &json!({"start":18,"end":22})]
            );
        }
        let record = dir.json("out/regen-metrics.json");
        let metrics = record
            .get("metrics")
            .and_then(Value::as_array)
            .ok_or("missing metrics")?;
        let metric = |id| {
            metrics
                .iter()
                .find(|m| m.get("id").and_then(Value::as_str) == Some(id))
                .ok_or("missing metric")
        };
        assert_eq!(metric("exercise.undeclared")?.get("value"), Some(&json!(0)));
        let coverage = metric("coverage.typed_values")?;
        assert_eq!(coverage.get("value"), Some(&json!(7)));
        assert_eq!(coverage.get("of"), Some(&json!(7)));
        let losses = metric("loss.units")?.get("parts").ok_or("loss breakdown")?;
        let syntax = named(losses, "key", "spelling: syntax");
        assert_eq!(syntax.get("rule").is_some(), source == "jsonl");
        for rule in record
            .get("rules")
            .and_then(Value::as_array)
            .ok_or("missing rules")?
        {
            if rule
                .get("source")
                .and_then(Value::as_str)
                .is_some_and(|s| s.ends_with("no-terminal-lf"))
            {
                assert_eq!(rule.get("fired").and_then(Value::as_u64), Some(0));
            } else if rule.get("effect").and_then(Value::as_str) != Some("refused") {
                assert!(
                    rule.get("fired")
                        .and_then(Value::as_u64)
                        .is_some_and(|n| n > 0),
                    "{source} to {target}: {rule}"
                );
            }
        }
    }
    Ok(())
}

#[cfg(all(feature = "html-convert", feature = "evidence-zip"))]
#[test]
fn raw_block_and_destination_are_carried_without_sanitization()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    let source = b"<script>\n/* sample */\n</script>\n\n[link](javascript:sample \"note\")\n";
    directory.write("input", source);
    let result = directory.run(
        "convert",
        &[
            "--from",
            "commonmark",
            "--to",
            "html",
            "--input",
            "input",
            "--output",
            "out",
            "--evidence",
            "complete",
            "--json",
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(
        report.pointer("/convenience/raw_pieces"),
        Some(&json!({"carried":4,"unknown":0}))
    );
    // The count comes from the run's dispositions, which a conversion keeps in its complete record.
    let mut archive = regen_core::evidence::read::Archive::open(fs::File::open(
        directory.0.join("out/regen-evidence.zip"),
    )?)?;
    let mut expanded = Vec::new();
    archive.expand("format-dispositions.json", &mut expanded)?;
    let rows: Value = serde_json::from_slice(&expanded)?;
    let html = directory.read("out/result.html");
    for (kind, expected) in [
        ("destination", b"href=\"javascript:sample\"".as_slice()),
        ("title", b"title=\"note\""),
    ] {
        let row = rows
            .as_array()
            .ok_or("missing dispositions")?
            .iter()
            .find(|row| row.pointer("/unit/path/1").and_then(Value::as_str) == Some(kind))
            .ok_or("missing value")?;
        assert_eq!(
            row.get("disposition").and_then(Value::as_str),
            Some("mapped")
        );
        let offset = |path| -> Result<usize, Box<dyn std::error::Error>> {
            Ok(usize::try_from(
                row.pointer(path)
                    .and_then(Value::as_u64)
                    .ok_or("missing attribute offset")?,
            )?)
        };
        assert_eq!(
            html.get(offset("/outputs/0/span/start")?..offset("/outputs/0/span/end")?),
            Some(expected)
        );
    }
    Ok(())
}

#[cfg(feature = "html-convert")]
#[test]
fn markup_trace_binds_repeated_labels_to_their_own_tags() -> Result<(), Box<dyn std::error::Error>>
{
    let directory = Directory::new();
    let source = b"# Same\n\n[Same](x) and [Same](y).\n\n~~~rust\nx\n~~~\n";
    directory.write("input", source);
    let mut args = vec![
        "--from",
        "commonmark",
        "--to",
        "html",
        "--input",
        "input",
        "--output",
        "measured",
        "--trace",
        "--inverse",
        "--json",
    ];
    if cfg!(feature = "diagram") {
        args.push("--explore");
    }
    success(directory.run("measure", &args));
    directory.convert_into("commonmark", "html", "input", "measured");
    let record = directory.json("measured/regen-trace.json");
    let output = directory.read("measured/result.html");
    let rows = |path| {
        record
            .pointer(path)
            .and_then(Value::as_array)
            .ok_or("missing trace population")
    };
    let from = rows("/layers/0/elements")?;
    let to = rows("/layers/1/elements")?;
    let mut pairs = Vec::new();
    let interval = |element: &Value| -> Option<std::ops::Range<usize>> {
        Some(
            usize::try_from(element.pointer("/span/start")?.as_u64()?).ok()?
                ..usize::try_from(element.pointer("/span/end")?.as_u64()?).ok()?,
        )
    };
    for link in rows("/steps/0/links")? {
        let element = |side: &[Value], field: &str| -> Option<usize> {
            let index = usize::try_from(link.get(field)?.as_u64()?).ok()?;
            (index < side.len()).then_some(index)
        };
        let a = from
            .get(element(from, "from").ok_or("missing source index")?)
            .ok_or("source index")?;
        let b = to
            .get(element(to, "to").ok_or("missing target index")?)
            .ok_or("target index")?;
        let Some(raw) = interval(a).and_then(|r| source.get(r)) else {
            continue;
        };
        let Some(tag) = interval(b).and_then(|r| output.get(r)) else {
            continue;
        };
        if [
            b"<h1>".as_slice(),
            b"<a href=\"x\">",
            b"<a href=\"y\">",
            b"<pre>",
        ]
        .contains(&tag)
        {
            pairs.push((raw, tag));
        }
    }
    assert_eq!(pairs.len(), 4);
    for (raw, tag) in [
        (b"# Same".as_slice(), b"<h1>".as_slice()),
        (b"[Same](x)", b"<a href=\"x\">"),
        (b"[Same](y)", b"<a href=\"y\">"),
        (b"~~~rust\nx\n~~~", b"<pre>"),
    ] {
        assert!(
            pairs
                .iter()
                .any(|(span, actual)| span.starts_with(raw) && *actual == tag),
            "{raw:?}"
        );
    }
    if cfg!(feature = "diagram") {
        assert!(directory.exists("measured/explore.html"));
    }
    Ok(())
}

#[cfg(all(feature = "reqif", feature = "sysml"))]
#[test]
fn medical_verifications_keep_their_reqif_targets_in_sysml()
-> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeSet;

    let dir = Directory::new();
    for name in ["delivery.reqif", "mapping.json", "loss.json"] {
        dir.write(
            name,
            &file(&format!(
                "examples/transformations/inputs/requirements/projects/set-c/{name}"
            )),
        );
    }
    success(dir.run(
        "convert",
        &[
            "--from",
            "reqif",
            "--to",
            "sysml",
            "--input",
            "delivery.reqif",
            "--mapping",
            "mapping.json",
            "--loss",
            "loss.json",
            "--output",
            "out",
            "--json",
        ],
    ));

    // Read the fixture's SOURCE and TARGET references, independently of relation identifiers
    // and of ReGen's requirements readers. The mapping excludes the run's passed links.
    let reqif = String::from_utf8(dir.read("delivery.reqif"))?;
    let endpoint = regex::Regex::new(r"<SPEC-OBJECT-REF>([^<]+)</SPEC-OBJECT-REF>")?;
    let mut expected = BTreeSet::new();
    let (_, relations) = reqif
        .split_once("<SPEC-RELATIONS>")
        .ok_or("missing relations")?;
    let (relations, _) = relations
        .split_once("</SPEC-RELATIONS>")
        .ok_or("unfinished relations")?;
    for relation in relations.split("<SPEC-RELATION ").skip(1) {
        let (body, _) = relation
            .split_once("</SPEC-RELATION>")
            .ok_or("unfinished relation")?;
        if body.contains("<SPEC-RELATION-TYPE-REF>rt.passed</SPEC-RELATION-TYPE-REF>") {
            continue;
        }
        assert!(body.contains("<SPEC-RELATION-TYPE-REF>rt.verifies</SPEC-RELATION-TYPE-REF>"));
        let (source, target) = body.split_once("<TARGET>").ok_or("missing target")?;
        let (_, [case]) = endpoint.captures(source).ok_or("missing case")?.extract();
        let (_, [requirement]) = endpoint
            .captures(target)
            .ok_or("missing requirement")?
            .extract();
        assert!(expected.insert((case, requirement)));
    }
    assert_eq!(expected.len(), 13);

    let model = String::from_utf8(dir.read("out/result.sysml"))?;
    let verification = regex::Regex::new(
        r"verification <'([^']+)'>\s*\{\s*objective\s*\{\s*verify 'RT-SRS'::'([^']+)';",
    )?;
    fn links<'a>(model: &'a str, verification: &regex::Regex) -> BTreeSet<(&'a str, &'a str)> {
        let pairs = verification
            .captures_iter(model)
            .map(|captures| {
                let (_, [case, requirement]) = captures.extract();
                (case, requirement)
            })
            .collect::<BTreeSet<_>>();
        assert_eq!(model.matches("verify ").count(), pairs.len());
        pairs
    }
    assert_eq!(links(&model, &verification), expected);
    assert_eq!(
        model.as_bytes(),
        file("examples/transformations/inputs/requirements/projects/set-c/acquisition-gate.sysml")
    );

    // Exchange just the targets, keeping every case, requirement and link count.
    let swapped = model
        .replace("::'RT-SW-001'", "::'temp'")
        .replace("::'RT-SW-002'", "::'RT-SW-001'")
        .replace("::'temp'", "::'RT-SW-002'");
    assert_ne!(links(&swapped, &verification), expected);
    Ok(())
}

#[cfg(all(feature = "reqif", feature = "rst", feature = "sysml"))]
#[test]
fn configured_domain_mappings_preserve_fields_exclusions_and_directed_verification_links()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    // Synthetic requirements project with custom types,
    // custom attributes, explicit excluded runtime-telemetry items/links, and directed HIL verifications.
    dir.write(
        "fcs-needs.toml",
        br#"[needs]
id_regex = "^[A-Z0-9-]+$"
types = [
  { directive = "flight_req", title = "Flight Control Requirement", prefix = "FCS-" },
  { directive = "hil_test", title = "Hardware-in-the-Loop Verification", prefix = "HIL-" },
  { directive = "telemetry_run", title = "Telemetry Run Log", prefix = "TLM-" },
]
extra_options = ["dal_level", "subsystem"]
extra_links = [
  { option = "proves", incoming = "proved_by", copy = false },
  { option = "logged_in", incoming = "logs", copy = false },
]
"#,
    );
    dir.write(
        "fcs-mapping.json",
        br#"{
  "format": "regen.requirements-mapping/1",
  "identity": "identifier",
  "reqif": {
    "timestamp": "2026-11-12T08:00:00+00:00",
    "source_tool": "CritX Avionics Suite 1.0",
    "title": "Flight Control Envelope Specification",
    "string_max_length": 4000,
    "foreign_id": "write"
  },
  "sysml": {
    "types": {
      "flight_req": "requirement",
      "hil_test": "verification",
      "telemetry_run": null
    },
    "links": {
      "proves": "verify",
      "logged_in": null
    }
  }
}"#,
    );
    dir.write(
        "fcs-loss.json",
        br#"{
  "format": "regen.requirements-loss/2",
  "residue": "exclude",
  "text": "refuse",
  "computed": "refuse"
}"#,
    );
    dir.write(
        "fcs.rst",
        br#".. _FCS-SRS:

Flight Control Envelope
=======================

.. flight_req:: Pitch Rate Limiter
   :id: FCS-REQ-101
   :dal_level: DAL-A
   :subsystem: pitch-axis

   Commanded pitch rate shall remain within 15 deg/s across the flight envelope.

.. flight_req:: Roll Mode Saturation Guard
   :id: FCS-REQ-102
   :dal_level: DAL-A
   :subsystem: roll-axis

   Actuator saturation shall trigger deterministic rate-command anti-windup within 10 ms.

.. hil_test:: Pitch Envelope Sweep
   :id: HIL-VER-201
   :proves: FCS-REQ-101
   :logged_in: TLM-RUN-900

   Execute closed-loop pitch sweep across Mach 0.2 to Mach 0.85.

.. hil_test:: Roll Anti-Windup Injection
   :id: HIL-VER-202
   :proves: FCS-REQ-102
   :logged_in: TLM-RUN-900

   Inject step disturbance at 100% aileron deflection and verify recovery within 10 ms.

.. telemetry_run:: Rig Run 900
   :id: TLM-RUN-900

   Recorded bench telemetry capture excluded from the formal SysML v2 architecture model.
"#,
    );

    // 1. Convert rst-needs -> reqif -> sysml under the avionics mapping and loss policy.
    success(dir.run(
        "convert",
        &[
            "--from",
            "rst-needs",
            "--to",
            "reqif",
            "--input",
            "fcs.rst",
            "--needs-config",
            "fcs-needs.toml",
            "--mapping",
            "fcs-mapping.json",
            "--output",
            "reqif-out",
            "--json",
        ],
    ));
    success(dir.run(
        "measure",
        &[
            "--from",
            "reqif",
            "--to",
            "sysml",
            "--input",
            "reqif-out/result.reqif",
            "--mapping",
            "fcs-mapping.json",
            "--loss",
            "fcs-loss.json",
            "--output",
            "measured-sysml",
            "--trace",
            "--json",
        ],
    ));
    let metrics = dir.json("measured-sysml/regen-metrics.json");
    holds(&metrics);
    assert_eq!(metrics["disposition"], json!("completed"));
    let trace = dir.json("measured-sysml/regen-trace.json");
    check::conforms(&trace_schema(), &trace)?;
    let mut excluded = Vec::new();
    let elements = trace
        .pointer("/layers/0/elements")
        .and_then(Value::as_array)
        .ok_or("elements")?;
    for end in trace
        .pointer("/steps/0/ends")
        .and_then(Value::as_array)
        .ok_or("ends")?
    {
        if end.get("state").and_then(Value::as_str) != Some("excluded") {
            continue;
        }
        // Normalization also accounts for syntax, trivia and source bytes.
        // Only element exclusions can identify an item or a link.
        if matches!(
            end.pointer("/units/universe").and_then(Value::as_str),
            Some("syntax" | "lexical_trivia" | "source_bytes")
        ) {
            continue;
        }
        let index = end
            .get("element")
            .and_then(Value::as_u64)
            .ok_or("element")?;
        let element = elements
            .get(usize::try_from(index)?)
            .ok_or("excluded element")?;
        if matches!(
            element.get("kind").and_then(Value::as_str),
            Some("item id" | "link target")
        ) {
            excluded.push(
                element
                    .get("address")
                    .and_then(Value::as_str)
                    .ok_or("address")?,
            );
        }
    }
    assert_eq!(
        excluded,
        [
            "/items/TLM-RUN-900",
            "/links/logged_in/HIL-VER-201/TLM-RUN-900",
            "/links/logged_in/HIL-VER-202/TLM-RUN-900",
        ]
    );

    let expected_links = [
        ("HIL-VER-201", "FCS-REQ-101"),
        ("HIL-VER-202", "FCS-REQ-102"),
    ];
    let items = [
        (
            "FCS-REQ-101",
            "flight_req",
            "requirement",
            "Pitch Rate Limiter",
            "Commanded pitch rate shall remain within 15 deg/s across the flight envelope.",
            Some("pitch-axis"),
        ),
        (
            "FCS-REQ-102",
            "flight_req",
            "requirement",
            "Roll Mode Saturation Guard",
            "Actuator saturation shall trigger deterministic rate-command anti-windup within 10 ms.",
            Some("roll-axis"),
        ),
        (
            "HIL-VER-201",
            "hil_test",
            "verification",
            "Pitch Envelope Sweep",
            "Execute closed-loop pitch sweep across Mach 0.2 to Mach 0.85.",
            None,
        ),
        (
            "HIL-VER-202",
            "hil_test",
            "verification",
            "Roll Anti-Windup Injection",
            "Inject step disturbance at 100% aileron deflection and verify recovery within 10 ms.",
            None,
        ),
        (
            "TLM-RUN-900",
            "telemetry_run",
            "",
            "Rig Run 900",
            "Recorded bench telemetry capture excluded from the formal SysML v2 architecture model.",
            None,
        ),
    ];

    // Read each SOURCE and TARGET independently of the generated relation ID.
    let check_reqif = |xml: &str, with_telemetry: bool| -> Result<(), &'static str> {
        let objects: Vec<_> = xml.split("<SPEC-OBJECT ").skip(1).collect();
        assert_eq!(objects.len(), if with_telemetry { 5 } else { 4 });
        for (object, &(id, kind, _, title, body, axis)) in objects.iter().zip(&items) {
            let object = object.split_once("</SPEC-OBJECT>").ok_or("object")?.0;
            assert!(object.starts_with(&format!("IDENTIFIER=\"{id}\"")));
            assert!(object.contains(&format!(
                "<SPEC-OBJECT-TYPE-REF>ot.{kind}</SPEC-OBJECT-TYPE-REF>"
            )));
            let xhtml: Vec<_> = object
                .split("<ATTRIBUTE-VALUE-XHTML>")
                .skip(1)
                .map(|v| {
                    v.split_once("</ATTRIBUTE-VALUE-XHTML>")
                        .map(|(value, _)| value)
                        .ok_or("xhtml")
                })
                .collect::<Result<_, _>>()?;
            assert_eq!(xhtml.len(), 2);
            for (field, text) in [("Name", title), ("Text", body)] {
                let value = xhtml
                    .iter()
                    .find(|v| v.contains(&format!(">ad.{kind}.ReqIF.{field}<")))
                    .ok_or("declared field")?;
                assert!(value.contains(&format!("<xhtml:div>{text}</xhtml:div>")));
            }
            let mut fields = vec![("ReqIF.ForeignID", id)];
            if let Some(subsystem) = axis {
                fields.extend([("dal_level", "DAL-A"), ("subsystem", subsystem)]);
            }
            let actual: Vec<_> = object.split("<ATTRIBUTE-VALUE-STRING ").skip(1).collect();
            assert_eq!(actual.len(), fields.len());
            for (value, (field, expected)) in actual.iter().zip(fields) {
                let value = value
                    .split_once("</ATTRIBUTE-VALUE-STRING>")
                    .ok_or("string field")?
                    .0;
                assert!(value.starts_with(&format!("THE-VALUE=\"{expected}\"")));
                assert!(value.contains(&format!(">ad.{kind}.{field}<")));
            }
        }
        let mut proves = Vec::new();
        let mut logged = Vec::new();
        for relation in xml.split("<SPEC-RELATION ").skip(1) {
            let body = relation.split_once("</SPEC-RELATION>").ok_or("relation")?.0;
            assert_eq!(body.matches("<SPEC-OBJECT-REF>").count(), 2);
            let endpoint = |role: &str| -> Result<&str, &'static str> {
                let (_, part) = body.split_once(&format!("<{role}>")).ok_or("endpoint")?;
                let (part, _) = part.split_once(&format!("</{role}>")).ok_or("endpoint")?;
                part.trim()
                    .strip_prefix("<SPEC-OBJECT-REF>")
                    .and_then(|v| v.strip_suffix("</SPEC-OBJECT-REF>"))
                    .ok_or("object ref")
            };
            let pair = (endpoint("SOURCE")?, endpoint("TARGET")?);
            let kind = body
                .split_once("<SPEC-RELATION-TYPE-REF>")
                .ok_or("relation type")?
                .1
                .split_once("</SPEC-RELATION-TYPE-REF>")
                .ok_or("relation type end")?
                .0;
            match kind {
                "rt.proves" => proves.push(pair),
                "rt.logged_in" => logged.push(pair),
                _ => return Err("unexpected relation"),
            }
        }
        assert_eq!(proves, expected_links);
        let telemetry = [
            ("HIL-VER-201", "TLM-RUN-900"),
            ("HIL-VER-202", "TLM-RUN-900"),
        ];
        assert_eq!(
            logged,
            if with_telemetry {
                telemetry.as_slice()
            } else {
                &[]
            }
        );
        Ok(())
    };
    check_reqif(
        &String::from_utf8(dir.read("reqif-out/result.reqif"))?,
        true,
    )?;

    // In this fixture each objective contains only verify statements. Preserve
    // every occurrence in order, even a second target in the same objective.
    fn endpoints(model: &str) -> Result<Vec<(&str, &str)>, &'static str> {
        let mut pairs = Vec::new();
        for declaration in model.split("verification <'").skip(1) {
            let (owner, block) = declaration.split_once("'>").ok_or("verification id")?;
            for objective in block.split("objective {").skip(1) {
                let body = objective.split_once('}').ok_or("objective")?.0;
                for statement in body.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                    let target = statement
                        .strip_prefix("verify '")
                        .and_then(|v| v.strip_suffix('\''))
                        .ok_or("objective target")?;
                    pairs.push((owner, target));
                }
            }
        }
        // The text of the roll test itself also uses the word "verify".
        let count = model
            .lines()
            .filter(|line| !line.trim_start().starts_with("doc /*"))
            .map(|line| line.matches("verify ").count())
            .sum::<usize>();
        assert_eq!(pairs.len(), count);
        Ok(pairs)
    }
    let check_model = |model: &str| -> Result<(), &'static str> {
        assert_eq!(endpoints(model)?, expected_links);
        assert!(!model.contains("TLM-RUN-900") && !model.contains("logged_in"));
        let declarations: Vec<_> = model
            .split("\n    ")
            .filter(|s| s.contains("<'") && !s.starts_with("package "))
            .collect();
        assert_eq!(declarations.len(), 4);
        for (declaration, &(id, _, kind, title, body, axis)) in declarations.iter().zip(&items) {
            let head = format!("{kind} <'{id}'> '{title}' {{");
            assert!(declaration.starts_with(&head));
            let block = model
                .split_once(&head)
                .ok_or("declaration")?
                .1
                .split_once("\n    }")
                .ok_or("declaration end")?
                .0;
            assert!(block.contains(&format!("doc /* {body} */")));
            let fields: Vec<_> = block
                .lines()
                .map(str::trim)
                .filter(|line| line.starts_with("attribute "))
                .collect();
            let expected = axis.map_or_else(Vec::new, |subsystem| {
                vec![
                    "attribute 'dal_level' = \"DAL-A\";".to_owned(),
                    format!("attribute 'subsystem' = \"{subsystem}\";"),
                ]
            });
            assert_eq!(fields, expected);
        }
        Ok(())
    };

    success(dir.run(
        "convert",
        &[
            "--from",
            "reqif",
            "--to",
            "sysml",
            "--input",
            "reqif-out/result.reqif",
            "--mapping",
            "fcs-mapping.json",
            "--loss",
            "fcs-loss.json",
            "--output",
            "sysml-out",
            "--json",
        ],
    ));
    let model = String::from_utf8(dir.read("sysml-out/result.sysml"))?;
    check_model(&model)?;
    let first = "verify 'FCS-REQ-101';";
    let second = "verify 'FCS-REQ-102';";
    let extra = model.replacen(first, &format!("{first} {second}"), 1);
    let duplicate = model.replacen(first, &format!("{first} {first}"), 1);
    let swapped = model
        .replace(first, "verify 'temporary';")
        .replace(second, first)
        .replace("verify 'temporary';", second);
    for changed in [&extra, &duplicate, &swapped] {
        assert_ne!(endpoints(changed)?, expected_links);
    }
    assert_eq!(endpoints(&extra)?.len(), 3);
    assert_eq!(endpoints(&duplicate)?.len(), 3);
    assert_eq!(endpoints(&swapped)?.len(), expected_links.len());

    // 2. Convert sysml -> reqif back and confirm declared fields & directed links survive round-trip.
    success(dir.run(
        "convert",
        &[
            "--from",
            "sysml",
            "--to",
            "reqif",
            "--input",
            "sysml-out/result.sysml",
            "--mapping",
            "fcs-mapping.json",
            "--output",
            "reqif-back",
            "--json",
        ],
    ));
    success(dir.run(
        "convert",
        &[
            "--from",
            "reqif",
            "--to",
            "sysml",
            "--input",
            "reqif-back/result.reqif",
            "--mapping",
            "fcs-mapping.json",
            "--loss",
            "fcs-loss.json",
            "--output",
            "sysml-back",
            "--json",
        ],
    ));
    check_reqif(
        &String::from_utf8(dir.read("reqif-back/result.reqif"))?,
        false,
    )?;
    check_model(&String::from_utf8(dir.read("sysml-back/result.sysml"))?)?;
    Ok(())
}

#[test]
fn recorded_deployment_has_a_complete_conforming_trace() -> Result<(), Box<dyn std::error::Error>> {
    let base = std::path::Path::new(ROOT).join("examples/documentation/showcase");
    let case: Value = serde_json::from_slice(&fs::read(base.join("deployment-review.json"))?)?;
    let trace: Value =
        serde_json::from_slice(&fs::read(base.join("deployment-review/element-trace.txt"))?)?;
    let artifacts = case["model"]["artifacts"].as_array().ok_or("artifacts")?;
    let bytes = artifacts
        .iter()
        .find(|a| a["id"] == "metrics")
        .and_then(|a| a["content"].as_str())
        .ok_or("metric set")?;
    let metrics: Value = serde_json::from_str(bytes)?;
    check::conforms(&trace_schema(), &trace)?;
    check::conforms(&metrics_schema(), &metrics)?;
    check::trace_holds(&trace)?;
    check::metrics_document_holds(&metrics)?;
    check::trace_matches_set(&trace, &metrics, &regen_core::sha256(bytes.as_bytes()))?;
    assert_eq!(trace["listing"]["mode"], "complete");
    Ok(())
}

#[cfg(all(
    feature = "csv",
    feature = "html-convert",
    feature = "jsonl",
    feature = "rst",
    feature = "workload",
    feature = "foundation"
))]
#[test]
fn cross_group_bridges_measure_pretty_html_root_documents_and_refusals()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();

    // 1. M-04: embedded CR inside a CSV cell fails closed on csv -> html with csv_html_cr.
    dir.write("cr.csv", b"sku,label\n005,\"Clock\rTick\"\n");
    let cr_out = dir.run(
        "convert",
        &[
            "--from", "csv", "--to", "html", "--input", "cr.csv", "--output", "cr-out", "--json",
        ],
    );
    failure(cr_out, 3, "csv_html_cr");

    // 2. m-05: non-need prose outside directives fails closed by default with req_residue_refused,
    // while an outline header succeeds by default and fails closed when residue="refuse".
    dir.write(
        "prose.rst",
        b"Introductory prose outside needs.\n\n.. req:: Timer\n   :id: TIME17\n",
    );
    let prose_out = dir.run(
        "convert",
        &[
            "--from",
            "rst-needs",
            "--to",
            "csv",
            "--input",
            "prose.rst",
            "--output",
            "prose-out",
            "--json",
        ],
    );
    failure(prose_out, 3, "req_residue_refused");
    dir.write(
        "titled.rst",
        b"Clock Specification\n===================\n\n.. req:: Timer\n   :id: TIME17\n",
    );
    success(dir.run(
        "convert",
        &[
            "--from",
            "rst-needs",
            "--to",
            "csv",
            "--input",
            "titled.rst",
            "--output",
            "titled-ok",
            "--json",
        ],
    ));
    dir.write(
        "refuse-residue.json",
        br#"{"format":"regen.requirements-loss/2","residue":"refuse","text":"refuse","computed":"refuse"}"#,
    );
    let titled_refused = dir.run(
        "convert",
        &[
            "--from",
            "rst-needs",
            "--to",
            "csv",
            "--input",
            "titled.rst",
            "--loss",
            "refuse-residue.json",
            "--output",
            "titled-refused",
            "--json",
        ],
    );
    failure(titled_refused, 3, "req_residue_refused");

    // 3. M-02, M-03, m-03: measure all 10 cross-group bridges (including pretty-printed multi-line HTML),
    // verifying `document` (`kinds[0]`) has `mapped == 1, failed == 0` and every kind has `failed == 0, unknown == 0`.
    let pretty_html = concat!(
        "\n  <table>\n",
        "    <thead>\n",
        "      <tr>\n",
        "        <th>sku</th>\n",
        "        <th>label</th>\n",
        "      </tr>\n",
        "    </thead>\n",
        "    <tbody>\n",
        "      <tr>\n",
        "        <td>005</td>\n",
        "        <td>Clock</td>\n",
        "      </tr>\n",
        "    </tbody>\n",
        "  </table>\n"
    );
    let compose_yaml = concat!(
        "services:\n",
        "  api:\n",
        "    image: \"ghcr.io/critx-ai/regen:2.2.0@sha256:3c9a71d4e8025f6b91c4a3e72d805b16f49e2c71a83d06b5e94c12f87a3b60d2\"\n",
        "    ports: [\"8443:8443/tcp\"]\n",
        "    read_only: true\n"
    );
    let rst_needs_doc =
        ".. req:: Timer\n   :id: TIME17\n   :status: approved\n\n   Read the clock.\n";
    let req_csv =
        "id,kind,title,status,links,statement\nTIME17,req,Timer,approved,,Read the clock.\n";
    let foundation_records = include_str!("../../regen-formats/tests/fixtures/foundation.jsonl");
    let plan_line = foundation_records
        .lines()
        .find(|line| {
            serde_json::from_str::<Value>(line)
                .is_ok_and(|v| v.get("format") == Some(&json!("critx.plan/1")))
        })
        .ok_or("missing critx.plan/1 fixture")?;
    let mut plan_val: Value = serde_json::from_str(plan_line)?;
    plan_val["scope"]["outputs"] = json!(["out/report.json"]);
    plan_val["criteria"] = json!([{
        "id": "REQ-REL-1",
        "subject": "out/report.json",
        "basis": "evidence",
        "claim": "Pinned release inventory binds every generated artifact digest",
        "condition": "All inventory entries match installed SHA-256 digests",
        "checks": []
    }]);
    let plan_json = serde_json::to_string(&plan_val)?;

    dir.write("sample.csv", b"sku,label\n005,Clock\n");
    dir.write("pretty.html", pretty_html.as_bytes());
    dir.write("compose.yaml", compose_yaml.as_bytes());
    success(dir.run(
        "convert",
        &[
            "--from",
            "compose",
            "--to",
            "csv",
            "--input",
            "compose.yaml",
            "--output",
            "svc-csv",
            "--json",
        ],
    ));
    success(dir.run(
        "convert",
        &[
            "--from",
            "compose",
            "--to",
            "jsonl",
            "--input",
            "compose.yaml",
            "--output",
            "svc-jsonl",
            "--json",
        ],
    ));
    dir.write("needs.rst", rst_needs_doc.as_bytes());
    dir.write("needs.csv", req_csv.as_bytes());
    dir.write("plan.json", plan_json.as_bytes());

    for (idx, (from, to, input)) in [
        ("csv", "html", "sample.csv"),
        ("html", "csv", "pretty.html"),
        ("compose", "csv", "compose.yaml"),
        ("csv", "compose", "svc-csv/result.csv"),
        ("compose", "jsonl", "compose.yaml"),
        ("jsonl", "compose", "svc-jsonl/result.jsonl"),
        ("rst-needs", "csv", "needs.rst"),
        ("csv", "rst-needs", "needs.csv"),
        ("compose", "inventory", "compose.yaml"),
        ("plan", "rst-needs", "plan.json"),
    ]
    .into_iter()
    .enumerate()
    {
        let out_dir = format!("m-{idx}");
        success(dir.run(
            "measure",
            &[
                "--from", from, "--to", to, "--input", input, "--output", &out_dir, "--json",
            ],
        ));
        let metrics = dir.json(&format!("{out_dir}/regen-metrics.json"));
        holds(&metrics);
        let kinds = metrics["kinds"].as_array().ok_or("kinds")?;
        let doc_kind = kinds
            .iter()
            .find(|k| k["kind"] == "document")
            .ok_or("missing document kind")?;
        assert_eq!(
            doc_kind["mapped"],
            json!(1),
            "{from} -> {to}: document not mapped: {doc_kind}"
        );
        assert_eq!(
            doc_kind["failed"],
            json!(0),
            "{from} -> {to}: document failed: {doc_kind}"
        );
        for row in kinds {
            assert_eq!(
                row["failed"],
                json!(0),
                "{from} -> {to}: kind failed: {row}"
            );
            if row["status"] != "unaddressed" {
                assert_eq!(
                    row["unknown"],
                    json!(0),
                    "{from} -> {to}: addressed kind unknown: {row}"
                );
            }
        }
        if (from, to) == ("html", "csv") {
            let decoded = kinds
                .iter()
                .find(|k| k["kind"] == "html/decoded-text")
                .ok_or("missing html/decoded-text")?;
            assert_eq!(
                (decoded["mapped"].as_u64(), decoded["unknown"].as_u64()),
                (Some(4), Some(0)),
                "pretty-printed HTML decoded-text must map all 4 cells: {decoded}"
            );
        }
    }
    Ok(())
}
