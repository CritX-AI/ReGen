// SPDX-License-Identifier: Apache-2.0
//! End-to-end CLI tests for ReGen 2.2 extended 5-format workload projections,
//! manifest rollout analysis, and built-in industrial report/coverage/SBOM readers.

#![cfg(all(feature = "workload", feature = "imports", feature = "xml"))]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "J-TEST: end-to-end CLI integration tests assert exact JSON receipt fields and unwrap test fixtures"
)]

use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("regen-cli-ext-{tag}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn regen(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_regen"))
        .args(args)
        .output()
        .expect("run regen binary")
}

#[test]
fn compose_to_k8s_export_and_verify_roundtrip() {
    let tmp = TempDir::new("compose-k8s");
    let root = tmp.path();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let compose = fs::read(repo.join("examples/deployment/source.compose.yaml"))
        .expect("read example compose");
    fs::write(root.join("compose.yaml"), &compose).expect("write compose");

    let out = regen(&[
        "workload",
        "--root",
        root.to_str().unwrap(),
        "--from",
        "compose",
        "--to",
        "k8s",
        "--input",
        "compose.yaml",
        "--output",
        "k8s-out",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let receipt: Value = serde_json::from_slice(&out.stdout).expect("parse receipt");
    assert_eq!(receipt["format"], "critx.workload-review/2");
    assert_eq!(receipt["decision"], "projection-only-review");
    assert_eq!(receipt["applied"], false);
    assert_eq!(receipt["checks"]["readback_equal"], false);
    let changes = receipt["dispositions"]["reconstructed"].as_array().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["service"], "reviewer");
    assert_eq!(changes[0]["field"], "restart");
    assert!(
        changes[0]["condition"]
            .as_str()
            .unwrap()
            .contains("source policy is no")
    );
    let candidate = fs::read_to_string(root.join("k8s-out/candidate.k8s.yaml")).unwrap();
    assert!(candidate.contains("restartPolicy: \"Always\""));
    assert!(root.join("k8s-out/receipt.json").is_file());

    let verify = regen(&[
        "workload",
        "--root",
        root.to_str().unwrap(),
        "--from",
        "compose",
        "--to",
        "k8s",
        "--input",
        "compose.yaml",
        "--verify",
        "k8s-out",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(
        verify.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&verify.stderr)
    );
    let verified: Value = serde_json::from_slice(&verify.stdout).expect("parse verify");
    assert_eq!(verified["inventory_matches"], true);
}

#[test]
fn blocked_multi_replica_requires_allow_loss_and_secrets_fail_closed() {
    let tmp = TempDir::new("blocked-secret");
    let root = tmp.path();
    let multi_replica = concat!(
        "services:\n",
        "  api:\n",
        "    image: \"registry.example.invalid/org/api:v1@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\"\n",
        "    deploy:\n",
        "      replicas: 3\n",
    );
    fs::write(root.join("scaled.yaml"), multi_replica).expect("write scaled");

    let blocked = regen(&[
        "workload",
        "--root",
        root.to_str().unwrap(),
        "--from",
        "compose",
        "--to",
        "quadlet",
        "--input",
        "scaled.yaml",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(blocked.status.code(), Some(4));
    let blocked_json: Value = serde_json::from_slice(&blocked.stdout).expect("parse blocked");
    assert_eq!(blocked_json["decision"], "blocked");
    assert!(blocked_json["candidate"].is_null());
    assert!(
        !blocked_json["dispositions"]["blocked"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let allowed = regen(&[
        "workload",
        "--root",
        root.to_str().unwrap(),
        "--from",
        "compose",
        "--to",
        "quadlet",
        "--input",
        "scaled.yaml",
        "--allow-loss",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(allowed.status.code(), Some(0));
    let allowed_json: Value = serde_json::from_slice(&allowed.stdout).expect("parse allowed");
    assert_eq!(allowed_json["decision"], "partial-review-with-loss");
    assert!(allowed_json["candidate"].is_object());

    // Inline AWS credential must fail closed and never echo the secret value.
    let secret_token = "AKIAIOSFODNN7EXAMPLE";
    let secret_yaml = format!(
        "services:\n  api:\n    image: \"registry.example.invalid/org/api@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\"\n    environment:\n      PUBLIC_INFO: \"{secret_token}\"\n"
    );
    fs::write(root.join("secret.yaml"), secret_yaml).expect("write secret");
    let refused = regen(&[
        "workload",
        "--root",
        root.to_str().unwrap(),
        "--from",
        "compose",
        "--to",
        "k8s",
        "--input",
        "secret.yaml",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(refused.status.code(), Some(2));
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&refused.stdout),
        String::from_utf8_lossy(&refused.stderr)
    );
    assert!(
        !combined.contains(secret_token),
        "secret value must never be echoed in diagnostic output"
    );
}

#[test]
fn manifest_rollout_analysis_reports_waves_and_availability_bounds() {
    let tmp = TempDir::new("rollout-manifest");
    let root = tmp.path();
    let stack = concat!(
        "services:\n",
        "  db:\n",
        "    image: \"registry.example.invalid/org/db@sha256:1111111111111111111111111111111111111111111111111111111111111111\"\n",
        "    ports: [\"5432:5432/tcp\"]\n",
        "  api:\n",
        "    image: \"registry.example.invalid/org/api@sha256:2222222222222222222222222222222222222222222222222222222222222222\"\n",
        "    ports: [\"8443:8443/tcp\"]\n",
        "    depends_on:\n",
        "      db:\n",
        "        condition: service_healthy\n",
    );
    fs::write(root.join("stack.yaml"), stack).expect("write stack");

    let out = regen(&[
        "workload",
        "--root",
        root.to_str().unwrap(),
        "--rollout",
        "stack.yaml",
        "--from",
        "compose",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).expect("parse rollout");
    assert_eq!(report["format"], "critx.rollout-review/1");
    assert_eq!(report["status"], "proposal");
    assert!(report["key_dictionary"].is_object());
    assert!(report["condition_dictionary"].is_object());
    assert_eq!(report["rollout_availability"].as_array().unwrap().len(), 2);
}

#[test]
fn industrial_map_lcov_coverage_report_gcc_otr_and_cyclonedx() {
    let tmp = TempDir::new("industrial-map");
    let root = tmp.path();
    fs::create_dir_all(root.join("src")).expect("mkdir src");
    fs::write(root.join("src/lib.rs"), "pub fn f() -> u32 {\n    42\n}\n").expect("write src");

    let lcov = "TN:unit\nSF:src/lib.rs\nDA:1,1\nDA:2,1\nDA:3,0\nLF:3\nLH:2\nend_of_record\n";
    fs::write(root.join("cov.info"), lcov).expect("write lcov");
    let cov_out = regen(&[
        "map",
        "--root",
        root.to_str().unwrap(),
        "--format",
        "lcov",
        "--input",
        "cov.info",
        "--source",
        "src/lib.rs=src/lib.rs",
        "--output-format",
        "critx.coverage-report/1",
    ]);
    assert_eq!(
        cov_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&cov_out.stderr)
    );
    let cov: Value = serde_json::from_slice(&cov_out.stdout).expect("parse coverage");
    assert_eq!(cov["format"], "critx.coverage-report/1");
    assert_eq!(cov["summary"]["lines_found"], 3);
    assert_eq!(cov["summary"]["lines_hit"], 2);

    let gcc = r#"[{"kind":"warning","message":"unused variable 'x'","option":"-Wunused-variable","locations":[{"caret":{"file":"src/lib.rs","line":2,"column":5}}]}]"#;
    fs::write(root.join("gcc.json"), gcc).expect("write gcc");
    let gcc_out = regen(&[
        "map",
        "--root",
        root.to_str().unwrap(),
        "--format",
        "gcc-json",
        "--input",
        "gcc.json",
        "--source",
        "src/lib.rs=src/lib.rs",
    ]);
    assert_eq!(gcc_out.status.code(), Some(0));
    let gcc_rep: Value = serde_json::from_slice(&gcc_out.stdout).expect("parse gcc");
    assert_eq!(gcc_rep["format"], "regen.mapped-report/1");
    assert_eq!(gcc_rep["rows"].as_array().unwrap().len(), 1);

    let otr = concat!(
        r#"<e:events xmlns:e="https://schemas.opentest4j.org/reporting/events/0.2.0">"#,
        r#"<e:started id="1" name="suite" time="2026-01-01T00:00:00Z"/>"#,
        r#"<e:started id="2" parentId="1" name="case_a" time="2026-01-01T00:00:01Z"/>"#,
        r#"<e:finished id="2" time="2026-01-01T00:00:02Z"><e:result status="SUCCESSFUL"/></e:finished>"#,
        r#"<e:finished id="1" time="2026-01-01T00:00:03Z"><e:result status="SUCCESSFUL"/></e:finished>"#,
        r#"</e:events>"#,
    );
    fs::write(root.join("events.xml"), otr).expect("write otr");
    let otr_out = regen(&[
        "map",
        "--root",
        root.to_str().unwrap(),
        "--format",
        "otr",
        "--input",
        "events.xml",
    ]);
    assert_eq!(otr_out.status.code(), Some(0));
    let otr_rep: Value = serde_json::from_slice(&otr_out.stdout).expect("parse otr");
    assert_eq!(otr_rep["format"], "regen.mapped-report/1");
    assert_eq!(otr_rep["rows"].as_array().unwrap().len(), 2);

    let cdx = r#"{"bomFormat":"CycloneDX","specVersion":"1.6","version":1,"components":[{"bom-ref":"pkg-a","type":"library","name":"demo","version":"1.0.0","purl":"pkg:cargo/demo@1.0.0","hashes":[{"alg":"SHA-256","content":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}]}],"dependencies":[{"ref":"pkg-a","dependsOn":[]}]}"#;
    fs::write(root.join("sbom.json"), cdx).expect("write cdx");
    let cdx_out = regen(&[
        "map",
        "--root",
        root.to_str().unwrap(),
        "--format",
        "cyclonedx@1.6",
        "--input",
        "sbom.json",
    ]);
    assert_eq!(cdx_out.status.code(), Some(0));
    let cdx_rep: Value = serde_json::from_slice(&cdx_out.stdout).expect("parse cdx");
    assert_eq!(cdx_rep["format"], "regen.mapped-report/1");
    assert_eq!(cdx_rep["rows"].as_array().unwrap().len(), 2);
    assert_eq!(cdx_rep["completion"]["value"], false);
    assert_eq!(cdx_rep["omissions"][0]["value"], "compositions_absent");
}

#[test]
fn cm_iac_projections_byte_span_trace_flag_rollout_and_mcp_include_trace() {
    let tmp = TempDir::new("cm-iac-trace");
    let root = tmp.path();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for file in [
        "source.ansible.yaml",
        "source.tf",
        "source.pp",
        "source.rb",
        "source.sls",
    ] {
        let bytes = fs::read(repo.join("examples/deployment").join(file)).expect("read example");
        fs::write(root.join(file), bytes).expect("write example");
    }

    // 1. Puppet -> Quadlet with standalone --trace trace.json
    let out = regen(&[
        "workload",
        "--root",
        root.to_str().unwrap(),
        "--from",
        "puppet",
        "--to",
        "quadlet",
        "--input",
        "source.pp",
        "--output",
        "quad-out",
        "--trace",
        "trace.json",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let receipt: Value = serde_json::from_slice(&out.stdout).expect("parse receipt");
    assert_eq!(receipt["format"], "critx.workload-review/2");
    assert_eq!(receipt["trace"]["format"], "regen.element-trace/1");
    assert_eq!(receipt["trace"]["path"], "trace.json");
    let trace_doc: Value =
        serde_json::from_slice(&fs::read(root.join("trace.json")).expect("read trace.json"))
            .expect("parse trace");
    assert_eq!(trace_doc["format"], "regen.element-trace/1");
    assert_eq!(trace_doc["layers"].as_array().unwrap().len(), 2);
    assert!(trace_doc["steps"][0]["totals"]["carried"].as_u64().unwrap() >= 3);

    // 2. Terraform -> Ansible with bundled element-trace.json + --verify
    let bundled = regen(&[
        "workload",
        "--root",
        root.to_str().unwrap(),
        "--from",
        "terraform",
        "--to",
        "ansible",
        "--input",
        "source.tf",
        "--output",
        "ans-out",
        "--trace",
        "ans-out/element-trace.json",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(
        bundled.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&bundled.stderr)
    );
    assert!(root.join("ans-out/element-trace.json").is_file());
    let verified = regen(&[
        "workload",
        "--root",
        root.to_str().unwrap(),
        "--from",
        "terraform",
        "--to",
        "ansible",
        "--input",
        "source.tf",
        "--verify",
        "ans-out",
        "--trace",
        "ans-out/element-trace.json",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(verified.status.code(), Some(0));
    let vdoc: Value = serde_json::from_slice(&verified.stdout).expect("parse verify");
    assert_eq!(vdoc["inventory_matches"], true);

    // 3. Rollout analysis across all 5 new CM/IaC formats
    for (fmt, file) in [
        ("ansible", "source.ansible.yaml"),
        ("terraform", "source.tf"),
        ("puppet", "source.pp"),
        ("chef", "source.rb"),
        ("salt", "source.sls"),
    ] {
        let rev = regen(&[
            "workload",
            "--root",
            root.to_str().unwrap(),
            "--rollout",
            file,
            "--from",
            fmt,
            "--public-data",
            "--ack-projection-only",
            "--json",
        ]);
        assert_eq!(
            rev.status.code(),
            Some(0),
            "{fmt} rollout stderr: {}",
            String::from_utf8_lossy(&rev.stderr)
        );
        let rdoc: Value = serde_json::from_slice(&rev.stdout).expect("parse rollout");
        assert_eq!(rdoc["format"], "critx.rollout-review/1");
        assert_eq!(rdoc["source_format"], fmt);
    }

    // 4. MCP regen_workload with include_trace: true returns embedded element_trace
    let mut child = Command::new(env!("CARGO_BIN_EXE_regen"))
        .args(["mcp", "--root", root.to_str().unwrap()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn regen mcp");
    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().expect("mcp stdin");
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#;
        let call = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"regen_workload","arguments":{"from":"chef","to":"salt","input_path":"source.rb","public_data":true,"ack_projection_only":true,"include_trace":true}}}"#;
        writeln!(stdin, "{init}").expect("write init");
        writeln!(stdin, "{call}").expect("write call");
    }
    let mcp_out = child.wait_with_output().expect("wait mcp");
    assert_eq!(mcp_out.status.code(), Some(0));
    let lines: Vec<&str> = std::str::from_utf8(&mcp_out.stdout)
        .expect("utf8")
        .lines()
        .collect();
    assert!(lines.len() >= 2, "expected 2 JSON-RPC responses: {lines:?}");
    let call_resp: Value = serde_json::from_str(lines[1]).expect("parse tool response");
    assert_ne!(
        call_resp["result"]["isError"], true,
        "mcp error: {call_resp}"
    );
    let sc = &call_resp["result"]["structuredContent"];
    assert_eq!(sc["format"], "critx.workload-review/2");
    assert_eq!(sc["element_trace"]["format"], "regen.element-trace/1");
    assert_eq!(sc["element_trace"]["layers"].as_array().unwrap().len(), 2);
}

#[test]
fn measurement_reports_bind_the_original_and_locate_each_finding() {
    let tmp = TempDir::new("measurement-map");
    for (format, header, record, rule, level) in [
        (
            "telemetry-csv",
            "subsystem,channel,value,status\r\n",
            "drive,rpm,1500,fail",
            "drive:rpm",
            "error",
        ),
        (
            "instrumentation-jsonl",
            "\n",
            r#"{"stimulus_id":"start","decision":"stop","fault_latched":true}"#,
            "start",
            "warning",
        ),
    ] {
        let input = format!("{header}{record}\r\n");
        fs::write(tmp.path().join("log"), &input).unwrap();
        let out = regen(&[
            "map",
            "--root",
            tmp.path().to_str().unwrap(),
            "--format",
            format,
            "--input",
            "log",
            "--source",
            "unused=absent",
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["format"], "regen.mapped-report/1");
        assert_eq!(
            report["sources"][0]["sha256"],
            regen_core::sha256(input.as_bytes())
        );
        let row = &report["rows"][0];
        assert_eq!(row["bytes"]["start"], header.len());
        assert_eq!(row["bytes"]["end"], header.len() + record.len());
        assert_eq!(row["result"]["ruleId"], rule);
        assert_eq!(row["result"]["level"], level);
    }
}
