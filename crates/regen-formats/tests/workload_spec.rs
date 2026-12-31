// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "workload")]
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::format_push_string,
    reason = "J-TEST: integration tests assert exact workload receipts and build test fixture strings"
)]

use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    rollout::{self, Observations, Status},
    workload::{self, ProjectOutcome},
    workload_spec::{self, ProjectOptions, SpecFormat},
    yaml,
};
use serde_json::Value;

const PINNED_APP: &str = "registry.internal:5000/org/ledger:v2.2@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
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
      - "8443:8443/tcp"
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

#[test]
fn yaml_stream_handles_19_doc_k8s_and_quoted_delimiters_with_bounds()
-> Result<(), Box<dyn std::error::Error>> {
    let mut manifest = String::new();
    for i in 0..19 {
        if i > 0 {
            manifest.push_str("---\n");
        }
        manifest.push_str(&format!(
            "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: cm-{i}\ndata:\n  note: |\n    line one\n    ---\n    ...\n  quoted: \"---\"\n"
        ));
    }
    let limits = Limits::bounded();
    let stream = yaml::parse_documents(manifest.as_bytes(), &limits, &NeverCancel)?;
    assert_eq!(stream.len(), 19);
    let arr: Vec<Value> = stream.to_json_values(&limits, &NeverCancel)?;
    assert_eq!(arr.len(), 19);
    assert_eq!(arr[18]["metadata"]["name"], "cm-18");
    assert!(arr[0]["data"]["note"].as_str().unwrap().contains("---"));

    let jsonl = stream.to_jsonl_checked(&limits, &NeverCancel)?;
    assert_eq!(std::str::from_utf8(&jsonl)?.lines().count(), 19);

    // Round-trip JSON array -> YAML stream -> JSON array.
    let json_arr_bytes = stream.to_json_array_checked(&limits, &NeverCancel)?;
    let json_doc = regen_formats::json::Document::parse(&json_arr_bytes, &limits)?;
    let emitted_stream = yaml::from_json_array_to_stream(&json_doc, &limits, &NeverCancel)?;
    let reparsed = yaml::parse_documents(&emitted_stream, &limits, &NeverCancel)?;
    assert_eq!(reparsed.len(), 19);

    // Exceeding MAX_STREAM_DOCUMENTS (256) refuses cleanly.
    let mut too_many = String::new();
    for i in 0..=yaml::MAX_STREAM_DOCUMENTS {
        too_many.push_str(&format!("---\nid: {i}\n"));
    }
    let err = yaml::parse_documents(too_many.as_bytes(), &limits, &NeverCancel).unwrap_err();
    assert_eq!(err.code, "limit_exceeded");

    // Cross-document anchor leak is refused.
    let cross_anchor = b"---\na: &shared 1\n---\nb: *shared\n";
    assert!(yaml::parse_documents(cross_anchor, &limits, &NeverCancel).is_err());
    Ok(())
}

fn field_anchors(format: SpecFormat) -> [&'static str; 6] {
    use SpecFormat::{Ansible, Chef, Compose, K8s, Nixos, Pod, Puppet, Quadlet, Salt, Terraform};
    // This fixture repeats the entrypoint in the probe, the mount in the
    // arguments, and the listener in both the arguments and environment.
    match format {
        Compose => [
            "entrypoint:",
            "command:",
            "ports:",
            "volumes:",
            "environment:",
            "healthcheck:",
        ],
        K8s => [
            "command:",
            "args:",
            "containerPort:",
            "mountPath:",
            "env:",
            "readinessProbe:",
        ],
        Pod => [
            "\"command\"",
            "\"args\"",
            "\"containerPort\"",
            "\"mountPath\"",
            "\"env\"",
            "\"readinessProbe\"",
        ],
        Nixos => [
            "\"entrypoint\"",
            "\"cmd\"",
            "\"ports\"",
            "\"volumes\"",
            "\"environment\"",
            "--health-cmd=",
        ],
        Quadlet => [
            "Entrypoint=",
            "Exec=",
            "PublishPort=",
            "Volume=",
            "Environment=",
            "HealthCmd=",
        ],
        Ansible => [
            "entrypoint:",
            "command:",
            "ports:",
            "volume:",
            "env:",
            "healthcheck:",
        ],
        Terraform => [
            "entrypoint",
            "command",
            "internal =",
            "container_path",
            "env ",
            "healthcheck {",
        ],
        Puppet => [
            "entrypoint",
            "command",
            "ports ",
            "volumes ",
            "env ",
            "healthcheck ",
        ],
        Chef => [
            "entrypoint ",
            "command ",
            "port ",
            "volumes ",
            "env ",
            "healthcheck(",
        ],
        Salt => [
            "entrypoint:",
            "command:",
            "port_bindings:",
            "binds:",
            "environment:",
            "healthcheck:",
        ],
    }
}

fn check_field_spans(format: SpecFormat, layer: &regen_formats::measure::trace::Layer, text: &str) {
    use SpecFormat::{K8s, Pod, Quadlet, Terraform};
    let [entry, args, ports, mounts, env, probe] = field_anchors(format);
    let check = |field: &str, anchor: &str, token: &str| {
        let address = format!("/services/ledger/{field}");
        let span = layer
            .elements
            .iter()
            .find(|e| e.address == address)
            .and_then(|e| e.span)
            .unwrap_or_else(|| panic!("{format:?}: missing {address} in {text}"));
        let section = text
            .find(anchor)
            .unwrap_or_else(|| panic!("{format:?}: absent {anchor}"));
        let at = section
            + text[section..]
                .find(token)
                .unwrap_or_else(|| panic!("{format:?}: absent {token} in {anchor}"));
        let range = usize::try_from(span.start).unwrap()..usize::try_from(span.end).unwrap();
        assert!(
            range.start >= section && range.start <= at && range.end >= at + token.len(),
            "{format:?} {address}: {range:?} misses {token} at {at} under {anchor}"
        );
    };
    check(
        "image",
        if format == Quadlet { "Image=" } else { "image" },
        PINNED_APP,
    );
    check("entrypoint", entry, "/usr/local/bin/ledger-gw");
    check("args", args, "--listen=0.0.0.0:8443");
    check("ports/0", ports, "8443");
    check("mounts/0", mounts, "/etc/ledger");
    check(
        "mounts/1",
        match format {
            K8s | Pod => mounts,
            Terraform => "mounts {",
            Quadlet => "Tmpfs=",
            _ => "tmpfs",
        },
        "/tmp",
    );
    for (name, value) in [
        ("LISTEN_ADDR", "0.0.0.0:8443"),
        ("RUST_LOG", "info"),
        ("OTEL_SERVICE_NAME", "ledger"),
    ] {
        let anchor = &text[text.find(env).unwrap()..];
        let key = &anchor[..anchor.find(name).unwrap() + name.len()];
        check(&format!("env/{name}"), key, value);
    }
    check("healthcheck", probe, "/usr/local/bin/ledger-gw");
}

