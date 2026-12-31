// SPDX-License-Identifier: Apache-2.0
use serde_json::Value;
#[cfg(any(feature = "site", feature = "toml"))]
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-project-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
    fn init(&self, kind: &str) {
        success(self.run(&["init", "--kind", kind, "--output", "project", "--json"]));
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
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, path: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(root, &path, files);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    visit(root, root, &mut files);
    files
}

#[cfg(not(feature = "workload"))]
#[test]
fn unavailable_workload_reader_refuses_before_input() {
    let dir = Directory::new();
    let result = dir.run(&[
        "workload",
        "--input",
        "missing",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(result.status.code(), Some(3));
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["diagnostics"][0]["code"], "workload_unavailable");
    assert_eq!(
        report["next"],
        serde_json::json!({"action":"needs_feature","feature":"workload"})
    );
    assert_eq!(report["installation"], "not_attempted");
}

#[cfg(any(not(feature = "site"), not(feature = "executable")))]
#[test]
fn unavailable_commands_name_the_needed_feature() {
    let dir = Directory::new();
    for (command, feature) in [
        #[cfg(not(feature = "site"))]
        ("site-descriptor", "site"),
        #[cfg(not(feature = "executable"))]
        ("catalog", "executable"),
    ] {
        let result = dir.run(&[command, "--root", ".", "--json"]);
        assert_eq!(result.status.code(), Some(3));
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(
            report["next"],
            serde_json::json!({"action":"needs_feature","feature":feature})
        );
    }
}

#[cfg(feature = "workload")]
#[test]
fn workload_export_is_opt_in_and_review_detects_changes() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = Directory::new();
    let raw = format!(
        "[Container]\nImage=registry.example.invalid/lab/tool@sha256:{}\nLabel=io.critx.workload=demo\nExec=inspect inspect x\n",
        "a".repeat(64)
    );
    fs::write(dir.0.join("launch"), raw)?;
    let base = [
        "workload", "--from", "quadlet", "--to", "nixos", "--input", "launch", "--json",
    ];
    let opt = ["--public-data", "--ack-projection-only"];
    let run = |extra: &[&str]| dir.run(&[base.as_slice(), &opt, extra].concat());
    for flags in [&opt[..1], &opt[1..], &opt[..0]] {
        let o = dir.run(&[base.as_slice(), flags, &["--output", "review"]].concat());
        assert_eq!(o.status.code(), Some(2));
        assert!(!dir.0.join("review").exists());
    }
    assert_eq!(success(run(&[]))["decision"], "projection-only-review");
    assert!(!dir.0.join("review").exists());
    let export = success(run(&["--output", "review"]));
    assert_eq!(export["applied"], false);
    let review = dir.0.join("review");
    let before = snapshot(&review);
    assert_eq!(run(&["--output", "review"]).status.code(), Some(2));
    assert_eq!(snapshot(&review), before);
    assert_eq!(
        success(run(&["--verify", "review"]))["inventory_matches"],
        true
    );
    for path in ["review/", "./review", "review/."] {
        assert_eq!(success(run(&["--verify", path]))["inventory_matches"], true);
    }
    assert_eq!(run(&["--verify", "."]).status.code(), Some(4));
    let candidate = fs::read_to_string(review.join("candidate.nixos.json"))?;
    fs::write(review.join("candidate.nixos.json"), vec![b'x'; 65_537])?;
    let oversized = run(&["--verify", "review/"]);
    assert_eq!(oversized.status.code(), Some(4));
    assert_eq!(
        serde_json::from_slice::<Value>(&oversized.stdout)?["inventory_matches"],
        false
    );
    fs::write(review.join("candidate.nixos.json"), &candidate)?;
    fs::write(dir.0.join("alternative"), format!(" {candidate}"))?;
    let spelling = run(&["--candidate", "alternative"]);
    assert_eq!(spelling.status.code(), Some(4));
    assert_eq!(
        serde_json::from_slice::<Value>(&spelling.stdout)?["comparison"]["differences"],
        serde_json::json!(["canonical_bytes"])
    );
    fs::write(
        dir.0.join("alternative"),
        candidate.replace("\"inspect\",\"x\"", "\"x\",\"inspect\""),
    )?;
    let result = run(&["--candidate", "alternative"]);
    assert_eq!(result.status.code(), Some(4));
    let changed: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(changed["decision"], "blocked");
    assert_eq!(
        changed["comparison"]["differences"],
        serde_json::json!(["args/1", "args/2"])
    );
    for name in [
        "unexpected",
        "candidate.nix",
        "receipt.json",
        "candidate.nixos.json",
    ] {
        let path = review.join(name);
        let old = fs::read(&path).ok();
        fs::write(&path, "other")?;
        let result = run(&["--verify", "review"]);
        assert_eq!(result.status.code(), Some(4));
        assert_eq!(fs::read(&path)?, b"other");
        fs::remove_file(&path)?;
        if let Some(bytes) = old {
            assert_eq!(run(&["--verify", "review"]).status.code(), Some(4));
            fs::write(path, bytes)?;
        }
    }
    Ok(())
}

#[test]
fn init_refuses_any_existing_content_and_never_replaces_it() {
    let dir = Directory::new();
    dir.init("site");
    let before = snapshot(&dir.0.join("project"));
    assert!(
        !dir.run(&["init", "--kind", "report", "--output", "project", "--json"])
            .status
            .success()
    );
    assert_eq!(snapshot(&dir.0.join("project")), before);
    fs::create_dir(dir.0.join("empty")).unwrap();
    assert!(
        !dir.run(&["init", "--kind", "site", "--output", "empty"])
            .status
            .success()
    );
    assert!(fs::read_dir(dir.0.join("empty")).unwrap().next().is_none());
    assert!(
        !dir.run(&["init", "--kind", "site", "--output", "../escape"])
            .status
            .success()
    );
}

