// SPDX-License-Identifier: Apache-2.0
//! `--detail` and `--select` on the commands that print or install a record:
//! the full view is the record's own bytes, a summary cites the installed
//! record by digest and keeps what each number rests on, and a selection is
//! parts of the full record as they stand in it.
use serde_json::{Value, json};
use std::process::{Command, Output};
use std::{fs, path::PathBuf};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
struct Directory(PathBuf);
impl Directory {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("regen-views-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::copy(
            format!("{ROOT}/examples/transformations/inputs/toml-compatible.json"),
            path.join("input.json"),
        )
        .unwrap();
        fs::copy(
            format!("{ROOT}/examples/transformations/inputs/null.json"),
            path.join("null.json"),
        )
        .unwrap();
        Self(path)
    }
    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .args(arguments)
            .output()
            .unwrap()
    }
    fn printed(&self, arguments: &[&str]) -> Vec<u8> {
        let output = self.run(arguments);
        assert!(
            output.status.success(),
            "{arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout[..output.stdout.len() - 1].to_vec()
    }
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn value(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}
#[cfg(not(feature = "toml"))]
const MEASURE: [&str; 7] = [
    "measure",
    "--from",
    "json",
    "--to",
    "json",
    "--input",
    "input.json",
];
#[cfg(feature = "toml")]
const MEASURE: [&str; 8] = [
    "measure",
    "--from",
    "json",
    "--to",
    "toml",
    "--input",
    "input.json",
    "--inverse",
];

#[test]
fn measure_prints_the_view_of_the_record_it_installs() {
    let directory = Directory::new("measure");
    // The full view is the installed file; a summary cites it by the digest of its bytes.
    let full =
        directory.printed(&[&MEASURE[..], &["--output", "full", "--detail", "full"]].concat());
    assert_eq!(full, directory.read("full/regen-metrics.json"));
    let summary = value(
        &directory.printed(&[&MEASURE[..], &["--output", "brief", "--detail", "summary"]].concat()),
    );
    let installed = directory.read("brief/regen-metrics.json");
    assert_eq!(
        (
            installed.as_slice(),
            &summary["format"],
            &summary["cite"]["record"]
        ),
        (
            full.as_slice(),
            &json!("regen.view/1"),
            &json!({"format":"regen.transformation-metrics/1","sha256":regen_core::sha256(&installed),"bytes":installed.len()})
        )
    );
    let record = value(&full);
    // Nothing that says what a number rests on is cut: basis, scope, checker, state and reason stay; the derivation goes.
    for (short, long) in summary["record"]["metrics"]
        .as_array()
        .unwrap()
        .iter()
        .zip(record["metrics"].as_array().unwrap())
    {
        let kept: serde_json::Map<String, Value> = long
            .as_object()
            .unwrap()
            .iter()
            .filter(|(name, _)| {
                !["question", "form", "from", "anchor", "parts"].contains(&name.as_str())
            })
            .map(|(name, member)| (name.clone(), member.clone()))
            .collect();
        assert_eq!(short, &Value::Object(kept));
    }
    assert_eq!(
        (
            &summary["record"]["caveats"],
            &summary["record"]["measured"],
            &summary["record"]["evidence"],
            summary["record"].get("kinds")
        ),
        (
            &record["caveats"],
            &record["measured"],
            &record["evidence"],
            None
        )
    );
    assert_eq!(
        summary["omitted"],
        json!({"kinds":record["kinds"].as_array().unwrap().len(),"rules":record["rules"].as_array().unwrap().len(),"of_each_metric":["question", "form", "from", "anchor", "parts"]})
    );
    // A selection is parts of the full record; with a trace the command prints both records in one envelope.
    let selected = value(
        &directory.printed(
            &[
                &MEASURE[..],
                &[
                    "--output",
                    "picked",
                    "--select",
                    "metric:fidelity.value",
                    "--select",
                    "rules",
                ],
            ]
            .concat(),
        ),
    );
    assert_eq!(
        (
            &selected["view"],
            selected["selected"]["metric:fidelity.value"]
                .as_array()
                .map(Vec::len),
            &selected["selected"]["rules"]
        ),
        (&json!("select"), Some(1), &record["rules"])
    );
    let both = directory.printed(
        &[
            &MEASURE[..],
            &["--output", "traced", "--trace", "--detail", "full"],
        ]
        .concat(),
    );
    assert_eq!(
        String::from_utf8(both).unwrap(),
        format!(
            "{{\"format\":\"regen.mcp-measure/1\",\"metrics\":{},\"trace\":{}}}",
            String::from_utf8(directory.read("traced/regen-metrics.json")).unwrap(),
            String::from_utf8(directory.read("traced/regen-trace.json")).unwrap()
        )
    );
    let brief = value(
        &directory.printed(
            &[
                &MEASURE[..],
                &["--output", "traced-brief", "--trace", "--detail", "summary"],
            ]
            .concat(),
        ),
    );
    assert_eq!(
        (
            &brief["format"],
            &brief["metrics"]["cite"]["operation"],
            brief["trace"]["cite"]["record"]["sha256"].as_str()
        ),
        (
            &json!("regen.mcp-measure/1"),
            &json!("regen.measure"),
            Some(regen_core::sha256(&directory.read("traced-brief/regen-trace.json")).as_str())
        )
    );
    // Without a view the command prints its message, as it always did.
    assert!(
        String::from_utf8(
            directory
                .run(&[&MEASURE[..], &["--output", "plain"]].concat())
                .stdout
        )
        .unwrap()
        .contains("Installed plain/regen-metrics.json")
    );
}

#[cfg(feature = "toml")]
#[test]
fn a_refused_conversion_prints_its_failure_view() {
    let directory = Directory::new("refusal");
    // A transformation that stops prints the failure document, which carries the record of the stop and what to do next.
    let stopped = directory.run(&[
        "measure",
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "null.json",
        "--output",
        "stopped",
        "--detail",
        "summary",
    ]);
    let document = value(&stopped.stdout);
    assert_eq!(
        (
            stopped.status.code(),
            &document["next"],
            document["metrics"]["disposition"].as_str(),
            directory.0.join("stopped").exists()
        ),
        (
            Some(3),
            &json!({"action":"fix_input"}),
            Some("unsupported"),
            false
        )
    );
}

#[test]
fn rules_and_the_refusals_of_a_view() {
    let directory = Directory::new("rules");
    let full = directory.printed(&["rules"]);
    assert_eq!(directory.printed(&["rules", "--detail", "full"]), full);
    let (summary, record) = (
        value(&directory.printed(&["rules", "--detail", "summary"])),
        value(&full),
    );
    assert_eq!(
        (
            summary["cite"]["record"]["sha256"].as_str(),
            summary["record"]["tables"].as_array().map(Vec::len)
        ),
        (
            Some(regen_core::sha256(&full).as_str()),
            record["tables"].as_array().map(Vec::len)
        )
    );
    assert!(
        summary["record"]["tables"]
            .as_array()
            .unwrap()
            .iter()
            .zip(record["tables"].as_array().unwrap())
            .all(|(short, long)| short["id"] == long["table"]["id"]
                && short["rules"] == long["table"]["rules"].as_array().unwrap().len()
                && short["conflicts"] == long["conflicts"])
    );
    let id = record["tables"][0]["table"]["id"].as_str().unwrap();
    assert_eq!(
        value(&directory.printed(&["rules", "--select", &format!("table:{id}")]))["selected"]
            [format!("table:{id}")][0],
        record["tables"][0]
    );
    // A model has no summary: the record is printed whole.
    assert_eq!(
        directory.printed(&["model", "--format", "json", "--detail", "summary"]),
        directory.printed(&["model", "--format", "json"])
    );
    // Refused: a view that is not one, a selector the record does not answer (and never repeated), and a view on a command without one.
    for (arguments, code) in [
        (&["rules", "--detail", "short", "--json"][..], "usage"),
        (&["rules", "--select", "PRIVATE:x", "--json"], "view_select"),
        (
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "json",
                "--input",
                "input.json",
                "--output",
                "o",
                "--trace",
                "--select",
                "kinds",
                "--json",
            ],
            "view_select",
        ),
    ] {
        let output = directory.run(arguments);
        let failure = value(&output.stdout);
        assert_eq!(
            (
                output.status.code(),
                failure["diagnostics"][0]["code"].as_str(),
                &failure["next"]
            ),
            (Some(2), Some(code), &json!({"action":"fix_input"})),
            "{arguments:?}"
        );
        assert!(!String::from_utf8_lossy(&output.stdout).contains("PRIVATE"));
    }
    for arguments in [
        &[
            "convert",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "input.json",
            "--output",
            "c",
            "--detail",
            "summary",
        ][..],
        &[
            "normalize",
            "--format",
            "json",
            "--input",
            "input.json",
            "--output",
            "n",
            "--select",
            "output",
        ],
    ] {
        assert_eq!(
            directory.run(arguments).status.code(),
            Some(2),
            "{arguments:?}"
        );
    }
}