#[test]
fn mount_path_survives_argument_change_and_image_comparison_uses_the_entire_pin()
-> Result<(), Box<dyn std::error::Error>> {
    let source = single_service_compose();
    let options = ProjectOptions {
        public_data: true,
        projection_only: true,
        allow_loss: false,
    };
    let projection = workload_spec::project_spec(
        SpecFormat::Compose,
        SpecFormat::K8s,
        source.as_bytes(),
        options,
    )?;
    let candidate = String::from_utf8(projection.candidate.ok_or("missing Deployment")?)?;
    let changed = candidate.replace("--config=/etc/ledger/", "--config=/usr/local/config/");
    assert_ne!(candidate, changed);
    let pin = format!("{}0", &PINNED_APP[..PINNED_APP.len() - 1]);
    let other = candidate.replace(PINNED_APP, &pin);
    assert_ne!(candidate, other);
    for (document, same_pin) in [(&candidate, true), (&changed, true), (&other, false)] {
        let trace = workload_spec::trace_spec_projection(
            SpecFormat::Compose,
            SpecFormat::K8s,
            source.as_bytes(),
            document.as_bytes(),
            &projection.receipt,
        )?;
        let target = &trace.layers[1].elements;
        let mount = target
            .iter()
            .find(|e| e.address == "/services/ledger/mounts/0")
            .and_then(|e| e.span)
            .ok_or("mountPath")?;
        let key = "mountPath: \"";
        let start = document.find(key).ok_or("mount key")? + key.len();
        assert_eq!(
            usize::try_from(mount.start)?..usize::try_from(mount.end)?,
            start..start + "/etc/ledger".len()
        );
        let image = trace.steps[0]
            .links
            .iter()
            .find(|link| {
                target[usize::try_from(link.to).unwrap()].address == "/services/ledger/image"
            })
            .ok_or("image link")?;
        assert_eq!(image.same.iter().any(|key| key == "value"), same_pin);
    }
    Ok(())
}

#[test]
fn service_and_scalar_boundaries_disambiguate_repeated_values()
-> Result<(), Box<dyn std::error::Error>> {
    let compose = format!(
        "services:\n  zebra:\n    image: \"{PINNED_APP}\"\n    command: [\"/app\"]\n    args: [\"/app\"]\n  alpha:\n    image: \"{PINNED_APP}\"\n    volumes: [\"/one:/app/data\", \"/two:/app\"]\n    command: [\"/app\", \"/app\"]\n"
    );
    let trace = workload_spec::trace_spec_projection(
        SpecFormat::Compose,
        SpecFormat::Compose,
        compose.as_bytes(),
        compose.as_bytes(),
        &Value::Null,
    )?;
    let fields = &trace.layers[0].elements;
    let span = |address: &str| fields.iter().find(|e| e.address == address).unwrap().span;
    assert_eq!(
        usize::try_from(span("/services/zebra/image").unwrap().start)?,
        compose.find(PINNED_APP).unwrap()
    );
    assert_eq!(
        usize::try_from(span("/services/alpha/image").unwrap().start)?,
        compose.rfind(PINNED_APP).unwrap()
    );
    assert_eq!(
        usize::try_from(span("/services/alpha/mounts/1").unwrap().start)?,
        compose.find("/two:/app").unwrap() + "/two:".len()
    );
    assert!(span("/services/alpha/args").is_none());
    assert_eq!(
        usize::try_from(span("/services/zebra/args").ok_or("command")?.start)?,
        compose.find("/app").ok_or("command word")?
    );

    let ports = format!(
        "services:\n  api:\n    image: \"{PINNED_APP}\"\n    ports: [\"8080:80/TCP\", {{target: 80, published: 8081}}]\n"
    );
    let trace = workload_spec::trace_spec_projection(
        SpecFormat::Compose,
        SpecFormat::Compose,
        ports.as_bytes(),
        ports.as_bytes(),
        &Value::Null,
    )?;
    let port = |i| {
        trace.layers[0]
            .elements
            .iter()
            .find(|e| e.address == format!("/services/api/ports/{i}"))
            .unwrap()
            .span
    };
    assert_eq!(
        usize::try_from(port(0).ok_or("short port")?.start)?,
        ports.find("8080:80/TCP").ok_or("short token")?
    );
    assert!(port(1).is_none());
    Ok(())
}

#[test]
fn hash_values_cannot_impersonate_environment_assignments() -> Result<(), Box<dyn std::error::Error>>
{
    let env = "{ 'A' => 'one', 'B' => 'A=one' }";
    for (format, text) in [
        (
            SpecFormat::Puppet,
            format!("podman::container {{ 'api': image => '{PINNED_APP}', env => {env}, }}\n"),
        ),
        (
            SpecFormat::Chef,
            format!("docker_container 'api' do\n  image '{PINNED_APP}'\n  env({env})\nend\n"),
        ),
    ] {
        let trace = workload_spec::trace_spec_projection(
            format,
            format,
            text.as_bytes(),
            text.as_bytes(),
            &Value::Null,
        )?;
        let span = trace.layers[0]
            .elements
            .iter()
            .find(|e| e.address == "/services/api/env/A")
            .and_then(|e| e.span)
            .ok_or("A")?;
        assert_eq!(
            usize::try_from(span.start)?,
            text.find("'one'").ok_or("first value")? + 1
        );
    }
    Ok(())
}