#[cfg(feature = "site")]
#[test]
fn site_evidence_uses_only_the_winning_selection() -> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    dir.init("site");
    let path = dir.0.join("project/regen.project.json");
    let mut project: BTreeMap<String, Value> = serde_json::from_slice(&fs::read(&path)?)?;
    project.insert("format".into(), json!("regen.project/2"));
    let run = |arg: Option<&str>, env: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_regen"));
        command
            .current_dir(&dir.0)
            .args(["run", "--root", "project", "--json"])
            .env_remove("REGEN_EVIDENCE");
        if let Some(value) = arg {
            command.args(["--evidence", value]);
        }
        if let Some(value) = env {
            command.env("REGEN_EVIDENCE", value);
        }
        command.output()
    };
    for (saved, env, arg, winner, origin) in [
        ("bad", Some("bad"), Some("none"), "none", "explicit"),
        ("bad", Some("summary"), None, "summary", "environment"),
        ("summary", None, None, "summary", "project"),
    ] {
        project.insert("evidence".into(), json!(saved));
        fs::write(&path, serde_json::to_vec(&project)?)?;
        let result = success(run(arg, env)?);
        assert_eq!(
            result.pointer("/evidence/level").and_then(Value::as_str),
            Some(winner)
        );
        assert_eq!(
            result.pointer("/evidence/origin").and_then(Value::as_str),
            Some(origin)
        );
    }
    project.insert("evidence".into(), json!("bad"));
    fs::write(&path, serde_json::to_vec(&project)?)?;
    for (arg, env) in [(Some("bad"), Some("none")), (None, Some("")), (None, None)] {
        let refused = run(arg, env)?;
        assert_eq!(refused.status.code(), Some(2));
        assert!(
            refused.stderr.is_empty()
                && String::from_utf8_lossy(&refused.stdout)
                    .contains("choose none, summary or complete")
        );
    }
    Ok(())
}

#[cfg(feature = "site")]
#[test]
fn starters_render_real_native_reports_and_bad_edits_keep_previous_output()
-> Result<(), Box<dyn std::error::Error>> {
    for kind in ["site", "report"] {
        let dir = Directory::new();
        dir.init(kind);
        let result = success(dir.run(&["run", "--root", "project", "--json"]));
        assert_eq!(result["installation"]["outcome"], "new");
        let public = dir.0.join("project/public");
        assert!(public.join("index.html").is_file());
        if kind == "site" {
            assert!(!public.join("regen-site.json").exists());
            assert!(public.join("sitemap.xml").is_file());
        } else {
            let report: Value =
                serde_json::from_slice(&fs::read(public.join("regen-render.json"))?)?;
            assert!(report.is_object());
        }
        let before = snapshot(&public);
        fs::write(
            dir.0.join(if kind == "site" {
                "project/home.json"
            } else {
                "project/report.json"
            }),
            b"{broken",
        )
        .unwrap();
        assert!(
            !dir.run(&["run", "--root", "project", "--json"])
                .status
                .success()
        );
        assert_eq!(snapshot(&public), before);
    }
    Ok(())
}

#[cfg(feature = "site")]
#[test]
fn launch_manifest_is_closed_duplicate_free_and_bound_to_the_explicit_root() {
    let dir = Directory::new();
    dir.init("report");
    success(dir.run(&["run", "--root", "project", "--json"]));
    let path = dir.0.join("project/regen.project.json");
    let valid = fs::read(&path).unwrap();
    let before = snapshot(&dir.0.join("project/public"));
    let manifest: Value = serde_json::from_slice(&valid).unwrap();
    let mut cases = Vec::new();
    for (key, value) in [
        ("provider", json!("shell")),
        ("input", json!("../outside.json")),
        ("output", json!("report.json")),
        ("output", json!("REPORT.JSON")),
        ("output", json!(".")),
        ("template", json!("/etc/passwd")),
    ] {
        let mut bad = manifest.clone();
        bad[key] = value;
        cases.push(serde_json::to_vec(&bad).unwrap());
    }
    cases.push(
        String::from_utf8(valid.clone())
            .unwrap()
            .replacen(
                "\"format\":",
                "\"format\":\"regen.project/1\",\"format\":",
                1,
            )
            .into_bytes(),
    );
    for bad in cases {
        fs::write(&path, bad).unwrap();
        assert!(
            !dir.run(&["run", "--root", "project", "--json"])
                .status
                .success()
        );
        assert_eq!(snapshot(&dir.0.join("project/public")), before);
    }
    fs::write(&path, valid).unwrap();
    fs::create_dir(dir.0.join("project/child")).unwrap();
    assert!(
        !dir.run(&["run", "--root", "project/child", "--json"])
            .status
            .success()
    );
    fs::copy(&path, dir.0.join("project/selected.json")).unwrap();
    success(dir.run(&[
        "run",
        "--root",
        "project",
        "--project",
        "selected.json",
        "--json",
    ]));
    fs::copy(&path, dir.0.join("project/child/selected.json")).unwrap();
    success(dir.run(&[
        "run",
        "--root",
        "project",
        "--project",
        "child/selected.json",
        "--json",
    ]));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            dir.0.join("project/report.json"),
            dir.0.join("project/linked.json"),
        )
        .unwrap();
        let mut bad = manifest.clone();
        bad["input"] = json!("linked.json");
        fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(!dir.run(&["run", "--root", "project"]).status.success());
        assert_eq!(snapshot(&dir.0.join("project/public")), before);
    }
}

