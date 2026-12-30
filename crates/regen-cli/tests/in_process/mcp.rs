// SPDX-License-Identifier: Apache-2.0
//! `regen mcp` through the router and stdio: the lifecycle on JSON lines in both
//! eras of the protocol, the tool list against the authored input contracts,
//! each tool's result against the record its command writes on the same bytes
//! (byte for byte), the views, the root mode, and what the boundary refuses.
//! `tests/mcp_parity.rs` holds the two frontends together row by row. The
//! feature is in the default build; a build without it refuses the command and
//! nothing else here runs.
#[cfg(feature = "mcp")]
#[path = "../../../regen-core/tests/support/measure_check.rs"]
mod check;
#[cfg(feature = "mcp")]
mod served {
    use super::check;
    use crate::testing::{in_process::InProcess, mcp_connection::Connection};
    use serde_json::{Value, json};
    use std::io::{BufRead, Write};
    use std::process::{Command, Output, Stdio};
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    const TOOLS: [&str; 12] = [
        "regen_capabilities",
        "regen_convert",
        "regen_rules",
        "regen_model",
        "regen_measure",
        "regen_measure_set",
        "regen_trace",
        "regen_requirement_set",
        "regen_map",
        "regen_source_index",
        "regen_workload",
        "regen_edit",
    ];
    const MODERN: &str = "2026-07-28";
    const GUIDE: &str = "https://regen.critx.ai/guide/workload-size/";
    #[cfg(not(feature = "workload"))]
    #[test]
    fn workload_refuses_before_input_without_feature() {
        let mut session = Session::open();
        let failure = session.failure("regen_workload", json!({"plan_path":"absent"}));
        assert_eq!(failure["diagnostics"][0]["code"], "workload_unavailable");
        assert_eq!(
            failure["next"],
            json!({"action":"needs_feature","feature":"workload"})
        );
        assert!(session.finish().is_empty());
    }