#[test]
fn all_ninety_directed_deployment_pairs_and_byte_span_traces_succeed()
-> Result<(), Box<dyn std::error::Error>> {
    let compose_bytes = single_service_compose().into_bytes();
    let opts = ProjectOptions {
        public_data: true,
        projection_only: true,
        allow_loss: false,
    };
    let formats = SpecFormat::ALL;
    assert_eq!(formats.len(), 10);

    // Generate one valid rich fixture in each of the 10 formats from the Compose source.
    let mut fixtures: Vec<(SpecFormat, Vec<u8>)> =
        vec![(SpecFormat::Compose, compose_bytes.clone())];
    for &target in &formats[1..] {
        let proj = workload_spec::project_spec(SpecFormat::Compose, target, &compose_bytes, opts)?;
        assert!(!proj.blocked, "compose -> {}", target.as_str());
        assert_eq!(proj.receipt["format"], workload_spec::REVIEW_FORMAT);
        // The fixture uses on-failure. Only Deployment templates force Always.
        assert_eq!(
            proj.receipt["checks"]["readback_equal"],
            target != SpecFormat::K8s
        );
        fixtures.push((target, proj.candidate.unwrap()));
    }

    // Exercise each directed route and check byte spans in its element trace.
    let mut pairs = 0;
    for (from, src_bytes) in &fixtures {
        for &to in &formats {
            if *from == to {
                continue;
            }
            let outcome = workload::project_any(from.as_str(), to.as_str(), src_bytes, opts)?;
            let ProjectOutcome::Extended(proj) = outcome else {
                panic!(
                    "expected extended projection for {} -> {}",
                    from.as_str(),
                    to.as_str()
                );
            };
            assert!(
                !proj.blocked,
                "{} -> {} unexpectedly blocked: {}",
                from.as_str(),
                to.as_str(),
                proj.receipt["dispositions"]["blocked"]
            );
            assert_eq!(proj.receipt["decision"], "projection-only-review");
            assert_eq!(proj.receipt["applied"], false);
            assert_eq!(proj.receipt["checks"]["secret_screen_passed"], true);
            assert_eq!(
                proj.receipt["checks"]["readback_equal"],
                to != SpecFormat::K8s
            );
            if to == SpecFormat::Nixos {
                assert!(proj.supplement.is_some());
                assert_eq!(proj.receipt["supplement"]["evaluated"], false);
            } else {
                assert!(proj.supplement.is_none());
            }

            // Verify byte-span element traceability across every single directed pair!
            let candidate_bytes = proj.candidate.as_ref().unwrap();
            let trace = workload_spec::trace_spec_projection(
                *from,
                to,
                src_bytes,
                candidate_bytes,
                &proj.receipt,
            )?;
            assert_eq!(trace.format, "regen.element-trace/1");
            assert_eq!(trace.layers.len(), 2);
            assert_eq!(trace.steps.len(), 1);
            assert!(trace.steps[0].totals.carried >= 10);
            let src_text = std::str::from_utf8(src_bytes)?;
            let cand_text = std::str::from_utf8(candidate_bytes)?;
            for (format, layer, text) in [
                (*from, &trace.layers[0], src_text),
                (to, &trace.layers[1], cand_text),
            ] {
                check_field_spans(format, layer, text);
                let mut spanned = 0usize;
                for elem in &layer.elements {
                    if let Some(span) = elem.span {
                        let s = usize::try_from(span.start)?;
                        let e = usize::try_from(span.end)?;
                        assert!(
                            s < e && e <= text.len(),
                            "{} -> {} invalid span {:?} in {} (len {})",
                            from.as_str(),
                            to.as_str(),
                            span,
                            layer.id,
                            text.len()
                        );
                        assert!(
                            text.get(s..e).is_some(),
                            "{} -> {} non-UTF8 boundary span {:?} in {}",
                            from.as_str(),
                            to.as_str(),
                            span,
                            layer.id
                        );
                        spanned += 1;
                    }
                }
                assert!(
                    spanned >= 8,
                    "{} -> {} expected >= 8 exact spans in {}, got {}",
                    from.as_str(),
                    to.as_str(),
                    layer.id,
                    spanned
                );
            }
            pairs += 1;
        }
    }
    assert_eq!(pairs, 90);
    Ok(())
}

#[test]
fn cm_and_iac_formats_refuse_imperative_escapes_templates_and_secrets_and_support_rollout()
-> Result<(), Box<dyn std::error::Error>> {
    let opts = ProjectOptions {
        public_data: true,
        projection_only: true,
        allow_loss: false,
    };

    // 1. Ansible refuses shell/raw/command tasks & Jinja lookups without echoing secrets.
    let ansible_shell =
        b"- hosts: all\n  tasks:\n    - name: bad\n      ansible.builtin.shell: echo nope\n";
    let err = workload_spec::project_spec(
        SpecFormat::Ansible,
        SpecFormat::Quadlet,
        ansible_shell,
        opts,
    )
    .unwrap_err();
    assert_eq!(err.code, "imperative_shell_forbidden");

    let ansible_lookup = format!(
        "- hosts: all\n  tasks:\n    - name: bad\n      containers.podman.podman_container:\n        name: api\n        image: \"{PINNED_APP}\"\n        env:\n          APP_CFG: \"{{{{ lookup('env', 'MY_SECRET') }}}}\"\n"
    );
    let err = workload_spec::project_spec(
        SpecFormat::Ansible,
        SpecFormat::Quadlet,
        ansible_lookup.as_bytes(),
        opts,
    )
    .unwrap_err();
    assert_eq!(err.code, "inline_secret_forbidden");

    // 2. Terraform refuses provisioner "local-exec" & data "external", accepts .tf.json & kubernetes_deployment_v1.
    let tf_exec = format!(
        "resource \"docker_container\" \"api\" {{\n  name = \"api\"\n  image = \"{PINNED_APP}\"\n  provisioner \"local-exec\" {{\n    command = \"id\"\n  }}\n}}\n"
    );
    let err = workload_spec::project_spec(
        SpecFormat::Terraform,
        SpecFormat::Quadlet,
        tf_exec.as_bytes(),
        opts,
    )
    .unwrap_err();
    assert_eq!(err.code, "imperative_provisioner_forbidden");

    let tf_external = format!(
        "data \"external\" \"leak\" {{\n  program = [\"sh\"]\n}}\nresource \"docker_container\" \"api\" {{\n  name = \"api\"\n  image = \"{PINNED_APP}\"\n}}\n"
    );
    let err = workload_spec::project_spec(
        SpecFormat::Terraform,
        SpecFormat::Quadlet,
        tf_external.as_bytes(),
        opts,
    )
    .unwrap_err();
    assert_eq!(err.code, "external_data_source_forbidden");

    let tf_json = serde_json::json!({
        "resource": {
            "docker_container": {
                "api": {
                    "name": "api",
                    "image": PINNED_APP,
                    "read_only": true,
                    "restart": "on-failure",
                    "env": ["RUST_LOG=info"]
                }
            }
        }
    });
    let tf_json_proj = workload_spec::project_spec(
        SpecFormat::Terraform,
        SpecFormat::K8s,
        serde_json::to_vec(&tf_json)?.as_slice(),
        opts,
    )?;
    assert!(!tf_json_proj.blocked);

    // 3. Puppet refuses exec { ... }, accepts legacy docker::run with extra_parameters and chaining arrows `->`.
    let puppet_exec = b"exec { 'pwn': command => '/bin/sh' }\n";
    let err =
        workload_spec::project_spec(SpecFormat::Puppet, SpecFormat::Quadlet, puppet_exec, opts)
            .unwrap_err();
    assert_eq!(err.code, "imperative_exec_forbidden");

    let brownfield_puppet = format!(
        "docker::run {{ 'postgres':\n  image => '{PINNED_DB}',\n  ports => ['5432:5432'],\n  restart => 'always',\n}}\n->\ndocker::run {{ 'ledger':\n  image => '{PINNED_APP}',\n  ports => ['8443:8443'],\n  extra_parameters => ['--read-only', '--cap-drop=ALL', '--security-opt=no-new-privileges', '--memory=256M'],\n  restart => 'on-failure',\n}}\n"
    );
    let puppet_to_quadlet = workload_spec::project_spec(
        SpecFormat::Puppet,
        SpecFormat::Quadlet,
        brownfield_puppet.as_bytes(),
        opts,
    )?;
    assert!(!puppet_to_quadlet.blocked);
    let q_text = String::from_utf8(puppet_to_quadlet.candidate.unwrap())?;
    assert!(q_text.contains("After=postgres.service"));
    assert!(q_text.contains("ReadOnly=true"));

    // 4. Chef refuses ruby_block / execute / backticks, accepts repo+tag pinned digest.
    let chef_ruby = b"ruby_block 'bad' do\n  block do\n    system('id')\n  end\nend\n";
    let err = workload_spec::project_spec(SpecFormat::Chef, SpecFormat::Quadlet, chef_ruby, opts)
        .unwrap_err();
    assert_eq!(err.code, "imperative_ruby_forbidden");

    let chef_exec = b"execute 'bad' do\n  command 'id'\nend\n";
    let err = workload_spec::project_spec(SpecFormat::Chef, SpecFormat::Quadlet, chef_exec, opts)
        .unwrap_err();
    assert_eq!(err.code, "imperative_exec_forbidden");

    let chef_repo_tag = "docker_container 'api' do\n  repo 'registry.example.invalid/org/api'\n  tag 'sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef'\n  read_only true\n  action :run\nend\n";
    let chef_ok = workload_spec::project_spec(
        SpecFormat::Chef,
        SpecFormat::Nixos,
        chef_repo_tag.as_bytes(),
        opts,
    )?;
    assert!(!chef_ok.blocked);

    // 5. Salt refuses cmd.run & Jinja {{ ... }}.
    let salt_cmd = b"bad:\n  cmd.run:\n    - name: id\n";
    let err = workload_spec::project_spec(SpecFormat::Salt, SpecFormat::Quadlet, salt_cmd, opts)
        .unwrap_err();
    assert_eq!(err.code, "imperative_cmd_forbidden");

    let salt_jinja =
        format!("api:\n  docker_container.running:\n    - image: \"{{{{ pillar['img'] }}}}\"\n");
    let err = workload_spec::project_spec(
        SpecFormat::Salt,
        SpecFormat::Quadlet,
        salt_jinja.as_bytes(),
        opts,
    )
    .unwrap_err();
    assert_eq!(err.code, "salt_template_forbidden");

    // 6. Rollout works across ALL 10 formats!
    let multi_compose = format!(
        "services:\n  postgres:\n    image: \"{PINNED_DB}\"\n    ports: [\"5432:5432/tcp\"]\n  ledger:\n    image: \"{PINNED_APP}\"\n    ports: [\"8443:8443/tcp\"]\n    depends_on:\n      postgres:\n        condition: service_healthy\n"
    );
    for fmt in SpecFormat::ALL {
        let manifest_bytes = if fmt == SpecFormat::Compose {
            multi_compose.as_bytes().to_vec()
        } else if fmt == SpecFormat::Pod {
            let p = workload_spec::project_spec(
                SpecFormat::Compose,
                SpecFormat::Pod,
                single_service_compose().as_bytes(),
                opts,
            )?;
            p.candidate.unwrap()
        } else {
            let p = workload_spec::project_spec(
                SpecFormat::Compose,
                fmt,
                multi_compose.as_bytes(),
                opts,
            )?;
            p.candidate.unwrap()
        };
        let rev =
            rollout::review_manifest(fmt.as_str(), &manifest_bytes, Observations::NotSupplied)?;
        assert_eq!(
            rev.status,
            Status::Proposal,
            "rollout failed for {}",
            fmt.as_str()
        );
        assert_eq!(rev.report["source_format"], fmt.as_str());
        if fmt != SpecFormat::Pod {
            assert_eq!(rev.report["slots"].as_array().unwrap().len(), 2);
            assert_eq!(rev.report["slots"][0]["wave"], 1);
            assert_eq!(rev.report["slots"][1]["wave"], 0);
        }
    }
    Ok(())
}

