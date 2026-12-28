// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "workload")]
#![expect(
    clippy::panic,
    reason = "J-TEST: external validator suite asserts exact zero-exit validation from local offline tools"
)]

//! End-to-end verification of ReGen's emitted artifacts across all 10 deployment formats
//! (`compose`, `k8s`, `pod`, `nixos`, `quadlet`, `ansible`, `terraform`, `puppet`, `chef`, `salt`)
//! using the offline validators in `$REGEN_EXTERNAL_VALIDATORS_BIN`.
//! If unset or empty, it defaults to `$HOME/.local/share/critx/test-envs/bin`.
//!
//! Always check the projected values. An explicitly requested bundle is mandatory.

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

fn validator_bin_dir() -> std::io::Result<Option<PathBuf>> {
    let explicit = std::env::var_os("REGEN_EXTERNAL_VALIDATORS_BIN").filter(|s| !s.is_empty());
    let dir = if let Some(bin) = &explicit {
        PathBuf::from(bin)
    } else if let Some(home) = std::env::var_os("HOME").filter(|s| !s.is_empty()) {
        PathBuf::from(home).join(".local/share/critx/test-envs/bin")
    } else {
        return Ok(None);
    };
    if explicit.is_none() && !dir.try_exists()? {
        return Ok(None);
    }
    if !dir.is_dir() {
        return Err(std::io::Error::other(format!(
            "REGEN_EXTERNAL_VALIDATORS_BIN must name an installed directory: {}",
            dir.display()
        )));
    }
    Ok(Some(dir))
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

fn check_candidate(
    bin_dir: Option<&Path>,
    tmp_root: &Path,
    format: SpecFormat,
    projection: &workload_spec::SpecProjection,
    multi: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let candidate = projection.candidate.as_deref().ok_or("missing candidate")?;
    let spec = workload_spec::parse_spec(format, candidate)?;
    let mut services = spec.services.iter();
    let ledger = services.next().ok_or("missing ledger")?;
    assert_eq!(ledger.id, "ledger");
    assert_eq!(ledger.image, PINNED_APP);
    assert!(ledger.read_only_rootfs);
    assert_eq!(
        ledger.entrypoint.as_deref().ok_or("missing entrypoint")?,
        ["/usr/local/bin/ledger-gw"]
    );
    if multi {
        assert_eq!(ledger.args, ["--listen=0.0.0.0:8443"]);
        let db = services.next().ok_or("missing database")?;
        assert_eq!(db.id, "postgres");
        assert_eq!(db.image, PINNED_DB);
        assert!(!db.read_only_rootfs);
        assert_eq!(
            ledger.depends_on,
            [workload_spec::DependencySpec {
                service: db.id.clone(),
                condition: workload_spec::DependencyCondition::ServiceHealthy,
            }]
        );
    } else {
        assert_eq!(
            ledger.args,
            ["--listen=0.0.0.0:8443", "--config=/etc/ledger/routes.toml"]
        );
    }
    assert!(services.next().is_none());

    let Some(bin_dir) = bin_dir else {
        return Ok(());
    };
    let tool = match format {
        SpecFormat::Compose => "compose-check",
        SpecFormat::K8s | SpecFormat::Pod => "k8s-check",
        SpecFormat::Nixos => "nixos-check",
        SpecFormat::Quadlet => "quadlet-check",
        SpecFormat::Ansible => "ansible-check",
        SpecFormat::Terraform => "tofu-check",
        SpecFormat::Puppet => "puppet-check",
        SpecFormat::Chef => "chef-check",
        SpecFormat::Salt => "salt-check",
    };
    let (name, bytes) = if format == SpecFormat::Nixos {
        (
            "candidate.nix",
            projection.supplement.as_deref().ok_or("no module")?,
        )
    } else {
        (format.candidate_name(), candidate)
    };
    let prefix = if multi { "multi" } else { "single" };
    let path = tmp_root.join(format!("{prefix}.{name}"));
    fs::write(&path, bytes)?;
    run_validator(bin_dir, tool, &path);
    Ok(())
}

#[test]
fn ten_profile_values_and_installed_offline_validators() -> Result<(), Box<dyn std::error::Error>> {
    let bin_dir = validator_bin_dir()?;
    let tmp_root =
        std::env::temp_dir().join(format!("regen-ext-validators-{}", std::process::id()));
    if bin_dir.is_some() {
        fs::create_dir(&tmp_root)?;
    } else {
        eprintln!("checking values only; no external validator bundle installed");
    }
    let opts = ProjectOptions {
        public_data: true,
        projection_only: true,
        allow_loss: false,
    };
    for (multi, source, via) in [
        (false, single_service_compose(), SpecFormat::K8s),
        (true, multi_service_compose(), SpecFormat::Terraform),
    ] {
        for target in SpecFormat::ALL {
            if target == SpecFormat::Compose || (multi && target == SpecFormat::Pod) {
                continue;
            }
            let projected =
                workload_spec::project_spec(SpecFormat::Compose, target, source.as_bytes(), opts)?;
            check_candidate(bin_dir.as_deref(), &tmp_root, target, &projected, multi)?;
            if target == via {
                let restored = workload_spec::project_spec(
                    target,
                    SpecFormat::Compose,
                    projected
                        .candidate
                        .as_deref()
                        .ok_or("missing return source")?,
                    opts,
                )?;
                check_candidate(
                    bin_dir.as_deref(),
                    &tmp_root,
                    SpecFormat::Compose,
                    &restored,
                    multi,
                )?;
            }
        }
    }
    if bin_dir.is_some() {
        fs::remove_dir_all(&tmp_root)?;
    }
    Ok(())
}