    #[cfg(feature = "workload")]
    #[test]
    fn workload_reviews_match_cli_for_supplied_and_rooted_inputs() {
        let dir = Directory::new();
        let pod = file("examples/deployment/source.pod.json");
        dir.write("pod", &pod);
        dir.write("stack", &file("proofs/lean/stack.json"));
        dir.write("plan", &file("examples/deployment/plan.json"));
        dir.write("obs", &file("examples/deployment/observations.json"));
        dir.write("changed", &file("examples/deployment/source.nixos.json"));
        dir.write("huge", &vec![b' '; 262_145]);
        let flags = ["--json", "--public-data", "--ack-projection-only"];
        let attest = || json!({"public_data":true,"ack_projection_only":true});
        let mut plain = Session::open();
        let mut rooted = Session::rooted(&dir);
        let compare = |session: &mut Session, args: Value, options: &[&str], code| {
            let cli = dir.run("workload", &[options, &flags].concat());
            assert_eq!(cli.status.code(), Some(code));
            let (answer, error) = session.answered("regen_workload", with(attest(), args));
            assert_eq!(error, code != 0);
            if code == 2 {
                let record: Value = serde_json::from_slice(&answer).unwrap();
                let expected: Value = serde_json::from_slice(&cli.stdout).unwrap();
                assert_eq!(
                    record["diagnostics"][0]["code"],
                    expected["diagnostics"][0]["code"]
                );
            } else {
                assert_eq!(Some(answer.as_slice()), cli.stdout.strip_suffix(b"\n"));
                if options.contains(&"--launch") {
                    // The original inventory and Pod must retain the complete 2.2 verdict.
                    assert_eq!(
                        regen_core::sha256(&cli.stdout),
                        "e336dc9de1c7844190c3ebc88d168185e45190895a752277eaa96ea9f2120000"
                    );
                }
            }
        };
        let route = ["--from", "pod", "--to", "nixos", "--input", "pod"];
        compare(
            &mut plain,
            json!({"from":"pod","to":"nixos","input":text(&pod)}),
            &route,
            0,
        );
        let candidate =
            || json!({"from":"pod","to":"nixos","input_path":"pod","candidate_path":"changed"});
        let options = [&route[..], &["--candidate", "changed"]].concat();
        compare(&mut rooted, candidate(), &options, 0);
        dir.write(
            "changed",
            format!(" {}", text(&dir.read("changed"))).as_bytes(),
        );
        compare(&mut rooted, candidate(), &options, 4);
        compare(
            &mut rooted,
            json!({"stack_path":"stack","launch":text(&pod)}),
            &["--input", "stack", "--launch", "pod"],
            4,
        );
        compare(
            &mut plain,
            json!({"plan":text(&dir.read("plan"))}),
            &["--plan", "plan"],
            0,
        );
        for (file, code) in [("obs", 0), ("missing", 4), ("huge", 4)] {
            compare(
                &mut rooted,
                json!({"plan_path":"plan","observations_path":file}),
                &["--plan", "plan", "--observations", file],
                code,
            );
        }
        for file in ["missing", "huge", "pod"] {
            compare(&mut rooted, json!({"plan_path":file}), &["--plan", file], 2);
        }
        compare(
            &mut rooted,
            json!({"from":"pod","to":"pod","input_path":"pod"}),
            &["--from", "pod", "--to", "pod", "--input", "pod"],
            2,
        );
        for args in [
            json!({"input_path":"pod","input":"a","from":"pod","to":"nixos"}),
            json!({"plan_path":"plan","stack_path":"stack"}),
            json!({"plan_path":"plan","output":"out"}),
        ] {
            assert_eq!(
                rooted.failure("regen_workload", with(attest(), args))["diagnostics"][0]["code"],
                "invalid_arguments"
            );
        }
        assert_eq!(
            plain.failure(
                "regen_workload",
                with(attest(), json!({"plan_path":"plan"}))
            )["diagnostics"][0]["code"],
            "invalid_arguments"
        );
        assert_eq!(
            rooted.failure("regen_workload", json!({"plan_path":"missing"}))["diagnostics"][0]["code"],
            "workload_attestation"
        );
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 6);
        assert!(plain.finish().is_empty() && rooted.finish().is_empty());
    }

    #[cfg(feature = "imports")]
    #[test]
    fn import_examples_match_cli_and_mcp() -> Result<(), Box<dyn std::error::Error>> {
        let mut session = Session::open();
        for (name, command, args) in [
            (
                "regen_map",
                vec![
                    "map",
                    "--root",
                    "examples/report-mapping",
                    "--mapping",
                    "clippy-jsonl.toml",
                    "--input",
                    "clippy.jsonl",
                ],
                json!({"mapping":content(&file("examples/report-mapping/clippy-jsonl.toml")),"source":content(&file("examples/report-mapping/clippy.jsonl"))}),
            ),
            (
                "regen_requirement_set",
                vec![
                    "requirement-set",
                    "--root",
                    "examples/specification",
                    "--format",
                    "markdown",
                    "--input",
                    "spec.md",
                    "--emit",
                    "set",
                ],
                json!({"source":{"content":text(&file("examples/specification/spec.md")),"key":"spec.md"},"format":"markdown","emit":"set"}),
            ),
        ] {
            let cli = Command::new(crate::testing::binary())
                .current_dir(ROOT)
                .args(command)
                .invoke()
                .unwrap();
            assert!(cli.status.success());
            if name == "regen_requirement_set" {
                let mut bounded = args.clone();
                let source = bounded
                    .pointer_mut("/source/content")
                    .ok_or("missing example source")?;
                *source = json!(text(&file("examples/specification/spec.md")).replace(
                    "The controller shall engage the lock.",
                    &"The controller shall engage the lock. ".repeat(32)
                ));
                let report = session.viewed(name, bounded.clone());
                bounded
                    .as_object_mut()
                    .ok_or("expected arguments")?
                    .insert("max_result_bytes".into(), json!(1024));
                let refusal = session.failure(name, bounded);
                assert_eq!(
                    refusal.get("next").ok_or("missing remedy")?,
                    &json!({"action":"raise_limit","limit":"max_result_bytes","result_bytes":report.len(),"max_result_bytes":1024})
                );
            }
            let result = session.viewed(name, args);
            assert_eq!(result, cli.stdout);
            if name == "regen_map" {
                let report: Value = serde_json::from_slice(&result).unwrap();
                assert_eq!(
                    report,
                    serde_json::from_slice::<Value>(&file("examples/report-mapping/expected.json"))
                        .unwrap()
                );
            } else {
                assert_eq!(
                    result,
                    file("crates/regen-core/contracts/fixtures/requirement-set.json")
                );
            }
        }
        assert!(session.finish().is_empty());
        Ok(())
    }

    #[cfg(all(feature = "imports", feature = "xml"))]
    #[test]
    fn junit_example_matches_cli_and_mcp() -> Result<(), Box<dyn std::error::Error>> {
        let example = |name| file(&format!("examples/report-mapping/{name}"));
        let mut session = Session::open();
        let args = json!({"mapping":content(&example("junit.toml")),"source":content(&example("junit.xml")),
            "sources":[{"uri":"counts_cases.py","artifact":content(&example("counts_cases.py"))}]});
        let cli = Command::new(crate::testing::binary())
            .current_dir(ROOT)
            .args([
                "map",
                "--root",
                "examples/report-mapping",
                "--mapping",
                "junit.toml",
                "--input",
                "junit.xml",
                "--source",
                "counts_cases.py=counts_cases.py",
            ])
            .invoke()?;
        assert!(
            cli.status.success(),
            "{}",
            String::from_utf8_lossy(&cli.stderr)
        );
        let mut bounded = args.clone();
        bounded
            .as_object_mut()
            .ok_or("expected arguments")?
            .insert("max_result_bytes".into(), json!(1024));
        let refusal = session.failure("regen_map", bounded);
        assert_eq!(cause(&refusal), "result_limit");
        assert_eq!(
            refusal.get("next").ok_or("missing remedy")?,
            &json!({"action":"raise_limit","limit":"max_result_bytes","result_bytes":cli.stdout.len(),"max_result_bytes":1024})
        );
        assert_eq!(session.viewed("regen_map", args), cli.stdout);
        assert_eq!(
            serde_json::from_slice::<Value>(&cli.stdout)?,
            serde_json::from_slice::<Value>(&example("junit-expected.json"))?
        );
        assert!(session.finish().is_empty());
        Ok(())
    }

    #[cfg(all(feature = "imports", not(feature = "xml")))]
    #[test]
    fn junit_requires_xml_before_opening_report() -> Result<(), Box<dyn std::error::Error>> {
        let cli = Command::new(crate::testing::binary())
            .current_dir(ROOT)
            .args([
                "map",
                "--json",
                "--root",
                "examples/report-mapping",
                "--mapping",
                "junit.toml",
                "--input",
                "absent.xml",
                "--source",
                "missing=absent.py",
            ])
            .invoke()?;
        assert_eq!(cli.status.code(), Some(3));
        assert_eq!(
            cause(&serde_json::from_slice(&cli.stdout)?),
            "xml_unavailable"
        );
        let mut session = Session::open();
        let refused = session.failure("regen_map",json!({"mapping":content(&file("examples/report-mapping/junit.toml")),"source":{"content":"<"}}));
        assert_eq!(cause(&refused), "xml_unavailable");
        assert!(session.finish().is_empty());
        Ok(())
    }

    #[cfg(feature = "imports")]
    #[test]
    fn verification_reports_match_cli_and_mcp() -> Result<(), Box<dyn std::error::Error>> {
        let dir = Directory::new();
        dir.write("source.c", b"int x;\n");
        let mut session = Session::open();
        let capabilities: Value = serde_json::from_slice(&dir.run("capabilities", &[]).stdout)?;
        let formats = &named(&capabilities["operations"], "id", "regen.map")["formats"];
        for (format, report) in [
            (
                "ctest-xml",
                r#"<Site><Testing><Test Status="failed"><Name>one</Name></Test></Testing></Site>"#,
            ),
            (
                "cppcheck-xml",
                r#"<results version="2"><errors><error id="unusedVariable" severity="style" msg="unused"><location file="source.c" line="1" column="5"/></error></errors></results>"#,
            ),
            (
                "clang-tidy",
                "source.c:1:5: warning: unused [unused-variable]",
            ),
            (
                "cbmc-json",
                r#"[{"result":[{"property":"p","status":"SUCCESS"}]},{"cProverStatus":"SUCCESS"}]"#,
            ),
            (
                "kani-json",
                r#"{"harnesses":[{"name":"proof","status":"FAILED"}],"verification":"FAILED"}"#,
            ),
            ("telemetry-csv", "seq,channel,value\r\n1,rpm,1500\r\n"),
            (
                "instrumentation-jsonl",
                r#"{"stimulus_id":"start","decision":"run","outputs":{"rpm":1500}}"#,
            ),
        ] {
            let available = !format.ends_with("-xml") || cfg!(feature = "xml");
            assert_eq!(formats[format], available);
            assert!(crate::EXPERT_HELP.contains(format));
            let mut args = json!({"format":format, "source":{"content":report},
                "sources":[{"uri":"source.c","artifact":{"content":"int x;\n"}}]});
            if !available {
                assert_eq!(
                    cause(&session.failure("regen_map", args)),
                    "xml_unavailable"
                );
                continue;
            }
            dir.write("report", report.as_bytes());
            let flags = [
                "--format",
                format,
                "--input",
                "report",
                "--source",
                "source.c=source.c",
            ];
            let cli = dir.run("map", &flags);
            assert!(cli.status.success(), "{format}: {}", text(&cli.stderr));
            assert_eq!(session.viewed("regen_map", args.clone()), cli.stdout);
            args["limits"] = json!({"work":1});
            let cli = dir.run("map", &[&flags[..], &["--work", "1", "--json"]].concat());
            assert_eq!(cli.status.code(), Some(5));
            assert_eq!(
                session.failure("regen_map", args),
                serde_json::from_slice::<Value>(&cli.stdout)?
            );
        }
        for (format, invalid) in [
            ("telemetry-csv", "seq,value\n1,1500\n2"),
            (
                "instrumentation-jsonl",
                concat!(
                    r#"{"stimulus_id":"s1","decision":"run"}"#,
                    "\n",
                    r#"{"stimulus_id":"s1","decision":"stop"}"#,
                ),
            ),
        ] {
            dir.write("report", invalid.as_bytes());
            let cli = dir.run("map", &["--format", format, "--input", "report", "--json"]);
            assert_eq!(cli.status.code(), Some(2));
            let refused = session.failure(
                "regen_map",
                json!({
                    "format":format, "source":{"content":invalid}
                }),
            );
            assert_eq!(refused, serde_json::from_slice::<Value>(&cli.stdout)?);
        }
        for args in [
            json!({"source":{"content":"x"}}),
            json!({"source":{"content":"x"},"format":"kani-json","mapping":{"content":"x"}}),
        ] {
            assert_eq!(
                cause(&session.failure("regen_map", args)),
                "invalid_arguments"
            );
        }
        assert!(session.finish().is_empty());
        Ok(())
    }

    #[cfg(feature = "imports")]
    #[test]
    fn sarif_sources_match_cli_and_mcp() -> Result<(), Box<dyn std::error::Error>> {
        let mut session = Session::open();
        let example = |name| file(&format!("examples/report-mapping/{name}"));
        let mut args = json!({"mapping":content(&example("sarif.toml")), "source":content(&example("sample.sarif"))});
        assert_eq!(
            cause(&session.failure("regen_map", args.clone())),
            "mapping_source_missing"
        );
        args.as_object_mut()
            .ok_or("expected tool arguments")?
            .insert(
                "sources".into(),
                json!([{"uri":"file:///C:/work/sample.txt","artifact":content(&example("sample.txt"))}]),
            );
        let cli = Command::new(crate::testing::binary())
            .current_dir(ROOT)
            .args([
                "map",
                "--root",
                "examples/report-mapping",
                "--mapping",
                "sarif.toml",
                "--input",
                "sample.sarif",
                "--source",
                "file:///C:/work/sample.txt=sample.txt",
            ])
            .invoke()?;
        assert!(
            cli.status.success(),
            "{}",
            String::from_utf8_lossy(&cli.stderr)
        );
        assert_eq!(session.viewed("regen_map", args), cli.stdout);
        assert_eq!(
            serde_json::from_slice::<Value>(&cli.stdout)?,
            serde_json::from_slice::<Value>(&example("sarif-expected.json"))?
        );
        let binding = json!({"uri":"some?key=a","artifact":{"content":"abc"}});
        let mut call = json!({"source":{"content":"{}"},"mapping":content(&example("sarif.toml")),
            "sources":[binding,{"uri":"some?key=a","artifact":{"content_base64":"!"}}]});
        let error = session.failure("regen_map", call.clone());
        assert_eq!(
            error.pointer("/where/pointer"),
            Some(&json!("/sources/1/uri"))
        );
        *call
            .pointer_mut("/sources/1/uri")
            .ok_or("missing test URI")? = json!(42);
        let error = session.failure("regen_map", call.clone());
        assert_eq!(
            error.pointer("/where/pointer"),
            Some(&json!("/sources/1/uri"))
        );
        let call = json!({"source":{"content":"{}"},"mapping":content(&example("sarif.toml")),
            "sources":[binding],"limits":{"report_bytes":2}});
        let error = session.failure("regen_map", call);
        assert_eq!(cause(&error), "limit_exceeded");
        assert_eq!(
            error.pointer("/where/pointer"),
            Some(&json!("/sources/0/artifact"))
        );
        assert!(session.finish().is_empty());
        Ok(())
    }

    #[cfg(feature = "imports")]
    #[test]
    fn map_escapes_and_bounds_unbound_uris() -> Result<(), Box<dyn std::error::Error>> {
        let root = Directory::new();
        root.write("mapping", &file("examples/report-mapping/sarif.toml"));
        let uri = format!("bad\u{1b}[31m{}", "x".repeat(8192));
        let capture = json!({"version":"2.1.0","runs":[{"tool":{"driver":{"name":"test"}},"results":[{"message":{"text":"finding"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":uri}}}]}]}]});
        root.write("capture", &serde_json::to_vec(&capture)?);
        let output = root.run(
            "map",
            &["--json", "--input", "capture", "--mapping", "mapping"],
        );
        assert_eq!(output.status.code(), Some(2));
        let doc: Value = serde_json::from_slice(&output.stdout)?;
        let message = doc
            .pointer("/diagnostics/0/message")
            .and_then(Value::as_str)
            .ok_or("missing refusal")?;
        assert!(output.stderr.is_empty());
        let plain = root.run("map", &["--input", "capture", "--mapping", "mapping"]);
        assert_eq!(plain.status.code(), Some(2));
        let human = std::str::from_utf8(&plain.stderr)?;
        assert!(human.contains(message) && human.len() < 512);
        assert!(message.contains("bad\\u{1b}[31m") && message.ends_with('…'));
        assert!(!human.contains('\u{1b}'));
        Ok(())
    }

    #[cfg(all(unix, feature = "imports"))]
    #[test]
    fn map_sources_never_escape_the_root() -> Result<(), Box<dyn std::error::Error>> {
        let root = Directory::new();
        root.write("capture", b"{}");
        root.write("mapping", &file("examples/report-mapping/sarif.toml"));
        std::os::unix::fs::symlink("capture", root.0.join("link"))?;
        for (binding, code) in [
            ("file:///a?x=y=../outside", "host_path"),
            ("--x=link", "symlink"),
        ] {
            let output = root.run(
                "map",
                &[
                    "--json",
                    "--input",
                    "capture",
                    "--mapping",
                    "mapping",
                    "--source",
                    binding,
                ],
            );
            assert_eq!(output.status.code(), Some(2));
            assert!(output.stderr.is_empty());
            assert!(String::from_utf8_lossy(&output.stdout).contains(binding));
            assert_eq!(cause(&serde_json::from_slice(&output.stdout)?), code);
        }
        Ok(())
    }

    #[cfg(feature = "imports")]
    #[test]
    fn specification_import_matches_the_guide_report() -> std::io::Result<()> {
        let cli = Command::new(crate::testing::binary())
            .current_dir(ROOT)
            .args([
                "requirement-set",
                "--root",
                "examples/specification",
                "--input",
                "spec.md",
                "--format",
                "markdown",
            ])
            .invoke()?;
        assert!(
            cli.status.success(),
            "{}",
            String::from_utf8_lossy(&cli.stderr)
        );
        let retained = "examples/specification/import.json";
        assert_eq!(cli.stdout, file(retained), "regenerate {retained}");
        Ok(())
    }

    #[cfg(feature = "imports")]
    #[test]
    fn mapping_refusal_has_a_location_and_artifact_ceiling() {
        let mut session = Session::open();
        let mut args = json!({"mapping":{"content":"source='json'\ndialect='junit'\nrows='$'\n[fields]\ncase='name:string'"},"source":{"content":"[{}]"}});
        let e = session.failure("regen_map", args.clone());
        assert_eq!(
            (
                cause(&e),
                &e["mapping_line"],
                &e["byte_offset"],
                &e["next"]["action"]
            ),
            (
                "mapping_missing_member",
                &json!(5),
                &json!(1),
                &json!("fix_report")
            )
        );
        assert!(!e.to_string().contains(GUIDE));
        args["limits"] = json!({"work":0});
        let limited = session.failure("regen_map", args.clone());
        assert_eq!(limited.to_string().matches(GUIDE).count(), 1);
        assert_eq!(
            limited.get("next"),
            Some(&json!({"action":"raise_limit","limit":"work"}))
        );
        let cli = Command::new(crate::testing::binary())
            .current_dir(ROOT)
            .args([
                "map",
                "--root",
                "examples/report-mapping",
                "--input",
                "clippy.jsonl",
                "--mapping",
                "clippy-jsonl.toml",
                "--work",
                "0",
                "--json",
            ])
            .invoke()
            .unwrap();
        assert_eq!(cli.status.code(), Some(5));
        let refusal: Value = serde_json::from_slice(&cli.stdout).unwrap();
        assert!(cli.stderr.is_empty());
        let same_report = session.failure(
            "regen_map",
            json!({
                "mapping":content(&file("examples/report-mapping/clippy-jsonl.toml")),
                "source":content(&file("examples/report-mapping/clippy.jsonl")),
                "limits":{"work":0}
            }),
        );
        assert_eq!(refusal.get("next"), limited.get("next"));
        assert_eq!(refusal, same_report);
        for (option, ceiling) in [
            ("report_bytes", 4194304),
            ("steps", 1024),
            ("rows", 100000),
            ("work", 16000000),
        ] {
            args["limits"] = json!({option:ceiling+1});
            let e = session.failure("regen_map", args.clone());
            assert_eq!(e["where"]["pointer"], format!("/limits/{option}"));
            assert_eq!(e.to_string().matches(GUIDE).count(), 1);
            assert!(
                e.pointer("/diagnostics/0/message")
                    .and_then(Value::as_str)
                    .is_some_and(
                        |s| s.contains(&format!("observed {}, allowed {ceiling}", ceiling + 1))
                    )
            );
        }
        assert!(session.finish().is_empty());
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fn file(path: &str) -> Vec<u8> {
        fs::read(format!("{ROOT}/{path}")).unwrap_or_else(|error| panic!("{path}: {error}"))
    }
    fn text(bytes: &[u8]) -> &str {
        std::str::from_utf8(bytes).unwrap()
    }
    fn named<'a>(items: &'a Value, key: &str, id: &str) -> &'a Value {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item[key] == id)
            .unwrap_or_else(|| panic!("no {key} {id}"))
    }
    fn base64(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        bytes
            .chunks(3)
            .flat_map(|group| {
                let word = group.iter().enumerate().fold(0u32, |word, (at, byte)| {
                    word | u32::from(*byte) << (16 - 8 * at)
                });
                (0..4).map(move |at| {
                    if at <= group.len() {
                        ALPHABET[(word >> (18 - 6 * at) & 63) as usize] as char
                    } else {
                        '='
                    }
                })
            })
            .collect()
    }

    /// The command side: a directory the CLI reads from and installs into.
    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "regen-mcp-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn write(&self, name: &str, bytes: &[u8]) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        fn read(&self, name: &str) -> Vec<u8> {
            fs::read(self.0.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
        }
        fn run(&self, command: &str, options: &[&str]) -> Output {
            Command::new(crate::testing::binary())
                .current_dir(&self.0)
                .arg(command)
                .args(options)
                .invoke()
                .unwrap()
        }
        /// The command's standard output without its final newline, whatever its exit code.
        fn printed(&self, command: &str, options: &[&str]) -> Vec<u8> {
            let mut printed = self.run(command, options).stdout;
            assert_eq!(printed.pop(), Some(b'\n'));
            printed
        }
        fn measure(&self, options: &[&str]) {
            let output = self.run("measure", &[options, &["--json"]].concat());
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            // A measurement installs its records; the converted file is `regen convert`'s, placed beside them
            // as 2.0 installed it, for the steps that read it.
            let value = |flag: &str| {
                options
                    .iter()
                    .position(|option| *option == flag)
                    .and_then(|at| options.get(at + 1).copied())
            };
            if value("--candidate").is_some() || value("--cases").is_some() {
                return;
            }
            let (Some(from), Some(to), Some(input), Some(out)) = (
                value("--from"),
                value("--to"),
                value("--input"),
                value("--output"),
            ) else {
                return;
            };
            let scratch = format!("{out}.converted");
            let mut words: Vec<&str> = if from == to && value("--conversion").is_none() {
                vec!["--format", from]
            } else {
                vec!["--from", from, "--to", to]
            };
            words.extend(["--input", input, "--output", &scratch]);
            for flag in [
                "--conversion",
                "--mapping",
                "--loss",
                "--needs-config",
                "--capacity",
                "--root",
            ] {
                if let Some(stated) = value(flag) {
                    words.extend([flag, stated]);
                }
            }
            let command = if words.first() == Some(&"--format") {
                "normalize"
            } else {
                "convert"
            };
            let converted = self.run(command, &[&words[..], &["--json"]].concat());
            assert!(
                converted.status.success(),
                "{}",
                String::from_utf8_lossy(&converted.stderr)
            );
            let result: Value = serde_json::from_slice(&converted.stdout).unwrap_or_default();
            let destination = result
                .pointer("/destinations/0/relative_path")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(!destination.is_empty(), "{result}");
            self.write(
                &format!("{out}/{destination}"),
                &self.read(&format!("{scratch}/{destination}")),
            );
            assert!(fs::remove_dir_all(self.0.join(&scratch)).is_ok());
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A dense CommonMark source whose per-unit records exceeded the record limit: neither the tool nor the
    /// command keeps a record by default, so both convert it, to the same bytes.
    #[cfg(feature = "markdown")]
    #[test]
    fn dense_commonmark_converts_on_both_transports_without_a_record()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = Directory::new();
        let input = "a".repeat(30_000);
        directory.write("input.md", input.as_bytes());
        let mut session = Session::open();
        let converted: Value = serde_json::from_slice(&session.viewed(
            "regen_convert",
            json!({"from":"commonmark","to":"commonmark","source":{"content":input},"capacity":"large"}),
        ))?;
        let cli = directory.run(
            "normalize",
            &[
                "--format",
                "commonmark",
                "--input",
                "input.md",
                "--output",
                "out",
                "--capacity",
                "large",
            ],
        );
        assert!(
            cli.status.success(),
            "{}",
            String::from_utf8_lossy(&cli.stderr)
        );
        assert_eq!(fs::read_dir(directory.0.join("out"))?.count(), 1);
        assert_eq!(
            converted
                .pointer("/record/output/content")
                .and_then(Value::as_str)
                .map(str::as_bytes),
            Some(directory.read("out/result.md").as_slice())
        );
        assert_eq!(
            converted.pointer("/record/evidence"),
            Some(&json!({"level":"none","origin":"default"}))
        );
        assert!(session.finish().is_empty());
        Ok(())
    }

    /// The arguments with the members of `extra` added.
    fn with(mut arguments: Value, extra: Value) -> Value {
        if let (Some(into), Some(from)) = (arguments.as_object_mut(), extra.as_object()) {
            into.extend(from.clone());
        }
        arguments
    }
    /// RFC 4648 base64 without line breaks, as a resource's blob carries it.
    fn decoded(text: &str) -> Option<Vec<u8>> {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        let (mut buffer, mut bits) = (0u32, 0);
        for byte in text.bytes().filter(|byte| *byte != b'=') {
            let value = ALPHABET.iter().position(|known| *known == byte)?;
            buffer = (buffer << 6) | u32::try_from(value).ok()?;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push(u8::try_from((buffer >> bits) & 0xff).ok()?);
            }
        }
        Some(out)
    }

    /// The companion a call returned as an embedded resource, as bytes.
    #[cfg(all(feature = "toml", feature = "evidence-zip"))]
    fn returned(item: &Value) -> Option<Vec<u8>> {
        let resource = item.get("resource")?;
        match resource.get("text").and_then(Value::as_str) {
            Some(text) => Some(text.as_bytes().to_vec()),
            None => decoded(resource.get("blob")?.as_str()?),
        }
    }
    /// `regen_measure` (also with `inverse`), `regen_measure_set` with a failing member and `regen_trace` at each
    /// level return what the commands deliver: the product, the same bytes at every level and as the command's,
    /// in `structuredContent` and the first text item, and at `summary` and `complete` the companion as an
    /// embedded resource with the bytes the command installs. A level the server's environment selects at start
    /// is the default of a call; the call's own level wins.
    #[cfg(all(feature = "toml", feature = "evidence-zip"))]
    #[test]
    fn the_measuring_tools_return_the_product_and_the_companion_the_commands_deliver()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = Directory::new();
        let fields: Vec<String> = (0..1000).map(|i| format!("\"field_{i:04}\":{i}")).collect();
        let c01 = format!("{{{}}}\n", fields.join(","));
        directory.write("bad.json", b"{\"a\":null}\n");
        let mut session = Session::opened_with(&[], None)?;
        let mut inherited = Session::opened_with(&[], Some("complete"))?;
        for (name, input) in [("small", "{\"port\":8080}\n".to_owned()), ("c01", c01)] {
            directory.write(&format!("{name}.json"), input.as_bytes());
            let source = json!({"content":input});
            let mut products: Vec<Vec<u8>> = Vec::new();
            for level in ["none", "summary", "complete"] {
                let file = match level {
                    "summary" => Some("regen-summary.json"),
                    "complete" => Some("regen-evidence.zip"),
                    _ => None,
                };
                // One measurement with its declared inverse.
                let out = format!("{name}-{level}");
                let cli = directory.run(
                    "measure",
                    &[
                        "--from",
                        "json",
                        "--to",
                        "toml",
                        "--input",
                        &format!("{name}.json"),
                        "--output",
                        &out,
                        "--inverse",
                        "--evidence",
                        level,
                    ],
                );
                assert!(
                    cli.status.success(),
                    "{}",
                    String::from_utf8_lossy(&cli.stderr)
                );
                let (record, error, attachment) = session.answered_with(
                    "regen_measure",
                    json!({"from":"json","to":"toml","source":source,"inverse":true,"evidence":level,"detail":"full"}),
                );
                assert!(
                    !error,
                    "{name} {level}: {}",
                    String::from_utf8_lossy(&record)
                );
                let product = directory.read(&format!("{out}/regen-metrics.json"));
                assert_eq!(
                    record, product,
                    "{name} {level}: the tool returns the installed record"
                );
                products.push(record);
                match (file, attachment) {
                    (None, None) => {}
                    (Some(file), Some(item)) => assert!(
                        returned(&item).ok_or("companion")?
                            == directory.read(&format!("{out}/{file}")),
                        "{name} {level}: the companion is the one the command installs"
                    ),
                    (expected, found) => {
                        return Err(format!("{name} {level}: {expected:?} {found:?}").into());
                    }
                }
                // A set with a failing member: the same set the command installs, and a companion beside it.
                let manifest = format!(
                    "{{\"format\":\"regen.measure-cases/1\",\"title\":\"json to toml\",\"cases\":[{{\"id\":\"good\",\"input\":\"{name}.json\"}},{{\"id\":\"bad\",\"input\":\"bad.json\"}}]}}"
                );
                directory.write("cases.json", manifest.as_bytes());
                let set_out = format!("{name}-set-{level}");
                let cli = directory.run(
                    "measure",
                    &[
                        "--from",
                        "json",
                        "--to",
                        "toml",
                        "--cases",
                        "cases.json",
                        "--output",
                        &set_out,
                        "--evidence",
                        level,
                    ],
                );
                assert!(
                    cli.status.success(),
                    "{}",
                    String::from_utf8_lossy(&cli.stderr)
                );
                let (set, error, attachment) = session.answered_with(
                    "regen_measure_set",
                    json!({"from":"json","to":"toml","title":"json to toml","evidence":level,"detail":"full",
                        "max_result_bytes":8_388_608,
                        "cases":[{"id":"good","source":source},{"id":"bad","source":{"content":"{\"a\":null}\n"}}]}),
                );
                assert!(!error, "{name} {level}: {}", String::from_utf8_lossy(&set));
                let installed: Value = serde_json::from_slice(
                    &directory.read(&format!("{set_out}/regen-metrics-set.json")),
                )?;
                let served: Value = serde_json::from_slice(&set)?;
                // The supplied bytes have the server's names, so the population is compared here and the bytes
                // with a root in `every_member_and_the_trace_record_are_what_the_commands_deliver`.
                assert_eq!(
                    served.pointer("/metrics_set/population"),
                    installed.get("population"),
                    "{name} {level}"
                );
                let ids = |members: Option<&Value>| -> Vec<Value> {
                    members
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter(|member| member.get("record_sha256").is_none_or(Value::is_string))
                        .filter_map(|member| member.get("id").cloned())
                        .collect()
                };
                assert_eq!(
                    ids(served.get("members")),
                    ids(installed.get("members")),
                    "{name} {level}: a result for every measured member"
                );
                assert_eq!(
                    ["failed", "refused", "invalid"]
                        .iter()
                        .filter_map(|outcome| {
                            served.pointer(&format!("/metrics_set/population/{outcome}"))
                        })
                        .filter_map(Value::as_u64)
                        .sum::<u64>(),
                    1
                );
                assert_eq!(file.is_some(), attachment.is_some(), "{name} {level}");
                // A trace: the command's standard output and the tool's record, and the same companion.
                let trace_out = format!("{name}-trace-{level}");
                directory.write(&format!("{trace_out}/.keep"), b"");
                let traced = directory.run(
                    "trace",
                    &[
                        "--from",
                        "json",
                        "--to",
                        "toml",
                        "--input",
                        &format!("{name}.json"),
                        "--evidence",
                        level,
                        "--output",
                        &trace_out,
                    ],
                );
                assert!(
                    traced.status.success(),
                    "{}",
                    String::from_utf8_lossy(&traced.stderr)
                );
                let (trace, error, attachment) = session.answered_with(
                    "regen_trace",
                    // C01's trace is larger than the default reply: the caller raises the bound (a transport limit).
                    json!({"from":"json","to":"toml","source":source,"evidence":level,"detail":"full",
                        "max_result_bytes":8 << 20}),
                );
                assert!(
                    !error,
                    "{name} {level}: {}",
                    String::from_utf8_lossy(&trace.iter().take(300).copied().collect::<Vec<u8>>())
                );
                assert_eq!(traced.stdout.strip_suffix(b"\n"), Some(trace.as_slice()));
                if let (Some(file), Some(item)) = (file, &attachment) {
                    let installed = directory.read(&format!("{trace_out}/{file}"));
                    let opened = regen_core::evidence::read::Archive::open(std::io::Cursor::new(
                        returned(item).ok_or("companion")?,
                    ))
                    .map(|_| ());
                    assert!(
                        file == "regen-summary.json" || opened.is_ok(),
                        "{name} {level}: the record opens"
                    );
                    assert_eq!(
                        returned(item).map(|bytes| !bytes.is_empty()),
                        Some(!installed.is_empty())
                    );
                }
            }
            assert!(
                products.windows(2).all(|pair| pair.first() == pair.last()),
                "{name}: the same product"
            );
            // The environment's level is the default of a call that states none; the call's own level wins.
            let (_, _, attachment) = inherited.answered_with(
                "regen_measure",
                json!({"from":"json","to":"toml","source":source,"detail":"full"}),
            );
            assert!(attachment.is_some_and(
                |item| item.pointer("/resource/mimeType") == Some(&json!("application/zip"))
            ));
            let (_, _, attachment) = inherited.answered_with(
                "regen_trace",
                json!({"from":"json","to":"toml","source":source,"evidence":"none"}),
            );
            assert!(attachment.is_none());
        }
        // The removed selection names the level that replaces it.
        let (refused, error, _) = session.answered_with(
            "regen_measure",
            json!({"from":"json","to":"toml","source":{"content":"{}"},"records":"compact"}),
        );
        assert!(error);
        let refused: Value = serde_json::from_slice(&refused)?;
        assert_eq!(
            refused.get("next").cloned().unwrap_or_default(),
            json!({"action":"replace_option","option":"records","replacement":"evidence complete"})
        );
        Ok(())
    }

    /// `regen_measure_set` returns every measured member's result, byte for byte as the command installs it,
    /// whatever their number (33 here, one of them failing), at each level stated and at `complete` inherited from
    /// the server's environment; a reply bound too small for the set or for an inverse measurement's record is
    /// refused naming the bytes it needs; and a trace's complete record is the bytes the command installs. The
    /// server has the command's directory as its root, so that the calls name the files as the command does.
    #[cfg(all(feature = "toml", feature = "evidence-zip"))]
    #[test]
    fn every_member_and_the_trace_record_are_what_the_commands_deliver()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = Directory::new();
        let mut cases = Vec::new();
        let mut listed = Vec::new();
        for n in 0..33 {
            let content = if n == 7 {
                "{\"a\":null}\n".to_owned()
            } else {
                format!("{{\"value\":{n}}}\n")
            };
            directory.write(&format!("case-{n}.json"), content.as_bytes());
            cases.push(
                json!({"id":format!("case-{n:02}"),"source":{"file":format!("case-{n}.json")}}),
            );
            listed.push(json!({"id":format!("case-{n:02}"),"input":format!("case-{n}.json")}));
        }
        directory.write(
            "cases.json",
            &serde_json::to_vec(
                &json!({"format":"regen.measure-cases/1","title":"json to toml","cases":listed}),
            )?,
        );
        let root = directory.0.to_string_lossy().into_owned();
        let mut session = Session::opened_with(&["--root", &root], None)?;
        let mut inherited = Session::opened_with(&["--root", &root], Some("complete"))?;
        for (level, stated) in [
            ("none", true),
            ("summary", true),
            ("complete", true),
            ("complete", false),
        ] {
            let out = format!("set-{level}-{stated}");
            let cli = directory.run(
                "measure",
                &[
                    "--from",
                    "json",
                    "--to",
                    "toml",
                    "--cases",
                    "cases.json",
                    "--output",
                    &out,
                    "--evidence",
                    level,
                ],
            );
            assert!(
                cli.status.success(),
                "{}",
                String::from_utf8_lossy(&cli.stderr)
            );
            let mut arguments = json!({"from":"json","to":"toml","title":"json to toml","cases":cases,
                "detail":"full","max_result_bytes":8 << 20});
            let (reply, error, attachment) = if stated {
                if let Some(object) = arguments.as_object_mut() {
                    object.insert("evidence".into(), json!(level));
                }
                session.answered_with("regen_measure_set", arguments)
            } else {
                inherited.answered_with("regen_measure_set", arguments)
            };
            assert!(
                !error,
                "{level}: {}",
                String::from_utf8_lossy(&reply.iter().take(300).copied().collect::<Vec<u8>>())
            );
            let reply: Value = serde_json::from_slice(&reply)?;
            assert_eq!(reply.get("format"), Some(&json!("regen.mcp-measure-set/1")));
            assert_eq!(
                reply.get("metrics_set"),
                Some(&serde_json::from_slice::<Value>(
                    &directory.read(&format!("{out}/regen-metrics-set.json"))
                )?)
            );
            let members = reply
                .get("members")
                .and_then(Value::as_array)
                .ok_or("members")?;
            assert_eq!(members.len(), 33, "{level}: every measured member");
            for member in members {
                let id = member.get("id").and_then(Value::as_str).ok_or("id")?;
                let installed = directory.read(&format!("{out}/members/{id}.metrics.json"));
                let served = serde_json::to_vec(member.get("metrics").ok_or("metrics")?)?;
                assert_eq!(served, installed, "{level}: {id}");
                let digest = reply
                    .get("metrics_set")
                    .and_then(|set| set.get("members"))
                    .and_then(Value::as_array)
                    .and_then(|listed| listed.iter().find(|m| m.get("id") == Some(&json!(id))))
                    .and_then(|m| m.get("record_sha256"));
                assert_eq!(
                    digest,
                    Some(&json!(regen_core::sha256(&installed))),
                    "{level}: {id}"
                );
            }
            assert_eq!(attachment.is_some(), level != "none");
        }
        // A reply bound that the set, or an inverse measurement's record with its companion, does not fit.
        for (tool, arguments) in [
            (
                "regen_measure_set",
                json!({"from":"json","to":"toml","cases":cases,"detail":"full","max_result_bytes":4096}),
            ),
            (
                "regen_measure",
                json!({"from":"json","to":"toml","source":{"content":"{\"a\":1}"},"inverse":true,
                "detail":"full","evidence":"complete","max_result_bytes":4096}),
            ),
        ] {
            let (reply, error, attachment) = session.answered_with(tool, arguments);
            assert!(error && attachment.is_none(), "{tool}");
            let refused: Value = serde_json::from_slice(&reply)?;
            assert_eq!(
                refused.pointer("/diagnostics/0/code"),
                Some(&json!("result_limit")),
                "{tool}"
            );
            assert_eq!(
                refused.pointer("/next/action"),
                Some(&json!("raise_limit")),
                "{tool}: {refused}"
            );
            assert!(
                refused
                    .pointer("/next/result_bytes")
                    .and_then(Value::as_u64)
                    .is_some_and(|n| n > 4096)
            );
            if tool == "regen_measure_set" {
                assert_eq!(
                    refused.pointer("/next/command"),
                    Some(&json!("regen measure --cases"))
                );
            }
        }
        // The trace's complete record from the tool is the bytes the command installs for the same input.
        directory.write("one.json", b"{\"a\":1}\n");
        directory.write("kept/.keep", b"");
        let cli = directory.run(
            "trace",
            &[
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "one.json",
                "--evidence",
                "complete",
                "--output",
                "kept",
            ],
        );
        assert!(
            cli.status.success(),
            "{}",
            String::from_utf8_lossy(&cli.stderr)
        );
        let (_, error, attachment) = session.answered_with(
            "regen_trace",
            json!({"from":"json","to":"toml","source":{"file":"one.json"},"evidence":"complete"}),
        );
        assert!(!error);
        assert_eq!(
            attachment.as_ref().and_then(returned),
            Some(directory.read("kept/regen-evidence.zip"))
        );
        Ok(())
    }

    /// `regen_convert` at each level returns what the command installs: the result in `structuredContent` and
    /// the first text item at every level, and beside it, as an embedded resource, the summary's text or the
    /// complete record's base64 with the bytes `regen convert` installs. A level the server's environment
    /// selects at start is the default of a call; the call's own level wins. `max_result_bytes` charges the
    /// result and the encoded companion: a complete record raises the default to 8 MiB, and a smaller explicit
    /// bound names the bytes it would need.
    #[cfg(feature = "toml")]
    #[test]
    fn the_tool_returns_the_companion_the_command_installs()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = Directory::new();
        let fields: Vec<String> = (0..1000).map(|i| format!("\"field_{i:04}\":{i}")).collect();
        let c01 = format!("{{{}}}\n", fields.join(","));
        let mut session = Session::opened_with(&[], None)?;
        let mut inherited = Session::opened_with(&[], Some("complete"))?;
        for (name, input) in [("small", "{\"port\":8080}".to_owned()), ("c01", c01)] {
            directory.write(&format!("{name}.json"), input.as_bytes());
            let arguments = json!({"from":"json","to":"toml","source":{"content":input}});
            for level in ["none", "summary", "complete"] {
                let out = format!("{name}-{level}");
                let cli = directory.run(
                    "convert",
                    &[
                        "--from",
                        "json",
                        "--to",
                        "toml",
                        "--input",
                        &format!("{name}.json"),
                        "--output",
                        &out,
                        "--evidence",
                        level,
                    ],
                );
                assert!(
                    cli.status.success(),
                    "{}",
                    String::from_utf8_lossy(&cli.stderr)
                );
                let (view, error, attachment) = session.answered_with(
                    "regen_convert",
                    with(arguments.clone(), json!({"evidence":level})),
                );
                assert!(!error, "{name} {level}: {}", String::from_utf8_lossy(&view));
                let view: Value = serde_json::from_slice(&view)?;
                assert_eq!(
                    view.pointer("/record/output/content")
                        .and_then(Value::as_str)
                        .map(str::as_bytes),
                    Some(directory.read(&format!("{out}/result.toml")).as_slice()),
                    "{name} {level}"
                );
                let companion = match level {
                    "none" => None,
                    "summary" => Some(("regen-summary.json", "application/json")),
                    _ => Some(("regen-evidence.zip", "application/zip")),
                };
                match (companion, attachment) {
                    (None, None) => assert_eq!(
                        view.pointer("/record/evidence"),
                        Some(&json!({"level":"none","origin":"explicit"}))
                    ),
                    (Some((file, media)), Some(item)) => {
                        let installed = directory.read(&format!("{out}/{file}"));
                        let resource = item.get("resource").ok_or("resource")?;
                        assert_eq!(resource.get("mimeType"), Some(&json!(media)));
                        assert_eq!(
                            resource.get("uri"),
                            Some(&json!(format!("regen:evidence/{file}")))
                        );
                        let returned = match resource.get("text").and_then(Value::as_str) {
                            Some(text) => text.as_bytes().to_vec(),
                            None => {
                                decoded(resource.get("blob").and_then(Value::as_str).ok_or("blob")?)
                                    .ok_or("base64")?
                            }
                        };
                        assert!(
                            returned == installed,
                            "{name} {level}: the companion differs"
                        );
                        assert_eq!(
                            view.pointer("/record/evidence/companion/sha256"),
                            Some(&json!(regen_core::sha256(&installed)))
                        );
                    }
                    (expected, found) => {
                        return Err(format!("{name} {level}: {expected:?} {found:?}").into());
                    }
                }
            }
            // The environment's level is the default of a call that states none.
            let (view, error, attachment) =
                inherited.answered_with("regen_convert", arguments.clone());
            assert!(!error, "{}", String::from_utf8_lossy(&view));
            let view: Value = serde_json::from_slice(&view)?;
            assert_eq!(
                view.pointer("/record/evidence/origin"),
                Some(&json!("environment"))
            );
            assert!(attachment.is_some(), "{name}");
            let (_, _, overridden) = inherited.answered_with(
                "regen_convert",
                with(arguments.clone(), json!({"evidence":"none"})),
            );
            assert!(overridden.is_none(), "{name}");
            // A small explicit bound wins, and names the bytes the result and its record need.
            let refused = session.failure(
                "regen_convert",
                with(
                    arguments.clone(),
                    json!({"evidence":"complete","max_result_bytes":1024}),
                ),
            );
            assert_eq!(refused.pointer("/next/action"), Some(&json!("raise_limit")));
            let required = refused
                .pointer("/next/result_bytes")
                .and_then(Value::as_u64)
                .ok_or("bytes")?;
            assert!(required > 1024);
            let (view, error, _) = session.answered_with(
                "regen_convert",
                with(
                    arguments,
                    json!({"evidence":"complete","detail":"full","max_result_bytes":required}),
                ),
            );
            assert!(
                !error,
                "{name}: the stated bytes fit: {}",
                String::from_utf8_lossy(&view)
            );
        }
        assert!(session.finish().is_empty() && inherited.finish().is_empty());
        Ok(())
    }

    /// A complete record the tool returns is built without a file of the caller's, and nothing of it stays in the
    /// server's temporary directory: after a call that returns it, and after one refused at its size.
    #[test]
    fn a_complete_record_leaves_nothing_in_the_temporary_directory()
    -> Result<(), Box<dyn std::error::Error>> {
        let temporary = Directory::new();
        let mut session = Session::opened_in(&[], None, Some(&temporary.0))?;
        let arguments = json!({"from":"json","to":"json","source":{"content":"{\"port\":8080}\n"},"evidence":"complete"});
        let entries = || -> std::io::Result<usize> { Ok(fs::read_dir(&temporary.0)?.count()) };
        let (_, error, attachment) = session.answered_with("regen_convert", arguments.clone());
        assert!(!error && attachment.is_some());
        assert_eq!(entries()?, 0, "after a complete record was returned");
        let (_, refused, _) = session.answered_with(
            "regen_convert",
            with(arguments, json!({"max_result_bytes":1024})),
        );
        assert!(refused);
        assert_eq!(
            entries()?,
            0,
            "after a complete record was refused at its size"
        );
        assert!(session.finish().is_empty());
        assert_eq!(entries()?, 0, "after the server ended");
        Ok(())
    }

    /// The server side of the same exchange, driven with JSON lines.
    struct Session {
        connection: Connection,
        next: u64,
    }
    impl Session {
        fn start() -> Self {
            let mut command = Command::new(crate::testing::binary());
            command.arg("mcp").stderr(Stdio::piped());
            Self {
                connection: Connection::child(&mut command).unwrap(),
                next: 0,
            }
        }
        fn started_in(
            options: &[&str],
            evidence: Option<&str>,
            temporary: Option<&std::path::Path>,
        ) -> std::io::Result<Self> {
            let connection = if evidence.is_none() && temporary.is_none() {
                let root = match options {
                    [] => None,
                    ["--root", path] => Some(std::path::Path::new(path)),
                    _ => return Err(std::io::Error::other("unexpected MCP options")),
                };
                Connection::open(root, true)?
            } else {
                let mut command = Command::new(crate::testing::binary());
                if let Some(directory) = temporary {
                    command.env("TMPDIR", directory);
                }
                command.env_remove("REGEN_EVIDENCE");
                if let Some(level) = evidence {
                    command.env("REGEN_EVIDENCE", level);
                }
                Connection::child(command.arg("mcp").args(options).stderr(Stdio::piped()))?
            };
            Ok(Self {
                connection,
                next: 0,
            })
        }
        fn open() -> Self {
            Self::opened(&[])
        }
        /// A server its operator started with a root.
        fn rooted(directory: &Directory) -> Self {
            Self::opened(&["--root", directory.0.to_str().unwrap()])
        }
        fn opened(options: &[&str]) -> Self {
            Self::opened_with(options, None).unwrap()
        }
        /// [`Session::opened`] with `REGEN_EVIDENCE` as `evidence` states it.
        fn opened_with(options: &[&str], evidence: Option<&str>) -> std::io::Result<Self> {
            Self::opened_in(options, evidence, None)
        }
        fn opened_in(
            options: &[&str],
            evidence: Option<&str>,
            temporary: Option<&std::path::Path>,
        ) -> std::io::Result<Self> {
            let mut session = Self::started_in(options, evidence, temporary)?;
            let answer = session.request("initialize", json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"regen-tests","version":"0"}}));
            assert_eq!(
                answer.pointer("/result/protocolVersion"),
                Some(&json!("2025-11-25"))
            );
            session.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
            Ok(session)
        }
        fn raw(&mut self, line: &[u8]) {
            let input = self.connection.input.as_mut().unwrap();
            input.write_all(line).unwrap();
            input.write_all(b"\n").unwrap();
            input.flush().unwrap();
        }
        fn send(&mut self, message: &Value) {
            self.raw(&serde_json::to_vec(message).unwrap());
        }
        fn line(&mut self) -> String {
            let mut line = String::new();
            assert!(
                self.connection.output.read_line(&mut line).unwrap() > 0,
                "the server closed its output"
            );
            assert_eq!(line.pop(), Some('\n'));
            line
        }
        fn answer(&mut self) -> Value {
            serde_json::from_str(&self.line()).unwrap()
        }
        fn request(&mut self, method: &str, params: Value) -> Value {
            self.next += 1;
            self.send(&json!({"jsonrpc":"2.0","id":self.next,"method":method,"params":params}));
            let answer = self.answer();
            assert_eq!(
                (&answer["jsonrpc"], &answer["id"]),
                (&json!("2.0"), &json!(self.next))
            );
            answer
        }
        /// The server still answers: whatever came before did not stop it.
        fn responsive(&mut self) {
            assert_eq!(self.request("ping", json!({}))["result"], json!({}));
        }
        /// Call a tool and return the raw response line.
        fn call(&mut self, tool: &str, arguments: Value) -> String {
            self.next += 1;
            self.send(&json!({"jsonrpc":"2.0","id":self.next,"method":"tools/call","params":{"name":tool,"arguments":arguments}}));
            self.line()
        }
        /// What a call returns with the resource that may follow the text copy: a conversion's companion.
        fn answered_with(
            &mut self,
            tool: &str,
            arguments: Value,
        ) -> (Vec<u8>, bool, Option<Value>) {
            let line = self.call(tool, arguments);
            let answer: Value = serde_json::from_str(&line).unwrap_or_default();
            let content = answer
                .pointer("/result/content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let text = content
                .first()
                .filter(|item| item.get("type") == Some(&json!("text")))
                .and_then(|item| item.get("text"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                !text.is_empty() && content.len() <= 2,
                "{}",
                line.get(..line.len().min(400)).unwrap_or_default()
            );
            (
                text.as_bytes().to_vec(),
                answer.pointer("/result/isError") == Some(&json!(true)),
                content.get(1).cloned(),
            )
        }
        /// What a call returns, as the tool sent it: the text copy, which the structured content repeats byte for byte, and whether it is an error.
        fn answered(&mut self, tool: &str, arguments: Value) -> (Vec<u8>, bool) {
            let line = self.call(tool, arguments);
            let answer: Value = serde_json::from_str(&line).unwrap();
            let result = &answer["result"];
            assert_eq!(
                (
                    result["content"].as_array().map(Vec::len),
                    &result["content"][0]["type"]
                ),
                (Some(1), &json!("text")),
                "{}",
                &line[..line.len().min(400)]
            );
            let (record, error) = (
                result["content"][0]["text"].as_str().unwrap(),
                result["isError"].as_bool().unwrap(),
            );
            assert!(
                line.ends_with(&format!(
                    "\"structuredContent\":{record},\"isError\":{error}}}}}"
                )),
                "the structured content is the record's own bytes"
            );
            assert_eq!(
                result["structuredContent"],
                serde_json::from_str::<Value>(record).unwrap()
            );
            (record.as_bytes().to_vec(), error)
        }
        /// A successful call in the view the arguments ask for; the summary where they ask for none.
        fn viewed(&mut self, tool: &str, arguments: Value) -> Vec<u8> {
            let (record, error) = self.answered(tool, arguments);
            assert!(!error, "{}", &text(&record)[..record.len().min(400)]);
            record
        }
        /// The full record a successful call returns: what the command writes.
        /// A set's record is the set in the reply, byte for byte; `regen.mcp-measure-set/1` around it is held by
        /// `every_member_and_the_trace_record_are_what_the_commands_deliver`.
        fn record(&mut self, tool: &str, arguments: Value) -> Vec<u8> {
            let record = self.viewed(tool, whole(tool, arguments));
            if tool == "regen_measure_set" {
                set_of(&record)
            } else {
                record
            }
        }
        /// The failure document of a refused call: the command's, with what to do next from the closed list.
        fn failure(&mut self, tool: &str, arguments: Value) -> Value {
            let (record, error) = self.answered(tool, whole(tool, arguments));
            let document: Value = serde_json::from_slice(&record).unwrap();
            assert!(
                error
                    && document["diagnostics"][0]["code"].is_string()
                    && document["diagnostics"][0]["message"].is_string(),
                "{}",
                &text(&record)[..record.len().min(400)]
            );
            assert!(
                [
                    "fix_input",
                    "replace_option",
                    "fix_mapping",
                    "fix_report",
                    "raise_limit",
                    "supply_artifact",
                    "select_less",
                    "use_cli",
                    "needs_feature",
                    "needs_operator",
                    "retry_later",
                    "report"
                ]
                .contains(&document["next"]["action"].as_str().unwrap()),
                "{}",
                document["next"]
            );
            // What the server refuses itself (arguments outside a contract, a transport limit, a view) names places, never what the
            // caller wrote there. A refusal of the command is the command's document, with the messages its diagnostics have.
            for secret in ["PRIVATE", "passwd", "example.invalid"] {
                assert!(
                    !text(&record).contains(secret),
                    "the refusal repeats its input"
                );
            }
            document
        }
        /// The code and disposition of a refused call: the provider's own code for the cause where it reported one.
        fn refused(&mut self, tool: &str, arguments: Value) -> (String, String) {
            let document = self.failure(tool, arguments);
            let size = document.get("disposition") == Some(&json!("limit_exceeded"))
                && cause(&document) != "busy";
            assert_eq!(
                document.to_string().matches(GUIDE).count(),
                usize::from(size),
                "{tool}: {}",
                cause(&document)
            );
            (
                cause(&document).to_owned(),
                document["disposition"].as_str().unwrap().to_owned(),
            )
        }
        /// End the input; the remaining output lines and whether the server left cleanly.
        fn finish(mut self) -> Vec<Value> {
            let rest = self.connection.finish().unwrap();
            rest.lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        }
    }
    fn refusal(code: &str, disposition: &str) -> (String, String) {
        (code.to_owned(), disposition.to_owned())
    }
    #[cfg(all(feature = "yaml", feature = "jsonl"))]
    #[test]
    fn chain_evidence_environment_can_be_overridden_only_with_none()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut session = Session::opened_with(&[], Some("summary"))?;
        let args = json!({"from":"yaml","to":"jsonl","via":"auto","source":{"content":"[1]"}});
        let refusal = session.failure("regen_convert", args.clone());
        assert_eq!(cause(&refusal), "chain_evidence");
        assert!(refusal.to_string().contains("trace --steps"));
        let response = session.record("regen_convert", with(args, json!({"evidence":"none"})));
        let record: Value = serde_json::from_slice(&response)?;
        assert_eq!(record.pointer("/output/content"), Some(&json!("1\n")));
        assert_eq!(record.pointer("/evidence/level"), Some(&json!("none")));
        assert!(session.finish().is_empty());
        Ok(())
    }

    /// The arguments with the full record asked for and the result bound lifted, where the caller did not say.
    fn whole(tool: &str, mut arguments: Value) -> Value {
        if !matches!(
            tool,
            "regen_model"
                | "regen_map"
                | "regen_requirement_set"
                | "regen_source_index"
                | "regen_workload"
                | "regen_edit"
        ) && arguments.get("detail").is_none()
            && arguments.get("select").is_none()
        {
            arguments["detail"] = json!("full");
        }
        if arguments.get("max_result_bytes").is_none() {
            arguments["max_result_bytes"] = json!(8 << 20);
        }
        arguments
    }
    fn cause(document: &Value) -> &str {
        document["provider_diagnostics"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|record| record["diagnostics"].as_array().into_iter().flatten())
            .find(|diagnostic| diagnostic["severity"] == "error")
            .and_then(|diagnostic| diagnostic["code"].as_str())
            .or(document["diagnostics"][0]["code"].as_str())
            .unwrap()
    }
    fn content(bytes: &[u8]) -> Value {
        json!({"content":text(bytes)})
    }
    /// The set in a `regen_measure_set` reply, the bytes between the envelope's prefix and its members.
    fn set_of(reply: &[u8]) -> Vec<u8> {
        let prefix = br#"{"format":"regen.mcp-measure-set/1","metrics_set":"#;
        let rest = reply.strip_prefix(prefix.as_slice()).unwrap_or_default();
        let mut values = serde_json::Deserializer::from_slice(rest).into_iter::<Value>();
        let _ = values.next();
        rest.get(..values.byte_offset())
            .unwrap_or_default()
            .to_vec()
    }
    fn metrics_schema() -> Value {
        serde_json::from_slice(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES).unwrap()
    }
    fn trace_schema() -> Value {
        serde_json::from_slice(regen_core::ELEMENT_TRACE_SCHEMA_BYTES).unwrap()
    }
    fn holds(record: &[u8]) -> Value {
        let record: Value = serde_json::from_slice(record).unwrap();
        check::conforms(&metrics_schema(), &record).unwrap();
        check::metrics_document_holds(&record).unwrap();
        record
    }
    fn traced(record: &[u8]) -> Value {
        let trace: Value = serde_json::from_slice(record).unwrap();
        check::conforms(&trace_schema(), &trace).unwrap();
        check::trace_holds(&trace).unwrap();
        trace
    }
    /// The landing example: the original JSON, its formatted form as the CLI writes it, and a JSON with a null.
    fn landing(directory: &Directory) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let (input, null) = (
            file("examples/documentation/showcase/deployment.json"),
            file("examples/transformations/inputs/null.json"),
        );
        directory.write("input.json", &input);
        directory.write("null.json", &null);
        directory.measure(&[
            "--from",
            "json",
            "--to",
            "json",
            "--input",
            "input.json",
            "--output",
            "format",
        ]);
        (input, directory.read("format/result.json"), null)
    }

    #[test]
    fn inline_surgical_edits_keep_openings_explicit() -> Result<(), Box<dyn std::error::Error>> {
        let mut session = Session::open();
        let patch =
            json!({"format":"regen.edit-patch/1","operations":[{"op":"redact","pointer":"/name"}]});
        let source = r#"{ "name": "local secret", "n": 1 }"#;
        let mut request = json!({"format":"json","input":source,"patch":patch.to_string(),"salt_seed":"53".repeat(32),"hide_original_digest":true});
        assert_eq!(
            session.failure("regen_edit", request.clone())["diagnostics"][0]["code"],
            "openings_path_required"
        );
        request["return_openings"] = json!(true);
        let result: Value = serde_json::from_slice(&session.record("regen_edit", request))?;
        let trace = result["trace"].to_string();
        assert!(!trace.contains("local secret"));
        let public: Value = serde_json::from_slice(&session.record(
            "regen_edit",
            json!({"mode":"verify","trace":trace,"edited":result["edited"]}),
        ))?;
        assert_eq!(public["withheld_hunks"], 1);
        let directory = Directory::new();
        directory.write("trace.json", trace.as_bytes());
        let edited = result
            .get("edited")
            .and_then(Value::as_str)
            .ok_or("edited")?;
        directory.write("edited", edited.as_bytes());
        let openings = result.get("openings").ok_or("openings")?.to_string();
        directory.write("openings", openings.as_bytes());
        let disclosure = result.get("disclosure").ok_or("disclosure")?;
        let canonical = disclosure.to_string();
        assert_eq!(
            result
                .pointer("/openings/wire_openings/disclosure/sha256")
                .ok_or("digest")?,
            &format!("sha256:{}", regen_core::sha256(canonical.as_bytes()))
        );
        let mut reordered = disclosure.as_object().ok_or("object")?.clone();
        let first = reordered.shift_remove("format").ok_or("format")?;
        reordered.insert("format".into(), first);
        let pretty = serde_json::to_string_pretty(disclosure)?;
        let reordered = Value::Object(reordered);
        let reordered = reordered.to_string();
        assert_eq!(reordered.len(), canonical.len());
        assert_ne!(reordered, canonical);
        for mode in ["verify", "reverse"] {
            let mut args = vec![
                mode,
                "--trace",
                "trace.json",
                "--openings",
                "openings",
                "--json",
            ];
            let mut call = json!({"mode":mode,"trace":trace,"openings":openings});
            let arguments = call.as_object_mut().ok_or("call")?;
            if mode == "verify" {
                args.extend(["--edited", "edited"]);
                arguments.insert("edited".into(), json!(edited));
            } else {
                args.extend(["--input", "edited", "--output", "restored"]);
                arguments.insert("input".into(), json!(edited));
            }
            directory.write("disclosure.json", canonical.as_bytes());
            arguments.insert("disclosure".into(), json!(canonical));
            let cli = directory.run("edit", &args);
            assert!(cli.status.success(), "{cli:?}");
            let record: Value =
                serde_json::from_slice(&session.record("regen_edit", call.clone()))?;
            if mode == "verify" {
                assert_eq!(record, serde_json::from_slice::<Value>(&cli.stdout)?);
                assert_eq!(record.get("reversal_checked").ok_or("reversal")?, true);
            } else {
                assert_eq!(record.get("restored").ok_or("restored")?, source);
                assert_eq!(directory.read("restored/edited"), source.as_bytes());
            }
            for changed in [Some(&pretty), Some(&reordered), None] {
                if let Some(raw) = changed {
                    directory.write("disclosure.json", raw.as_bytes());
                    call.as_object_mut()
                        .ok_or("call")?
                        .insert("disclosure".into(), json!(raw));
                } else {
                    fs::remove_file(directory.0.join("disclosure.json"))?;
                    call.as_object_mut().ok_or("call")?.remove("disclosure");
                }
                let cli = directory.run("edit", &args);
                assert_eq!(cli.status.code(), Some(1));
                let refused: Value = serde_json::from_slice(&cli.stdout)?;
                let error = session.failure("regen_edit", call.clone());
                assert_eq!(
                    error.pointer("/diagnostics/0/code").ok_or("code")?,
                    "edit_mismatch"
                );
                assert_eq!(error.get("diagnostics"), refused.get("diagnostics"));
            }
        }
        Ok(())
    }

    #[test]
    fn the_lifecycle_and_the_tool_list() {
        let mut session = Session::start();
        // Before initialize: a ping is answered, a tool request is refused, and a method of a later revision is unknown,
        // which is how a client that probes with it learns to initialize.
        session.responsive();
        assert_eq!(
            session.request("tools/list", json!({}))["error"]["code"],
            -32600
        );
        assert_eq!(
            session.request("server/discover", json!({}))["error"]["code"],
            -32602
        );
        assert_eq!(
            session.request("resources/list", json!({}))["error"]["code"],
            -32601
        );
        assert_eq!(
            session.request("initialize", json!({"capabilities":{}}))["error"]["code"],
            -32602
        );
        // The handshake belongs to the earlier revisions: a client that names another in it is answered with the newest of them.
        let answer = session.request("initialize", json!({"protocolVersion":"2026-07-28","capabilities":{},"clientInfo":{"name":"regen-tests","version":"0"}}));
        assert_eq!(
            answer["result"],
            json!({"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"regen","title":"ReGen","version":env!("CARGO_PKG_VERSION")},"instructions":answer["result"]["instructions"]})
        );
        assert!(
            answer["result"]["instructions"]
                .as_str()
                .unwrap()
                .contains("not qualification, domain acceptance or permission to publish")
        );
        session.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        // A second initialize is refused and changes nothing.
        let again = session.request("initialize", json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"regen-tests","version":"0"}}));
        assert_eq!(
            (
                again["error"]["code"].as_i64(),
                again["error"]["message"].as_str()
            ),
            (Some(-32600), Some("already initialized"))
        );
        assert_eq!(
            session.request("tools/list", json!({"cursor":"next"}))["error"]["code"],
            -32602
        );
        let listed = session.request("tools/list", json!({}));
        let tools = listed["result"]["tools"].as_array().unwrap();
        assert_eq!(
            tools
                .iter()
                .map(|tool| tool["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            TOOLS
        );
        fn members(schema: &Value, found: &mut Vec<String>) {
            for (name, property) in schema["properties"].as_object().into_iter().flatten() {
                found.push(name.clone());
                members(property, found);
            }
            for definition in schema["$defs"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(_, definition)| definition)
            {
                members(definition, found);
            }
            if schema.get("items").is_some() {
                members(&schema["items"], found);
            }
        }
        assert!(
            serde_json::to_vec(&listed["result"]).unwrap().len() <= 20 << 10,
            "the tool list keeps its budget"
        );
        for tool in tools {
            // The input contract is unchanged; conversion also advertises the non-default format names.
            assert_eq!(
                tool["annotations"],
                json!({"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false})
            );
            let mut contract: Value = serde_json::from_slice(&file(&format!(
                "crates/regen-cli/contracts/mcp/{}.schema.json",
                tool["name"].as_str().unwrap().replace('_', "-")
            )))
            .unwrap();
            let mut served = tool["inputSchema"].clone();
            for member in ["title", "description"] {
                served[member] = tool[member].clone();
            }
            if tool.get("name") == Some(&json!("regen_convert"))
                && let Some(Value::String(description)) = served.get_mut("description")
            {
                let (authored, additions) = description
                    .split_once("\nFormats enabled by features: ")
                    .unwrap_or_default();
                // The exact list of each build: the SQL dump formats only where they are compiled in.
                assert_eq!(
                    additions,
                    if cfg!(feature = "sql") {
                        "csv, tsv, asciidoc, rst, html, xml, sql-pg, sql-sqlite, xhtml, reqif, rst-needs, needs-json, sysml, sysml-json, compose, quadlet, k8s, pod, nixos, ansible, terraform, puppet, chef, salt, inventory, packet, binder, plan, add-bundle, record, policy, test-discovery, assurance-case, examination"
                    } else {
                        "csv, tsv, asciidoc, rst, html, xml, xhtml, reqif, rst-needs, needs-json, sysml, sysml-json, compose, quadlet, k8s, pod, nixos, ansible, terraform, puppet, chef, salt, inventory, packet, binder, plan, add-bundle, record, policy, test-discovery, assurance-case, examination"
                    }
                );
                let formats = session.record("regen_capabilities", json!({"select":["formats"]}));
                let formats: Value = serde_json::from_slice(&formats).unwrap_or_default();
                assert!(additions.split(", ").all(|name| {
                    formats
                        .pointer("/selected/formats")
                        .and_then(Value::as_array)
                        .is_some_and(|rows| {
                            rows.iter()
                                .any(|row| row.get("name").and_then(Value::as_str) == Some(name))
                        })
                }));
                description.truncate(authored.len());
            }
            for member in ["$id", "$schema"] {
                assert!(contract.as_object_mut().unwrap().remove(member).is_some());
            }
            assert!(
                tool["outputSchema"]["properties"]["format"]["enum"]
                    .as_array()
                    .is_some_and(|formats| !formats.is_empty()),
                "{}",
                tool["name"]
            );
            // A build with the SQL dump formats adds their members to the authored contract;
            // the default build serves the contract exactly as authored.
            #[cfg(feature = "sql")]
            if tool.get("name") == Some(&json!("regen_convert")) {
                if let Some(properties) = contract
                    .pointer_mut("/properties")
                    .and_then(Value::as_object_mut)
                {
                    properties.insert("strict".to_owned(), json!({"type":"boolean"}));
                }
                if let Some(select) = contract
                    .pointer_mut("/properties/select/items/enum")
                    .and_then(Value::as_array_mut)
                {
                    select.insert(1, json!("sql"));
                }
            }
            assert_eq!(served, contract, "{}", tool["name"]);
            assert_eq!(
                (&served["type"], &served["additionalProperties"]),
                (&json!("object"), &json!(false))
            );
            // No member takes a path, a URL, a command, an executable-adapter registration or an output location.
            let mut names = Vec::new();
            members(&served, &mut names);
            if cfg!(feature = "sql") && tool.get("name") == Some(&json!("regen_convert")) {
                names.retain(|name| name != "strict");
            }
            if tool["name"] == "regen_workload" {
                names.retain(|name| {
                    ![
                        "public_data",
                        "ack_projection_only",
                        "allow_loss",
                        "include_trace",
                        "input",
                        "stack",
                        "launch",
                        "plan",
                        "rollout",
                        "observations",
                    ]
                    .contains(&name.as_str())
                });
            }
            if tool["name"] == "regen_edit" {
                names.retain(|name| {
                    ![
                        "mode",
                        "input",
                        "patch",
                        "edited",
                        "original",
                        "openings",
                        "disclosure",
                        "predecessor_trace",
                        "salt_seed",
                        "allow_withheld",
                        "canonical",
                        "hide_original_digest",
                        "return_openings",
                        "all_hunks",
                        "pointers",
                    ]
                    .contains(&name.as_str())
                });
            }
            if tool["name"] == "regen_map" {
                // Bindings supply bytes under a logical URI; no URI is fetched.
                names.retain(|name| {
                    ![
                        "sources",
                        "uri",
                        "artifact",
                        "limits",
                        "mapping_bytes",
                        "report_bytes",
                        "output_bytes",
                        "steps",
                        "rows",
                        "work",
                    ]
                    .contains(&name.as_str())
                });
            }
            // What a supplied pair adds is supplied bytes too: element lists, the candidate's table, trace and reconstruction.
            assert!(
                names.iter().all(|name| [
                    "from",
                    "to",
                    "via",
                    "format",
                    "source",
                    "candidate",
                    "reference",
                    "reference_origin",
                    "source_model",
                    "target_model",
                    "inverse",
                    "trace",
                    "max_elements",
                    "steps",
                    "cases",
                    "title",
                    "emit",
                    "key",
                    "property",
                    "expect_population",
                    "id",
                    "label",
                    "expect",
                    "outcome",
                    "code",
                    "hold",
                    "content",
                    "content_base64",
                    "sha256",
                    "elements",
                    "source_elements",
                    "candidate_elements",
                    "rules",
                    "rule_trace",
                    "inverse_candidate",
                    // The resources of a requirements format are supplied bytes too; the rest selects a capacity and a view.
                    "needs_config",
                    "mapping",
                    "loss",
                    "capacity",
                    "conversion",
                    "evidence",
                    "mode",
                    "records",
                    "detail",
                    "select",
                    "max_result_bytes"
                ]
                .contains(&name.as_str())),
                "{names:?}"
            );
        }
        // A client that asks for the other served revision gets it.
        let mut older = Session::start();
        assert_eq!(older.request("initialize", json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"regen-tests","version":"0"}}))["result"]["protocolVersion"], "2025-06-18");
        assert!(older.finish().is_empty() && session.finish().is_empty());
    }

    #[test]
    fn each_tool_returns_the_record_its_command_writes() {
        let (directory, mut session) = (Directory::new(), Session::open());
        let (input, formatted, null) = landing(&directory);
        let (from, to) = ("json", "toml");

        // regen_rules: every table, one conversion, and a supplied candidate with and without a conflict.
        assert_eq!(
            session.record("regen_rules", json!({})),
            directory.printed("rules", &[])
        );
        let one = session.record("regen_rules", json!({"from":from,"to":to}));
        assert_eq!(
            one,
            directory.printed("rules", &["--from", from, "--to", to])
        );
        let mut table =
            serde_json::from_slice::<Value>(&one).unwrap()["tables"][0]["table"].clone();
        for conflicting in [false, true] {
            if conflicting {
                let rules = table["rules"].as_array_mut().unwrap();
                rules.push(rules[5].clone());
            }
            let candidate = serde_json::to_vec(&table).unwrap();
            directory.write("candidate", &candidate);
            // The command prints the analysis of a conflicting table and exits 2; the tool returns the same record as an error.
            let (checked, error) = session.answered("regen_rules", whole("regen_rules", json!({"candidate":{"content_base64":base64(&candidate),"sha256":regen_core::sha256(&candidate)}})));
            assert_eq!(
                (checked.as_slice(), error),
                (
                    directory
                        .printed("rules", &["--check", "candidate"])
                        .as_slice(),
                    conflicting
                )
            );
            assert_eq!(
                serde_json::from_slice::<Value>(&checked).unwrap()["accepted"],
                !conflicting
            );
        }
        // regen_model.
        assert_eq!(
            session.record("regen_model", json!({"format":"toml"})),
            directory.printed("model", &["--format", "toml"])
        );

        // regen_measure, the compiled conversion with its declared inverse.
        directory.measure(&[
            "--from",
            from,
            "--to",
            to,
            "--input",
            "format/result.json",
            "--output",
            "run",
            "--inverse",
            "--trace",
        ]);
        let run = session.record(
            "regen_measure",
            json!({"from":from,"to":to,"source":content(&formatted),"inverse":true}),
        );
        directory.measure(&[
            "--from",
            from,
            "--to",
            to,
            "--input",
            "format/result.json",
            "--output",
            "plain",
            "--inverse",
        ]);
        assert_eq!(run, directory.read("plain/regen-metrics.json"));
        assert!(
            holds(&run).get("implementation").is_none(),
            "a 2.1 product names no executable: that is the run's metadata"
        );
        // With the trace: both records, each byte for byte, in one result.
        let both = session.record(
            "regen_measure",
            json!({"from":from,"to":to,"source":content(&formatted),"inverse":true,"trace":true}),
        );
        assert_eq!(
            text(&both),
            format!(
                "{{\"format\":\"regen.mcp-measure/1\",\"metrics\":{},\"trace\":{}}}",
                text(&directory.read("run/regen-metrics.json")),
                text(&directory.read("run/regen-trace.json"))
            )
        );
        // Pair mode with a reference: a supplied output that changes a value and drops a member, against the product's own output as an engine's.
        let output = directory.read("run/result.toml");
        let changed = text(&output)
            .replace("8443", "8444")
            .replace("\"enabled\" = false\n", "");
        directory.write("changed.toml", changed.as_bytes());
        directory.write("reference", &output);
        directory.measure(&[
            "--from",
            from,
            "--to",
            to,
            "--input",
            "format/result.json",
            "--candidate",
            "changed.toml",
            "--reference",
            "reference",
            "--reference-origin",
            "engine:tomlkit 0.13",
            "--output",
            "pair",
        ]);
        let pair = session.record("regen_measure", json!({"from":from,"to":to,"source":{"content":text(&formatted),"sha256":regen_core::sha256(&formatted)},"candidate":content(changed.as_bytes()),
            "reference":{"content_base64":base64(&output)},"reference_origin":"engine:tomlkit 0.13"}));
        assert_eq!(pair, directory.read("pair/regen-metrics.json"));
        let record = holds(&pair);
        let share = |id: &str| {
            let metric = named(&record["metrics"], "id", id);
            (
                metric["value"].as_u64().unwrap(),
                metric["of"].as_u64().unwrap(),
            )
        };
        assert_eq!(
            (
                share("coverage.scalars"),
                share("fidelity.value"),
                share("agreement.elements").1,
                &record["implementation"],
                &record["reference"]["kind"]
            ),
            ((11, 12), (22, 23), 32, &Value::Null, &json!("engine"))
        );
        assert!(share("agreement.elements").0 < 32 && share("agreement.bytes") == (0, 1));
        // Basis, scope and who checked travel with every number.
        assert!(record["metrics"].as_array().unwrap().iter().all(|metric| {
            ["basis", "scope", "checked_by"]
                .iter()
                .all(|member| metric[*member].is_string())
        }));
        // A refused input has one mapping in both frontends: the command's failure document, which carries the record of the stop.
        let refused = directory.run(
            "measure",
            &[
                "--from",
                from,
                "--to",
                to,
                "--input",
                "null.json",
                "--output",
                "refused",
                "--json",
            ],
        );
        assert_eq!(refused.status.code(), Some(3));
        let (stopped, error) = session.answered(
            "regen_measure",
            json!({"from":from,"to":to,"source":content(&null)}),
        );
        assert_eq!(
            (text(&stopped), error),
            (text(&refused.stdout).trim_end_matches('\n'), true)
        );
        let document: Value = serde_json::from_slice(&stopped).unwrap();
        assert_eq!(
            (
                cause(&document),
                &document["next"],
                &document["provider_diagnostics"][0]["diagnostics"][0]["spans"][0]["start"]
            ),
            ("json_toml_null", &json!({"action":"fix_input"}), &json!(11))
        );
        let record = holds(&serde_json::to_vec(&document["metrics"]).unwrap());
        assert_eq!(
            (
                record["disposition"].as_str(),
                named(&record["metrics"], "id", "refusal.declared")["value"].as_u64(),
                named(&record["metrics"], "id", "exercise.rules")["value"].as_u64()
            ),
            (Some("unsupported"), Some(1), Some(1))
        );

        // regen_measure_set: the frozen population of the W0 fixture, then a population with a missing case and a reference.
        let expected: Value = serde_json::from_slice(&file(
            "crates/regen-core/contracts/fixtures/measure/example.cases.metrics-set.json",
        ))
        .unwrap();
        let population = expected["population"]["manifest_sha256"].as_str().unwrap();
        directory.write("cases/convert/input", &formatted);
        directory.write("cases/refuse-null/input", &null);
        directory.write("cases/agreed/input", &formatted);
        directory.write("cases/agreed/reference", &output);
        directory.write("cases.json", br#"{"format":"regen.measure-cases/1","title":"JSON to TOML: one accepted input, one refused","cases":[
            {"id":"convert","label":"Convert","input":"cases/convert/input","expect":{"outcome":"completed"}},
            {"id":"refuse-null","label":"Refuse null","input":"cases/refuse-null/input","expect":{"outcome":"refused","code":"json_toml_null"}}]}"#);
        directory.measure(&[
            "--from",
            from,
            "--to",
            to,
            "--cases",
            "cases.json",
            "--output",
            "set",
            "--inverse",
            "--expect-population",
            population,
        ]);
        let set = session.record("regen_measure_set", json!({"from":from,"to":to,"title":"JSON to TOML: one accepted input, one refused","inverse":true,"expect_population":population,"cases":[
            {"id":"convert","label":"Convert","source":content(&formatted),"expect":{"outcome":"completed"}},
            {"id":"refuse-null","label":"Refuse null","source":content(&null),"expect":{"outcome":"refused","code":"json_toml_null"}}]}));
        assert_eq!(set, directory.read("set/regen-metrics-set.json"));
        assert_eq!(holds(&set)["population"], expected["population"]);
        directory.write("more.json", br#"{"format":"regen.measure-cases/1","title":"json to toml","reference_origin":"suite:landing","cases":[
            {"id":"agreed","input":"cases/agreed/input","reference":"cases/agreed/reference","expect":{"outcome":"completed"}},
            {"id":"gone","input":"cases/gone/input","expect":{"outcome":"completed"}},{"id":"held","input":"cases/held/input","hold":"expectation under review"}]}"#);
        directory.write("cases/held/input", &null);
        let cli = directory.run(
            "measure",
            &[
                "--from",
                from,
                "--to",
                to,
                "--cases",
                "more.json",
                "--output",
                "more",
                "--json",
            ],
        );
        assert_eq!(cli.status.code(), Some(4), "{}", text(&cli.stderr));
        let arguments = json!({"from":from,"to":to,"reference_origin":"suite:landing","cases":[
            {"id":"agreed","source":content(&formatted),"reference":content(&output),"expect":{"outcome":"completed"}},{"id":"gone","expect":{"outcome":"completed"}},{"id":"held","source":content(&null),"hold":"expectation under review"}]});
        let (reply, error) =
            session.answered("regen_measure_set", whole("regen_measure_set", arguments));
        assert!(error, "a missing case sets isError");
        let more = set_of(&reply);
        assert_eq!(more, directory.read("more/regen-metrics-set.json"));
        // Missing and held cases stay in the denominator.
        let record = holds(&more);
        let share = |id: &str| {
            let metric = named(&record["metrics"], "id", id);
            (
                metric["value"].as_u64().unwrap(),
                metric["of"].as_u64().unwrap(),
            )
        };
        assert_eq!(
            (
                share("acceptance.inputs"),
                share("refusal.expected"),
                record["population"]["missing"].as_u64(),
                record["population"]["held"].as_u64(),
                &record["reference"]["kind"]
            ),
            ((1, 3), (1, 2), Some(1), Some(1), &json!("upstream_suite"))
        );

        // regen_trace: the command's trace, complete and under a small listing budget.
        assert_eq!(
            session.record(
                "regen_trace",
                json!({"from":from,"to":to,"source":content(&formatted),"inverse":true})
            ),
            directory.read("run/regen-trace.json")
        );
        directory.measure(&[
            "--from",
            from,
            "--to",
            to,
            "--input",
            "format/result.json",
            "--output",
            "small",
            "--trace",
            "--max-elements",
            "28",
        ]);
        let small = session.record(
            "regen_trace",
            json!({"from":from,"to":to,"source":content(&formatted),"max_elements":28}),
        );
        assert_eq!(small, directory.read("small/regen-trace.json"));
        assert_eq!(traced(&small)["listing"]["mode"], "sampled");
        // A chain has no command of its own: its steps are the command's steps on the same bytes, member for member.
        let chain = traced(&session.record("regen_trace", json!({"steps":[{"from":"json","to":"json","source":content(&input)},{"from":"json","to":"toml","source":{"content":text(&formatted),"sha256":regen_core::sha256(&formatted)}},{"from":"toml","to":"json"}]})));
        let command = traced(&directory.read("run/regen-trace.json"));
        assert_eq!(
            (
                chain["layers"].as_array().unwrap().len(),
                chain["steps"].as_array().unwrap().len(),
                chain["listing"]["mode"].as_str()
            ),
            (4, 3, Some("complete"))
        );
        for (step, wanted) in [
            (&chain["steps"][1], &command["steps"][0]),
            (&chain["steps"][2], &command["steps"][1]),
        ] {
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
                assert_eq!(step[member], wanted[member], "{member}");
            }
        }
        for (layer, wanted) in chain["layers"].as_array().unwrap()[1..]
            .iter()
            .zip(command["layers"].as_array().unwrap())
        {
            for member in ["elements", "groups", "totals", "universe", "unit"] {
                assert_eq!(layer[member], wanted[member], "{member}");
            }
            assert_eq!(layer["artifact"]["sha256"], wanted["artifact"]["sha256"]);
        }
        // In pair mode a chain takes each step's output as supplied.
        let supplied = traced(&session.record("regen_trace", json!({"steps":[{"from":"json","to":"toml","source":content(&formatted),"candidate":content(&output)},{"from":"toml","to":"json","source":content(&output),"candidate":content(&formatted)}]})));
        assert_eq!(supplied["steps"][0]["links"], command["steps"][0]["links"]);
        assert!(session.finish().is_empty());
    }

    /// The worked example of `examples/transformations`: INI, which this build cannot read, and a candidate written outside it.
    fn example(name: &str) -> Vec<u8> {
        file(&format!("examples/transformations/inputs/ini/{name}"))
    }

    #[test]
    fn a_candidate_for_a_format_this_build_cannot_read() {
        let (directory, mut session) = (Directory::new(), Session::open());
        let files = [
            ("input", "service.ini"),
            ("candidate", "service.json"),
            ("input-elements", "service.elements.json"),
            ("rules", "ini-to-json.rules.json"),
            ("rule-trace", "service.rule-trace.json"),
            ("source-model", "ini.model.json"),
            ("reference", "service.reference.json"),
        ];
        for (name, source) in files {
            directory.write(name, &example(source));
        }
        let with = |mut arguments: Value, extra: Value| {
            for (name, member) in extra.as_object().unwrap() {
                arguments[name.as_str()] = member.clone();
            }
            arguments
        };
        let pair = || json!({"from":"ini","to":"json","source":content(&example("service.ini")),"candidate":content(&example("service.json")),"source_elements":content(&example("service.elements.json"))});
        let material = || json!({"rules":content(&example("ini-to-json.rules.json")),"rule_trace":content(&example("service.rule-trace.json")),"source_model":content(&example("ini.model.json"))});
        let command = [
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
        ];
        let own = [
            "--rules",
            "rules",
            "--rule-trace",
            "rule-trace",
            "--source-model",
            "source-model",
        ];

        // regen_measure: the list alone, then with the candidate's table, trace and model, a reference and the trace. Each is the command's record.
        directory.measure(&[&command[..], &["--output", "pair"]].concat());
        let listed = session.record("regen_measure", pair());
        assert_eq!(listed, directory.read("pair/regen-metrics.json"));
        let record = holds(&listed);
        let share = |record: &Value, id: &str| {
            let metric = named(&record["metrics"], "id", id);
            (
                metric["value"].as_u64().unwrap(),
                metric["of"].as_u64().unwrap(),
            )
        };
        assert_eq!(
            (
                share(&record, "coverage.typed_values"),
                share(&record, "fidelity.value"),
                record["measured"]["denominators"].as_str(),
                &record["implementation"],
                record["evidence"][0]["supplied_by"].as_str()
            ),
            (
                (14, 16),
                (10, 10),
                Some("supplied"),
                &Value::Null,
                Some("examples/transformations/candidate/ini_to_json.py")
            )
        );
        // What rests on the list is declared, and the reconciliation the host could not make is unknown.
        assert_eq!(
            (
                named(&record["metrics"], "id", "coverage.typed_values")["checked_by"].as_str(),
                named(&record["metrics"], "id", "accounting.reconciled")["state"].as_str()
            ),
            (Some("declared"), Some("unknown"))
        );
        directory.measure(
            &[
                &command[..],
                &own[..],
                &[
                    "--reference",
                    "reference",
                    "--reference-origin",
                    "authored",
                    "--output",
                    "full",
                    "--trace",
                ],
            ]
            .concat(),
        );
        let both = session.record("regen_measure", with(with(pair(), material()), json!({"reference":content(&example("service.reference.json")),"reference_origin":"authored","trace":true})));
        assert_eq!(
            text(&both),
            format!(
                "{{\"format\":\"regen.mcp-measure/1\",\"metrics\":{},\"trace\":{}}}",
                text(&directory.read("full/regen-metrics.json")),
                text(&directory.read("full/regen-trace.json"))
            )
        );
        let record = holds(&directory.read("full/regen-metrics.json"));
        assert_eq!(
            (
                share(&record, "exercise.rules"),
                named(&record["metrics"], "id", "exercise.rules")["checked_by"].as_str(),
                share(&record, "agreement.elements")
            ),
            ((10, 11), Some("producer"), (14, 16))
        );
        // regen_trace: the same trace; its source layer says its elements were supplied.
        directory.measure(&[&command[..], &own[..], &["--output", "traced", "--trace"]].concat());
        let trace = session.record("regen_trace", with(pair(), material()));
        assert_eq!(trace, directory.read("traced/regen-trace.json"));
        assert_eq!(
            traced(&trace)["layers"][0]["label"],
            "Input: elements supplied by examples/transformations/candidate/ini_to_json.py"
        );

        // regen_measure_set: both inputs as a frozen population; the supplied lists are part of its digest.
        for (case, stem) in [("service", "service"), ("limits", "limits")] {
            for (name, suffix) in [
                ("input", "ini"),
                ("candidate", "json"),
                ("input_elements", "elements.json"),
                ("rule_trace", "rule-trace.json"),
            ] {
                directory.write(
                    &format!("cases/{case}/{name}"),
                    &example(&format!("{stem}.{suffix}")),
                );
            }
        }
        directory.write("source_model", &example("ini.model.json"));
        directory.write("cases.json", br#"{"format":"regen.measure-cases/1","title":"INI to JSON","cases":[
            {"id":"service","input":"cases/service/input","candidate":"cases/service/candidate","input_elements":"cases/service/input_elements","rule_trace":"cases/service/rule_trace","expect":{"outcome":"completed"}},
            {"id":"limits","input":"cases/limits/input","candidate":"cases/limits/candidate","input_elements":"cases/limits/input_elements","rule_trace":"cases/limits/rule_trace"}]}"#);
        directory.measure(&[
            "--from",
            "ini",
            "--to",
            "json",
            "--cases",
            "cases.json",
            "--rules",
            "rules",
            "--source-model",
            "source_model",
            "--output",
            "set",
        ]);
        let case = |stem: &str, extra: Value| {
            with(
                json!({"source":content(&example(&format!("{stem}.ini"))),"candidate":content(&example(&format!("{stem}.json"))),"source_elements":content(&example(&format!("{stem}.elements.json"))),
            "rule_trace":content(&example(&format!("{stem}.rule-trace.json")))}),
                extra,
            )
        };
        let cases = |extra: Value| {
            with(
                json!({"from":"ini","to":"json","title":"INI to JSON","rules":content(&example("ini-to-json.rules.json")),"source_model":content(&example("ini.model.json")),
            "cases":[case("service", json!({"id":"service","expect":{"outcome":"completed"}})), case("limits", json!({"id":"limits"}))]}),
                extra,
            )
        };
        let set = session.record("regen_measure_set", cases(json!({})));
        assert_eq!(set, directory.read("set/regen-metrics-set.json"));
        let record = holds(&set);
        let exercise = named(&record["adapters"][0]["metrics"], "id", "exercise.rules");
        assert_eq!(
            (
                exercise["value"].as_u64(),
                exercise["of"].as_u64(),
                exercise["checked_by"].as_str(),
                record["population"]["completed"].as_u64()
            ),
            (Some(11), Some(11), Some("producer"), Some(2))
        );
        let frozen = record["population"]["manifest_sha256"]
            .as_str()
            .unwrap()
            .to_owned();
        holds(&session.record(
            "regen_measure_set",
            cases(json!({"expect_population":frozen})),
        ));
        // The same cases with a list that leaves an element out are another population.
        let mut shorter: Value = serde_json::from_slice(&example("limits.elements.json")).unwrap();
        shorter["elements"].as_array_mut().unwrap().truncate(6);
        let mut changed = cases(json!({"expect_population":frozen}));
        changed["cases"][1]["source_elements"] = json!({"content":shorter.to_string()});
        changed["cases"][1]
            .as_object_mut()
            .unwrap()
            .remove("rule_trace");
        assert_eq!(
            session.refused("regen_measure_set", changed),
            refusal("population_changed", "invalid_input")
        );

        // regen_rules and regen_model: the candidate's table and model as data, and a list held to the model.
        directory.write("candidate", &example("ini-to-json.rules.json"));
        directory.write("source_model", &example("ini.model.json"));
        assert_eq!(session.record("regen_rules", json!({"candidate":content(&example("ini-to-json.rules.json")),"source_model":content(&example("ini.model.json"))})), directory.printed("rules", &["--check", "candidate", "--source-model", "source_model"]));
        directory.write("model", &example("ini.model.json"));
        directory.write("elements", &example("service.elements.json"));
        assert_eq!(
            session.record(
                "regen_model",
                json!({"candidate":content(&example("ini.model.json"))})
            ),
            directory.printed("model", &["--check", "model"])
        );
        let held = session.record("regen_model", json!({"candidate":content(&example("ini.model.json")),"elements":content(&example("service.elements.json")),"source":content(&example("service.ini"))}));
        assert_eq!(
            held,
            directory.printed(
                "model",
                &[
                    "--check",
                    "model",
                    "--elements",
                    "elements",
                    "--input",
                    "input"
                ]
            )
        );
        assert_eq!(
            (
                &serde_json::from_slice::<Value>(&held).unwrap()["accepted"],
                &serde_json::from_slice::<Value>(&held).unwrap()["elements"]["unwitnessed"]
            ),
            (&json!(true), &json!(["ini/float"]))
        );

        // What the command refuses of supplied material, the tools refuse with its code; an artifact stays supplied bytes.
        let (invalid, usage) = (
            refusal("invalid_arguments", "invalid_input"),
            refusal("usage", "invalid_input"),
        );
        let ini = json!({"from":"ini","to":"json","source":content(&example("service.ini")),"candidate":content(&example("service.json"))});
        assert_eq!(
            session.refused("regen_measure", ini.clone()),
            refusal("format_unreadable", "unsupported")
        );
        assert_eq!(
            session.refused(
                "regen_measure",
                with(
                    ini.clone(),
                    json!({"source_elements":content(&example("limits.elements.json"))})
                )
            ),
            refusal("element_list", "invalid_input")
        );
        assert_eq!(
            session.refused(
                "regen_measure",
                with(
                    ini.clone(),
                    json!({"source_elements":{"path":"PRIVATE.json"}})
                )
            ),
            invalid
        );
        assert_eq!(
            session.refused(
                "regen_measure",
                with(
                    pair(),
                    json!({"rule_trace":content(&example("service.rule-trace.json"))})
                )
            ),
            usage
        );
        assert_eq!(session.refused("regen_measure", with(pair(), json!({"rules":content(&example("ini-to-json.rules.json")),"rule_trace":content(&example("limits.rule-trace.json").iter().map(|byte| if *byte == b'5' { b'6' } else { *byte }).collect::<Vec<u8>>())}))), refusal("rule_trace", "invalid_input"));
        assert_eq!(session.refused("regen_measure", json!({"from":"json","to":"json","source":content(&example("service.json")),"candidate":content(&example("service.json")),"source_elements":content(&example("service.elements.json"))})), usage);
        assert_eq!(session.refused("regen_measure", json!({"from":"json","to":"toml","source":content(&example("service.json")),"rules":content(&example("ini-to-json.rules.json"))})), usage);
        assert_eq!(session.refused("regen_trace", json!({"source_elements":content(&example("service.elements.json")),"steps":[{"from":"json","to":"json","source":content(&example("service.json"))}]})), invalid);
        assert_eq!(session.refused("regen_model", json!({})), usage);
        assert_eq!(
            session.refused(
                "regen_model",
                json!({"format":"json","candidate":content(&example("ini.model.json"))})
            ),
            usage
        );
        assert_eq!(session.refused("regen_model", json!({"candidate":content(&example("ini.model.json")),"elements":content(&example("service.elements.json"))})), usage);
        // A candidate its format rejects is a measured outcome over the listed elements.
        let stopped = holds(
            &serde_json::to_vec(
                &session.failure(
                    "regen_measure",
                    with(pair(), json!({"candidate":{"content":"{\"server\":"}})),
                )["metrics"],
            )
            .unwrap(),
        );
        assert_eq!(
            (
                stopped["disposition"].as_str(),
                stopped["measured"]["denominators"].as_str(),
                named(&stopped["metrics"], "id", "coverage.typed_values")["of"].as_u64()
            ),
            (Some("invalid_input"), Some("supplied"), Some(16))
        );
        assert!(session.finish().is_empty());
    }

    #[test]
    fn the_boundary_refuses_what_it_must() {
        let (directory, mut session) = (Directory::new(), Session::open());
        let (_, formatted, null) = landing(&directory);
        directory.measure(&[
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "format/result.json",
            "--output",
            "run",
        ]);
        let output = directory.read("run/result.toml");
        let with = |mut arguments: Value, extra: Value| {
            for (name, member) in extra.as_object().unwrap() {
                arguments[name.as_str()] = member.clone();
            }
            arguments
        };
        let measure = |extra: Value| {
            with(
                json!({"from":"json","to":"toml","source":content(&formatted)}),
                extra,
            )
        };
        let (invalid, limit) = (
            refusal("invalid_arguments", "invalid_input"),
            |code: &str| refusal(code, "limit_exceeded"),
        );

        // Unknown members: a path, a URL, a command, an executable-adapter registration, an output location.
        for (name, member) in [
            ("path", json!("/etc/passwd")),
            ("input", json!("PRIVATE.json")),
            ("url", json!("https://example.invalid/a.json")),
            ("command", json!("sh -c PRIVATE")),
            ("registration", json!({"adapter":"PRIVATE"})),
            ("output", json!("PRIVATE")),
            ("destination", json!("result.toml")),
            ("root", json!("/")),
            ("time", json!(3)),
            ("explore", json!(true)),
        ] {
            let mut extra = json!({});
            extra[name] = member;
            assert_eq!(
                session.refused("regen_measure", measure(extra)),
                invalid,
                "{name}"
            );
        }
        assert_eq!(
            session.refused("regen_model", json!({"format":"json","path":"/etc/passwd"})),
            invalid
        );
        // An artifact is supplied bytes: never a name, and it has no member beside its content and digest.
        for source in [
            json!("PRIVATE.json"),
            json!({"content":"{}","path":"PRIVATE.json"}),
            json!({"path":"/etc/passwd"}),
            json!({"content":7}),
        ] {
            assert_eq!(
                session.refused(
                    "regen_measure",
                    json!({"from":"json","to":"toml","source":source})
                ),
                invalid
            );
        }
        for source in [
            json!({}),
            json!({"content":"{}","content_base64":"e30="}),
            json!({"content_base64":"e30"}),
            json!({"content_base64":"e3 ="}),
            json!({"sha256":"0".repeat(64)}),
        ] {
            assert_eq!(
                session.refused(
                    "regen_measure",
                    json!({"from":"json","to":"toml","source":source})
                ),
                refusal("artifact_encoding", "invalid_input")
            );
        }
        assert_eq!(
            session.refused(
                "regen_measure",
                json!({"from":"json","to":"toml","source":{"content":"{}","sha256":"0".repeat(64)}})
            ),
            refusal("artifact_digest", "invalid_input")
        );
        assert_eq!(
            session.refused(
                "regen_measure",
                json!({"from":"json","to":"toml","source":{"content":"{}","sha256":"ABC"}})
            ),
            invalid
        );
        assert_eq!(
            session.refused("regen_measure", json!({"from":"json","to":"toml"})),
            invalid
        );
        assert_eq!(
            session.refused("regen_trace", json!({"from":"json","to":"toml"})),
            refusal("usage", "invalid_input")
        );

        // Limits: 4 MiB an artifact, in text and decoded; 256 cases; 256 artifacts; 8 MiB a request.
        assert_eq!(
            session.refused(
                "regen_measure",
                json!({"from":"json","to":"toml","source":{"content":" ".repeat((4 << 20) + 1)}})
            ),
            limit("argument_limit")
        );
        assert_eq!(session.refused("regen_measure", json!({"from":"json","to":"toml","source":{"content_base64":base64(&vec![b' '; (4 << 20) + 1])}})), limit("artifact_limit"));
        assert_eq!(
            session.refused(
                "regen_measure",
                json!({"from":"json","to":"toml","source":{"content":"é".repeat((2 << 20) + 1)}})
            ),
            limit("artifact_limit")
        );
        let many = |cases: usize| json!({"from":"json","to":"toml","cases":(0..cases).map(|index| json!({"id":format!("c{index}"),"source":{"content":"{}"},"candidate":{"content":""}})).collect::<Vec<_>>()});
        assert_eq!(
            session.refused("regen_measure_set", many(257)),
            limit("argument_limit")
        );
        assert_eq!(
            session.refused("regen_measure_set", many(129)),
            limit("artifact_count")
        );
        assert_eq!(
            session.refused("regen_trace", measure(json!({"max_elements":4097}))),
            limit("argument_limit")
        );
        session.raw(&vec![b' '; (8 << 20) + 1]);
        let oversized = session.answer();
        assert_eq!(oversized.get("id"), Some(&Value::Null));
        assert_eq!(oversized.pointer("/error/code"), Some(&json!(-32600)));
        assert!(
            oversized
                .pointer("/error/message")
                .and_then(Value::as_str)
                .is_some_and(|s| s.contains("8 MiB") && s.matches(GUIDE).count() == 1)
        );
        session.responsive();

        // The gaming guards of the commands hold here: a reference is never the candidate's own, and a frozen population stays frozen.
        for origin in [
            "candidate",
            "self",
            "output",
            "engine:regen",
            "engine: Candidate ",
        ] {
            assert_eq!(
                session.refused(
                    "regen_measure",
                    measure(json!({"reference":content(&output),"reference_origin":origin}))
                ),
                refusal("reference_origin", "invalid_input"),
                "{origin}"
            );
        }
        assert_eq!(
            session.refused(
                "regen_measure",
                measure(json!({"reference_origin":"authored"}))
            ),
            refusal("usage", "invalid_input")
        );
        let cases = |extra: Value| {
            with(
                json!({"from":"json","to":"toml","cases":[{"id":"convert","source":content(&formatted),"reference":content(&output)},{"id":"refuse-null","source":content(&null)}]}),
                extra,
            )
        };
        assert_eq!(
            session.refused(
                "regen_measure_set",
                cases(json!({"reference_origin":"candidate"}))
            ),
            refusal("reference_origin", "invalid_input")
        );
        assert_eq!(
            session.refused(
                "regen_measure_set",
                cases(json!({"expect_population":"0".repeat(64)}))
            ),
            refusal("population_changed", "invalid_input")
        );
        // A reference equal to the output on every case, with no stated origin, is measured and flagged; the stated population is accepted.
        let flagged = holds(&session.record("regen_measure_set", cases(json!({}))));
        assert!(
            flagged["caveats"]
                .as_array()
                .unwrap()
                .contains(&json!("reference_origin_not_stated"))
        );
        assert_eq!(
            (
                flagged["population"]["cases"].as_u64(),
                flagged["population"]["refused"].as_u64(),
                named(&flagged["metrics"], "id", "acceptance.inputs")["of"].as_u64()
            ),
            (Some(2), Some(1), Some(2))
        );
        let frozen = flagged["population"]["manifest_sha256"].as_str().unwrap();
        holds(&session.record(
            "regen_measure_set",
            cases(json!({"expect_population":frozen})),
        ));
        // Dropping the refused case is a different population.
        assert_eq!(session.refused("regen_measure_set", json!({"from":"json","to":"toml","expect_population":frozen,"cases":[{"id":"convert","source":content(&formatted),"reference":content(&output)}]})), refusal("population_changed", "invalid_input"));
        assert_eq!(session.refused("regen_measure_set", json!({"from":"json","to":"toml","cases":[{"id":"a","source":content(&null)},{"id":"a","source":content(&null)}]})), refusal("measure_cases", "invalid_input"));
        assert_eq!(session.refused("regen_measure_set", json!({"from":"json","to":"toml","cases":[{"id":"a","source":content(&null),"expect":{"outcome":"completed","code":"x"}}]})), refusal("measure_cases", "invalid_input"));

        // What each command refuses, the tool refuses with the command's code.
        assert_eq!(
            session.refused("regen_model", json!({"format":"no-such-format"})),
            refusal("usage", "invalid_input")
        );
        assert_eq!(
            session.refused("regen_model", json!({"format":"commonmark"})),
            refusal("format_model_undeclared", "unsupported")
        );
        assert_eq!(
            session.refused(
                "regen_rules",
                json!({"from":"commonmark","to":"commonmark"})
            ),
            refusal("rule_table_undeclared", "unsupported")
        );
        assert_eq!(
            session.refused("regen_rules", json!({"from":"json"})),
            refusal("usage", "invalid_input")
        );
        assert_eq!(
            session.refused(
                "regen_rules",
                json!({"from":"json","to":"toml","candidate":{"content":"{}"}})
            ),
            refusal("usage", "invalid_input")
        );
        assert_eq!(session.refused("regen_rules", json!({"candidate":{"content":r#"{"format":"regen.adapter-rules/1","id":"x","source":"a","target":"b","rules":[{"universe":"syntax","source":null,"when":"","effect":{"kind":"excluded"}}],"run":"sh"}"#}})), refusal("rule_table", "invalid_input"));
        assert_eq!(
            session.refused(
                "regen_measure",
                json!({"from":"toml","to":"json","source":content(&output),"inverse":true})
            ),
            refusal("inverse_undeclared", "unsupported")
        );
        // A conversion this build does not check cannot run. With a candidate the two formats are measured as a supplied pair, and no adapter is named.
        let unchecked = json!({"from":"jsonl","to":"yaml","source":{"content":"{\"a\":1}"}});
        assert_eq!(
            session.refused("regen_measure", unchecked.clone()),
            refusal("conversion_profile", "unsupported")
        );
        let paired = holds(&session.record(
            "regen_measure",
            with(unchecked, json!({"candidate":{"content":"[{a: 1}]\n"}})),
        ));
        assert_eq!(
            (
                &paired["conversion"],
                &paired["implementation"],
                named(&paired["metrics"], "id", "coverage.typed_values")["value"].as_u64(),
                named(&paired["metrics"], "id", "exercise.rules")["state"].as_str()
            ),
            (&Value::Null, &Value::Null, Some(5), Some("unsupported"))
        );
        // A transformation that stops has no trace: the refusal carries the provider's own code. A candidate its format rejects is a measured outcome.
        assert_eq!(
            session.refused(
                "regen_trace",
                json!({"from":"json","to":"toml","source":content(&null)})
            ),
            refusal("json_toml_null", "unsupported")
        );
        assert_eq!(
            session.refused(
                "regen_trace",
                json!({"steps":[{"from":"json","to":"toml","source":content(&null)}]})
            ),
            refusal("json_toml_null", "unsupported")
        );
        let rejected = session.failure(
            "regen_measure",
            measure(json!({"candidate":{"content":"= 1\n"}})),
        );
        assert_eq!(
            (
                holds(&serde_json::to_vec(&rejected["metrics"]).unwrap())["disposition"].as_str(),
                rejected["disposition"].as_str(),
                rejected["provider_diagnostics"].as_array().map(Vec::len)
            ),
            (Some("invalid_input"), Some("invalid_input"), Some(0))
        );
        let stopped = session.failure(
            "regen_measure",
            json!({"from":"json","to":"toml","source":content(&null),"trace":true}),
        );
        assert_eq!(
            (
                cause(&stopped),
                &stopped["metrics"]["disposition"],
                stopped.get("trace")
            ),
            ("json_toml_null", &json!("unsupported"), None)
        );
        // A chain whose step does not read the previous step's output, by format or by digest, is refused; so is a chain mixed with a single transformation.
        let broken = refusal("chain_broken", "invalid_input");
        assert_eq!(session.refused("regen_trace", json!({"steps":[{"from":"json","to":"toml","source":content(&formatted)},{"from":"toml","to":"json","source":{"content":"a = 1\n"}}]})), broken);
        assert_eq!(session.refused("regen_trace", json!({"steps":[{"from":"json","to":"toml","source":content(&formatted)},{"from":"json","to":"json"}]})), broken);
        assert_eq!(
            session.refused(
                "regen_trace",
                json!({"steps":[{"from":"json","to":"toml"}]})
            ),
            invalid
        );
        assert_eq!(session.refused("regen_trace", json!({"from":"json","to":"toml","source":content(&formatted),"steps":[{"from":"json","to":"toml","source":content(&formatted)}]})), invalid);

        // Protocol errors name nothing of the request.
        for params in [
            json!({"name":"regen_PRIVATE","arguments":{}}),
            json!({"name":"regen_model","arguments":["PRIVATE"]}),
            json!({"arguments":{}}),
        ] {
            session.next += 1;
            session.send(
                &json!({"jsonrpc":"2.0","id":session.next,"method":"tools/call","params":params}),
            );
            let line = session.line();
            assert!(
                line.contains("\"error\":{\"code\":-32602,") && !line.contains("PRIVATE"),
                "{line}"
            );
        }
        session.responsive();
        assert!(session.finish().is_empty());
    }

    #[test]
    fn the_revision_without_a_handshake() {
        let mut session = Session::start();
        let meta = |version: &str| json!({"io.modelcontextprotocol/protocolVersion":version,"io.modelcontextprotocol/clientInfo":{"name":"regen-tests","version":"0"},"io.modelcontextprotocol/clientCapabilities":{}});
        let served = json!([MODERN, "2025-11-25", "2025-06-18"]);
        // server/discover: the versions, the capabilities, the instructions and the caching hints; every result says its type and who answered.
        let found = session.request("server/discover", json!({"_meta":meta(MODERN)}));
        let result = &found["result"];
        assert_eq!(
            (
                &result["resultType"],
                &result["supportedVersions"],
                &result["capabilities"],
                &result["ttlMs"],
                &result["cacheScope"],
                &result["_meta"]["io.modelcontextprotocol/serverInfo"]
            ),
            (
                &json!("complete"),
                &served,
                &json!({"tools":{}}),
                &json!(300_000),
                &json!("public"),
                &json!({"name":"regen","title":"ReGen","version":env!("CARGO_PKG_VERSION")})
            )
        );
        let instructions = result["instructions"].as_str().unwrap();
        assert!(
            instructions.chars().count() <= 1500
                && TOOLS.iter().all(|tool| instructions.contains(tool))
                && instructions
                    .contains("not qualification, domain acceptance or permission to publish")
        );
        // No handshake: the list and a call are served on their own, each request naming its version.
        let listed = session.request("tools/list", json!({"_meta":meta(MODERN)}));
        assert_eq!(
            (
                &listed["result"]["resultType"],
                &listed["result"]["ttlMs"],
                &listed["result"]["cacheScope"],
                listed["result"]["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|tool| tool["name"].as_str().unwrap())
                    .collect::<Vec<_>>()
            ),
            (
                &json!("complete"),
                &json!(300_000),
                &json!("public"),
                TOOLS.to_vec()
            )
        );
        assert_eq!(
            session.request("tools/list", json!({"cursor":"next","_meta":meta(MODERN)}))["error"]["code"],
            -32602
        );
        let called = session.request(
            "tools/call",
            json!({"name":"regen_model","arguments":{"format":"json"},"_meta":meta(MODERN)}),
        );
        assert_eq!(
            (
                &called["result"]["resultType"],
                &called["result"]["isError"],
                called["result"]["structuredContent"]["model"].is_object(),
                &called["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"]
            ),
            (&json!("complete"), &json!(false), true, &json!("regen"))
        );
        // A version this server does not serve statelessly is answered with those it serves; the earlier ones need their handshake.
        for other in ["2030-01-01", "2025-11-25"] {
            assert_eq!(
                session.request("tools/list", json!({"_meta":meta(other)}))["error"],
                json!({"code":-32022,"message":"Unsupported protocol version","data":{"supported":served,"requested":other}})
            );
        }
        // A request without the client's capabilities, or with something that is no version, is malformed and is not repeated.
        assert_eq!(
            session.request(
                "tools/list",
                json!({"_meta":{"io.modelcontextprotocol/protocolVersion":MODERN}})
            )["error"]["code"],
            -32602
        );
        session.next += 1;
        session.send(&json!({"jsonrpc":"2.0","id":session.next,"method":"tools/list","params":{"_meta":meta("PRIVATE version\n")}}));
        let line = session.line();
        assert!(
            line.contains("\"code\":-32602") && !line.contains("PRIVATE"),
            "{line}"
        );
        // `ping` is not a method of this revision; without a version it is the earlier revisions' ping.
        assert_eq!(
            session.request("ping", json!({"_meta":meta(MODERN)}))["error"]["code"],
            -32601
        );
        session.responsive();
        // The same process serves the handshake beside it, and both eras list the same tools.
        assert_eq!(
            session.request("tools/list", json!({}))["error"]["code"],
            -32600
        );
        assert_eq!(session.request("initialize", json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"regen-tests","version":"0"}}))["result"]["protocolVersion"], "2025-11-25");
        let earlier = session.request("tools/list", json!({}));
        assert_eq!(
            (
                earlier["result"].get("resultType"),
                &earlier["result"]["tools"]
            ),
            (None, &listed["result"]["tools"])
        );
        assert!(session.finish().is_empty());
    }

    #[test]
    fn a_result_is_the_summary_unless_more_is_asked_for() {
        let (directory, mut session) = (Directory::new(), Session::open());
        let (_, formatted, _) = landing(&directory);
        let with = |mut arguments: Value, extra: Value| {
            for (name, member) in extra.as_object().unwrap() {
                arguments[name.as_str()] = member.clone();
            }
            arguments
        };
        let arguments =
            json!({"from":"json","to":"toml","source":content(&formatted),"inverse":true});
        let full = session.record("regen_measure", arguments.clone());
        let record = holds(&full);
        // The summary: every metric with its denominator, basis, scope and checker, without its parts; the full record cited by digest.
        let summary: Value =
            serde_json::from_slice(&session.viewed("regen_measure", arguments.clone())).unwrap();
        assert_eq!(
            (
                &summary["format"],
                &summary["view"],
                &summary["cite"]["operation"],
                &summary["cite"]["record"]
            ),
            (
                &json!("regen.view/1"),
                &json!("summary"),
                &json!("regen.measure"),
                &json!({"format":"regen.transformation-metrics/2","sha256":regen_core::sha256(&full),"bytes":full.len()})
            )
        );
        assert_eq!(
            (
                summary
                    .pointer("/cite/build/package_sha256")
                    .unwrap_or(&Value::Null),
                &summary["cite"]["inputs"][0],
                &summary["record"]["caveats"],
                &summary["record"]["disposition"]
            ),
            (
                summary
                    .pointer("/cite/build/package_sha256")
                    .unwrap_or(&Value::Null),
                &json!({"id":"input","sha256":regen_core::sha256(&formatted)}),
                &record["caveats"],
                &record["disposition"]
            )
        );
        let (brief, whole_metrics) = (
            summary["record"]["metrics"].as_array().unwrap(),
            record["metrics"].as_array().unwrap(),
        );
        assert_eq!(brief.len(), whole_metrics.len());
        for (short, long) in brief.iter().zip(whole_metrics) {
            for member in [
                "id",
                "value",
                "of",
                "unit",
                "state",
                "basis",
                "scope",
                "checked_by",
                "grade",
                "reason",
            ] {
                assert_eq!(short.get(member), long.get(member), "{member}");
            }
            assert!(short.get("parts").is_none() && short.get("from").is_none());
        }
        assert!(
            serde_json::to_vec(&summary).unwrap().len() * 2 < full.len()
                && summary["record"].get("rules").is_none()
                && summary["omitted"]["rules"] == record["rules"].as_array().unwrap().len()
        );
        assert!(
            summary["more"]["select"]
                .as_array()
                .unwrap()
                .contains(&json!("metric:ID"))
        );
        // Selection: named parts of the full record, as they stand in it.
        let selected: Value = serde_json::from_slice(&session.viewed(
            "regen_measure",
            with(
                arguments.clone(),
                json!({"select":["metric:coverage.", "metric:roundtrip.grade", "kinds"]}),
            ),
        ))
        .unwrap();
        let coverage: Vec<&Value> = whole_metrics
            .iter()
            .filter(|metric| metric["id"].as_str().unwrap().starts_with("coverage."))
            .collect();
        assert_eq!(
            (
                &selected["view"],
                &selected["cite"]["record"]["sha256"],
                selected["selected"]["metric:coverage."]
                    .as_array()
                    .unwrap()
                    .iter()
                    .collect::<Vec<_>>(),
                &selected["selected"]["metric:roundtrip.grade"][0],
                &selected["selected"]["kinds"]
            ),
            (
                &json!("select"),
                &json!(regen_core::sha256(&full)),
                coverage,
                named(&record["metrics"], "id", "roundtrip.grade"),
                &record["kinds"]
            )
        );
        let unknown = session.failure(
            "regen_measure",
            with(arguments.clone(), json!({"select":["PRIVATE:part"]})),
        );
        assert_eq!(
            (cause(&unknown), &unknown["next"]),
            ("view_select", &json!({"action":"fix_input"}))
        );
        // The bound a caller sets: a larger result is refused with the size it would have had and what fits.
        let bounded = session.failure(
            "regen_measure",
            with(
                arguments.clone(),
                json!({"detail":"full","max_result_bytes":8192}),
            ),
        );
        assert_eq!(
            (cause(&bounded), &bounded["next"]),
            (
                "result_limit",
                &json!({"action":"select_less","result_bytes":full.len(),"max_result_bytes":8192,"fits":["summary", "select"]})
            )
        );
        assert!(serde_json::to_vec(&summary).unwrap().len() <= 8192 && full.len() > 8192);
        // Where not even the summary fits, a selection still can.
        assert_eq!(
            session.failure(
                "regen_measure",
                with(arguments.clone(), json!({"max_result_bytes":2048}))
            )["next"]["fits"],
            json!(["select"])
        );
        assert!(
            session
                .viewed(
                    "regen_measure",
                    with(
                        arguments.clone(),
                        json!({"select":["output"],"max_result_bytes":2048})
                    )
                )
                .len()
                <= 2048
        );
        // A trace answers where an element went: the element in each layer, the link that carried it and its rule.
        let trace = traced(&session.record("regen_trace", arguments.clone()));
        let address = trace["layers"][0]["elements"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|element| element["address"].as_str())
            .find(|address| !address.is_empty())
            .unwrap()
            .to_owned();
        let followed: Value = serde_json::from_slice(&session.viewed(
            "regen_trace",
            with(
                arguments.clone(),
                json!({"select":[format!("address:{address}")]}),
            ),
        ))
        .unwrap();
        let found = &followed["selected"][format!("address:{address}")];
        assert!(found["layers"].as_array().unwrap().iter().all(|layer| {
            layer["elements"].as_array().unwrap().iter().all(|element| {
                element["address"].as_str().unwrap().starts_with(&address) && element["at"].is_u64()
            })
        }));
        assert!(
            found["layers"].as_array().unwrap().len() >= 2
                && found["steps"][0]["links"][0]["by"]["label"].is_string()
                && found["listing"] == trace["listing"]["mode"]
        );
        let brief: Value =
            serde_json::from_slice(&session.viewed("regen_trace", arguments.clone())).unwrap();
        assert!(
            brief["record"]["layers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|layer| layer.get("elements").is_none() && layer["totals"].is_object())
                && brief["record"]["steps"][0].get("links").is_none()
                && brief["record"]["steps"][0]["totals"] == trace["steps"][0]["totals"]
        );
        // Capabilities and conversion: the summary by default, the same record in full on request.
        let capabilities: Value =
            serde_json::from_slice(&session.viewed("regen_capabilities", json!({}))).unwrap();
        assert!(
            serde_json::to_vec(&capabilities).unwrap().len() < 3328,
            "the capability summary stays under 3,328 bytes"
        );
        assert_eq!(
            capabilities["record"]["operations"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|operation| operation["mcp"].as_str())
                .collect::<std::collections::BTreeSet<_>>(),
            TOOLS.iter().copied().collect()
        );
        let converted: Value = serde_json::from_slice(&session.viewed(
            "regen_convert",
            json!({"from":"json","to":"toml","source":content(&formatted)}),
        ))
        .unwrap();
        directory.measure(&[
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "format/result.json",
            "--output",
            "run",
        ]);
        assert_eq!(
            (
                converted
                    .pointer("/record/output/content")
                    .and_then(Value::as_str)
                    .map(str::as_bytes),
                converted.pointer("/record/evidence"),
                converted.pointer("/record/records")
            ),
            (
                Some(directory.read("run/result.toml").as_slice()),
                Some(&json!({"level":"none","origin":"default"})),
                None
            )
        );
        // The removed selections are refused with the level that replaces them, whatever their spelling.
        let convert = |extra: Value| {
            with(
                json!({"from":"json","to":"json","source":content(&formatted)}),
                extra,
            )
        };
        for (removed, member, replacement) in [
            (json!({"mode":"quick"}), "mode", "evidence none"),
            (json!({"mode":"full"}), "mode", "evidence complete"),
            (json!({"mode":"brief"}), "mode", "evidence complete"),
            (json!({"records":"compact"}), "records", "evidence complete"),
            (
                json!({"records":"per-unit"}),
                "records",
                "evidence complete",
            ),
        ] {
            let refused = session.failure("regen_convert", convert(removed));
            assert_eq!(
                (cause(&refused), refused.get("next")),
                (
                    "removed_option",
                    Some(
                        &json!({"action":"replace_option","option":member,"replacement":replacement})
                    )
                )
            );
        }
        for accepted in [
            json!({"capacity":"large"}),
            json!({"evidence":"none"}),
            json!({"evidence":"summary"}),
            json!({"evidence":"complete"}),
        ] {
            assert!(!session.answered_with("regen_convert", convert(accepted)).1);
        }
        let fields = (0..1000)
            .map(|i| format!("\"field_{i:04}\":{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let dense =
            json!({"from":"json","to":"toml","source":{"content":format!("{{{fields}}}\n")}});
        let none = serde_json::from_slice::<Value>(&session.viewed("regen_convert", dense.clone()))
            .ok()
            .and_then(|view| view.pointer("/record/output").cloned());
        let (complete, _, attachment) = session.answered_with(
            "regen_convert",
            with(dense.clone(), json!({"evidence":"complete"})),
        );
        let complete = serde_json::from_slice::<Value>(&complete)
            .ok()
            .and_then(|view| view.pointer("/record/output").cloned());
        assert!(none.is_some() && none == complete);
        assert!(attachment.is_some_and(
            |item| item.pointer("/resource/mimeType") == Some(&json!("application/zip"))
        ));
        let inverse = with(dense, json!({"inverse":true}));
        assert_eq!(
            session.record("regen_measure", inverse.clone()),
            session.record("regen_measure", with(inverse, json!({"evidence":"none"})))
        );
        // An output too large for this channel: refused at the limit with the command that carries it.
        let many =
            serde_json::to_string(&json!({"values":(0..40_000).collect::<Vec<u32>>()})).unwrap();
        let stopped = session.failure(
            "regen_convert",
            json!({"from":"json","to":"toml","source":{"content":many}}),
        );
        assert_eq!(stopped.get("disposition"), Some(&json!("limit_exceeded")));
        assert_eq!(
            stopped.get("next"),
            Some(&json!({"action":"use_cli","command":"regen convert"}))
        );
        // The compact reader can admit this array; the result still cannot fit the MCP channel.
        let primary = session.failure("regen_convert", json!({
            "from":"json","to":"toml","source":{"content":json!({"values":vec![json!([]); 700_000]}).to_string()}
        }));
        assert_eq!(primary.get("disposition"), Some(&json!("limit_exceeded")));
        assert_eq!(primary.get("next"), stopped.get("next"));
        assert!(session.finish().is_empty());
    }

    #[test]
    fn a_server_started_with_a_root_reads_files_under_it_and_only_reads() {
        let (directory, mut plain) = (Directory::new(), Session::open());
        let (_, formatted, _) = landing(&directory);
        let mut session = Session::rooted(&directory);
        let root = directory.0.canonicalize().unwrap();
        let entries = || {
            let mut names: Vec<_> = fs::read_dir(&directory.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            names.sort();
            names
        };
        let before = entries();
        // The start mode decides the tool list: only a rooted server lets an artifact name a file.
        let file = |session: &mut Session| {
            session.request("tools/list", json!({}))["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|tool| {
                    tool["inputSchema"]["$defs"]["artifact"]["properties"]
                        .get("file")
                        .is_some()
                })
                .count()
        };
        assert_eq!((file(&mut session), file(&mut plain)), (TOOLS.len() - 3, 0));
        assert_eq!(
            plain.refused(
                "regen_measure",
                json!({"from":"json","to":"toml","source":{"file":"format/result.json"}})
            ),
            refusal("invalid_arguments", "invalid_input")
        );
        // A file is read as the command reads it: the record is the one the command installs, and the one supplied bytes give.
        let by_file = session.record("regen_measure", json!({"from":"json","to":"toml","source":{"file":"format/result.json","sha256":regen_core::sha256(&formatted)},"inverse":true}));
        assert_eq!(
            by_file,
            plain.record(
                "regen_measure",
                json!({"from":"json","to":"toml","source":content(&formatted),"inverse":true})
            )
        );
        directory.measure(&[
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "format/result.json",
            "--output",
            "run",
            "--inverse",
        ]);
        assert_eq!(by_file, directory.read("run/regen-metrics.json"));
        // Names in a record are root-relative paths, as the command writes them.
        let table = serde_json::to_vec(
            &serde_json::from_slice::<Value>(
                &plain.record("regen_rules", json!({"from":"json","to":"toml"})),
            )
            .unwrap()["tables"][0]["table"],
        )
        .unwrap();
        directory.write("tables/candidate.json", &table);
        let checked = session.record(
            "regen_rules",
            json!({"candidate":{"file":"tables/candidate.json"}}),
        );
        assert_eq!(
            (
                checked.as_slice(),
                serde_json::from_slice::<Value>(&checked).unwrap()["checked"].as_str()
            ),
            (
                directory
                    .printed("rules", &["--check", "tables/candidate.json"])
                    .as_slice(),
                Some("tables/candidate.json")
            )
        );
        // What the root refuses, the command refuses in the same words; no refusal holds the root's own path.
        assert_eq!(session.refused("regen_measure", json!({"from":"json","to":"toml","source":{"file":"format/result.json","sha256":"0".repeat(64)}})), refusal("artifact_digest", "invalid_input"));
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            directory.0.join("input.json"),
            directory.0.join("link.json"),
        )
        .unwrap();
        for path in [
            "absent.json",
            "../outside.json",
            "/absolute.json",
            "format",
            #[cfg(unix)]
            "link.json",
        ] {
            let document = session.failure(
                "regen_measure",
                json!({"from":"json","to":"toml","source":{"file":path}}),
            );
            let command = directory.run(
                "measure",
                &[
                    "--from", "json", "--to", "toml", "--input", path, "--output", "refused",
                    "--json",
                ],
            );
            assert_eq!(
                (
                    serde_json::to_string(&document).unwrap().as_str(),
                    command.status.code().is_some_and(|code| code >= 2)
                ),
                (text(&command.stdout).trim_end_matches('\n'), true),
                "{path}"
            );
            assert!(
                !serde_json::to_string(&document)
                    .unwrap()
                    .contains(root.to_str().unwrap()),
                "{path}"
            );
        }
        #[cfg(unix)]
        fs::remove_file(directory.0.join("link.json")).unwrap();
        // Nothing was written: the directory holds what it held and what the command of this test installed.
        let mut after = entries();
        after.retain(|name| !["run", "tables"].contains(&name.to_str().unwrap()));
        assert_eq!(after, before);
        assert!(session.finish().is_empty() && plain.finish().is_empty());
    }

    #[test]
    fn malformed_messages_cancellation_and_admission() {
        let mut session = Session::open();
        // Malformed JSON-RPC: a parse error, a batch, another version, a wrong id, no method, an unknown method.
        for (line, code, id) in [
            (
                &b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":"[..],
                -32700,
                Value::Null,
            ),
            (b"\xff\xfe", -32700, Value::Null),
            (b"[]", -32600, Value::Null),
            (
                br#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#,
                -32600,
                Value::Null,
            ),
            (
                br#"{"jsonrpc":"1.0","id":"a","method":"ping"}"#,
                -32600,
                json!("a"),
            ),
            (br#"{"id":4,"method":"ping"}"#, -32600, json!(4)),
            (
                br#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#,
                -32600,
                Value::Null,
            ),
            (
                br#"{"jsonrpc":"2.0","id":1.5,"method":"ping"}"#,
                -32600,
                Value::Null,
            ),
            (
                br#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
                -32600,
                Value::Null,
            ),
            (br#"{"jsonrpc":"2.0","id":5}"#, -32600, json!(5)),
            (br#"{"jsonrpc":"2.0","id":6,"method":7}"#, -32600, json!(6)),
            (
                br#"{"jsonrpc":"2.0","id":7,"method":"resources/list"}"#,
                -32601,
                json!(7),
            ),
            (
                br#"{"jsonrpc":"2.0","id":8,"method":"tools/list","params":[1]}"#,
                -32602,
                json!(8),
            ),
        ] {
            session.raw(line);
            let answer = session.answer();
            assert_eq!(
                (
                    &answer["jsonrpc"],
                    &answer["id"],
                    answer["error"]["code"].as_i64(),
                    answer.get("result")
                ),
                (&json!("2.0"), &id, Some(code), None),
                "{}",
                String::from_utf8_lossy(line)
            );
            session.responsive();
        }
        // Nothing answers a notification, a response or an empty line.
        for line in [
            &br#"{"jsonrpc":"2.0","method":"notifications/unknown"}"#[..],
            br#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":404}}"#,
            br#"{"jsonrpc":"2.0","id":9,"result":{}}"#,
            b"",
            b"  \r",
        ] {
            session.raw(line);
        }
        session.responsive();

        // Cancellation, sent in one burst: while the first call runs, the second waits and is cancelled; it gets no response.
        let call = |id: Value| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"regen_measure","arguments":{"from":"json","to":"toml","source":{"content":"{\"a\":1,\"b\":[true,\"x\"]}"}}}});
        let burst = |messages: &[Value]| {
            messages
                .iter()
                .flat_map(|message| [serde_json::to_vec(message).unwrap(), b"\n".to_vec()].concat())
                .collect::<Vec<u8>>()
        };
        // A call that is cancelled while it runs is not answered either. The ping before the cancellation shows the server answers while the call runs.
        session.send(&call(json!("running")));
        session.responsive();
        session.send(&json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"running"}}));
        session.responsive();
        session.connection.input.as_mut().unwrap().write_all(&burst(&[call(json!("first")), call(json!("second")), json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"second","reason":"no longer needed"}}),
            json!({"jsonrpc":"2.0","id":"after","method":"ping"})])).unwrap();
        let rest = session.finish();
        assert_eq!(
            rest.iter()
                .filter(|answer| answer["id"] == "after" && answer["result"] == json!({}))
                .count(),
            1
        );
        assert_eq!(
            rest.iter()
                .filter(|answer| answer["id"] == "first" && answer["result"]["isError"] == false)
                .count(),
            1
        );
        assert_eq!(rest.len(), 2, "a cancelled request is not answered");

        // Admission: one call runs and four wait; a call beyond that is refused at once, and so is a request id still in use.
        let mut session = Session::open();
        let mut messages: Vec<Value> = (0..12).map(|index| call(json!(index))).collect();
        messages.push(call(json!(0)));
        session
            .connection
            .input
            .as_mut()
            .unwrap()
            .write_all(&burst(&messages))
            .unwrap();
        let rest = session.finish();
        let (busy, done): (Vec<&Value>, Vec<&Value>) = rest
            .iter()
            .filter(|answer| answer.get("result").is_some())
            .partition(|answer| answer["result"]["isError"] == true);
        assert_eq!(rest.len(), 13);
        assert!(busy.iter().all(|answer| {
            let refused = &answer["result"]["structuredContent"];
            refused["diagnostics"][0]["code"] == "busy"
                && refused["disposition"] == "limit_exceeded"
                && refused["next"] == json!({"action":"retry_later"})
        }));
        // A call that names no view returns the summary, which cites the record it reduces.
        assert!(done.iter().all(|answer| {
            let view = &answer["result"]["structuredContent"];
            view["format"] == "regen.view/1"
                && view["view"] == "summary"
                && view.pointer("/cite/record/format")
                    == Some(&json!("regen.transformation-metrics/2"))
        }));
        assert!(
            done.len() >= 5 && !busy.is_empty(),
            "{} completed, {} refused as busy",
            done.len(),
            busy.len()
        );
        let (ids, repeated): (std::collections::BTreeSet<u64>, Vec<&Value>) = (
            rest.iter()
                .filter(|answer| answer.get("result").is_some())
                .map(|answer| answer["id"].as_u64().unwrap())
                .collect(),
            rest.iter()
                .filter(|answer| answer.get("error").is_some())
                .collect(),
        );
        assert_eq!((ids.len(), repeated.len()), (12, 1));
        assert_eq!(
            (&repeated[0]["id"], repeated[0]["error"]["code"].as_i64()),
            (&json!(0), Some(-32600))
        );
    }
}