#[test]
fn refuses_unpinned_tags_inline_secrets_and_k8s_secret_data_without_echoing() {
    let opts = ProjectOptions {
        public_data: true,
        projection_only: true,
        allow_loss: false,
    };

    // Unpinned :latest tag refused with sha256_pin_required.
    let unpinned = b"services:\n  api:\n    image: registry.example.invalid/org/api:latest\n";
    let err = workload_spec::project_spec(SpecFormat::Compose, SpecFormat::K8s, unpinned, opts)
        .unwrap_err();
    assert_eq!(err.code, "sha256_pin_required");

    // Sensitive env key + literal secret refused without echoing the secret.
    let env_secret = format!(
        "services:\n  api:\n    image: \"{PINNED_APP}\"\n    environment:\n      API_KEY: \"top-secret-sentinel-987\"\n"
    );
    let err = workload_spec::project_spec(
        SpecFormat::Compose,
        SpecFormat::Quadlet,
        env_secret.as_bytes(),
        opts,
    )
    .unwrap_err();
    assert_eq!(err.code, "sensitive_name");
    assert!(!err.message.contains("top-secret-sentinel-987"));

    // Embedded AWS key in an innocuously named env var refused fail-closed without echo.
    let aws_secret = format!(
        "services:\n  api:\n    image: \"{PINNED_APP}\"\n    environment:\n      APP_CONFIG: \"AKIAIOSFODNN7EXAMPLE\"\n"
    );
    let err = workload_spec::project_spec(
        SpecFormat::Compose,
        SpecFormat::Quadlet,
        aws_secret.as_bytes(),
        opts,
    )
    .unwrap_err();
    assert_eq!(err.code, "inline_secret_forbidden");
    assert!(!err.message.contains("AKIAIOSFODNN7EXAMPLE"));

    // Kubernetes Secret with stringData refused fail-closed.
    let k8s_secret = format!(
        "apiVersion: v1\nkind: Secret\nmetadata:\n  name: db-creds\nstringData:\n  pw: \"super-secret-value\"\n---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: api\nspec:\n  template:\n    spec:\n      containers:\n        - name: api\n          image: \"{PINNED_APP}\"\n"
    );
    let err = workload_spec::project_spec(
        SpecFormat::K8s,
        SpecFormat::Compose,
        k8s_secret.as_bytes(),
        opts,
    )
    .unwrap_err();
    assert_eq!(err.code, "inline_secret_forbidden");
    assert!(!err.message.contains("super-secret-value"));

    // Handle-only Kubernetes Secret (no data/stringData) + secretKeyRef IS admitted.
    let k8s_handle_only = format!(
        "apiVersion: v1\nkind: Secret\nmetadata:\n  name: db-creds\n---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: api\nspec:\n  template:\n    spec:\n      containers:\n        - name: api\n          image: \"{PINNED_APP}\"\n          env:\n            - name: DB_PASSWORD\n              valueFrom:\n                secretKeyRef:\n                  name: db-creds\n                  key: password\n"
    );
    let ok = workload_spec::project_spec(
        SpecFormat::K8s,
        SpecFormat::Quadlet,
        k8s_handle_only.as_bytes(),
        opts,
    )
    .unwrap();
    assert!(!ok.blocked);
    let quadlet_text = String::from_utf8(ok.candidate.unwrap()).unwrap();
    assert!(quadlet_text.contains("Secret=db-creds"));
}

