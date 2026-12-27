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
            "regen-simple-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, path: &str, bytes: &[u8]) {
        fs::write(self.0.join(path), bytes).unwrap();
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_regen"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
    fn select(&self, pointer: &str, output: &str) -> Output {
        self.run(&[
            "select",
            "--input",
            "data.json",
            "--pointer",
            pointer,
            "--output",
            output,
            "--json",
        ])
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn report(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "{e}: stdout={}, stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}
fn success(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "stdout={}, stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    report(output)
}

#[cfg(unix)]
#[test]
fn pointers_preserve_root_empty_names_escapes_and_input_typed_indices() {
    let directory = Directory::new();
    directory.write("data.json", br#"{"":"empty","a/b":{"~key":[false,null,{"01":"object-key","~1":"single-pass"}]},"01":"numeric-key"}"#);
    let cases: &[(&str, &[u8])] = &[
        ("", br#"[{"":"empty","a/b":{"~key":[false,null,{"01":"object-key","~1":"single-pass"}]},"01":"numeric-key"}]"#),
        ("/", br#"["empty"]"#),
        ("/a~1b/~0key/0", b"[false]"),
        ("/a~1b/~0key/1", b"[null]"),
        ("/a~1b/~0key/2/01", br#"["object-key"]"#),
        ("/a~1b/~0key/2/~01", br#"["single-pass"]"#),
        ("/01", br#"["numeric-key"]"#),
    ];
    for (at, (pointer, expected)) in cases.iter().enumerate() {
        let output = format!("out-{at}");
        let observed = success(&directory.select(pointer, &output));
        assert_eq!(
            fs::read(directory.0.join(format!("{output}/result.json"))).unwrap(),
            *expected
        );
        assert_eq!(
            observed["inventory"]["entries"][0]["artifact"]["profile"]["sha256"],
            regen_build::PROFILES_SHA256
        );
    }
}

#[cfg(unix)]
#[test]
fn selection_keeps_exact_scalar_types_and_decimal_spelling() {
    let directory = Directory::new();
    for (at, source) in [
        "false",
        "null",
        "9007199254740993",
        "1234567890123456789012345678901234567890",
        "1.2300e+400",
        "-0",
        "\"text\"",
    ]
    .iter()
    .enumerate()
    {
        directory.write("data.json", source.as_bytes());
        let output = format!("scalar-{at}");
        success(&directory.select("", &output));
        assert_eq!(
            fs::read(directory.0.join(format!("{output}/result.json"))).unwrap(),
            format!("[{source}]").as_bytes()
        );
    }
}

#[test]
fn invalid_pointers_never_replace_existing_output() {
    let directory = Directory::new();
    directory.write("data.json", br#"{"array":[false,null],"scalar":false}"#);
    fs::create_dir(directory.0.join("out")).unwrap();
    directory.write("out/last-good", b"untouched");
    for pointer in [
        "not-a-pointer",
        "/missing",
        "/array/01",
        "/array/-",
        "/array/+1",
        "/array/1.0",
        "/array/2",
        "/array/999999999999999999999999999",
        "/array/",
        "/scalar/x",
        "/bad~",
        "/bad~2",
    ] {
        let output = directory.select(pointer, "out");
        assert_eq!(
            output.status.code(),
            Some(2),
            "{pointer}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(report(&output)["installation"], "not_attempted");
        assert_eq!(
            fs::read(directory.0.join("out/last-good")).unwrap(),
            b"untouched"
        );
        assert!(!directory.0.join(".regen-recovery-out.json").exists());
    }
}

#[cfg(unix)]
#[test]
fn text_is_exact_decoded_string_bytes_and_never_coerces() {
    let directory = Directory::new();
    directory.write("data.json", br#"{"text":"h\u00e9\ud83d\ude00\r\n\u0000","no":false,"null":null,"number":9007199254740993,"array":[],"object":{}}"#);
    let output = directory.run(&[
        "extract-text",
        "--input",
        "data.json",
        "--pointer",
        "/text",
        "--output",
        "out",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("out/result.txt"));
    assert_eq!(
        fs::read(directory.0.join("out/result.txt")).unwrap(),
        "hé😀\r\n\0".as_bytes()
    );
    for pointer in ["/no", "/null", "/number", "/array", "/object", ""] {
        let output = directory.run(&[
            "extract-text",
            "--input",
            "data.json",
            "--pointer",
            pointer,
            "--output",
            "out",
            "--json",
        ]);
        assert_eq!(output.status.code(), Some(2));
        let failed = report(&output);
        assert_eq!(failed["transformation"], "not_accepted");
        assert_eq!(
            fs::read(directory.0.join("out/result.txt")).unwrap(),
            "hé😀\r\n\0".as_bytes()
        );
    }
    directory.write("data.json", br#""root string""#);
    let output = directory.run(&[
        "extract-text",
        "--input",
        "data.json",
        "--pointer",
        "",
        "--output",
        "root-text",
        "--json",
    ]);
    success(&output);
    assert_eq!(
        fs::read(directory.0.join("root-text/result.txt")).unwrap(),
        b"root string"
    );
}

#[test]
fn arguments_and_source_output_overlap_fail_closed() {
    let directory = Directory::new();
    fs::create_dir(directory.0.join("source")).unwrap();
    let original = br#"{"x":1}"#;
    directory.write("source/data.json", original);
    for output in ["source", "SOURCE", "source/data.json", ".", ".."] {
        let result = directory.run(&[
            "select",
            "--input",
            "source/data.json",
            "--pointer",
            "/x",
            "--output",
            output,
            "--json",
        ]);
        assert_eq!(result.status.code(), Some(2));
        assert_eq!(
            fs::read(directory.0.join("source/data.json")).unwrap(),
            original
        );
    }
    directory.write("data.json", original);
    for extra in [
        vec!["--unknown", "x"],
        vec!["--pointer", "/x"],
        vec!["--json"],
        vec!["--selection", "path.json"],
    ] {
        let mut args = vec![
            "select",
            "--input",
            "data.json",
            "--pointer",
            "/x",
            "--output",
            "out",
            "--json",
        ];
        args.extend(extra);
        assert_eq!(directory.run(&args).status.code(), Some(2));
    }
    for args in [
        vec![
            "select",
            "--input",
            "data.json",
            "--output",
            "out",
            "--json",
        ],
        vec![
            "select",
            "--input",
            "data.json",
            "--pointer",
            "/x",
            "--json",
        ],
        vec![
            "extract-text",
            "--input",
            "data.json",
            "--pointer",
            "/x",
            "--selection",
            "path.json",
            "--output",
            "out",
            "--json",
        ],
    ] {
        assert_eq!(directory.run(&args).status.code(), Some(2));
    }
    fs::create_dir(directory.0.join("controls")).unwrap();
    directory.write("controls/declaration.json", b"{}");
    let output = directory.run(&[
        "select",
        "--input",
        "data.json",
        "--pointer",
        "/x",
        "--declaration",
        "controls/declaration.json",
        "--output",
        "controls",
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        report(&output)["diagnostics"][0]["code"],
        "input_output_overlap"
    );
    assert_eq!(
        fs::read(directory.0.join("controls/declaration.json")).unwrap(),
        b"{}"
    );
}

#[cfg(unix)]
#[test]
fn defaults_are_observed_stable_and_equivalent_to_explicit_controls() {
    let directory = Directory::new();
    directory.write("data.json", br#"{"x":9007199254740993}"#);
    let first = success(&directory.select("/x", "first"));
    let second = success(&directory.select("/x", "second"));
    for field in [
        "convenience",
        "closure",
        "inventory",
        "selection",
        "evaluation",
    ] {
        assert_eq!(first[field], second[field], "{field}");
    }
    assert_eq!(
        first["convenience"]["declaration"]["maximum_bytes"],
        regen_core::contracts::Limits::bounded()
            .output_bytes
            .min(regen_core::contracts::Limits::bounded().stream_bytes)
            .min(regen_core::contracts::Limits::bounded().memory_bytes / 8)
    );
    directory.write(
        "declaration.json",
        &serde_json::to_vec(&first["convenience"]["declaration"]).unwrap(),
    );
    let request = first["convenience"]["request_id"].as_str().unwrap();
    let root = directory.0.to_str().unwrap();
    let explicit = success(&directory.run(&[
        "select",
        "--root",
        root,
        "--input",
        "data.json",
        "--pointer",
        "/x",
        "--output",
        "explicit",
        "--destination",
        "chosen.json",
        "--request",
        request,
        "--declaration",
        "declaration.json",
        "--json",
    ]));
    for field in ["closure", "inventory", "selection", "evaluation"] {
        assert_eq!(first[field], explicit[field], "{field}");
    }
    assert_eq!(
        fs::read(directory.0.join("first/result.json")).unwrap(),
        fs::read(directory.0.join("explicit/chosen.json")).unwrap()
    );
    directory.write(
        "config.json",
        &serde_json::to_vec(&first["convenience"]["configuration"]).unwrap(),
    );
    let expert = success(&directory.run(&[
        "transform",
        "--root",
        root,
        "--input",
        "data.json",
        "--kind",
        "select",
        "--config",
        "config.json",
        "--declaration",
        "declaration.json",
        "--request",
        request,
        "--output",
        "expert",
        "--destination",
        "result.json",
    ]));
    assert!(expert.get("convenience").is_none());
    for field in ["closure", "inventory", "selection", "evaluation"] {
        assert_eq!(first[field], expert[field], "{field}");
    }
    assert_eq!(
        expert["installation"]["recovery"],
        ".regen-recovery-expert.json"
    );
    let journal = fs::read(directory.0.join(".regen-recovery-expert.json")).unwrap();
    let rejected = directory.select("/x", "expert");
    assert_eq!(rejected.status.code(), Some(8));
    assert_eq!(report(&rejected)["installation"]["outcome"], "old");
    assert_eq!(
        fs::read(directory.0.join(".regen-recovery-expert.json")).unwrap(),
        journal
    );
    assert_eq!(
        fs::read(directory.0.join("expert/result.json")).unwrap(),
        b"[9007199254740993]"
    );
    let caller = success(&directory.run(&[
        "select",
        "--input",
        "data.json",
        "--pointer",
        "/x",
        "--request",
        "caller-request",
        "--output",
        "caller",
        "--json",
    ]));
    assert_eq!(caller["convenience"]["request_id"], "caller-request");
    assert_eq!(caller["inventory"]["request_id"], "caller-request");
    assert_eq!(
        fs::read(directory.0.join("caller/result.json")).unwrap(),
        b"[9007199254740993]"
    );
    let caller_directory = Directory::new();
    let human = caller_directory.run(&[
        "select",
        "--root",
        root,
        "--input",
        "data.json",
        "--pointer",
        "/x",
        "--output",
        "human",
    ]);
    assert!(
        human.status.success(),
        "{}",
        String::from_utf8_lossy(&human.stderr)
    );
    assert!(String::from_utf8_lossy(&human.stdout).contains("human/result.json"));
    assert!(String::from_utf8_lossy(&human.stdout).contains(root));
    assert_eq!(
        fs::read(directory.0.join("human/result.json")).unwrap(),
        b"[9007199254740993]"
    );
    directory.write("data.json", br#"{"x":9007199254740994}"#);
    let changed = success(&directory.select("/x", "changed"));
    assert_ne!(
        first["convenience"]["request_id"],
        changed["convenience"]["request_id"]
    );
    let other_pointer = success(&directory.select("", "other-pointer"));
    assert_ne!(
        changed["convenience"]["request_id"],
        other_pointer["convenience"]["request_id"]
    );
    let mut declaration = first["convenience"]["declaration"].clone();
    declaration["maximum_bytes"] = 4096.into();
    directory.write(
        "declaration.json",
        &serde_json::to_vec(&declaration).unwrap(),
    );
    let changed_declaration = success(&directory.run(&[
        "select",
        "--input",
        "data.json",
        "--pointer",
        "/x",
        "--declaration",
        "declaration.json",
        "--output",
        "changed-declaration",
        "--json",
    ]));
    assert_ne!(
        changed["convenience"]["request_id"],
        changed_declaration["convenience"]["request_id"]
    );
}

#[cfg(unix)]
#[test]
fn explicit_text_controls_and_bounds_keep_the_same_engine_and_old_output() {
    let directory = Directory::new();
    directory.write("data.json", br#"{"text":"exact\r\n"}"#);
    let args = [
        "extract-text",
        "--input",
        "data.json",
        "--pointer",
        "/text",
        "--output",
        "first",
        "--json",
    ];
    let first = success(&directory.run(&args));
    assert_eq!(
        first["inventory"]["entries"][0]["artifact"]["profile"]["id"],
        "asset-inventory-and-opaque-copy"
    );
    assert_eq!(
        first["inventory"]["entries"][0]["artifact"]["profile"]["sha256"],
        regen_build::PROFILES_SHA256
    );
    let second = success(&directory.run(&[
        "extract-text",
        "--input",
        "data.json",
        "--pointer",
        "/text",
        "--output",
        "second",
        "--json",
    ]));
    for field in [
        "convenience",
        "closure",
        "inventory",
        "selection",
        "evaluation",
    ] {
        assert_eq!(first[field], second[field], "{field}");
    }
    directory.write(
        "path.json",
        &serde_json::to_vec(&first["convenience"]["configuration"]).unwrap(),
    );
    directory.write(
        "declaration.json",
        &serde_json::to_vec(&first["convenience"]["declaration"]).unwrap(),
    );
    let expert = success(&directory.run(&[
        "extract-text",
        "--root",
        directory.0.to_str().unwrap(),
        "--input",
        "data.json",
        "--selection",
        "path.json",
        "--declaration",
        "declaration.json",
        "--request",
        first["convenience"]["request_id"].as_str().unwrap(),
        "--output",
        "expert",
        "--destination",
        "exact.txt",
    ]));
    assert!(expert.get("convenience").is_none());
    for field in ["closure", "inventory", "selection", "evaluation"] {
        assert_eq!(first[field], expert[field], "{field}");
    }
    assert_eq!(
        fs::read(directory.0.join("expert/exact.txt")).unwrap(),
        b"exact\r\n"
    );
    assert_eq!(
        expert["installation"]["recovery"],
        ".regen-recovery-expert.json"
    );
    let journal = fs::read(directory.0.join(".regen-recovery-expert.json")).unwrap();
    let rejected = directory.run(&[
        "extract-text",
        "--input",
        "data.json",
        "--pointer",
        "/text",
        "--output",
        "expert",
        "--json",
    ]);
    assert_eq!(rejected.status.code(), Some(8));
    assert_eq!(report(&rejected)["installation"]["outcome"], "old");
    assert_eq!(
        fs::read(directory.0.join(".regen-recovery-expert.json")).unwrap(),
        journal
    );
    assert_eq!(
        fs::read(directory.0.join("expert/exact.txt")).unwrap(),
        b"exact\r\n"
    );
    let mut declaration = first["convenience"]["declaration"].clone();
    declaration["maximum_bytes"] = 1.into();
    directory.write(
        "declaration.json",
        &serde_json::to_vec(&declaration).unwrap(),
    );
    let failed = directory.run(&[
        "extract-text",
        "--input",
        "data.json",
        "--pointer",
        "/text",
        "--declaration",
        "declaration.json",
        "--output",
        "first",
        "--json",
    ]);
    assert!(!failed.status.success());
    assert_eq!(report(&failed)["installation"], "not_attempted");
    assert_eq!(
        fs::read(directory.0.join("first/result.txt")).unwrap(),
        b"exact\r\n"
    );
}

#[cfg(unix)]
#[test]
fn repeated_pointer_installs_complete_only_their_own_verified_receipts() {
    for (command, destination, expected) in [
        ("select", "result.json", br#"["first\r\n"]"#.as_slice()),
        ("extract-text", "result.txt", b"first\r\n".as_slice()),
    ] {
        let directory = Directory::new();
        directory.write("data.json", br#"{"text":"first\r\n"}"#);
        let args = [
            command,
            "--input",
            "data.json",
            "--pointer",
            "/text",
            "--output",
            "out",
            "--json",
        ];
        let first = success(&directory.run(&args));
        // A repeated identical install finds the accepted tree in place and writes nothing.
        for (observed, outcome) in [
            (&first, "new"),
            (&success(&directory.run(&args)), "unchanged"),
        ] {
            assert_eq!(observed["installation_initial"]["outcome"], outcome);
            assert_eq!(
                observed["installation_initial"]["recovery"],
                if outcome == "new" {
                    json!(".regen-recovery-out.json")
                } else {
                    Value::Null
                }
            );
            assert_eq!(observed["installation"]["outcome"], outcome);
            assert_eq!(observed["installation"]["synchronized"], true);
            assert_eq!(observed["installation"]["cleanup_pending"], false);
            assert_eq!(observed["installation"]["error"], Value::Null);
            assert_eq!(observed["installation"]["recovery"], Value::Null);
            assert_eq!(
                fs::read(directory.0.join("out").join(destination)).unwrap(),
                expected
            );
            assert!(!directory.0.join(".regen-recovery-out.json").exists());
            assert!(!directory.0.join(".regen-stage-out").exists());
            assert!(!directory.0.join(".regen-old-out").exists());
        }
        directory.write("data.json", br#"{"text":"changed\u0000"}"#);
        let changed = success(&directory.run(&args));
        assert_ne!(
            first["convenience"]["request_id"],
            changed["convenience"]["request_id"]
        );
        assert_eq!(changed["installation"]["outcome"], "new");
        assert_eq!(changed["installation"]["recovery"], Value::Null);
        assert!(!directory.0.join(".regen-recovery-out.json").exists());
        assert_eq!(
            fs::read(directory.0.join("out").join(destination)).unwrap(),
            if command == "select" {
                br#"["changed\u0000"]"#.as_slice()
            } else {
                b"changed\0".as_slice()
            }
        );
        let retained_output = fs::read(directory.0.join("out").join(destination)).unwrap();
        directory.write("data.json", b"{invalid");
        let invalid = directory.run(&args);
        assert_eq!(invalid.status.code(), Some(2));
        assert_eq!(report(&invalid)["installation"], "not_attempted");
        assert_eq!(
            fs::read(directory.0.join("out").join(destination)).unwrap(),
            retained_output
        );
        assert!(!directory.0.join(".regen-recovery-out.json").exists());
    }
}

#[test]
fn collection_identity_binds_named_bytes_not_paths_or_flag_order() {
    let directory = Directory::new();
    directory.write("data.json", b"[false]");
    directory.write("a.json", b"[null]");
    directory.write("z.json", b"[9007199254740993]");
    directory.write("copy.json", b"[null]");
    directory.write("config.json", br#"{"format":"regen.collect-config/1","input_roles":["input"],"order":"invocation_input_order","flatten":"one_sequence_level","missing":"reject"}"#);
    let run = |sources: &[&str]| {
        let mut args = vec![
            "collect",
            "--input",
            "data.json",
            "--config",
            "config.json",
            "--output",
            "out",
            "--json",
        ];
        args.extend_from_slice(sources);
        directory.run(&args)
    };
    let first = success(&run(&["--source", "z=z.json", "--source", "a=a.json"]));
    assert_eq!(
        fs::read(directory.0.join("out/result.json")).unwrap(),
        b"[false,null,9007199254740993]"
    );
    let relocated = success(&run(&["--source", "a=copy.json", "--source", "z=z.json"]));
    assert_eq!(
        first["convenience"]["request_id"],
        relocated["convenience"]["request_id"]
    );
    directory.write("copy.json", b"[true]");
    let changed = success(&run(&["--source", "a=copy.json", "--source", "z=z.json"]));
    assert_ne!(
        first["convenience"]["request_id"],
        changed["convenience"]["request_id"]
    );
    assert_eq!(
        fs::read(directory.0.join("out/result.json")).unwrap(),
        b"[false,true,9007199254740993]"
    );
    directory.write("copy.json", b"{invalid");
    let rejected = run(&["--source", "a=copy.json"]);
    assert_eq!(rejected.status.code(), Some(2));
    assert_eq!(
        fs::read(directory.0.join("out/result.json")).unwrap(),
        b"[false,true,9007199254740993]"
    );
    assert!(!directory.0.join(".regen-recovery-out.json").exists());
}

#[test]
fn configured_commands_preserve_inputs_and_prior_recovery_authority() {
    let directory = Directory::new();
    directory.write("data.json", br#"{"value":false}"#);
    directory.write("config.json", br#"{"format":"regen.project-config/1","fields":[{"name":"kept","source":[{"kind":"key","key":"value"}],"missing":"reject"}],"unselected":"explicit_exclusion"}"#);
    let run = |output| {
        directory.run(&[
            "project",
            "--input",
            "data.json",
            "--config",
            "config.json",
            "--output",
            output,
            "--json",
        ])
    };
    let source = fs::read(directory.0.join("data.json")).unwrap();
    let config = fs::read(directory.0.join("config.json")).unwrap();
    for output in ["data.json", "config.json", "CONFIG.JSON"] {
        assert_eq!(run(output).status.code(), Some(2));
        assert_eq!(fs::read(directory.0.join("data.json")).unwrap(), source);
        assert_eq!(fs::read(directory.0.join("config.json")).unwrap(), config);
    }
    success(&run("out"));
    directory.write(".regen-recovery-out.json", b"foreign recovery state");
    let refused = run("out");
    assert_eq!(refused.status.code(), Some(8));
    assert_eq!(
        fs::read(directory.0.join("out/result.json")).unwrap(),
        br#"{"kept":false}"#
    );
    assert_eq!(
        fs::read(directory.0.join(".regen-recovery-out.json")).unwrap(),
        b"foreign recovery state"
    );
}

#[cfg(feature = "toml")]
#[test]
fn receiver_hazards_distinguish_zero_and_the_binary64_integer_boundary()
-> Result<(), Box<dyn std::error::Error>> {
    for (token, inexact) in [
        ("0.0", 0),
        ("1e-325", 1),
        ("5e-324", 1),
        ("9007199254740992", 0),
        ("9007199254740993", 1),
    ] {
        let dir = Directory::new();
        fs::write(dir.0.join("policy.toml"), format!("v = {token}\n"))?;
        let run = success(&dir.run(&[
            "roundtrip",
            "--from",
            "toml",
            "--via",
            "json",
            "--input",
            "policy.toml",
            "--output",
            "checked",
            "--relation",
            "toml-values",
            "--evidence",
            "none",
            "--json",
        ]));
        let forward = fs::read_to_string(dir.0.join("checked/forward.json"))?;
        let offset = forward.find(token).ok_or("numeric spelling changed")?;
        let record: Value =
            serde_json::from_slice(&fs::read(dir.0.join("checked/regen-roundtrip.json"))?)?;
        assert_eq!(
            record.pointer("/relation/verdict").ok_or("verdict")?,
            "pass",
            "{token}"
        );
        let hazards = run.get("receiver_hazards").ok_or("run hazards")?;
        assert_eq!(
            hazards,
            record.get("receiver_hazards").ok_or("record hazards")?
        );
        assert_eq!(
            hazards,
            &json!({
                "binary64_inexact":inexact, "first_inexact_byte":(inexact==1).then_some(offset),
                "unchecked_numbers":0,"negative_zeros":0
            }),
            "{token}"
        );
    }
    Ok(())
}
