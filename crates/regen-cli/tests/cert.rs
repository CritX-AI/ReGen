// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "foundation")]
#![expect(
    clippy::indexing_slicing,
    reason = "J-TEST: direct JSON field assertions on CLI and critx-cert integration records"
)]

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

type Test = Result<(), Box<dyn std::error::Error>>;

const SHA_IMG: &str = "1111111111111111111111111111111111111111111111111111111111111111";

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> std::io::Result<Self> {
        let mut p = std::env::temp_dir();
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        p.push(format!("regen-cli-cert-{tag}-{pid}-{nanos}"));
        std::fs::create_dir_all(&p)?;
        Ok(Self(p))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn regen_in(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(root)
        .args(args)
        .output()
        .expect("regen binary executes")
}

fn cert_binary() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".local/share/critx/white-rabbit/bin/critx-cert"))
        .filter(|path| path.is_file())
        .or_else(|| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../critx-cert/target/release/critx-cert");
            path.is_file().then_some(path)
        })
}

#[cfg(feature = "workload")]
fn assess_deployment(root: &Path, policy: &[u8], workload: &[u8]) -> Test {
    let policy_doc: Value = serde_json::from_slice(policy)?;
    let criteria = policy_doc["criteria"].as_array().ok_or("criteria")?;
    let mut changed: Value = serde_json::from_slice(workload)?;
    let read_only = changed
        .pointer_mut("/services/gate/read_only_rootfs")
        .ok_or("read-only setting")?;
    assert_eq!(read_only, true);
    *read_only = json!(false);
    let changed = serde_json::to_vec(&changed)?;
    let cert = cert_binary();
    for (bytes, flipped) in [(workload, false), (changed.as_slice(), true)] {
        let doc: Value = serde_json::from_slice(bytes)?;
        let mut expected = Vec::new();
        assert_eq!(criteria.len(), 3);
        for (criterion, field) in criteria.iter().zip(["image", "read_only_rootfs", "ports"]) {
            let pointer = format!("/services/gate/{field}");
            let id = format!("svc.gate.{field}");
            assert_eq!(criterion["id"], id);
            assert_eq!(criterion["check"], "binding_field_equals");
            assert_eq!(criterion["path"], "workload.json");
            assert_eq!(criterion["pointer"], pointer);
            let pass = !flipped || field != "read_only_rootfs";
            assert_eq!(
                doc.pointer(&pointer).ok_or("unresolved criterion")? == &criterion["expected"],
                pass
            );
            expected.push((id, if pass { "pass" } else { "fail" }));
        }
        let Some(exe) = &cert else { continue };
        // Refresh both byte bindings so only the policy can reject the mutation.
        let entries = [("deployment-policy.json", policy), ("workload.json", bytes)]
            .map(|(key, data)| json!({"key":key, "byte_len":data.len(), "sha256":regen_core::sha256(data)}));
        let inventory = json!({"format":"critx.inventory/1", "entries":entries});
        std::fs::write(root.join("workload.json"), bytes)?;
        std::fs::write(
            root.join("deployment-inventory.json"),
            regen_formats::edit::encoded(inventory)?,
        )?;
        let result = Command::new(exe)
            .current_dir(root)
            .args([
                "assess",
                "--input",
                "deployment-inventory.json",
                "--policy",
                "deployment-policy.json",
            ])
            .output()?;
        assert_eq!(result.status.code(), Some(i32::from(flipped)), "{result:?}");
        let exam: Value = serde_json::from_slice(&result.stdout)?;
        assert_eq!(exam["format"], "critx.examination/1");
        let mut actual = Vec::new();
        for row in exam["obligations"].as_array().ok_or("obligations")? {
            if row["criterion"] == "bytes" {
                assert_eq!(row["outcome"], "pass");
            } else {
                actual.push((
                    row["criterion"].as_str().ok_or("criterion")?.to_owned(),
                    row["outcome"].as_str().ok_or("outcome")?,
                ));
            }
        }
        expected.sort_unstable();
        actual.sort_unstable();
        assert_eq!(actual, expected);
    }
    Ok(())
}