#[test]
fn pod_and_deployment_readers_never_drop_other_containers() -> Result<(), Box<dyn std::error::Error>>
{
    let base: Value = serde_json::from_slice(include_bytes!(
        "../../../examples/deployment/source.pod.json"
    ))?;
    let extra = serde_json::json!({"name":"extra","image":"registry.example.invalid/extra:latest"});
    for key in ["containers", "initContainers", "ephemeralContainers"] {
        let mut pod = base.clone();
        let spec = &mut pod["spec"];
        if key == "containers" {
            spec[key].as_array_mut().unwrap().push(extra.clone());
        } else {
            spec[key] = serde_json::json!([extra]);
        }
        let deployment = serde_json::json!({
            "apiVersion":"apps/v1","kind":"Deployment","metadata":{"name":"api"},
            "spec":{"template":{"spec":spec}}
        });
        for (format, doc) in [
            (SpecFormat::Pod, &pod),
            (SpecFormat::K8s, &pod),
            (SpecFormat::K8s, &deployment),
        ] {
            let error = workload_spec::parse_spec(format, &serde_json::to_vec(doc)?).unwrap_err();
            assert_eq!(error.code, "k8s_containers", "{format:?} {key}");
            assert!(!error.message.contains("extra:latest"));
        }
    }

    for field in ["command", "args"] {
        let mut pod = base.clone();
        pod["spec"]["containers"][0][field] = Value::from("a b");
        let err =
            workload_spec::parse_spec(SpecFormat::Pod, &serde_json::to_vec(&pod)?).unwrap_err();
        assert_eq!(
            err.code,
            if field == "command" {
                "invalid_entrypoint"
            } else {
                "arguments_shape"
            }
        );
    }

    let hcl = format!(
        r#"resource "kubernetes_deployment_v1" "api" {{
  spec {{
    template {{
      spec {{
        container {{ image = "{PINNED_APP}" }}
        container {{ image = "{PINNED_DB}" }}
      }}
    }}
  }}
}}"#
    );
    let tf_json = serde_json::json!({
        "resource":{"kubernetes_deployment_v1":{"api":{"spec":[{"template":[{"spec":[{
            "container":[{"image":PINNED_APP}], "init_container":[{"image":PINNED_DB}]
        }]}]}]}}}
    });
    for bytes in [hcl.into_bytes(), serde_json::to_vec(&tf_json)?] {
        let error = workload_spec::parse_spec(SpecFormat::Terraform, &bytes).unwrap_err();
        assert_eq!(error.code, "k8s_containers");
    }
    Ok(())
}

#[test]
fn service_array_positions_follow_ids_not_output_order() -> Result<(), Box<dyn std::error::Error>> {
    use regen_formats::{Context, Exclusions, Profile, workload_spec::profile};

    let input = serde_json::json!({"services":[
        {"id":"worker","image":PINNED_DB,"args":["start","db"],"entrypoint":[]},
        {"id":"client","image":PINNED_APP,"args":["connect","worker"],
         "depends_on":[{"service":"worker","condition":"service_started"}]}
    ]});
    let records = Exclusions::default();
    let compose = profile::convert(
        "json-to-compose-checked",
        Profile::Json,
        Profile::Compose,
        &serde_json::to_vec(&input)?,
        &Context {
            excluded: Some(&records),
            ..Context::default()
        },
        &Limits::bounded(),
        &NeverCancel,
    )?;
    let model = workload_spec::parse_spec(SpecFormat::Compose, &compose)?;
    let output = profile::spec_to_json_value(&model);
    let moves = records.take_moved();
    for (index, id) in [(0, "worker"), (1, "client")] {
        let item = format!("/services/{index}");
        for pointer in [&item, &format!("{item}/id")] {
            let destination = moves
                .get(pointer)
                .and_then(|v| v.first())
                .ok_or("lost service")?
                .0
                .pointer();
            assert_eq!(destination, format!("/services/{id}"));
            let observed = output.pointer(&destination).ok_or("invalid service link")?;
            assert_eq!(observed["image"], input["services"][index]["image"]);
            assert_eq!(observed["args"], input["services"][index]["args"]);
        }
    }
    assert_eq!(
        output["services"]["worker"]["entrypoint"],
        serde_json::json!([])
    );
    let salt = workload_spec::project_spec(
        SpecFormat::Compose,
        SpecFormat::Salt,
        &compose,
        ProjectOptions {
            public_data: true,
            projection_only: true,
            allow_loss: false,
        },
    )?;
    let text = std::str::from_utf8(salt.candidate.as_deref().ok_or("missing SLS")?)?;
    assert!(text.starts_with("worker:\n"));
    assert!(text.contains("\nclient:\n"));
    let restored = workload_spec::parse_spec(SpecFormat::Salt, text.as_bytes())?;
    assert_eq!(restored, model);
    Ok(())
}

