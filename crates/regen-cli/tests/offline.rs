// SPDX-License-Identifier: Apache-2.0
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        fs::write(self.0.join(name), bytes).unwrap();
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .arg(args[0])
            .arg("--root")
            .arg(&self.0)
            .args(&args[1..])
            .arg("--json")
            .output()
            .unwrap()
    }
    fn fixture(&self, text: bool) {
        self.write(
            "input.json",
            br#"{"number":9007199254740993,"falsy":false,"text":"h\u00e9\ud83d\ude00\r\n"}"#,
        );
        self.write("select.json",br#"{"format":"regen.select-config/1","paths":[[{"kind":"key","key":"number"}],[{"kind":"key","key":"falsy"}]],"missing":"reject"}"#);
        self.write("path.json", br#"[{"kind":"key","key":"text"}]"#);
        self.write("declaration.json",&serde_json::to_vec(&json!({"id":"result","role":"primary","media_type":if text {"text/plain"} else {"application/json"},"profile":{"id":if text {"asset-inventory-and-opaque-copy"} else {"json-rfc8259-unique-utf8"},"version":"1.0.0","sha256":regen_build::PROFILES_SHA256},"kind":"primary_required","maximum_bytes":4096})).unwrap());
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn result(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "{e}: stdout={}, stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}
fn transform_args() -> Vec<&'static str> {
    vec![
        "transform",
        "--input",
        "input.json",
        "--config",
        "select.json",
        "--kind",
        "select",
        "--declaration",
        "declaration.json",
        "--request",
        "offline",
        "--output",
        "out",
        "--destination",
        "result.json",
    ]
}
#[test]
#[cfg(target_os = "linux")]
fn output_failure_never_reports_success_or_appends_a_second_result() -> std::io::Result<()> {
    for args in [
        &["--help"][..],
        &["--version"],
        &["--help-expert"],
        &["convert", "--help"],
        &["measure", "--help"],
        &["capabilities"],
        &["unknown", "--json"],
        &["normalize", "--json"],
        &["evidence", "list", "absent", "--json"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_regen"))
            .args(args)
            .stdout(fs::File::options().write(true).open("/dev/full")?)
            .output()?;
        assert_eq!(out.status.code(), Some(7), "{args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.starts_with("regen: stdout:"), "{args:?}: {stderr}");
        assert_eq!(stderr.lines().count(), 1, "{args:?}: {stderr}");
    }
    Ok(())
}

#[test]
#[cfg(unix)]
fn closed_pipe_is_an_output_error_not_a_panic() -> std::io::Result<()> {
    let (reader, writer) = std::io::pipe()?;
    drop(reader);
    let out = Command::new(env!("CARGO_BIN_EXE_regen"))
        .arg("--version")
        .stdout(writer)
        .output()?;
    assert_eq!(out.status.code(), Some(7));
    assert!(out.stderr.starts_with(b"regen: stdout:"));
    Ok(())
}

#[test]
#[cfg(all(unix, feature = "mcp"))]
fn mcp_eof_and_closed_output_have_distinct_statuses() -> std::io::Result<()> {
    use std::{io::Write, process::Stdio};
    let eof = Command::new(env!("CARGO_BIN_EXE_regen"))
        .arg("mcp")
        .stdin(Stdio::null())
        .output()?;
    assert!(eof.status.success() && eof.stdout.is_empty() && eof.stderr.is_empty());
    let (reader, writer) = std::io::pipe()?;
    drop(reader);
    let mut server = Command::new(env!("CARGO_BIN_EXE_regen"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(writer)
        .stderr(Stdio::piped())
        .spawn()?;
    server
        .stdin
        .take()
        .ok_or_else(|| std::io::Error::other("missing input"))?
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n")?;
    let out = server.wait_with_output()?;
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stderr.is_empty());
    Ok(())
}

#[test]
fn help_and_version_are_normal_executable_interfaces() {
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("verify-inventory")
    );
    for command in ["rules", "model", "measure", "trace", "capabilities"] {
        let out = Command::new(env!("CARGO_BIN_EXE_regen"))
            .args([command, "--help"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{command}: {:?}", out.stderr);
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains(&format!("regen {command}")));
        assert!(text.contains("--input-elements") && text.contains("--candidate-elements"));
    }
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        format!("regen {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
}
#[cfg(all(windows, target_arch = "x86_64", feature = "executable"))]
fn windows_executable_identity_fixture(
    directory: &Directory,
) -> Result<(PathBuf, impl Fn(&str) -> Output + '_), Box<dyn std::error::Error>> {
    fs::create_dir(directory.0.join("long-runtime-directory"))?;
    let member = "long-runtime-directory/member";
    directory.write(member, b"test");
    let compiled = directory.run(&["compiled-descriptor", "--package", member]);
    assert!(compiled.status.success());
    let descriptor = result(&compiled)["descriptor_utf8"]
        .as_str()
        .ok_or("missing descriptor")?
        .replace("\"compiled-pure\"", "\"windows-x86_64\"");
    directory.write("descriptor.json", descriptor.as_bytes());
    let identity = move |path: &str| {
        let registration = json!({
            "format": "regen.local-executable/2", "adapter_id": "regen-build",
            "executable": path, "argv": [], "descriptor_sha256": regen_core::sha256(descriptor.as_bytes()),
            "target": "windows-x86_64", "isolation": "windows-job-trusted/1", "address_space_bytes": null,
            "members": [{"kind": "executable", "path": path, "bytes": 4, "sha256": regen_core::sha256(b"test")}]
        });
        directory.write("registration.json", registration.to_string().as_bytes());
        directory.run(&[
            "executable-identity",
            "--registration",
            "registration.json",
            "--adapter-descriptor",
            "descriptor.json",
        ])
    };
    Ok((directory.0.join(member).canonicalize()?, identity))
}

#[cfg(all(windows, target_arch = "x86_64", feature = "executable"))]
fn ordinary_windows_fixture_path(verbatim: &str) -> Result<String, &'static str> {
    if let Some(share) = verbatim.strip_prefix(r"\\?\UNC\") {
        Ok(format!(r"\\{share}"))
    } else {
        verbatim
            .strip_prefix(r"\\?\")
            .map(str::to_owned)
            .ok_or("not a verbatim path")
    }
}

#[cfg(all(windows, target_arch = "x86_64", feature = "executable"))]
#[test]
fn executable_identity_accepts_canonical_windows_spellings_but_not_aliases()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = Directory::new();
    let (member, identity) = windows_executable_identity_fixture(&directory)?;
    let verbatim = member.to_str().ok_or("non-UTF-8 fixture path")?;
    let ordinary = ordinary_windows_fixture_path(verbatim)?;
    for path in [verbatim, ordinary.as_str()] {
        let output = identity(path);
        assert!(output.status.success(), "{}", result(&output));
        assert_eq!(result(&output)["execution"], "not_run");
    }
    let (parent, name) = ordinary.rsplit_once('\\').ok_or("no fixture parent")?;
    let output = identity(&format!(r"{parent}\.\{name}"));
    assert!(!output.status.success());
    assert_eq!(result(&output)["diagnostics"][0]["code"], "runtime_closure");
    Ok(())
}

#[cfg(all(windows, target_arch = "x86_64", feature = "executable"))]
#[test]
fn executable_identity_refuses_windows_short_name_alias() -> Result<(), Box<dyn std::error::Error>>
{
    use std::{os::windows::process::CommandExt, path::Path};

    let directory = Directory::new();
    let (canonical, identity) = windows_executable_identity_fixture(&directory)?;
    let verbatim = canonical.to_str().ok_or("non-UTF-8 fixture path")?;
    let ordinary = ordinary_windows_fixture_path(verbatim)?;
    let member = Path::new(&ordinary);
    for ancestor in member.ancestors().skip(1) {
        let Some(name) = ancestor.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let short = Command::new("cmd")
            .args(["/d", "/u", "/v:off", "/c"])
            .raw_arg(r#"for %I in ("%REGEN_TEST_ANCESTOR%") do @echo "%~snxI""#)
            .env("REGEN_TEST_ANCESTOR", ancestor)
            .output()?;
        assert!(short.status.success());
        let (units, remainder) = short.stdout.as_chunks::<2>();
        assert!(remainder.is_empty());
        let short = char::decode_utf16(units.iter().copied().map(u16::from_le_bytes))
            .collect::<Result<String, _>>()?;
        let short = short
            .trim_end_matches(['\r', '\n'])
            .strip_prefix('"')
            .and_then(|name| name.strip_suffix('"'))
            .filter(|name| !name.is_empty())
            .ok_or("missing short path component")?;
        if short.eq_ignore_ascii_case(name) {
            continue;
        }

        let alias = ancestor
            .with_file_name(short)
            .join(member.strip_prefix(ancestor)?);
        assert_eq!(alias.canonicalize()?, canonical);
        assert_eq!(fs::read(&alias)?, b"test");
        let output = identity(alias.to_str().ok_or("non-UTF-8 alias path")?);
        assert!(!output.status.success());
        assert_eq!(result(&output)["diagnostics"][0]["code"], "runtime_closure");
        return Ok(());
    }
    eprintln!("Skipping 8.3 alias: no fixture ancestor has a distinct short name");
    Ok(())
}
#[cfg(unix)]
#[test]
fn offline_json_install_inventory_verification_and_cleanup() {
    let directory = Directory::new();
    directory.fixture(false);
    let output = directory.run(&transform_args());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = result(&output);
    assert_eq!(report["installation"]["outcome"], "new");
    assert_eq!(report["transformation"], "completed");
    assert_eq!(
        report["evaluation"]["provider_diagnostics"],
        json!([]),
        "silent successful invocations are not diagnostic telemetry"
    );
    assert_eq!(
        fs::read(directory.0.join("out/result.json")).unwrap(),
        b"[9007199254740993,false]"
    );
    directory.write(
        "inventory.json",
        &serde_json::to_vec(&report["inventory"]).unwrap(),
    );
    let verified = directory.run(&[
        "verify-inventory",
        "--inventory",
        "inventory.json",
        "--source",
        "result=out/result.json",
    ]);
    assert!(
        verified.status.success(),
        "{}",
        String::from_utf8_lossy(&verified.stderr)
    );
    assert_eq!(
        result(&verified)["verification"]["artifacts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let observed = directory.run(&["recover", "--output", "out", "--action", "observe"]);
    assert_eq!(observed.status.code(), Some(8));
    assert_eq!(result(&observed)["disposition"], "attention_required");
    assert_eq!(result(&observed)["installation"]["outcome"], "new");
    let cleanup = directory.run(&["recover", "--output", "out", "--action", "cleanup"]);
    assert!(cleanup.status.success());
    assert!(!directory.0.join(".regen-recovery-out.json").exists());
}
#[cfg(unix)]
#[test]
fn offline_text_is_decoded_selected_string_with_honest_profile_and_loss() {
    let directory = Directory::new();
    directory.fixture(true);
    let output = directory.run(&[
        "extract-text",
        "--input",
        "input.json",
        "--selection",
        "path.json",
        "--declaration",
        "declaration.json",
        "--request",
        "text",
        "--output",
        "out",
        "--destination",
        "selected.txt",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = result(&output);
    assert_eq!(
        fs::read(directory.0.join("out/selected.txt")).unwrap(),
        "hé😀\r\n".as_bytes()
    );
    assert_eq!(
        report["inventory"]["entries"][0]["artifact"]["profile"]["id"],
        "asset-inventory-and-opaque-copy"
    );
    assert!(
        report["selection"]["loss"]
            .as_str()
            .unwrap()
            .contains("no whole-input inverse")
    );
}
#[test]
fn invalid_json_unknown_profile_and_nonstring_never_replace_previous_output() {
    let directory = Directory::new();
    directory.fixture(false);
    fs::create_dir(directory.0.join("out")).unwrap();
    directory.write("out/previous.txt", b"last good generation");
    directory.write("input.json", br#"{"x":false,"x":null}"#);
    let output = directory.run(&transform_args());
    assert_eq!(output.status.code(), Some(2));
    let report = result(&output);
    assert_eq!(report["diagnostics"][0]["code"], "duplicate_key");
    assert_eq!(report["transformation"], "not_accepted");
    assert!(output.stderr.is_empty());
    assert!(!directory.0.join(".regen-recovery-out.json").exists());
    directory.fixture(false);
    let mut declaration: Value =
        serde_json::from_slice(&fs::read(directory.0.join("declaration.json")).unwrap()).unwrap();
    declaration["profile"]["id"] = "unknown-profile".into();
    directory.write(
        "declaration.json",
        &serde_json::to_vec(&declaration).unwrap(),
    );
    assert!(!directory.run(&transform_args()).status.success());
    directory.fixture(true);
    directory.write("path.json", br#"[{"kind":"key","key":"falsy"}]"#);
    let output = directory.run(&[
        "extract-text",
        "--input",
        "input.json",
        "--selection",
        "path.json",
        "--declaration",
        "declaration.json",
        "--request",
        "text",
        "--output",
        "out",
        "--destination",
        "selected.txt",
    ]);
    assert_eq!(output.status.code(), Some(2));
    let failed = result(&output);
    let observations = failed["provider_diagnostics"].as_array().unwrap();
    assert_eq!(observations.len(), 1);
    assert_eq!(observations[0]["request_id"], "text");
    assert_eq!(observations[0]["stage"], "provider_operation");
    assert_eq!(observations[0]["diagnostics"][0]["severity"], "error");
    assert!(
        observations[0]["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("string")
    );
    assert!(output.stderr.is_empty());
    assert_eq!(
        fs::read(directory.0.join("out/previous.txt")).unwrap(),
        b"last good generation"
    );
}
#[test]
fn ordinary_data_cannot_bypass_report_schema_or_replace_previous_output() {
    for existing_output in [false, true] {
        let directory = Directory::new();
        directory.fixture(false);
        if existing_output {
            fs::create_dir(directory.0.join("out")).unwrap();
            directory.write("out/previous.txt", b"last good generation");
        }
        let mut declaration: Value =
            serde_json::from_slice(&fs::read(directory.0.join("declaration.json")).unwrap())
                .unwrap();
        declaration["kind"] = "report".into();
        directory.write(
            "declaration.json",
            &serde_json::to_vec(&declaration).unwrap(),
        );
        let output = directory.run(&transform_args());
        assert_eq!(output.status.code(), Some(7));
        let report = result(&output);
        assert_eq!(report["transformation"], "not_accepted");
        assert_eq!(report["diagnostics"][0]["code"], "protocol_error");
        assert_eq!(report["diagnostics"][0]["phase"], "output");
        assert_eq!(report["installation"], "not_attempted");
        assert!(!directory.0.join("out/result.json").exists());
        assert!(!directory.0.join(".regen-recovery-out.json").exists());
        if existing_output {
            assert_eq!(
                fs::read(directory.0.join("out/previous.txt")).unwrap(),
                b"last good generation"
            );
            assert_eq!(fs::read_dir(directory.0.join("out")).unwrap().count(), 1);
        } else {
            assert!(!directory.0.join("out").exists());
        }
    }
}
#[test]
fn installation_failure_is_separate_from_completed_transformation() {
    let directory = Directory::new();
    directory.fixture(false);
    directory.write("out", b"protected existing file");
    let output = directory.run(&transform_args());
    assert_eq!(output.status.code(), Some(8));
    let report = result(&output);
    assert_eq!(report["transformation"], "completed");
    assert_eq!(report["installation"]["outcome"], "old");
    assert!(report["inventory"]["entries"].as_array().is_some());
    assert_eq!(
        fs::read(directory.0.join("out")).unwrap(),
        b"protected existing file"
    );
}
#[cfg(unix)]
#[test]
fn divergent_installed_tree_is_uncertain_and_not_silently_recovered() {
    let directory = Directory::new();
    directory.fixture(false);
    assert!(directory.run(&transform_args()).status.success());
    directory.write("out/result.json", b"unexpected user change");
    let output = directory.run(&["recover", "--output", "out", "--action", "observe"]);
    assert_eq!(output.status.code(), Some(8));
    assert_eq!(result(&output)["installation"]["outcome"], "uncertain");
    assert!(
        !directory
            .run(&["recover", "--output", "out", "--action", "finish-new"])
            .status
            .success()
    );
    assert_eq!(
        fs::read(directory.0.join("out/result.json")).unwrap(),
        b"unexpected user change"
    );
}

#[cfg(unix)]
#[test]
fn invalid_native_argument_bytes_are_typed_usage_errors_not_panics() {
    use std::os::unix::ffi::OsStringExt;
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .arg("transform")
        .arg(std::ffi::OsString::from_vec(vec![0xff]))
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(result(&output)["diagnostics"][0]["code"], "usage");
    assert!(output.stderr.is_empty());
}

#[test]
fn ordinary_build_cli_exposes_native_parser_cause_and_keeps_previous_generation() {
    let directory = Directory::new();
    directory.fixture(false);
    let prepared = directory.run(&transform_args());
    assert!(
        prepared.status.success(),
        "{}",
        String::from_utf8_lossy(&prepared.stderr)
    );
    let cleanup = directory.run(&["recover", "--output", "out", "--action", "cleanup"]);
    assert!(
        cleanup.status.success(),
        "{}",
        String::from_utf8_lossy(&cleanup.stderr)
    );
    let prepared = result(&prepared);
    let mut plan = prepared["evaluation"]["plan"].clone();
    let policy = &prepared["evaluation"]["nodes"][0]["policy"];
    let parser = json!({"format":"regen.parse-config/1","profile":plan["nodes"][0]["operation"]["profile"],
        "mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"});
    let validator = &policy["extractor"];
    let mut sources = vec![
        "input=input.json".to_owned(),
        "configuration=select.json".to_owned(),
    ];
    for resource in plan["nodes"][0]["resources"]["resources"]
        .as_array_mut()
        .unwrap()
    {
        let id = resource["artifact"]["id"].as_str().unwrap().to_owned();
        let bytes = match id.as_str() {
            "common-schema" => regen_core::COMMON_SCHEMA_BYTES.to_vec(),
            "profiles" => regen_core::PROFILES_BYTES.to_vec(),
            "output-declaration" => fs::read(directory.0.join("declaration.json")).unwrap(),
            "source-parser-config" | "output-parser-config" => serde_json::to_vec(&parser).unwrap(),
            "evaluation-policy" => serde_json::to_vec(policy).unwrap(),
            "format-validator" => serde_json::to_vec(validator).unwrap(),
            other => panic!("unexpected ordinary resource {other}"),
        };
        let path = format!("{id}.metadata");
        directory.write(&path, &bytes);
        resource["artifact"]["bytes"] = (bytes.len() as u64).into();
        resource["artifact"]["sha256"] = regen_core::sha256(&bytes).into();
        sources.push(format!("{id}={path}"));
    }
    let invalid = br#"{"duplicate":1,"duplicate":2}"#;
    directory.write("input.json", invalid);
    plan["inputs"][0]["bytes"] = (invalid.len() as u64).into();
    plan["inputs"][0]["sha256"] = regen_core::sha256(invalid).into();
    plan["destinations"] = json!([{"artifact_id":"result","relative_path":"result.json"}]);
    let limits = regen_core::contracts::Limits::bounded();
    let bytes = serde_json::to_vec(&plan).unwrap();
    let document = regen_formats::json::Document::parse(&bytes, &limits).unwrap();
    let closure = regen_build::wire::with_plan(&document, |plan| {
        regen_build::resource_closure_sha256(plan.nodes[0].resources)
    })
    .unwrap();
    plan["nodes"][0]["resources"]["closure_sha256"] = closure.into();
    directory.write("plan.json", &serde_json::to_vec(&plan).unwrap());
    let package_bytes = fs::read(env!("CARGO_BIN_EXE_regen")).unwrap();
    directory.write("package.bin", &package_bytes);
    let package = regen_build::PackageIdentity::from_bytes(
        &package_bytes,
        limits.stream_bytes,
        &regen_core::NeverCancel,
    )
    .unwrap();
    let descriptor = regen_build::json::with_descriptor(&package, |descriptor| {
        regen_build::descriptor_json(descriptor, limits.control_bytes)
    })
    .unwrap();
    directory.write("descriptor.json", &descriptor);
    directory.write(
        "runtime.json",
        &serde_json::to_vec(&json!({"compiled_package_sha256":package.sha256(),
        "runtime_custody":"not_independently_qualified","isolation":"trusted_in_process"}))
        .unwrap(),
    );
    let mut args = vec![
        "build",
        "--package",
        "package.bin",
        "--descriptor",
        "descriptor.json",
        "--runtime-closure",
        "runtime.json",
        "--plan",
        "plan.json",
        "--request",
        "native-cli-failure",
        "--output",
        "out",
    ];
    for source in &sources {
        args.extend(["--source", source.as_str()]);
    }
    let output = directory.run(&args);
    assert_eq!(
        output.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let failed = result(&output);
    assert_eq!(failed["transformation"], "not_accepted");
    assert_eq!(failed["installation"], "not_attempted");
    let record = &failed["provider_diagnostics"][0];
    assert_eq!(record["request_id"], "native-cli-failure");
    assert_eq!(record["node_id"], "baseline");
    assert_eq!(record["stage"], "original_format_validity");
    assert_eq!(record["operation"]["operation"], "parse");
    assert_eq!(record["disposition"], "invalid_input");
    assert_eq!(record["diagnostics"][0]["code"], "duplicate_key");
    assert!(output.stderr.is_empty());
    assert_eq!(
        fs::read(directory.0.join("out/result.json")).unwrap(),
        b"[9007199254740993,false]"
    );
    assert!(!directory.0.join(".regen-recovery-out.json").exists());
}