#[cfg(all(feature = "yaml", feature = "toml", feature = "jsonl"))]
#[test]
fn checked_data_routes_compare_in_the_source_relation() -> std::io::Result<()> {
    let dir = Directory::new();
    for (from, via, input, relation) in [
        ("json", "yaml", " {\"n\":1}", "json-values"),
        ("json", "jsonl", " [1,1]", "json-values"),
        ("yaml", "toml", "n: 1", "yaml-values"),
        ("yaml", "json", "n: 1", "yaml-values"),
        ("toml", "yaml", "n = 1", "toml-values"),
        ("jsonl", "json", "1\r\n1", "jsonl-values"),
        #[cfg(feature = "csv")]
        ("csv", "jsonl", "id\n007", "csv-values"),
        #[cfg(feature = "csv")]
        ("tsv", "csv", "id\tcity\n007\tLima, PE", "tsv-values"),
        #[cfg(feature = "html-convert")]
        ("commonmark", "html", "*text*", "document-values"),
    ] {
        fs::write(dir.0.join("input"), input)?;
        for preformat in [false, true] {
            let mut args = vec![
                "roundtrip",
                "--from",
                from,
                "--via",
                via,
                "--input",
                "input",
                "--output",
                "out",
                "--json",
            ];
            if preformat {
                args.extend(["--preformat", "native"]);
            }
            let report = success(dir.run(&args));
            assert_eq!(
                report.pointer("/relation/selected").and_then(Value::as_str),
                Some(relation)
            );
            assert_eq!(
                report.pointer("/relation/verdict").and_then(Value::as_str),
                Some("pass")
            );
        }
    }
    for (from, via, options, status, code) in [
        #[cfg(feature = "html-convert")]
        ("html", "commonmark", &[][..], 3, "commonmark via html"),
        (
            "yaml",
            "toml",
            &["--relation", "json-values"][..],
            2,
            "roundtrip_relation",
        ),
    ] {
        let mut args = vec![
            "roundtrip",
            "--from",
            from,
            "--via",
            via,
            "--input",
            "input",
            "--output",
            "refused",
            "--json",
        ];
        args.extend(options);
        let output = dir.run(&args);
        assert_eq!(output.status.code(), Some(status));
        assert!(output.stderr.is_empty());
        assert!(String::from_utf8_lossy(&output.stdout).contains(code));
        assert!(!dir.0.join("refused").exists());
    }
    Ok(())
}
#[cfg(feature = "toml")]
const TOML_JSON_ROUNDTRIP: &[&str] = &[
    "roundtrip",
    "--from",
    "toml",
    "--via",
    "json",
    "--input",
    "policy.toml",
    "--output",
    "checked",
];

#[cfg(feature = "toml")]
#[test]
fn checked_projection_warns_about_receiver_rounding_without_changing_the_relation()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    fs::write(
        dir.0.join("policy.toml"),
        "v = [0.125, 0.1, 9007199254740993, -0.0]\n",
    )?;
    let run = success(
        dir.run(
            &[
                TOML_JSON_ROUNDTRIP,
                &["--relation", "toml-values", "--evidence", "none", "--json"],
            ]
            .concat(),
        ),
    );
    let record: Value =
        serde_json::from_slice(&fs::read(dir.0.join("checked/regen-roundtrip.json"))?)?;
    assert_eq!(record["relation"]["verdict"], "pass");
    assert_eq!(run["receiver_hazards"], record["receiver_hazards"]);
    assert_eq!(
        record["receiver_hazards"],
        serde_json::json!({
            "binary64_inexact":2, "first_inexact_byte":12, "negative_zeros":1, "unchecked_numbers":0
        })
    );
    Ok(())
}