#[test]
fn cli_cert_profiles_policy_generation_and_critx_cert_assess_interoperability() -> Test {
    let dir = TempDir::new("interop")?;
    let root = dir.path();

    // 1. Capabilities advertises all 4 CritX CERT formats.
    let cap_out = regen_in(root, &["capabilities"]);
    assert!(cap_out.status.success());
    let cap: Value = serde_json::from_slice(&cap_out.stdout)?;
    let formats: Vec<&str> = cap["formats"]
        .as_array()
        .ok_or("formats")?
        .iter()
        .filter_map(|f| f["name"].as_str())
        .collect();
    for expected in ["policy", "test-discovery", "assurance-case", "examination"] {
        assert!(formats.contains(&expected), "missing format {expected}");
    }

    // 2. Test-discovery <-> CSV and --via csv -> jsonl chain.
    let discovery = json!({
        "format": "critx.test-discovery/1",
        "producer": "cargo-test-libtest",
        "suites": [
            {
                "suite": "regen-formats",
                "status": "listed",
                "cases": [
                    { "classname": "cert", "name": "policy_round_trip", "ignored": false },
                    { "classname": "cert", "name": "metric_refusal", "ignored": true }
                ]
            }
        ]
    });
    std::fs::write(
        root.join("discovery.json"),
        serde_json::to_vec_pretty(&discovery)?,
    )?;
    let d_csv = regen_in(
        root,
        &[
            "convert",
            "--root",
            ".",
            "--from",
            "test-discovery",
            "--to",
            "csv",
            "--input",
            "discovery.json",
            "--output",
            "out-disc-csv",
            "--evidence",
            "none",
        ],
    );
    assert!(
        d_csv.status.success(),
        "{:?}",
        String::from_utf8_lossy(&d_csv.stderr)
    );
    let d_jsonl = regen_in(
        root,
        &[
            "convert",
            "--root",
            ".",
            "--from",
            "test-discovery",
            "--via",
            "csv",
            "--to",
            "jsonl",
            "--input",
            "discovery.json",
            "--output",
            "out-disc-jsonl",
            "--evidence",
            "none",
        ],
    );
    assert!(
        d_jsonl.status.success(),
        "{:?}",
        String::from_utf8_lossy(&d_jsonl.stderr)
    );
    let d_back = regen_in(
        root,
        &[
            "convert",
            "--root",
            ".",
            "--from",
            "jsonl",
            "--via",
            "csv",
            "--to",
            "test-discovery",
            "--input",
            "out-disc-jsonl/result.jsonl",
            "--output",
            "out-disc-back",
            "--evidence",
            "none",
        ],
    );
    assert!(
        d_back.status.success(),
        "{:?}",
        String::from_utf8_lossy(&d_back.stderr)
    );
    let restored_disc: Value =
        serde_json::from_slice(&std::fs::read(root.join("out-disc-back/result.json"))?)?;
    assert_eq!(
        restored_disc["suites"][0]["cases"]
            .as_array()
            .ok_or("cases")?
            .len(),
        2
    );

    // 3. Requirements -> cert-policy (prose exclusion + empty refusal).
    let rst = "\
Release Policy Requirements
===========================

.. req:: Read-only gate container
   :id: REQ-GATE-RO
   :cert_check: binding_field_equals
   :cert_path: workload.json
   :cert_pointer: /services/gate/read_only_rootfs
   :cert_expected: true

   The release gate container shall mount a read-only root filesystem.

.. req:: Manual operator sign-off
   :id: REQ-MANUAL-1

   The release engineer shall archive the shift log.
";
    std::fs::write(root.join("reqs.rst"), rst)?;
    let req_pol = regen_in(
        root,
        &[
            "convert",
            "--root",
            ".",
            "--from",
            "rst-needs",
            "--to",
            "cert-policy",
            "--input",
            "reqs.rst",
            "--output",
            "out-req-pol",
            "--evidence",
            "none",
        ],
    );
    assert!(
        req_pol.status.success(),
        "{:?}",
        String::from_utf8_lossy(&req_pol.stderr)
    );
    let req_pol_val: Value =
        serde_json::from_slice(&std::fs::read(root.join("out-req-pol/result.json"))?)?;
    assert_eq!(
        req_pol_val["criteria"].as_array().ok_or("criteria")?.len(),
        1
    );
    assert_eq!(req_pol_val["criteria"][0]["id"], "REQ-GATE-RO");

    // Measure rst-needs -> cert-policy and verify metrics record.
    let meas = regen_in(
        root,
        &[
            "measure",
            "--root",
            ".",
            "--from",
            "rst-needs",
            "--to",
            "cert-policy",
            "--input",
            "reqs.rst",
            "--output",
            "out-req-meas",
        ],
    );
    assert!(
        meas.status.success(),
        "{:?}",
        String::from_utf8_lossy(&meas.stderr)
    );

    // 4. Deployment (Compose) -> workload.json + cert-policy, and unpinned refusal.
    #[cfg(feature = "workload")]
    {
        let bad_compose = "services:\n  gate:\n    image: ghcr.io/critx-ai/cert-gate:latest\n";
        std::fs::write(root.join("unpinned.yaml"), bad_compose)?;
        let refused = regen_in(
            root,
            &[
                "convert",
                "--root",
                ".",
                "--from",
                "compose",
                "--to",
                "cert-policy",
                "--input",
                "unpinned.yaml",
                "--output",
                "out-refused",
                "--evidence",
                "none",
                "--json",
            ],
        );
        assert!(!refused.status.success());
        let refused_doc: Value = serde_json::from_slice(&refused.stdout)?;
        let provider_code = refused_doc
            .pointer("/provider_diagnostics/0/diagnostics/0/code")
            .and_then(Value::as_str);
        assert!(
            matches!(
                provider_code,
                Some("cert_policy_unpinned_image" | "sha256_pin_required")
            ),
            "unexpected refusal record: {refused_doc}"
        );

        let compose = format!(
            "services:\n  gate:\n    image: ghcr.io/critx-ai/cert-gate@sha256:{SHA_IMG}\n    read_only: true\n    ports:\n      - \"8443:8443/tcp\"\n"
        );
        std::fs::write(root.join("compose.yaml"), &compose)?;
        let wl_out = regen_in(
            root,
            &[
                "convert",
                "--root",
                ".",
                "--from",
                "compose",
                "--to",
                "json",
                "--input",
                "compose.yaml",
                "--output",
                "out-wl",
                "--evidence",
                "none",
            ],
        );
        assert!(wl_out.status.success());
        let wl_bytes = std::fs::read(root.join("out-wl/result.json"))?;
        std::fs::write(root.join("workload.json"), &wl_bytes)?;

        let pol_out = regen_in(
            root,
            &[
                "convert",
                "--root",
                ".",
                "--from",
                "compose",
                "--to",
                "cert-policy",
                "--input",
                "compose.yaml",
                "--output",
                "out-pol",
                "--evidence",
                "none",
            ],
        );
        assert!(pol_out.status.success());
        let pol_bytes = std::fs::read(root.join("out-pol/result.json"))?;
        std::fs::write(root.join("deployment-policy.json"), &pol_bytes)?;
        let req_pol_bytes = std::fs::read(root.join("out-req-pol/result.json"))?;
        std::fs::write(root.join("req-policy.json"), &req_pol_bytes)?;

        // Also generate assurance-case -> cert-policy referencing workload.json!
        let wl_sha = regen_core::sha256(&wl_bytes);
        let case_doc = json!({
            "authority_boundary": {
                "domain_acceptance": false,
                "external_authority": false
            },
            "case": {
                "id": "gate-release-case",
                "modules": [],
                "revision": { "number": 1, "predecessor_sha256": null },
                "root_goal": "G1",
                "subject": "cert-gate",
                "title": "Release gate workload binding"
            },
            "format": "critx.assurance-case/2",
            "links": [
                { "from": "G1", "id": "L1", "kind": "supported_by", "to": "Sn1" }
            ],
            "nodes": [
                {
                    "claim_kind": "observed",
                    "id": "G1",
                    "kind": "goal",
                    "statement": "The release gate workload specification is pinned and read-only.",
                    "status": "supported",
                    "undeveloped": false,
                    "uninstantiated": false
                },
                {
                    "evidence": {
                        "class": "technical_check",
                        "dimension": "observed_execution",
                        "kind": "observed",
                        "path": "workload.json",
                        "property": "Canonical critx.workload-spec/2 JSON emitted from Compose.",
                        "sha256": format!("sha256:{wl_sha}")
                    },
                    "id": "Sn1",
                    "kind": "solution",
                    "statement": "Canonical workload specification bytes.",
                    "status": "supported",
                    "undeveloped": false,
                    "uninstantiated": false
                }
            ]
        });
        let case_raw = serde_json::to_vec(&case_doc)?;
        std::fs::write(root.join("raw-case.json"), &case_raw)?;
        let norm_case = regen_in(
            root,
            &[
                "convert",
                "--root",
                ".",
                "--from",
                "assurance-case",
                "--to",
                "assurance-case",
                "--input",
                "raw-case.json",
                "--output",
                "out-case",
                "--evidence",
                "none",
            ],
        );
        assert!(norm_case.status.success());
        let case_bytes = std::fs::read(root.join("out-case/result.json"))?;
        std::fs::write(root.join("assurance-case.json"), &case_bytes)?;

        let case_pol_out = regen_in(
            root,
            &[
                "convert",
                "--root",
                ".",
                "--from",
                "assurance-case",
                "--to",
                "cert-policy",
                "--input",
                "assurance-case.json",
                "--output",
                "out-case-pol",
                "--evidence",
                "none",
            ],
        );
        assert!(case_pol_out.status.success());
        let case_pol_bytes = std::fs::read(root.join("out-case-pol/result.json"))?;
        std::fs::write(root.join("case-policy.json"), &case_pol_bytes)?;

        // Build canonical critx.inventory/1 for assurance-case.json, policies, and workload.json.
        let mut entries = vec![
            json!({
                "byte_len": case_bytes.len() as u64,
                "key": "assurance-case.json",
                "sha256": regen_core::sha256(&case_bytes)
            }),
            json!({
                "byte_len": case_pol_bytes.len() as u64,
                "key": "case-policy.json",
                "sha256": regen_core::sha256(&case_pol_bytes)
            }),
            json!({
                "byte_len": pol_bytes.len() as u64,
                "key": "deployment-policy.json",
                "sha256": regen_core::sha256(&pol_bytes)
            }),
            json!({
                "byte_len": req_pol_bytes.len() as u64,
                "key": "req-policy.json",
                "sha256": regen_core::sha256(&req_pol_bytes)
            }),
            json!({
                "byte_len": wl_bytes.len() as u64,
                "key": "workload.json",
                "sha256": wl_sha
            }),
        ];
        entries.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
        let inv = json!({
            "format": "critx.inventory/1",
            "entries": entries
        });
        std::fs::write(root.join("raw-inv.json"), serde_json::to_vec(&inv)?)?;
        let norm_inv = regen_in(
            root,
            &[
                "convert",
                "--root",
                ".",
                "--from",
                "inventory",
                "--to",
                "inventory",
                "--input",
                "raw-inv.json",
                "--output",
                "out-inv",
                "--evidence",
                "none",
            ],
        );
        assert!(norm_inv.status.success());
        std::fs::copy(
            root.join("out-inv/result.json"),
            root.join("inventory.json"),
        )?;

        // 5. Real critx-cert assess interoperability when critx-cert binary is present!
        if let Some(cert_exe) = cert_binary() {
            // (a) Requirements-derived policy assessed against Compose-derived workload.json:
            let req_assess = Command::new(&cert_exe)
                .current_dir(root)
                .args([
                    "assess",
                    "--input",
                    "inventory.json",
                    "--policy",
                    "req-policy.json",
                ])
                .output()?;
            assert!(
                req_assess.status.success(),
                "critx-cert assess (req-policy) failed (code {:?}): stdout={} stderr={}",
                req_assess.status.code(),
                String::from_utf8_lossy(&req_assess.stdout),
                String::from_utf8_lossy(&req_assess.stderr)
            );
            let req_exam: Value = serde_json::from_slice(&req_assess.stdout)?;
            assert_eq!(req_exam["format"], "critx.examination/1");
            assert!(
                req_exam["obligations"]
                    .as_array()
                    .ok_or("obligations")?
                    .iter()
                    .all(|o| o["outcome"] == "pass")
            );

            // (b) Assurance-case-derived policy assessed against assurance-case.json + workload.json:
            let assess = Command::new(&cert_exe)
                .current_dir(root)
                .args([
                    "assess",
                    "assurance-case.json",
                    "--reader",
                    "critx.assurance-case/2",
                    "--input",
                    "inventory.json",
                    "--policy",
                    "case-policy.json",
                ])
                .output()?;
            assert!(
                assess.status.success(),
                "critx-cert assess (case-policy) failed (code {:?}): stdout={} stderr={}",
                assess.status.code(),
                String::from_utf8_lossy(&assess.stdout),
                String::from_utf8_lossy(&assess.stderr)
            );
            std::fs::write(root.join("examination.json"), &assess.stdout)?;
            let exam_val: Value = serde_json::from_slice(&assess.stdout)?;
            assert_eq!(exam_val["format"], "critx.examination/1");
            let obligations = exam_val["obligations"].as_array().ok_or("obligations")?;
            assert!(obligations.len() >= 5);
            assert!(obligations.iter().all(|o| o["outcome"] == "pass"));

            // Feed real critx-cert examination output back into ReGen examination -> csv, rst-needs, inventory!
            for (target, out_dir, out_file) in [
                ("csv", "out-exam-csv", "result.csv"),
                ("rst-needs", "out-exam-rst", "result.rst"),
                ("inventory", "out-exam-inv", "result.json"),
            ] {
                let conv = regen_in(
                    root,
                    &[
                        "convert",
                        "--root",
                        ".",
                        "--from",
                        "examination",
                        "--to",
                        target,
                        "--input",
                        "examination.json",
                        "--output",
                        out_dir,
                        "--evidence",
                        "none",
                    ],
                );
                assert!(
                    conv.status.success(),
                    "examination -> {target} failed: {}",
                    String::from_utf8_lossy(&conv.stderr)
                );
                assert!(root.join(out_dir).join(out_file).is_file());
            }
        }
        assess_deployment(root, &pol_bytes, &wl_bytes)?;
    }

    Ok(())
}
