// SPDX-License-Identifier: Apache-2.0
//! Check node memo reuse against the installed package and real process state.
use serde_json::{Value, json};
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
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "regen-incremental-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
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
/// Every regular file below `root`, by relative path.
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    files
}
#[cfg(unix)]
fn stamp(path: &Path) -> (u64, i64, i64) {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::metadata(path).unwrap();
    (metadata.ino(), metadata.mtime(), metadata.mtime_nsec())
}

/// A one-node build plan prepared from an ordinary `transform` report, with
/// every resource written as a file under the root.
fn prepare(directory: &Directory, input: &[u8]) -> Vec<String> {
    directory.write(
        "input.json",
        br#"{"number":9007199254740993,"falsy":false}"#,
    );
    directory.write("select.json", br#"{"format":"regen.select-config/1","paths":[[{"kind":"key","key":"number"}],[{"kind":"key","key":"falsy"}]],"missing":"reject"}"#);
    directory.write("declaration.json", &serde_json::to_vec(&json!({"id":"result","role":"primary","media_type":"application/json","profile":{"id":"json-rfc8259-unique-utf8","version":"1.0.0","sha256":regen_build::PROFILES_SHA256},"kind":"primary_required","maximum_bytes":4096})).unwrap());
    let prepared = directory.run(&[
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
        "incremental",
        "--output",
        "prepared",
        "--destination",
        "result.json",
    ]);
    assert!(
        prepared.status.success(),
        "{}",
        String::from_utf8_lossy(&prepared.stderr)
    );
    let prepared = result(&prepared);
    if prepared["installation"]["outcome"] == "new" {
        assert!(
            directory
                .run(&["recover", "--output", "prepared", "--action", "cleanup"])
                .status
                .success()
        );
    }
    let mut plan = prepared["evaluation"]["plan"].clone();
    let policy = &prepared["evaluation"]["nodes"][0]["policy"];
    let parser = json!({"format":"regen.parse-config/1","profile":plan["nodes"][0]["operation"]["profile"],
        "mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"});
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
            "format-validator" => serde_json::to_vec(&policy["extractor"]).unwrap(),
            other => panic!("unexpected ordinary resource {other}"),
        };
        let path = format!("{id}.metadata");
        directory.write(&path, &bytes);
        resource["artifact"]["bytes"] = (bytes.len() as u64).into();
        resource["artifact"]["sha256"] = regen_core::sha256(&bytes).into();
        sources.push(format!("{id}={path}"));
    }
    directory.write("input.json", input);
    plan["inputs"][0]["bytes"] = (input.len() as u64).into();
    plan["inputs"][0]["sha256"] = regen_core::sha256(input).into();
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
    let descriptor = regen_build::json::with_descriptor(&package, |d| {
        regen_build::descriptor_json(d, limits.control_bytes)
    })
    .unwrap();
    directory.write("descriptor.json", &descriptor);
    directory.write(
        "runtime.json",
        &serde_json::to_vec(&json!({"compiled_package_sha256":package.sha256(),
        "runtime_custody":"not_independently_qualified","isolation":"trusted_in_process"}))
        .unwrap(),
    );
    sources
}
fn build(directory: &Directory, sources: &[String], memo: Option<&str>) -> Value {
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
        "incremental",
        "--output",
        "out",
    ];
    if let Some(memo) = memo {
        args.extend(["--memo-cache", memo]);
    }
    for source in sources {
        args.extend(["--source", source.as_str()]);
    }
    let output = directory.run(&args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = result(&output);
    if report["installation"]["outcome"] == "new" {
        let cleanup = directory.run(&["recover", "--output", "out", "--action", "cleanup"]);
        assert!(
            cleanup.status.success(),
            "{}",
            String::from_utf8_lossy(&cleanup.stderr)
        );
    }
    report
}

#[test]
fn build_memo_reuses_unchanged_nodes_and_recreates_changed_ones() {
    let directory = Directory::new();
    let input: &[u8] = br#"{"number":9007199254740993,"falsy":false}"#;
    let sources = prepare(&directory, input);
    let first = build(&directory, &sources, Some("memo"));
    assert_eq!(first["installation"]["outcome"], "new");
    assert_eq!(first["nodes"][0]["memo"]["outcome"], "recreated");
    assert_eq!(first["nodes"][0]["memo"]["reason"], "no_entry");
    assert_eq!(first["nodes"][0]["memo"]["stored"], true);
    #[cfg(unix)]
    let installed = directory.0.join("out/result.json");
    #[cfg(unix)]
    let before = stamp(&installed);
    std::thread::sleep(std::time::Duration::from_millis(20));

    let second = build(&directory, &sources, Some("memo"));
    assert_eq!(second["nodes"][0]["memo"]["outcome"], "reused");
    assert_eq!(
        second["nodes"][0]["memo"]["key_sha256"],
        first["nodes"][0]["memo"]["key_sha256"]
    );
    assert_eq!(second["installation"]["outcome"], "unchanged");
    assert_eq!(second["installation"]["recovery"], Value::Null);
    #[cfg(unix)]
    assert_eq!(
        stamp(&installed),
        before,
        "the installed file was not rewritten"
    );
    assert_eq!(second["inventory"], first["inventory"]);
    assert!(!directory.0.join(".regen-recovery-out.json").exists());

    // Cold build of the same inputs in a fresh root, without a memo.
    let cold = Directory::new();
    let cold_sources = prepare(&cold, input);
    let cold_report = build(&cold, &cold_sources, None);
    assert!(cold_report["nodes"][0].get("memo").is_none());
    assert_eq!(tree(&cold.0.join("out")), tree(&directory.0.join("out")));

    // Changed input bytes recreate the node; the result equals a cold build.
    let changed: &[u8] = br#"{"number":1,"falsy":true}"#;
    let sources = prepare(&directory, changed);
    let third = build(&directory, &sources, Some("memo"));
    assert_eq!(third["nodes"][0]["memo"]["outcome"], "recreated");
    assert_eq!(third["nodes"][0]["memo"]["changed"], json!(["inputs"]));
    assert_eq!(third["installation"]["outcome"], "new");
    let cold = Directory::new();
    let cold_sources = prepare(&cold, changed);
    build(&cold, &cold_sources, None);
    assert_eq!(tree(&cold.0.join("out")), tree(&directory.0.join("out")));
    assert_eq!(
        fs::read(directory.0.join("out/result.json")).unwrap(),
        b"[1,true]"
    );

    // The cache may not overlap the output.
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
        "incremental",
        "--output",
        "out",
        "--memo-cache",
        "out/memo",
    ];
    for source in &sources {
        args.extend(["--source", source.as_str()]);
    }
    assert!(!directory.run(&args).status.success());
}
