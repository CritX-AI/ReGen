// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "workload")]
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "J-TEST: external validator suite asserts exact zero-exit validation from local offline tools"
)]

//! End-to-end verification of ReGen's emitted artifacts across all 10 deployment formats
//! (`compose`, `k8s`, `pod`, `nixos`, `quadlet`, `ansible`, `terraform`, `puppet`, `chef`, `salt`)
//! using the offline validators in `$REGEN_EXTERNAL_VALIDATORS_BIN`.
//! If unset or empty, it defaults to `$HOME/.local/share/critx/test-envs/bin`.
//!
//! Skips gracefully only on hosts where that local validator directory is not installed.

use regen_formats::workload_spec::{self, ProjectOptions, SpecFormat};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PINNED_APP: &str = "registry.example.invalid/platform/ledger@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const PINNED_DB: &str = "registry.example.invalid/data/postgres@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn single_service_compose() -> String {
    format!(
        r#"services:
  ledger:
    image: "{PINNED_APP}"
    entrypoint:
      - "/usr/local/bin/ledger-gw"
    command:
      - "--listen=0.0.0.0:8443"
      - "--config=/etc/ledger/routes.toml"
    working_dir: "/srv/ledger"
    user: "65532:65532"
    environment:
      RUST_LOG: "info"
      LISTEN_ADDR: "0.0.0.0:8443"
      OTEL_SERVICE_NAME: "ledger"
    ports:
      - "127.0.0.1:8443:8443/tcp"
    volumes:
      - "routes-config:/etc/ledger:ro"
    tmpfs:
      - "/tmp"
    healthcheck:
      test: ["CMD", "/usr/local/bin/ledger-gw", "--health"]
      interval: "15s"
      timeout: "3s"
      retries: 3
      start_period: "5s"
    restart: "on-failure"
    read_only: true
    cap_drop:
      - "ALL"
    security_opt:
      - "no-new-privileges:true"
    deploy:
      resources:
        limits:
          cpus: "0.5"
          memory: "256M"
volumes:
  routes-config: {{}}
"#
    )
}

fn multi_service_compose() -> String {
    format!(
        r#"services:
  postgres:
    image: "{PINNED_DB}"
    user: "999:999"
    environment:
      PGDATA: "/var/lib/postgresql/data"
    ports:
      - "127.0.0.1:5432:5432/tcp"
    volumes:
      - "pg-data:/var/lib/postgresql/data"
    healthcheck:
      test: ["CMD", "pg_isready", "-U", "ledger"]
      interval: "10s"
      timeout: "3s"
      retries: 5
    restart: "always"
    read_only: false
    deploy:
      resources:
        limits:
          cpus: "1.0"
          memory: "512M"
  ledger:
    image: "{PINNED_APP}"
    entrypoint:
      - "/usr/local/bin/ledger-gw"
    command:
      - "--listen=0.0.0.0:8443"
    working_dir: "/srv/ledger"
    user: "65532:65532"
    environment:
      RUST_LOG: "info"
      LISTEN_ADDR: "0.0.0.0:8443"
    ports:
      - "127.0.0.1:8443:8443/tcp"
    volumes:
      - "routes-config:/etc/ledger:ro"
    tmpfs:
      - "/tmp"
    healthcheck:
      test: ["CMD", "/usr/local/bin/ledger-gw", "--health"]
      interval: "15s"
      timeout: "3s"
      retries: 3
      start_period: "5s"
    restart: "on-failure"
    read_only: true
    cap_drop:
      - "ALL"
    security_opt:
      - "no-new-privileges:true"
    depends_on:
      postgres:
        condition: service_healthy
    deploy:
      resources:
        limits:
          cpus: "0.5"
          memory: "256M"
volumes:
  pg-data: {{}}
  routes-config: {{}}
"#
    )
}

fn validator_bin_dir() -> Option<PathBuf> {
    let dir = match std::env::var_os("REGEN_EXTERNAL_VALIDATORS_BIN") {
        Some(bin) if !bin.is_empty() => PathBuf::from(bin),
        _ => {
            let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
            PathBuf::from(home).join(".local/share/critx/test-envs/bin")
        }
    };
    dir.is_dir().then_some(dir)
}

fn run_validator(bin_dir: &Path, tool: &str, artifact: &Path) {
    let exe = bin_dir.join(tool);
    assert!(
        exe.is_file(),
        "expected offline validator {} to exist in {}",
        tool,
        bin_dir.display()
    );
    let output = Command::new(&exe)
        .arg(artifact)
        .output()
        .unwrap_or_else(|e| panic!("failed to run {}: {e}", exe.display()));
    assert!(
        output.status.success(),
        "{tool} rejected {}:\n--- stdout ---\n{}\n--- stderr ---\n{}\n--- artifact ---\n{}",
        artifact.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
        fs::read_to_string(artifact).unwrap_or_default()
    );
}