#[test]
fn nixos_keeps_argv_boundaries_files_and_declared_gates() -> Result<(), Box<dyn std::error::Error>>
{
    let source = format!(
        r#"services:
  client:
    image: "{PINNED_APP}"
    entrypoint: ["/bin/launch", "pre flight", "", "a\"b", "c\\d"]
    command: ["run", "--region=west coast"]
    env_file: ["/etc/client.env"]
    depends_on:
      worker:
        condition: service_completed_successfully
  worker:
    image: "{PINNED_DB}"
"#
    );
    let projected = workload_spec::project_spec(
        SpecFormat::Compose,
        SpecFormat::Nixos,
        source.as_bytes(),
        ProjectOptions {
            public_data: true,
            projection_only: true,
            allow_loss: false,
        },
    )?;
    let bytes = projected
        .candidate
        .as_deref()
        .ok_or("missing container options")?;
    let model = workload_spec::parse_spec(SpecFormat::Nixos, bytes)?;
    let client = &model.services[0];
    assert_eq!(client.id, "client");
    assert_eq!(
        client.entrypoint.as_deref().ok_or("missing entrypoint")?,
        ["/bin/launch", "pre flight", "", "a\"b", "c\\d"]
    );
    assert_eq!(client.args, ["run", "--region=west coast"]);
    assert_eq!(client.env_files, ["/etc/client.env"]);
    assert_eq!(client.depends_on.len(), 1);
    assert_eq!(client.depends_on[0].service, "worker");
    assert_eq!(
        client.depends_on[0].condition,
        workload_spec::DependencyCondition::ServiceCompletedSuccessfully
    );
    let module = std::str::from_utf8(projected.supplement.as_deref().ok_or("missing module")?)?;
    assert!(module.contains(r#"environmentFiles = [ "/etc/client.env" ];"#));
    assert!(module.contains(r#"entrypoint = "/bin/launch \"pre flight\" \"\""#));
    assert!(module.contains("--label=io.critx.depends-on=worker:service_completed_successfully"));
    let dispositions = &projected.receipt["dispositions"];
    assert!(
        dispositions["reconstructed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| { d["field"] == "depends_on" && d["service"] == "client" })
    );
    let mut broken: Value = serde_json::from_slice(bytes)?;
    broken["containers"]["client"]["dependsOn"] = serde_json::json!([]);
    let error =
        workload_spec::parse_spec(SpecFormat::Nixos, &serde_json::to_vec(&broken)?).unwrap_err();
    assert_eq!(error.code, "invalid_depends_on");
    Ok(())
}

#[test]
fn blocks_multi_replica_on_single_host_unless_allow_loss_is_supplied() {
    let multi_replica = format!(
        r#"services:
  ledger:
    image: "{PINNED_APP}"
    deploy:
      replicas: 3
      update_config:
        order: start-first
        max_surge: 1
"#
    );
    let blocked = workload_spec::project_spec(
        SpecFormat::Compose,
        SpecFormat::Quadlet,
        multi_replica.as_bytes(),
        ProjectOptions {
            public_data: true,
            projection_only: true,
            allow_loss: false,
        },
    )
    .unwrap();
    assert!(blocked.blocked);
    assert!(blocked.candidate.is_none());
    assert_eq!(blocked.receipt["decision"], "blocked");
    assert!(
        blocked.receipt["dispositions"]["blocked"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );

    let partial = workload_spec::project_spec(
        SpecFormat::Compose,
        SpecFormat::Quadlet,
        multi_replica.as_bytes(),
        ProjectOptions {
            public_data: true,
            projection_only: true,
            allow_loss: true,
        },
    )
    .unwrap();
    assert!(!partial.blocked);
    assert!(partial.candidate.is_some());
    assert_eq!(partial.receipt["decision"], "partial-review-with-loss");
}

#[test]
fn rollout_from_compose_computes_waves_conflicts_cycles_and_formal_availability()
-> Result<(), Box<dyn std::error::Error>> {
    let stack = format!(
        r#"services:
  postgres:
    image: "{PINNED_DB}"
    healthcheck:
      test: ["CMD", "pg_isready"]
    ports:
      - "5432:5432/tcp"
  ledger:
    image: "{PINNED_APP}"
    ports:
      - "8443:8443/tcp"
    depends_on:
      postgres:
        condition: service_healthy
    deploy:
      replicas: 2
      update_config:
        order: start-first
        max_surge: 1
"#
    );
    let review = rollout::review_manifest("compose", stack.as_bytes(), Observations::NotSupplied)?;
    assert_eq!(review.status, Status::Proposal);
    assert_eq!(review.report["format"], rollout::REPORT_FORMAT);
    assert_eq!(review.report["key_dictionary"]["compose/0/1/1"], "ledger");
    assert_eq!(review.report["key_dictionary"]["compose/0/1/2"], "postgres");
    // postgres is wave 0, ledger depends on postgres so wave 1.
    assert_eq!(review.report["slots"][0]["wave"], 1);
    assert_eq!(review.report["slots"][1]["wave"], 0);
    // Availability analysis matches OrchestratorRollout.lean:
    // ledger: desired=2, surge=1, floor=2 -> feasible, full_overlap_hosts=3, convergence_steps=6.
    // postgres: desired=1, surge=0, floor=0 -> single_slot_gap=true.
    let avail = review.report["rollout_availability"].as_array().unwrap();
    let ledger_av = avail.iter().find(|a| a["service"] == "ledger").unwrap();
    assert_eq!(ledger_av["feasible"], true);
    assert_eq!(ledger_av["single_slot_gap"], false);
    assert_eq!(ledger_av["deadlocked"], false);
    assert_eq!(ledger_av["full_overlap_hosts"], 3);
    assert_eq!(ledger_av["convergence_steps"], 6);
    let pg_av = avail.iter().find(|a| a["service"] == "postgres").unwrap();
    assert_eq!(pg_av["single_slot_gap"], true);

    // Cycle detection reports human-readable service names.
    let cyclic = format!(
        "services:\n  api:\n    image: \"{PINNED_APP}\"\n    depends_on: [worker]\n  worker:\n    image: \"{PINNED_DB}\"\n    depends_on: [api]\n"
    );
    let err = rollout::review_manifest("compose", cyclic.as_bytes(), Observations::NotSupplied)
        .unwrap_err();
    assert_eq!(err.code, "rollout_strict_cycle");
    assert!(err.message.contains("api") && err.message.contains("worker"));

    // Duplicate published host port flags unsupported with port_conflicts.
    let colliding = format!(
        "services:\n  a:\n    image: \"{PINNED_APP}\"\n    ports: [\"8443:8443\"]\n  b:\n    image: \"{PINNED_DB}\"\n    ports: [\"8443:9000\"]\n"
    );
    let conflict =
        rollout::review_manifest("compose", colliding.as_bytes(), Observations::NotSupplied)?;
    assert_eq!(conflict.status, Status::Unsupported);
    assert_eq!(
        conflict.report["port_conflicts"].as_array().unwrap().len(),
        1
    );
    Ok(())
}

/// A health gate must survive the *generated* HCL and the Compose reader.
/// Match the entire normalized value instead of just the image and service count.
#[test]
fn edge_stack_reconstructs_and_only_the_gateway_publishes() -> Result<(), Box<dyn std::error::Error>>
{
    let source = include_bytes!("../../../examples/documentation/showcase/compose.yaml");
    let opts = ProjectOptions {
        public_data: true,
        projection_only: true,
        allow_loss: false,
    };
    let spec = workload_spec::parse_spec(SpecFormat::Compose, source)?;
    assert_eq!(spec.services.len(), 3);
    for format in [
        SpecFormat::K8s,
        SpecFormat::Ansible,
        SpecFormat::Terraform,
        SpecFormat::Nixos,
        SpecFormat::Quadlet,
    ] {
        let product = workload_spec::project_spec(SpecFormat::Compose, format, source, opts)?;
        let bytes = product.candidate.ok_or("no candidate")?;
        let text = std::str::from_utf8(&bytes)?;
        let target = workload_spec::parse_spec(format, &bytes)?;
        for service in &target.services {
            assert_eq!(service.ports.len(), 1);
            let port = &service.ports[0];
            assert_eq!(port.published, (service.id == "cert-gate").then_some(8443));
            assert_eq!(
                port.target,
                match service.id.as_str() {
                    "cert-gate" => 8443,
                    "bundle-store" => 5432,
                    "regen-mcp" => 8787,
                    _ => return Err("unexpected service".into()),
                }
            );
        }
        match format {
            SpecFormat::Terraform => {
                assert_eq!(text.matches("resource \"docker_container\"").count(), 3);
                assert_eq!(text.matches("  ports {").count(), 1);
                assert_eq!(spec, target);
                let rebuilt =
                    workload_spec::project_spec(format, SpecFormat::Compose, &bytes, opts)?
                        .candidate
                        .ok_or("no Compose")?;
                assert_eq!(
                    spec,
                    workload_spec::parse_spec(SpecFormat::Compose, &rebuilt)?
                );
                let review =
                    rollout::review_manifest("compose", &rebuilt, Observations::NotSupplied)?;
                assert_eq!(review.status, Status::Proposal);
                let original =
                    rollout::review_manifest("compose", source, Observations::NotSupplied)?;
                for key in ["key_dictionary", "slots", "strict_dependencies"] {
                    assert_eq!(original.report[key], review.report[key]);
                }
            }
            SpecFormat::K8s => {
                assert_eq!(text.matches("kind: \"Deployment\"").count(), 3);
                assert_eq!(text.matches("kind: \"Service\"").count(), 3);
            }
            SpecFormat::Ansible => {
                let tasks = text
                    .lines()
                    .filter_map(|s| s.trim().strip_prefix("- name: \"Manage container "))
                    .map(|s| s.trim_end_matches('"'))
                    .collect::<Vec<_>>();
                assert_eq!(tasks, ["bundle-store", "regen-mcp", "cert-gate"]);
                assert_eq!(
                    text.matches("containers.podman.podman_container:").count(),
                    3
                );
            }
            SpecFormat::Nixos => {
                let module = String::from_utf8(product.supplement.ok_or("no module")?)?;
                for (consumer, provider) in
                    [("regen-mcp", "bundle-store"), ("cert-gate", "regen-mcp")]
                {
                    for key in ["after", "requires"] {
                        assert!(module.contains(&format!(
                            "\"podman-{consumer}\".{key} = [ \"podman-{provider}.service\" ]"
                        )));
                    }
                }
            }
            SpecFormat::Quadlet => {
                assert_eq!(text.matches("PublishPort=").count(), 1);
                for name in ["bundle-store", "regen-mcp"] {
                    assert!(
                        text.contains(&format!("After={name}.service\nRequires={name}.service"))
                    );
                }
            }
            _ => return Err("unexpected target".into()),
        }
    }
    let text = std::str::from_utf8(source)?;
    for dynamic in [
        "ports: [5432]",
        "ports: [\"5432/tcp\"]",
        "ports: [{target: 5432}]",
    ] {
        let input = text.replace("expose: [\"5432/tcp\"]", dynamic);
        assert_eq!(
            workload_spec::parse_spec(SpecFormat::Compose, input.as_bytes())
                .unwrap_err()
                .code,
            "workload_dynamic_port"
        );
    }
    let bad_port = text.replace("5432/tcp", "5432:5432/tcp");
    assert_eq!(
        workload_spec::parse_spec(SpecFormat::Compose, bad_port.as_bytes())
            .unwrap_err()
            .code,
        "invalid_port"
    );
    let gate = spec
        .services
        .iter()
        .find(|s| s.id == "cert-gate")
        .ok_or("cert-gate")?;
    let unpinned = format!(
        "# Mühle\n{}",
        text.replace(&gate.image, "ghcr.io/critx-ai/critx-cert-gate:latest")
    );
    let error = workload_spec::project_spec(
        SpecFormat::Compose,
        SpecFormat::Terraform,
        unpinned.as_bytes(),
        opts,
    )
    .unwrap_err();
    assert_eq!(error.code, "sha256_pin_required");
    assert_eq!(
        error.offset,
        unpinned
            .find("\"ghcr.io/critx-ai/critx-cert-gate:latest\"")
            .map(|n| n as u64)
    );
    Ok(())
}

fn kubernetes_listeners() -> Value {
    let mut objects = Vec::new();
    for name in ["alpha", "beta"] {
        objects.push(serde_json::json!({"apiVersion":"v1","kind":"Pod","metadata":{"name":name},
            "spec":{"containers":[{"name":name,"image":PINNED_APP,"ports":[{"containerPort":8080}]}]}}));
        objects.push(
            serde_json::json!({"apiVersion":"v1","kind":"Service","metadata":{"name":name},
            "spec":{"selector":{"app":name},"ports":[{"port":80,"targetPort":8080}]}}),
        );
    }
    objects[1]["spec"]["type"] = Value::from("ClusterIP");
    Value::Array(objects)
}

#[test]
fn cluster_services_share_ports_without_publishing_them() -> Result<(), Box<dyn std::error::Error>>
{
    use workload_spec::{PortScope, profile};
    let raw = serde_json::to_vec(&kubernetes_listeners())?;
    let spec = workload_spec::parse_spec(SpecFormat::K8s, &raw)?;
    assert_eq!(spec.services.len(), 2);
    for service in &spec.services {
        assert_eq!(service.ports.len(), 1);
        let port = &service.ports[0];
        assert_eq!(port.scope, PortScope::ClusterService);
        assert_eq!(port.service_port, Some(80));
        assert_eq!(port.published, None);
        assert_eq!(port.target, 8080);
    }
    let mut structured = profile::spec_to_json_value(&spec);
    assert_eq!(profile::spec_from_json_value(&structured)?, spec);
    structured["services"]["alpha"]["ports"][0]["published"] = Value::from(80);
    assert!(profile::spec_from_json_value(&structured).is_err());
    let review = rollout::review_manifest("k8s", &raw, Observations::NotSupplied)?;
    assert_eq!(review.status, Status::Proposal);
    assert_eq!(review.report["port_conflicts"], serde_json::json!([]));
    let opts = ProjectOptions {
        projection_only: true,
        public_data: true,
        allow_loss: false,
    };
    for (target, internal, published) in [
        (SpecFormat::Compose, "expose:", "ports:"),
        (
            SpecFormat::Quadlet,
            "ExposeHostPort=8080/tcp",
            "PublishPort=",
        ),
    ] {
        let product = workload_spec::project_spec(SpecFormat::K8s, target, &raw, opts)?;
        let text = String::from_utf8(product.candidate.ok_or("no candidate")?)?;
        assert_eq!(text.matches(internal).count(), 2);
        assert!(!text.contains(published));
        assert!(!text.contains("80:8080"));
        let dispositions = &product.receipt["dispositions"];
        assert!(
            dispositions["preserved"]
                .as_array()
                .unwrap()
                .iter()
                .all(|d| d["field"] != "ports")
        );
        assert_eq!(
            dispositions["reconstructed"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|d| d["field"] == "ports")
                .count(),
            2
        );
    }
    Ok(())
}

#[test]
fn a_loopback_binding_does_not_authorize_a_cluster_listener()
-> Result<(), Box<dyn std::error::Error>> {
    let source = format!(
        "services:\n  db:\n    image: \"{PINNED_APP}\"\n    ports: [\"127.0.0.1:55432:5432/tcp\"]\n"
    );
    let projection = workload_spec::project_spec(
        SpecFormat::Compose,
        SpecFormat::K8s,
        source.as_bytes(),
        ProjectOptions {
            public_data: true,
            projection_only: true,
            allow_loss: false,
        },
    )?;
    let candidate = projection.candidate.ok_or("no Kubernetes candidate")?;
    let docs = yaml::parse_documents(&candidate, &Limits::bounded(), &NeverCancel)?
        .to_json_values(&Limits::bounded(), &NeverCancel)?;
    assert_eq!(docs.len(), 1);
    let deployment = docs.first().ok_or("no Deployment")?;
    assert_eq!(deployment["kind"], "Deployment");
    let listener = deployment
        .pointer("/spec/template/spec/containers/0/ports/0")
        .ok_or("no listener")?;
    assert_eq!(listener["hostIP"], "127.0.0.1");
    assert_eq!(listener["hostPort"], 55432);
    assert_eq!(listener["containerPort"], 5432);
    let parsed = workload_spec::parse_spec(SpecFormat::K8s, &candidate)?;
    assert_eq!(
        parsed.services[0].ports,
        workload_spec::parse_spec(SpecFormat::Compose, source.as_bytes())?.services[0].ports
    );

    // An independently declared Service at the same port must not disappear, either.
    let mut input = kubernetes_listeners();
    input[0]["spec"]["containers"][0]["ports"][0]["hostIP"] = Value::from("127.0.0.1");
    input[0]["spec"]["containers"][0]["ports"][0]["hostPort"] = Value::from(80);
    let both = workload_spec::parse_spec(SpecFormat::K8s, &serde_json::to_vec(&input)?)?;
    assert_eq!(both.services[0].ports.len(), 2);
    assert!(
        both.services[0]
            .ports
            .iter()
            .any(|p| p.service_port == Some(80))
    );
    assert!(
        both.services[0]
            .ports
            .iter()
            .any(|p| p.host_ip.as_deref() == Some("127.0.0.1"))
    );
    Ok(())
}

#[test]
fn explicit_host_and_node_ports_still_collide() -> Result<(), Box<dyn std::error::Error>> {
    use workload_spec::PortScope;
    let mut objects = kubernetes_listeners();
    for idx in [1, 3] {
        objects[idx]["spec"]["type"] = Value::from("NodePort");
        objects[idx]["spec"]["ports"][0]["nodePort"] = Value::from(30080);
    }
    for pod_host in [false, true] {
        if pod_host {
            objects[0]["spec"]["containers"][0]["ports"][0]["hostPort"] = Value::from(30080);
            objects[1]["spec"]["type"] = Value::from("ClusterIP");
            objects[1]["spec"]["ports"][0]
                .as_object_mut()
                .unwrap()
                .shift_remove("nodePort");
        }
        let raw = serde_json::to_vec(&objects)?;
        let spec = workload_spec::parse_spec(SpecFormat::K8s, &raw)?;
        assert_eq!(spec.services[0].ports[0].scope, PortScope::Host);
        assert_eq!(spec.services[0].ports[0].published, Some(30080));
        assert_eq!(workload_spec::detect_port_conflicts(&spec).len(), 1);
        assert_eq!(
            rollout::review_manifest("k8s", &raw, Observations::NotSupplied)?.status,
            Status::Unsupported
        );
    }
    Ok(())
}

fn check_nixos_relations(
    bytes: &[u8],
    opts: ProjectOptions,
    directives: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let nixos = workload_spec::project_spec(SpecFormat::Quadlet, SpecFormat::Nixos, bytes, opts)?;
    let candidate = nixos.candidate.ok_or("missing NixOS JSON")?;
    let json: Value = serde_json::from_slice(&candidate)?;
    let module = String::from_utf8(nixos.supplement.ok_or("missing Nix module")?)?;
    assert!(!module.contains("dependsOn"));
    for (consumer, provider) in [("beta", "alpha"), ("gamma", "beta")] {
        let unit = format!("podman-{consumer}");
        let target = format!("podman-{provider}.service");
        let service = &json["systemd"]["services"][&unit];
        assert!(json["containers"][consumer].get("dependsOn").is_none());
        for directive in ["After", "Requires", "Wants"] {
            let key = directive.to_ascii_lowercase();
            let prefix = format!("\"{unit}\".{key} = ");
            if directives.contains(directive) {
                assert_eq!(service[&key], serde_json::json!([target]));
                assert!(module.contains(&format!("{prefix}[ \"{target}\" ];")));
            } else {
                assert!(service.get(&key).is_none());
                assert!(!module.contains(&prefix));
            }
        }
    }
    let readback = workload_spec::parse_spec(SpecFormat::Nixos, &candidate)?;
    let source = workload_spec::parse_spec(SpecFormat::Quadlet, bytes)?;
    for (got, expected) in readback.services.iter().zip(&source.services) {
        assert_eq!(got.depends_on, expected.depends_on);
    }
    Ok(())
}

#[test]
fn quadlet_membership_and_order_round_trip_independently() -> Result<(), Box<dyn std::error::Error>>
{
    use regen_formats::{Profile, serialize};
    let opts = ProjectOptions {
        projection_only: true,
        public_data: true,
        allow_loss: false,
    };
    for (directives, strict, members) in [
        ("Requires", 0, 2),
        ("Wants", 0, 2),
        ("After", 2, 0),
        ("After Requires", 2, 2),
    ] {
        let mut units = String::new();
        for (name, provider) in [("alpha", ""), ("beta", "alpha"), ("gamma", "beta")] {
            units.push_str(&format!("# --- unit: {name}.container ---\n[Unit]\n"));
            if !provider.is_empty() {
                for key in directives.split_whitespace() {
                    units.push_str(&format!("{key}={provider}.service\n"));
                }
            }
            units.push_str(&format!(
                "[Container]\nContainerName={name}\nImage={PINNED_APP}\n"
            ));
        }
        let bytes = units.as_bytes();
        let review = rollout::review_manifest("quadlet", bytes, Observations::NotSupplied)?.report;
        assert_eq!(
            review["strict_dependencies"].as_array().unwrap().len(),
            strict
        );
        assert_eq!(review["membership"].as_array().unwrap().len(), members);
        assert_eq!(review["slots"].as_array().unwrap().len(), 3);
        for (i, slot) in review["slots"].as_array().unwrap().iter().enumerate() {
            assert_eq!(slot["wave"], if strict == 0 { 0 } else { i });
        }
        let normalized = serialize(
            Profile::Quadlet,
            bytes,
            &Limits::bounded(),
            &NeverCancel,
            false,
        )?;
        let text = std::str::from_utf8(&normalized)?;
        for key in ["After", "Requires", "Wants"] {
            assert_eq!(
                text.matches(&format!("{key}=")).count(),
                if directives.contains(key) { 2 } else { 0 }
            );
        }
        check_nixos_relations(bytes, opts, directives)?;
        let compose =
            workload_spec::project_spec(SpecFormat::Quadlet, SpecFormat::Compose, bytes, opts)?;
        let text = String::from_utf8(compose.candidate.ok_or("missing Compose")?)?;
        assert_eq!(text.matches("service_started").count(), 2);
        if strict == 0 {
            let dispositions = &compose.receipt["dispositions"];
            assert!(
                dispositions["preserved"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|d| d["field"] != "depends_on")
            );
            assert!(
                dispositions["reconstructed"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|d| d["field"] == "depends_on"
                        && d["condition"].as_str().unwrap().contains("precedence"))
            );
        }
    }
    Ok(())
}

#[test]
fn mixed_service_scopes_stay_separate_in_kubernetes() -> Result<(), Box<dyn std::error::Error>> {
    use regen_formats::{Profile, serialize};
    let mut objects = kubernetes_listeners();
    objects[3]["spec"]["selector"]["app"] = Value::from("alpha");
    objects[3]["spec"]["type"] = Value::from("NodePort");
    objects[3]["spec"]["ports"][0] =
        serde_json::json!({"port":81,"targetPort":9090,"nodePort":30081});
    objects.as_array_mut().unwrap().remove(2);
    let source = serde_json::to_vec(&objects)?;
    let canonical = serialize(
        Profile::K8s,
        &source,
        &Limits::bounded(),
        &NeverCancel,
        true,
    )?;
    let stream = yaml::parse_documents(&canonical, &Limits::bounded(), &NeverCancel)?;
    let docs: Vec<Value> = stream.to_json_values(&Limits::bounded(), &NeverCancel)?;
    let services: Vec<_> = docs.iter().filter(|v| v["kind"] == "Service").collect();
    assert_eq!(services.len(), 2);
    assert_eq!(services[0]["spec"]["type"], "ClusterIP");
    assert_eq!(services[0]["spec"]["ports"][0]["port"], 80);
    assert_eq!(services[1]["spec"]["type"], "NodePort");
    assert_eq!(services[1]["spec"]["ports"][0]["nodePort"], 30081);
    for service in services {
        assert_eq!(service["spec"]["ports"].as_array().unwrap().len(), 1);
    }
    Ok(())
}