#[cfg(feature = "toml")]
#[test]
fn checked_toml_json_delivers_the_same_projection_and_binds_both_products()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let fixture = include_str!("fixtures/roundtrip-policy.toml");
    fs::write(dir.0.join("policy.toml"), fixture)?;
    success(dir.run(&[
        "convert",
        "--from",
        "toml",
        "--to",
        "json",
        "--input",
        "policy.toml",
        "--output",
        "projection",
        "--evidence",
        "none",
        "--json",
    ]));
    let forward = fs::read(dir.0.join("projection/result.json"))?;
    let expected = concat!(
        r#"{"execution":{"rust":"1.100.1","seconds_per_stage":1800,"rate":0.0,"isolated":true,"labels":[]},"session":{"layouts":{"review":["#,
        r#"{"title":"First","path":"work/a"},{"title":"Second","path":"work/b"}]}}}"#,
        "\n"
    );
    assert_eq!(forward.as_slice(), expected.as_bytes());

    let mut previous_comparison = None;
    for level in [
        "none",
        "summary",
        #[cfg(feature = "evidence-zip")]
        "complete",
    ] {
        let run = success(
            dir.run(
                &[
                    TOML_JSON_ROUNDTRIP,
                    &["--relation", "toml-values", "--evidence", level, "--json"],
                ]
                .concat(),
            ),
        );
        let out = dir.0.join("checked");
        assert_eq!(fs::read(out.join("forward.json"))?, forward);
        let reconstructed = fs::read_to_string(out.join("reconstructed.toml"))?;
        let decoded: toml::Value = toml::from_str(&reconstructed)?;
        let original: toml::Value = toml::from_str(fixture)?;
        assert_eq!(decoded, original);

        let comparison = fs::read(out.join("regen-roundtrip.json"))?;
        assert_eq!(run["comparison_sha256"], regen_core::sha256(&comparison));
        let native: Value = serde_json::from_slice(&comparison)?;
        assert_eq!(native["transformation"]["forward"], "toml-to-json-checked");
        assert_eq!(native["transformation"]["inverse"], "json-to-toml-checked");
        assert_eq!(native["relation"]["selected"], "toml-values");
        assert_eq!(native["relation"]["verdict"], "pass");
        assert_eq!(
            native["forward_output"]["sha256"],
            regen_core::sha256(&forward)
        );
        assert_eq!(
            native["reconstructed_output"]["sha256"],
            regen_core::sha256(reconstructed.as_bytes())
        );
        if let Some(previous) = &previous_comparison {
            assert_eq!(previous, &comparison);
        }
        assert_eq!(out.join("regen-summary.json").exists(), level == "summary");
        assert_eq!(out.join("regen-evidence.zip").exists(), level == "complete");
        if level == "complete" {
            let member = |path: &str| {
                let output = dir.run(&["evidence", "read", "checked/regen-evidence.zip", path]);
                assert!(output.status.success(), "missing evidence member {path}");
                output.stdout
            };
            assert_eq!(member("regen-roundtrip.json"), comparison);
            for (stage, mode, input) in [
                ("forward", "toml-to-json-checked", fixture.as_bytes()),
                ("inverse", "json-to-toml-checked", &forward),
            ] {
                let receipt: Value =
                    serde_json::from_slice(&member(&format!("{stage}/native-observation.json")))?;
                assert_eq!(receipt["convenience"]["conversion"], mode);
                assert_eq!(
                    receipt["plan"]["inputs"][0]["sha256"],
                    regen_core::sha256(input)
                );
            }
        }
        previous_comparison = Some(comparison);
    }

    fs::write(
        dir.0.join("policy.toml"),
        "wide = 9007199254740993\nnegative_zero = -0.0\npositive_zero = 0.0\nexponent = 1e+2\n",
    )?;
    success(
        dir.run(
            &[
                TOML_JSON_ROUNDTRIP,
                &[
                    "--conversion",
                    "toml-to-json-checked",
                    "--relation",
                    "toml-values",
                    "--evidence",
                    "none",
                    "--json",
                ],
            ]
            .concat(),
        ),
    );
    assert_eq!(
        fs::read_to_string(dir.0.join("checked/forward.json"))?,
        "{\"wide\":9007199254740993,\"negative_zero\":-0.0,\"positive_zero\":0.0,\"exponent\":1e+2}\n"
    );
    let reconstructed: toml::Value = toml::from_str(&fs::read_to_string(
        dir.0.join("checked/reconstructed.toml"),
    )?)?;
    assert_eq!(
        reconstructed["wide"].as_integer(),
        Some(9_007_199_254_740_993)
    );
    assert_eq!(
        reconstructed["negative_zero"].as_float().map(f64::to_bits),
        Some((-0.0_f64).to_bits())
    );
    assert_eq!(
        reconstructed["positive_zero"].as_float().map(f64::to_bits),
        Some(0.0_f64.to_bits())
    );
    assert_eq!(reconstructed["exponent"].as_float(), Some(100.0));
    Ok(())
}

#[cfg(feature = "toml")]
#[test]
fn checked_toml_json_diagnoses_the_first_failure_without_replacing_output()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let input = dir.0.join("policy.toml");
    let output = dir.0.join("checked");
    let run = |options: &[&str]| {
        dir.run(
            &[
                TOML_JSON_ROUNDTRIP,
                &["--evidence", "none", "--json"],
                options,
            ]
            .concat(),
        )
    };
    fs::write(&input, "ready = true\n")?;
    success(run(&["--relation", "toml-values"]));
    let installed = snapshot(&output);
    for (options, code) in [
        (&[][..], "roundtrip_profile"),
        (&["--relation", "bytes"][..], "roundtrip_profile"),
        (
            &["--conversion", "toml-to-json-checked"][..],
            "roundtrip_forward_only",
        ),
    ] {
        let refused = run(options);
        assert_eq!(refused.status.code(), Some(3));
        assert!(refused.stderr.is_empty());
        let report: Value = serde_json::from_slice(&refused.stdout)?;
        assert_eq!(report["diagnostics"][0]["code"], code);
        assert_eq!(report["installation"], "not_attempted");
        assert!(report.get("relation").is_none());
        assert_eq!(snapshot(&output), installed);
    }

    let sentinel = "PRIVATE_POLICY_VALUE_Z8K9";
    for (source, status, code, verdict, reason, path) in [
        (
            "items = [{ count = 1 }, { \"ratio/~\" = +1e+2, later = 1_000 }]",
            2,
            "roundtrip_relation_failed",
            "fail",
            "number_spelling",
            "/policy/items/1/ratio~1~0",
        ),
        (
            "wide = 9_007_199_254_740_993",
            2,
            "roundtrip_relation_failed",
            "fail",
            "number_spelling",
            "/policy/wide",
        ),
        (
            "integer_zero = -0",
            2,
            "roundtrip_relation_failed",
            "fail",
            "number_spelling",
            "/policy/integer_zero",
        ),
        (
            "items = [{ when = 07:32:00 }, { when = 1979-05-27T07:32:00Z }]",
            3,
            "toml_json_datetime",
            "not_run",
            "toml_json_datetime",
            "/policy/items/0/when",
        ),
        (
            "items = [{ ratio = 0.0 }, { ratio = nan }, { ratio = -inf }]",
            3,
            "toml_json_nonfinite",
            "not_run",
            "toml_json_nonfinite",
            "/policy/items/1/ratio",
        ),
        (
            "overflow = 9223372036854775808",
            2,
            "toml_syntax",
            "not_run",
            "toml_syntax",
            "/policy/overflow",
        ),
    ] {
        fs::write(
            &input,
            format!("[policy]\nprivate = \"{sentinel}\"\n{source}\n"),
        )?;
        let refused = run(&["--relation", "toml-values"]);
        assert_eq!(
            refused.status.code(),
            Some(status),
            "{}",
            String::from_utf8_lossy(&refused.stdout)
        );
        assert!(refused.stderr.is_empty());
        assert!(!String::from_utf8_lossy(&refused.stdout).contains(sentinel));
        let report: Value = serde_json::from_slice(&refused.stdout)?;
        assert_eq!(report["diagnostics"][0]["code"], code);
        assert_eq!(
            report["relation"],
            json!({"selected":"toml-values","verdict":verdict})
        );
        assert_eq!(report["location"], json!({"path":path,"reason":reason}));
        assert_eq!(report["installation"], "not_attempted");
        assert_eq!(snapshot(&output), installed);
    }

    // A malformed token, not just a neighboring valid string, must stay redacted.
    fs::write(&input, format!("[policy]\nprivate = {sentinel}\n"))?;
    let refused = run(&["--relation", "toml-values"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(refused.stderr.is_empty());
    assert!(!String::from_utf8_lossy(&refused.stdout).contains(sentinel));
    assert_eq!(snapshot(&output), installed);
    Ok(())
}

#[cfg(not(any(feature = "toml", feature = "frontmatter", feature = "rst")))]
#[test]
fn checked_toml_json_reports_an_unavailable_build_before_reading_input()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    let refused = dir.run(&[
        "roundtrip",
        "--from",
        "toml",
        "--via",
        "json",
        "--relation",
        "toml-values",
        "--input",
        "absent.toml",
        "--output",
        "checked",
        "--evidence",
        "none",
        "--json",
    ]);
    assert_eq!(refused.status.code(), Some(3));
    assert!(refused.stderr.is_empty());
    let report: Value = serde_json::from_slice(&refused.stdout)?;
    assert_eq!(report["diagnostics"][0]["code"], "format_feature");
    assert_eq!(report["installation"], "not_attempted");
    assert!(!dir.0.join("checked").exists());
    Ok(())
}