#[test]
fn all_ten_formats_pass_real_offline_external_validators() -> Result<(), Box<dyn std::error::Error>>
{
    let Some(bin_dir) = validator_bin_dir() else {
        eprintln!(
            "skipping workload_external_validators: no validator directory at \
             $REGEN_EXTERNAL_VALIDATORS_BIN (default $HOME/.local/share/critx/test-envs/bin)"
        );
        return Ok(());
    };

    let tmp_root =
        std::env::temp_dir().join(format!("regen-ext-validators-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_root);
    fs::create_dir_all(&tmp_root)?;

    let opts = ProjectOptions {
        public_data: true,
        projection_only: true,
        allow_loss: false,
    };

    // 1. Single-service stack validated across ALL 10 formats!
    let single_src = single_service_compose().into_bytes();
    let single_k8s =
        workload_spec::project_spec(SpecFormat::Compose, SpecFormat::K8s, &single_src, opts)?;
    let single_compose_rt = workload_spec::project_spec(
        SpecFormat::K8s,
        SpecFormat::Compose,
        single_k8s.candidate.as_ref().unwrap(),
        opts,
    )?;

    let single_targets: [(SpecFormat, &str); 9] = [
        (SpecFormat::K8s, "k8s-check"),
        (SpecFormat::Pod, "k8s-check"),
        (SpecFormat::Nixos, "nixos-check"),
        (SpecFormat::Quadlet, "quadlet-check"),
        (SpecFormat::Ansible, "ansible-check"),
        (SpecFormat::Terraform, "tofu-check"),
        (SpecFormat::Puppet, "puppet-check"),
        (SpecFormat::Chef, "chef-check"),
        (SpecFormat::Salt, "salt-check"),
    ];

    // Validate round-tripped Compose via compose-check.
    let single_compose_path = tmp_root.join("single.compose.yaml");
    fs::write(
        &single_compose_path,
        single_compose_rt.candidate.as_ref().unwrap(),
    )?;
    run_validator(&bin_dir, "compose-check", &single_compose_path);

    for (fmt, tool) in single_targets {
        let proj = workload_spec::project_spec(SpecFormat::Compose, fmt, &single_src, opts)?;
        assert!(
            !proj.blocked,
            "single compose -> {} unexpectedly blocked",
            fmt.as_str()
        );
        if fmt == SpecFormat::Nixos {
            let nix_path = tmp_root.join("single.candidate.nix");
            fs::write(&nix_path, proj.supplement.as_ref().unwrap())?;
            run_validator(&bin_dir, tool, &nix_path);
        } else {
            let out_path = tmp_root.join(format!("single.{}", fmt.candidate_name()));
            fs::write(&out_path, proj.candidate.as_ref().unwrap())?;
            run_validator(&bin_dir, tool, &out_path);
        }
    }

    // 2. Multi-service dependency stack validated across all 9 multi-service formats!
    let multi_src = multi_service_compose().into_bytes();
    let multi_tf =
        workload_spec::project_spec(SpecFormat::Compose, SpecFormat::Terraform, &multi_src, opts)?;
    let multi_compose_rt = workload_spec::project_spec(
        SpecFormat::Terraform,
        SpecFormat::Compose,
        multi_tf.candidate.as_ref().unwrap(),
        opts,
    )?;
    let multi_compose_path = tmp_root.join("multi.compose.yaml");
    fs::write(
        &multi_compose_path,
        multi_compose_rt.candidate.as_ref().unwrap(),
    )?;
    run_validator(&bin_dir, "compose-check", &multi_compose_path);

    let multi_targets: [(SpecFormat, &str); 8] = [
        (SpecFormat::K8s, "k8s-check"),
        (SpecFormat::Nixos, "nixos-check"),
        (SpecFormat::Quadlet, "quadlet-check"),
        (SpecFormat::Ansible, "ansible-check"),
        (SpecFormat::Terraform, "tofu-check"),
        (SpecFormat::Puppet, "puppet-check"),
        (SpecFormat::Chef, "chef-check"),
        (SpecFormat::Salt, "salt-check"),
    ];
    for (fmt, tool) in multi_targets {
        let proj = workload_spec::project_spec(SpecFormat::Compose, fmt, &multi_src, opts)?;
        assert!(
            !proj.blocked,
            "multi compose -> {} unexpectedly blocked",
            fmt.as_str()
        );
        if fmt == SpecFormat::Nixos {
            let nix_path = tmp_root.join("multi.candidate.nix");
            fs::write(&nix_path, proj.supplement.as_ref().unwrap())?;
            run_validator(&bin_dir, tool, &nix_path);
        } else {
            let out_path = tmp_root.join(format!("multi.{}", fmt.candidate_name()));
            fs::write(&out_path, proj.candidate.as_ref().unwrap())?;
            run_validator(&bin_dir, tool, &out_path);
        }
    }

    let _ = fs::remove_dir_all(&tmp_root);
    Ok(())
}
