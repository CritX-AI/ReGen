// SPDX-License-Identifier: Apache-2.0
//! Exercise the documented conversion, render and review commands as a consumer.
#![cfg(all(feature = "site", feature = "toml", feature = "workload"))]

use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

const SHOWCASE: &str = "examples/documentation/showcase";
const SOURCE: &str = "examples/documentation/showcase/deployment.json";
const CONFIG: &str = "examples/documentation/showcase/launch-site.json";
const POD: &str = "launch/ledger.pod.json";
const IMAGE: &str = "registry.example.invalid/releases/ledger-routing-check@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const REVISION: i64 = 9_007_199_254_740_993;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(root: &Path, args: &[&str], code: i32) -> TestResult<Value> {
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .current_dir(root)
        .args(args)
        .arg("--json")
        .output()?;
    assert_eq!(
        output.status.code(),
        Some(code),
        "regen {args:?}\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn read_json(path: &Path) -> TestResult<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn inspect_chain(root: &Path, expected: &Value, port: u16) -> TestResult {
    run(
        root,
        &[
            "normalize",
            "--format",
            "json",
            "--input",
            SOURCE,
            "--output",
            "normalized",
            "--evidence",
            "none",
        ],
        0,
    )?;
    assert_eq!(&read_json(&root.join("normalized/result.json"))?, expected);
    run(
        root,
        &[
            "convert",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "normalized/result.json",
            "--output",
            "forward",
            "--evidence",
            "none",
        ],
        0,
    )?;
    let toml: toml::Value = toml::from_str(&fs::read_to_string(root.join("forward/result.toml"))?)?;
    assert_eq!(toml["revision"].as_integer(), Some(REVISION));
    assert_eq!(toml["enabled"].as_bool(), expected["enabled"].as_bool());
    assert_eq!(toml["service"]["port"].as_integer(), Some(i64::from(port)));
    run(
        root,
        &[
            "convert",
            "--from",
            "toml",
            "--to",
            "json",
            "--input",
            "forward/result.toml",
            "--output",
            "rebuilt",
            "--evidence",
            "none",
        ],
        0,
    )?;
    assert_eq!(&read_json(&root.join("rebuilt/result.json"))?, expected);
    run(
        root,
        &[
            "site",
            "--config",
            CONFIG,
            "--source",
            "deployment.json=rebuilt/result.json",
            "--output",
            "launch",
            "--evidence",
            "none",
        ],
        0,
    )?;
    let pod = fs::read(root.join(POD))?;
    assert_eq!(
        pod,
        format!(
            concat!(
                "{{\"apiVersion\":\"v1\",\"kind\":\"Pod\",\"metadata\":{{\"name\":\"ledger\"}},",
                "\"spec\":{{\"containers\":[{{\"args\":[\"check-release-routing\",\"--port={}\",",
                "\"--revision=9007199254740993\",\"--no-activate\"],\"env\":[{{\"name\":\"PUBLIC_REGION\",",
                "\"value\":\"eu-west\"}}],\"image\":\"{}\",\"name\":\"main\"}}],\"restartPolicy\":\"Never\"}}}}\n",
            ),
            port, IMAGE,
        )
        .into_bytes(),
    );

    let port_arg = format!("--port={port}");
    let args = [
        "check-release-routing",
        port_arg.as_str(),
        "--revision=9007199254740993",
        "--no-activate",
    ];
    let projection = json!({
        "workload_id": "ledger", "image": IMAGE, "args": args, "env": {"PUBLIC_REGION": "eu-west"},
    });
    for (target, candidate) in [
        ("nixos", "candidate.nixos.json"),
        ("quadlet", "candidate.container.review"),
    ] {
        let out = root.join(target);
        let command = [
            "workload",
            "--from",
            "pod",
            "--to",
            target,
            "--input",
            POD,
            "--output",
            target,
            "--public-data",
        ];
        let refused = run(root, &command, 2)?;
        assert_eq!(refused["diagnostics"][0]["code"], "workload_attestation");
        assert!(!out.exists());
        run(
            root,
            &[command.as_slice(), &["--ack-projection-only"]].concat(),
            0,
        )?;
        let bytes = fs::read(out.join(candidate))?;
        let receipt = read_json(&out.join("receipt.json"))?;
        assert_eq!(receipt["decision"], "projection-only-review");
        assert_eq!(receipt["applied"], false);
        assert_eq!(receipt["checks"]["equal_projection"], true);
        assert_eq!(receipt["checks"]["exact_reverse_bytes"], true);
        assert_eq!(receipt["source"]["sha256"], regen_core::sha256(&pod));
        assert_eq!(receipt["candidate"]["format"], target);
        assert_eq!(receipt["candidate"]["name"], candidate);
        assert_eq!(receipt["candidate"]["sha256"], regen_core::sha256(&bytes));
        assert_eq!(receipt["projection"], projection);
        assert!(receipt["excluded"].as_array().is_some_and(|excluded| {
            excluded.contains(&json!("deployment authorization"))
                && excluded.contains(&json!("runtime equivalence"))
        }));

        if target == "nixos" {
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes)?,
                json!({"backend":"podman","containers":{"ledger":{
                    "autoStart":false,"cmd":args,"entrypoint":null,
                    "environment":{"PUBLIC_REGION":"eu-west"},"image":IMAGE,
                }}}),
            );
            let fragment = fs::read_to_string(out.join("candidate.nix"))?;
            assert_eq!(receipt["supplement"]["evaluated"], false);
            assert_eq!(
                receipt["supplement"]["sha256"],
                regen_core::sha256(fragment.as_bytes())
            );
            let quoted = args.map(|arg| format!("\"{arg}\"")).join(" ");
            assert_eq!(
                fragment,
                format!(
                    concat!(
                        "# Review candidate only. No Nix evaluation performed.\n",
                        "{{\n  virtualisation.oci-containers = {{\n    backend = \"podman\";\n",
                        "    containers.\"ledger\" = {{\n      autoStart = false;\n",
                        "      entrypoint = null;\n      image = \"{}\";\n      cmd = [ {} ];\n",
                        "      environment = {{\n        \"PUBLIC_REGION\" = \"eu-west\";\n",
                        "      }};\n    }};\n  }};\n}}\n",
                    ),
                    IMAGE, quoted,
                ),
            );
        } else {
            assert_eq!(
                bytes,
                format!(
                    "[Container]\nImage={IMAGE}\nLabel=io.critx.workload=ledger\nExec={}\nEnvironment=PUBLIC_REGION=eu-west\n",
                    args.join(" "),
                )
                .into_bytes(),
            );
            assert_eq!(receipt.get("supplement"), Some(&Value::Null));
        }
    }
    Ok(())
}

#[test]
fn rebuilt_routing_inputs_flow_to_offline_launch_reviews() -> TestResult {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let scratch = std::env::temp_dir().join(format!(
        "regen-launch-example-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&scratch)?;
    let scratch = Scratch(scratch);
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = fs::read(checkout.join(SOURCE))?;
    let expected: Value = serde_json::from_slice(&source)?;
    let mut changed = expected.clone();
    changed["service"]["port"] = json!(9443);
    changed["enabled"] = json!(true);
    let control = serde_json::to_vec(&changed)?;
    for (case, input, data, port) in [
        ("baseline", source.as_slice(), &expected, 8443),
        ("changed", control.as_slice(), &changed, 9443),
    ] {
        let root = scratch.0.join(case);
        fs::create_dir_all(root.join(SHOWCASE))?;
        for name in [
            "launch-site.json",
            "launch-pod.json.tera",
            "launch-settings.json",
        ] {
            let path = Path::new(SHOWCASE).join(name);
            fs::copy(checkout.join(&path), root.join(path))?;
        }
        fs::write(root.join(SOURCE), input)?;
        inspect_chain(&root, data, port)?;
    }
    Ok(())
}