#[cfg(feature = "toml")]
#[test]
fn roundtrip_consumes_actual_forward_bytes_retains_reports_and_exact_ordered_numbers() {
    let dir = Directory::new();
    fn members(input: &[u8]) -> Vec<(String, &serde_json::value::RawValue)> {
        struct Object;
        impl<'de> serde::de::Visitor<'de> for Object {
            type Value = Vec<(String, &'de serde_json::value::RawValue)>;
            fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                out.write_str("an object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                while let Some(value) = map.next_entry()? {
                    values.push(value);
                }
                Ok(values)
            }
        }
        let mut parser = serde_json::Deserializer::from_slice(input);
        let value = serde::Deserializer::deserialize_map(&mut parser, Object).unwrap();
        parser.end().unwrap();
        value
    }
    let input = b" {\"z\":9007199254740993,\"a\":false,\"nested\":{\"b\":7,\"a\":\"value\"},\"last\":[1,2]} ";
    fs::write(dir.0.join("input.json"), input).unwrap();
    let report = success(dir.run(&[
        "roundtrip",
        "--from",
        "json",
        "--via",
        "toml",
        "--input",
        "input.json",
        "--output",
        "out",
        "--evidence",
        "complete",
        "--json",
    ]));
    let native: Value =
        serde_json::from_slice(&fs::read(dir.0.join("out/regen-roundtrip.json")).unwrap()).unwrap();
    let toml = fs::read(dir.0.join("out/forward.toml")).unwrap();
    assert_eq!(
        native["forward_output"]["sha256"],
        regen_core::sha256(&toml)
    );
    // Each stage's receipt and records are in the complete record, under the stage.
    let member = |path: &str| -> Vec<u8> {
        let output = dir.run(&["evidence", "read", "out/regen-evidence.zip", path]);
        assert!(
            output.status.success(),
            "{path}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    };
    let receipt = |stage: &str| -> Value {
        serde_json::from_slice(&member(&format!("{stage}/native-observation.json")))
            .unwrap_or_default()
    };
    let inverse = receipt("inverse");
    let inverse_inputs = inverse
        .pointer("/plan/inputs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(inverse_inputs.len(), 1);
    assert_eq!(inverse_inputs[0]["sha256"], regen_core::sha256(&toml));
    let reconstructed = fs::read(dir.0.join("out/reconstructed.json")).unwrap();
    let values = members(&reconstructed);
    assert_eq!(
        values
            .iter()
            .map(|(key, _)| key.as_str())
            .collect::<Vec<_>>(),
        ["z", "a", "nested", "last"]
    );
    assert_eq!(values[0].1.get(), "9007199254740993");
    assert_eq!(values[1].1.get(), "false");
    let nested = members(values[2].1.get().as_bytes());
    assert_eq!(
        nested
            .iter()
            .map(|(key, _)| key.as_str())
            .collect::<Vec<_>>(),
        ["b", "a"]
    );
    assert_eq!(nested[0].1.get(), "7");
    assert_eq!(nested[1].1.get(), "\"value\"");
    assert_eq!(report["relation"]["verdict"], "pass");
    assert_eq!(native["checks"]["forward_domain_validation"], "not_run");
    for stage in ["forward", "inverse"] {
        let native = json!({stage: receipt(stage)});
        for name in [
            "format-inventory.json",
            "format-dispositions.json",
            "format-provenance.json",
        ] {
            let bytes = member(&format!("{stage}/{name}"));
            let destination = native[stage]["destinations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["relative_path"] == name)
                .unwrap();
            let binding = native[stage]["inventory"]["entries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["artifact"]["id"] == destination["artifact_id"])
                .unwrap();
            assert_eq!(binding["artifact"]["sha256"], regen_core::sha256(&bytes));
            assert_eq!(binding["artifact"]["bytes"], bytes.len() as u64);
        }
    }
    let before = snapshot(&dir.0.join("out"));
    for relation in ["bytes", "wrong-relation"] {
        assert!(
            !dir.run(&[
                "roundtrip",
                "--from",
                "json",
                "--via",
                "toml",
                "--input",
                "input.json",
                "--output",
                "out",
                "--relation",
                relation,
                "--json"
            ])
            .status
            .success()
        );
        assert_eq!(snapshot(&dir.0.join("out")), before);
    }
    for input in [
        b"{\"value\":null}".as_slice(),
        b"{\"n\":18446744073709551616}",
        b"{\"same\":1,\"same\":2}",
    ] {
        fs::write(dir.0.join("input.json"), input).unwrap();
        assert!(
            !dir.run(&[
                "roundtrip",
                "--from",
                "json",
                "--via",
                "toml",
                "--input",
                "input.json",
                "--output",
                "out",
                "--json"
            ])
            .status
            .success()
        );
        assert_eq!(snapshot(&dir.0.join("out")), before);
    }
    // A user may select the actual normalized artifact as the next exact-byte
    // input. This checks idempotent reconstruction without pinning whitespace.
    fs::write(dir.0.join("input.json"), &reconstructed).unwrap();
    success(dir.run(&[
        "roundtrip",
        "--from",
        "json",
        "--via",
        "toml",
        "--input",
        "input.json",
        "--output",
        "out",
        "--relation",
        "bytes",
        "--json",
    ]));
    assert_eq!(
        fs::read(dir.0.join("out/reconstructed.json")).unwrap(),
        reconstructed
    );
}

#[cfg(feature = "toml")]
#[test]
fn roundtrip_preformat_retains_the_original_and_compares_with_the_formatted_input() {
    let dir = Directory::new();
    let input = b" {\"z\" : 9007199254740993,\r\n \"a\":false, \"text\":\"\\u00e9\"} ";
    fs::write(dir.0.join("input.json"), input).unwrap();
    let run = |output: &str, extra: &[&str]| {
        let mut arguments = vec![
            "roundtrip",
            "--from",
            "json",
            "--via",
            "toml",
            "--input",
            "input.json",
            "--output",
            output,
        ];
        arguments.extend_from_slice(extra);
        arguments.push("--json");
        dir.run(&arguments)
    };
    let report = success(run(
        "out",
        &["--preformat", "native", "--evidence", "complete"],
    ));
    assert_eq!(report["relation"]["verdict"], "pass");
    let member = |path: &str| -> Vec<u8> {
        let output = dir.run(&["evidence", "read", "out/regen-evidence.zip", path]);
        assert!(
            output.status.success(),
            "{path}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    };
    let expanded = |path: &str| -> Vec<u8> {
        let output = dir.run(&[
            "evidence",
            "read",
            "out/regen-evidence.zip",
            path,
            "--expand",
        ]);
        assert!(
            output.status.success(),
            "{path}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    };
    // The original is untouched and identified; the formatted input is its own
    // installed artifact with the formatting stage's native reports beside it.
    assert_eq!(fs::read(dir.0.join("input.json")).unwrap(), input);
    let formatted = fs::read(dir.0.join("out/formatted.json")).unwrap();
    assert_eq!(
        formatted,
        "{\"z\":9007199254740993,\"a\":false,\"text\":\"é\"}\n".as_bytes()
    );
    let native: Value =
        serde_json::from_slice(&fs::read(dir.0.join("out/regen-roundtrip.json")).unwrap()).unwrap();
    assert_eq!(native["input"]["sha256"], regen_core::sha256(input));
    let preformat = &native["preformat"];
    assert_eq!(preformat["mode"], "native");
    assert_eq!(
        preformat["formatted_output"]["sha256"],
        regen_core::sha256(&formatted)
    );
    let dispositions: Vec<Value> =
        serde_json::from_slice(&expanded("preformat/format-dispositions.json")).unwrap_or_default();
    let typed = dispositions
        .iter()
        .filter(|record| record["unit"]["universe"] == "typed_values")
        .count();
    assert!(typed > 0);
    assert_eq!(
        preformat["typed_values"],
        json!({"kept":typed,"total":typed})
    );
    assert_eq!(preformat["stable_when_formatted_again"], true);
    assert_eq!(
        preformat["original_relations"],
        json!({"json-values":true,"bytes":false})
    );
    for name in [
        "format-inventory.json",
        "format-dispositions.json",
        "format-provenance.json",
    ] {
        assert!(!member(&format!("preformat/{name}")).is_empty());
    }
    // The forward stage consumed the formatted bytes, and the relation is
    // decided against them.
    let forward: Value =
        serde_json::from_slice(&member("forward/native-observation.json")).unwrap_or_default();
    assert_eq!(
        forward
            .pointer("/plan/inputs/0/sha256")
            .cloned()
            .unwrap_or_default(),
        regen_core::sha256(&formatted)
    );
    // Conversions into JSON write through the JSON format's own writer, so
    // the reconstruction is the formatted input byte for byte and the byte
    // relation holds for this unformatted original.
    let reconstructed = fs::read(dir.0.join("out/reconstructed.json")).unwrap();
    assert_eq!(reconstructed, formatted);
    let exact = success(run(
        "exact",
        &["--preformat", "native", "--relation", "bytes"],
    ));
    assert_eq!(exact["relation"]["verdict"], "pass");
    assert_eq!(
        fs::read(dir.0.join("exact/reconstructed.json")).unwrap(),
        formatted
    );
    let before = snapshot(&dir.0.join("out"));
    assert!(!run("out", &["--preformat", "pretty"]).status.success());
    // Pre-formatting is opt-in: without it the byte relation is decided
    // against the original bytes and refuses, replacing nothing.
    assert!(!run("out", &["--relation", "bytes"]).status.success());
    assert_eq!(snapshot(&dir.0.join("out")), before);
    let plain = success(run("plain", &["--preformat", "none"]));
    assert!(plain.get("preformat").is_none() && !dir.0.join("plain/formatted.json").exists());
    assert_ne!(plain["request_id"], report["request_id"]);
}

#[cfg(not(feature = "toml"))]
#[test]
fn roundtrip_admission_and_missing_input_preserve_prior_output()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = Directory::new();
    fs::create_dir(dir.0.join("out"))?;
    fs::write(dir.0.join("out/keep"), b"prior")?;
    let before = snapshot(&dir.0.join("out"));
    let result = dir.run(&[
        "roundtrip",
        "--from",
        "json",
        "--via",
        "toml",
        "--input",
        "missing.json",
        "--output",
        "out",
        "--json",
    ]);
    // A linked TOML reader permits input lookup even when a different
    // workspace package selected that reader.
    let (status, code) = if regen_formats::Profile::Toml.available() {
        (7, "host_io")
    } else {
        (3, "format_feature")
    };
    assert_eq!(result.status.code(), Some(status));
    let report: Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(
        report
            .pointer("/diagnostics/0/code")
            .and_then(Value::as_str),
        Some(code)
    );
    assert_eq!(
        report.get("installation").and_then(Value::as_str),
        Some("not_attempted")
    );
    assert_eq!(snapshot(&dir.0.join("out")), before);
    Ok(())
}

#[cfg(feature = "watch-http")]
mod preview {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{SocketAddr, TcpStream},
        process::{Child, Stdio},
        sync::mpsc::{self, Receiver},
        time::{Duration, Instant},
    };
    struct Session {
        child: Child,
        events: Receiver<Value>,
    }
    impl Session {
        fn start(dir: &Directory) -> Self {
            let mut child = Command::new(env!("CARGO_BIN_EXE_regen"))
                .current_dir(&dir.0)
                .args(["preview", "--root", "project", "--json"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
                .unwrap();
            let stdout = child.stdout.take().unwrap();
            let (send, events) = mpsc::channel();
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if let Ok(value) = serde_json::from_str(&line)
                        && send.send(value).is_err()
                    {
                        break;
                    }
                }
            });
            Self { child, events }
        }
        fn until(&self, mut predicate: impl FnMut(&Value) -> bool) -> Value {
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                let value = self
                    .events
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .expect("preview event deadline");
                if predicate(&value) {
                    return value;
                }
            }
        }
        fn installed(&self) -> Value {
            self.until(|v| {
                v["event"] == "watch_status" && v["status"]["latest_attempt"] == "installed"
            })
        }
    }
    impl Drop for Session {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
    fn get(address: SocketAddr, path: &str) -> String {
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut result = String::new();
        stream.read_to_string(&mut result).unwrap();
        result
    }
    #[test]
    fn real_site_preview_refreshes_sources_routes_and_preserves_last_good_on_bad_edits() {
        let dir = Directory::new();
        dir.init("site");
        fs::write(dir.0.join("project/private.txt"), b"not-public-secret").unwrap();
        let session = Session::start(&dir);
        let started = session.until(|v| v["event"] == "watch_started");
        let address: SocketAddr = started["http"].as_str().unwrap().parse().unwrap();
        assert!(address.ip().is_loopback());
        assert_ne!(address.port(), 0);
        let first = session.installed();
        let first_build = first["status"]["last_installed"]["build_id"]
            .as_str()
            .unwrap();
        for path in [
            "private.txt",
            "home.json",
            "site.json",
            "regen.project.json",
            "regen-site.json",
            ".regen/runs/public/regen-evidence.zip",
            "page.html",
        ] {
            for prefix in [String::new(), format!("g/{first_build}/")] {
                let response = get(address, &format!("/{prefix}{path}"));
                assert!(response.starts_with("HTTP/1.1 404"));
                assert!(!response.contains("not-public-secret"));
            }
        }
        let before = snapshot(&dir.0.join("project/public/current"));
        fs::write(dir.0.join("project/home.json"), b"{broken").unwrap();
        let failed = session
            .until(|v| v["event"] == "watch_status" && v["status"]["latest_attempt"] == "failed");
        assert_eq!(failed["status"]["last_installed"]["build_id"], first_build);
        assert_eq!(snapshot(&dir.0.join("project/public/current")), before);
        let entry = first["status"]["last_installed"]["entry"].as_str().unwrap();
        assert!(get(address, entry).starts_with("HTTP/1.1 200"));
        fs::write(
            dir.0.join("project/home.json"),
            include_bytes!("../starters/site/home.json"),
        )
        .unwrap();
        session.installed();
        let config_path = dir.0.join("project/site.json");
        let mut config: Value = serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
        let mut page = config["pages"][1].clone();
        page["translation_id"] = json!("notes");
        page["slug"] = json!("notes");
        page["data"] = json!("notes.json");
        fs::write(dir.0.join("project/notes.json"), br#"{"title":"Notes","description":"New route","data":{"heading":"Fresh closure","sections":[]}}"#).unwrap();
        config["pages"].as_array_mut().unwrap().push(page);
        fs::write(&config_path, serde_json::to_vec(&config).unwrap()).unwrap();
        let changed = session.installed();
        let build = changed["status"]["last_installed"]["build_id"]
            .as_str()
            .unwrap();
        let route = format!("/g/{build}/notes/index.html");
        let response = get(address, &route);
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(response.contains("Fresh closure"));
        fs::write(dir.0.join("project/notes.json"), br#"{"title":"Notes","description":"Updated route","data":{"heading":"Watched new file","sections":[]}}"#).unwrap();
        let refreshed = session.installed();
        let build = refreshed["status"]["last_installed"]["build_id"]
            .as_str()
            .unwrap();
        assert!(get(address, &format!("/g/{build}/notes/index.html")).contains("Watched new file"));
        // Removing a configured page also drops its file from the source closure.
        config["pages"].as_array_mut().unwrap().pop();
        fs::remove_file(dir.0.join("project/notes.json")).unwrap();
        fs::write(&config_path, serde_json::to_vec(&config).unwrap()).unwrap();
        let removed = session.installed();
        let build = removed["status"]["last_installed"]["build_id"]
            .as_str()
            .unwrap();
        assert!(get(address, &format!("/g/{build}/notes/index.html")).starts_with("HTTP/1.1 404"));
        let before = snapshot(&dir.0.join("project/public/current"));
        fs::write(&config_path, b"{bad configuration").unwrap();
        session
            .until(|v| v["event"] == "watch_status" && v["status"]["latest_attempt"] == "failed");
        assert_eq!(snapshot(&dir.0.join("project/public/current")), before);
    }
    #[test]
    fn changed_project_launch_scope_refuses_without_retargeting_preview() {
        let dir = Directory::new();
        dir.init("site");
        let session = Session::start(&dir);
        session.until(|value| value["event"] == "watch_started");
        session.installed();
        let path = dir.0.join("project/regen.project.json");
        let original = fs::read(&path).unwrap();
        let before = snapshot(&dir.0.join("project/public/current"));
        let mut changed: Value = serde_json::from_slice(&original).unwrap();
        changed["output"] = json!("different-output");
        fs::write(&path, serde_json::to_vec(&changed).unwrap()).unwrap();
        session.until(|value| {
            value["event"] == "watch_failure"
                && value["diagnostics"].as_array().is_some_and(|rows| {
                    rows.iter()
                        .any(|row| row["code"] == "project_settings_changed")
                })
        });
        assert!(!dir.0.join("project/different-output").exists());
        assert_eq!(snapshot(&dir.0.join("project/public/current")), before);
        fs::write(path, original).unwrap();
        session.installed();
        assert!(!dir.0.join("project/different-output").exists());
    }

    #[test]
    fn preview_rejects_nonloopback_before_output_mutation() {
        let dir = Directory::new();
        dir.init("report");
        assert!(
            !dir.run(&[
                "preview",
                "--root",
                "project",
                "--http",
                "0.0.0.0:0",
                "--ticks",
                "1",
                "--json"
            ])
            .status
            .success()
        );
        assert!(!dir.0.join("project/public").exists());
    }
    #[test]
    fn document_preview_uses_the_same_native_renderer_and_retains_last_good() {
        let dir = Directory::new();
        dir.init("report");
        let session = Session::start(&dir);
        let started = session.until(|v| v["event"] == "watch_started");
        let address: SocketAddr = started["http"].as_str().unwrap().parse().unwrap();
        let first = session.installed();
        let entry = first["status"]["last_installed"]["entry"].as_str().unwrap();
        assert_eq!(first["url"], format!("http://{address}{entry}"));
        let rendered = get(address, entry);
        assert!(rendered.starts_with("HTTP/1.1 200"));
        assert!(
            get(address, &entry.replace("index.html", "regen-render.json"))
                .starts_with("HTTP/1.1 200")
        );
        let before = snapshot(&dir.0.join("project/public/current"));
        fs::write(dir.0.join("project/report.json"), b"{bad").unwrap();
        session
            .until(|v| v["event"] == "watch_status" && v["status"]["latest_attempt"] == "failed");
        assert_eq!(snapshot(&dir.0.join("project/public/current")), before);
        let retained = get(address, entry);
        assert_eq!(
            retained.split_once("\r\n\r\n").unwrap().1,
            rendered.split_once("\r\n\r\n").unwrap().1
        );
    }
    #[test]
    fn overlapping_site_routes_refuse_before_preview_creates_output() {
        let dir = Directory::new();
        dir.init("site");
        let path = dir.0.join("project/site.json");
        let mut config: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        config["pages"][1]["slug"] = json!("");
        fs::write(path, serde_json::to_vec(&config).unwrap()).unwrap();
        assert!(
            !dir.run(&["preview", "--root", "project", "--ticks", "1", "--json"])
                .status
                .success()
        );
        assert!(!dir.0.join("project/public").exists());
    }
}

#[cfg(not(feature = "watch-http"))]
#[test]
fn unavailable_preview_keeps_existing_output() {
    let dir = Directory::new();
    dir.init("report");
    fs::create_dir(dir.0.join("project/public")).unwrap();
    fs::write(dir.0.join("project/public/keep"), b"last good").unwrap();
    let before = snapshot(&dir.0.join("project/public"));
    assert_eq!(
        dir.run(&["preview", "--root", "project", "--ticks", "1", "--json"])
            .status
            .code(),
        Some(3)
    );
    assert_eq!(snapshot(&dir.0.join("project/public")), before);
}
