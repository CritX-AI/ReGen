// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "workload")]

use regen_core::{Error, Result, sha256};
use regen_formats::workload::{MAX_INPUT_BYTES, Workload, canonical, parse, project};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const IMAGE: &str = concat!(
    "review.registry.invalid/staging/widget_v2@sha256:",
    "8899aabbccddeeff00112233445566778899aabbccddeeff0011223344556677",
);
const POD: &str = concat!(
    r#"{"apiVersion":"v1","kind":"Pod","metadata":{"name":"attic-7"},"spec":{"containers":["#,
    r#"{"args":["open","--view=brief","open"],"env":[{"name":"PUBLIC_LAYOUT","value":"wide"},"#,
    r#"{"name":"PUBLIC_ZONE","value":"z4"}],"image":"PINNED","name":"main"}],"restartPolicy":"Never"}}"#,
    "\n",
);
const NIXOS: &str = concat!(
    r#"{"backend":"podman","containers":{"attic-7":{"autoStart":false,"cmd":["open","--view=brief","open"],"#,
    r#""entrypoint":null,"environment":{"PUBLIC_LAYOUT":"wide","PUBLIC_ZONE":"z4"},"image":"PINNED"}}}"#,
    "\n",
);
const QUADLET: &str = concat!(
    "[Container]\nImage=PINNED\nLabel=io.critx.workload=attic-7\n",
    "Exec=open --view=brief open\nEnvironment=PUBLIC_LAYOUT=wide\nEnvironment=PUBLIC_ZONE=z4\n",
);
const FRAGMENT: &str = concat!(
    "# Review candidate only. No Nix evaluation performed.\n",
    "{\n  virtualisation.oci-containers = {\n    backend = \"podman\";\n    containers.\"attic-7\" = {\n",
    "      autoStart = false;\n      entrypoint = null;\n      image = \"PINNED\";\n",
    "      cmd = [ \"open\" \"--view=brief\" \"open\" ];\n      environment = {\n",
    "        \"PUBLIC_LAYOUT\" = \"wide\";\n        \"PUBLIC_ZONE\" = \"z4\";\n",
    "      };\n    };\n  };\n}\n",
);

fn refusal<T>(result: Result<T>, code: &str) -> Result<Error> {
    match result {
        Err(error) => {
            assert_eq!(error.code, code, "{error}");
            Ok(error)
        }
        Ok(_) => Err(Error::invalid(
            "unexpected_acceptance",
            format!("expected {code}"),
        )),
    }
}

#[test]
fn six_routes_bind_exact_candidates_and_local_obligations() -> Result<(), Box<dyn std::error::Error>>
{
    let fixtures = [
        (
            "pod",
            "candidate.pod.json",
            POD.replace("PINNED", IMAGE),
            json!({
                "binding": {"metadata.name": "attic-7"},
                "fixed": {"apiVersion": "v1", "kind": "Pod", "spec.containers[0].name": "main", "spec.restartPolicy": "Never"},
                "outside": ["namespace and runtime identity", "admission and defaults", "pod lifecycle and placement"],
            }),
        ),
        (
            "nixos",
            "candidate.nixos.json",
            NIXOS.replace("PINNED", IMAGE),
            json!({
                "binding": {"containers attribute key": "attic-7"},
                "fixed": {"backend": "podman", "containers[ID].autoStart": false, "containers[ID].entrypoint": null},
                "outside": ["module evaluation and omitted options", "unit and runtime naming", "service dependencies and restart"],
            }),
        ),
        (
            "quadlet",
            "candidate.container.review",
            QUADLET.replace("PINNED", IMAGE),
            json!({
                "binding": {"Container.Label.io.critx.workload": "attic-7"},
                "fixed": {"label key": "io.critx.workload", "section": "Container"},
                "outside": ["file name, service and runtime identity", "drop-ins and activation", "generator defaults"],
            }),
        ),
    ];
    let fragment = FRAGMENT.replace("PINNED", IMAGE);
    let expected_workload = Workload {
        workload_id: "attic-7".to_owned(),
        image: IMAGE.to_owned(),
        args: ["open", "--view=brief", "open"].map(str::to_owned).into(),
        env: BTreeMap::from([
            ("PUBLIC_LAYOUT".to_owned(), "wide".to_owned()),
            ("PUBLIC_ZONE".to_owned(), "z4".to_owned()),
        ]),
    };
    let projection_bytes = concat!(
        r#"{"args":["open","--view=brief","open"],"env":{"PUBLIC_LAYOUT":"wide","PUBLIC_ZONE":"z4"},"#,
        r#""image":"PINNED","workload_id":"attic-7"}"#,
        "\n",
    )
    .replace("PINNED", IMAGE);
    let expected_projection: Value = serde_json::from_str(&projection_bytes)?;
    for (from, _, source, source_residual) in &fixtures {
        for (to, filename, target, target_residual) in &fixtures {
            if from == to {
                continue;
            }
            let projected = project(from, to, source.as_bytes(), true, true)?;
            assert_eq!(projected.candidate_name, *filename);
            assert_eq!(projected.candidate, target.as_bytes(), "{from} -> {to}");
            let extra = (*to == "nixos").then_some(fragment.as_bytes());
            assert_eq!(projected.supplement.as_deref(), extra);
            assert_eq!(parse(to, &projected.candidate)?, expected_workload);
            let source_hash = sha256(source.as_bytes());
            let mut receipt = json!({
                "applied": false,
                "attestations": {"projection_only": true, "public_literals": true},
                "candidate": {"bytes": target.len(), "format": to, "name": filename, "residual": target_residual, "sha256": sha256(target.as_bytes())},
                "checks": {"canonical_source": true, "canonical_target": true, "equal_projection": true, "exact_reverse_bytes": true, "reverse": {"bytes": source.len(), "sha256": source_hash}},
                "decision": "projection-only-review",
                "excluded": ["runtime equivalence", "deployment authorization", "image availability or integrity", "secret classification", "networking and storage", "operating-system and cluster defaults"],
                "profile": "critx.public-workload/1",
                "projection": expected_projection,
                "projection_digest": sha256(projection_bytes.as_bytes()),
                "source": {"bytes": source.len(), "format": from, "residual": source_residual, "sha256": source_hash},
                "supplement": extra.map(|bytes| json!({"bytes": bytes.len(), "evaluated": false, "name": "candidate.nix", "sha256": sha256(bytes)})),
            });
            receipt.sort_all_objects();
            let mut expected = serde_json::to_vec(&receipt)?;
            expected.push(b'\n');
            assert_eq!(canonical(&projected.receipt)?, expected, "{from} -> {to}");
            let reverse = project(to, from, &projected.candidate, true, true)?;
            assert_eq!(reverse.candidate, source.as_bytes());
        }
    }
    Ok(())
}

#[test]
fn requires_both_acknowledgements_and_an_explicit_directed_route() -> Result<()> {
    let pod = POD.replace("PINNED", IMAGE);
    for (public, ack, code) in [
        (true, false, "ack_projection_only_required"),
        (false, true, "public_data_attestation_required"),
        (false, false, "ack_projection_only_required"),
    ] {
        refusal(project("pod", "nixos", pod.as_bytes(), public, ack), code)?;
    }
    for (from, to) in [("pod", "pod"), ("pod", "yaml"), ("NixOS", "quadlet")] {
        refusal(
            project(from, to, pod.as_bytes(), true, true),
            "directed_route",
        )?;
    }
    refusal(parse("Pod", pod.as_bytes()), "format")?;
    Ok(())
}

#[test]
fn refuses_duplicates_before_interpretation_without_showing_submitted_keys() -> Result<()> {
    for format in ["pod", "nixos"] {
        let error = refusal(
            parse(
                format,
                b"{\"a\":{\"sentinel-99\":false,\"sentinel-\\u00399\":true}}\n",
            ),
            "duplicate_key",
        )?;
        assert!(!format!("{error:?} {error}").contains("sentinel-99"));
    }
    let pod = POD
        .replace("PINNED", IMAGE)
        .replace("PUBLIC_ZONE", "PUBLIC_LAYOUT");
    refusal(parse("pod", pod.as_bytes()), "duplicate_environment")?;
    let quadlet = QUADLET
        .replace("PINNED", IMAGE)
        .replace("PUBLIC_ZONE", "PUBLIC_LAYOUT");
    refusal(
        parse("quadlet", quadlet.as_bytes()),
        "duplicate_environment",
    )?;
    let nixos = NIXOS
        .replace("PINNED", IMAGE)
        .replace("PUBLIC_ZONE", "PUBLIC_LAYOUT");
    refusal(parse("nixos", nixos.as_bytes()), "duplicate_key")?;
    Ok(())
}

#[test]
fn sensitive_words_are_screened_at_every_literal_boundary() -> Result<()> {
    let pod = POD.replace("PINNED", IMAGE);
    for value in ["pass.txt", "a.KEY", "a.Pem-demo", "demo_Cert.bin"] {
        refusal(
            parse("pod", pod.replace("wide", value).as_bytes()),
            "sensitive_name",
        )?;
    }
    for value in [
        "--view=pass",
        "--view=key.txt",
        "--view=pem-demo",
        "--view=cert",
    ] {
        refusal(
            parse("pod", pod.replace("--view=brief", value).as_bytes()),
            "sensitive_name",
        )?;
    }
    parse("pod", pod.replace("wide", "compass.monkey").as_bytes())?;
    Ok(())
}

#[test]
fn refuses_noncanonical_unknown_fixed_and_sensitive_fields() -> Result<()> {
    let pod = POD.replace("PINNED", IMAGE);
    let nixos = NIXOS.replace("PINNED", IMAGE);
    let quadlet = QUADLET.replace("PINNED", IMAGE);
    let cases = [
        ("pod", format!(" {pod}"), "noncanonical_bytes"),
        (
            "pod",
            pod.trim_end_matches('\n').to_owned(),
            "noncanonical_bytes",
        ),
        (
            "pod",
            pod.replace("attic-7", r#"attic-\u0037"#),
            "noncanonical_bytes",
        ),
        (
            "pod",
            pod.replace(r#""name":"main""#, r#""name":"main","command":["open"]"#),
            "unknown_or_missing_field",
        ),
        ("pod", pod.replace("Never", "Always"), "pod_restart"),
        (
            "pod",
            pod.replace(r#"["open","--view=brief","open"]"#, r#"[false]"#),
            "argument_literal",
        ),
        (
            "nixos",
            nixos.replace("false", "true"),
            "autostart_forbidden",
        ),
        ("nixos", nixos.replace("false", "0"), "number_unsupported"),
        (
            "nixos",
            nixos.replace("null", r#""open""#),
            "entrypoint_override",
        ),
        (
            "nixos",
            nixos.replace(
                r#""PUBLIC_LAYOUT":"wide","PUBLIC_ZONE":"z4""#,
                r#""PUBLIC_ZONE":"z4","PUBLIC_LAYOUT":"wide""#,
            ),
            "environment_order",
        ),
        ("quadlet", quadlet.replace('\n', "\r\n"), "lf_required"),
        (
            "quadlet",
            format!("{quadlet}[Install]\n"),
            "quadlet_directive",
        ),
        (
            "quadlet",
            quadlet.replace("--view=brief", "--view=brief=yes"),
            "argument_literal",
        ),
        (
            "quadlet",
            quadlet.replace("open --view", "open  --view"),
            "argument_literal",
        ),
        (
            "quadlet",
            quadlet.replace(IMAGE, &IMAGE.to_uppercase()),
            "sha256_pin_required",
        ),
        (
            "quadlet",
            quadlet.replace("--view=brief", "--cert=demo"),
            "sensitive_name",
        ),
        (
            "quadlet",
            quadlet.replace("PUBLIC_ZONE", "PUBLIC_API_KEY"),
            "sensitive_name",
        ),
    ];
    for (format, source, code) in cases {
        refusal(parse(format, source.as_bytes()), code)?;
    }
    refusal(
        parse("pod", b"{\"apiVersion\":\"\xff\"}\n"),
        "invalid_encoding_or_structure",
    )?;
    let deeply_nested = format!("{}null{}\n", "[".repeat(32), "]".repeat(32));
    let depth = refusal(
        parse("nixos", deeply_nested.as_bytes()),
        "invalid_encoding_or_structure",
    )?;
    assert_eq!(
        depth.refusal.as_ref().map(|limit| limit.budget),
        Some("depth")
    );
    let sensitive = quadlet.replace("wide", "LAB-bEARER-example");
    let error = refusal(
        project("quadlet", "nixos", sensitive.as_bytes(), true, true),
        "sensitive_name",
    )?;
    assert!(!format!("{error:?} {error}").contains("LAB-bEARER-example"));
    Ok(())
}

#[test]
fn refuses_one_argument_that_would_collide_with_two_quadlet_arguments() -> Result<()> {
    let one_arg = r#"["left right"]"#;
    for (profile, source) in [("pod", POD), ("nixos", NIXOS)] {
        let source = source
            .replace("PINNED", IMAGE)
            .replace(r#"["open","--view=brief","open"]"#, one_arg);
        refusal(
            project(profile, "quadlet", source.as_bytes(), true, true),
            "argument_literal",
        )?;
    }
    let quadlet =
        format!("[Container]\nImage={IMAGE}\nLabel=io.critx.workload=a\nExec=left right\n");
    let converted = project("quadlet", "pod", quadlet.as_bytes(), true, true)?;
    let launch = parse("pod", &converted.candidate)?;
    assert_eq!(launch.args, ["left", "right"]);
    assert!(launch.env.is_empty());
    assert_eq!(
        project("pod", "quadlet", &converted.candidate, true, true)?.candidate,
        quadlet.as_bytes()
    );
    Ok(())
}

#[test]
fn admitted_boundary_shape_round_trips_and_rejects_excess() -> Result<()> {
    let id = format!("z{}7", "-".repeat(30));
    let image = format!(
        "cdn.invalid/{}/{}/{}/{}@sha256:{}",
        "h".repeat(63),
        "i".repeat(63),
        "j".repeat(63),
        "k".repeat(36),
        "e".repeat(64)
    );
    let flag = format!("--{}={}", "q".repeat(31), "V".repeat(63));
    let word = "W".repeat(64);
    let args = [flag.as_str(); 16].join(" ");
    let mut quadlet =
        format!("[Container]\nImage={image}\nLabel=io.critx.workload={id}\nExec={args}\n");
    for n in 10..26 {
        writeln!(quadlet, "Environment=PUBLIC_B{n}{}={word}", "Z".repeat(29))
            .map_err(|_| Error::invalid("fixture", "cannot build boundary fixture"))?;
    }
    for endpoint in ["pod", "nixos"] {
        let converted = project("quadlet", endpoint, quadlet.as_bytes(), true, true)?;
        let launch = parse(endpoint, &converted.candidate)?;
        assert_eq!(launch.workload_id, id);
        assert_eq!(launch.image, image);
        assert_eq!(launch.args, vec![flag.clone(); 16]);
        assert_eq!(launch.env.len(), 16);
        assert_eq!(
            project(endpoint, "quadlet", &converted.candidate, true, true)?.candidate,
            quadlet.as_bytes()
        );
    }
    let extra_arg = quadlet.replace(&args, &format!("{args} add"));
    refusal(parse("quadlet", extra_arg.as_bytes()), "arguments_shape")?;
    let extra_env = format!("{quadlet}Environment=PUBLIC_C=b\n");
    refusal(parse("quadlet", extra_env.as_bytes()), "quadlet_shape")?;
    let extra_repository_char = quadlet.replace(&image, &image.replace("@sha256:", "k@sha256:"));
    refusal(
        parse("quadlet", extra_repository_char.as_bytes()),
        "repository_syntax",
    )?;
    let pod = POD.replace("PINNED", IMAGE);
    let mut padded = format!("{pod}{}", " ".repeat(MAX_INPUT_BYTES - pod.len()));
    refusal(parse("pod", padded.as_bytes()), "noncanonical_bytes")?;
    padded.push(' ');
    let size = refusal(parse("pod", padded.as_bytes()), "input_size")?;
    assert_eq!(
        size.refusal
            .as_ref()
            .map(|limit| (limit.observed, limit.ceiling)),
        Some((16_385, 16_384)),
    );
    Ok(())
}

#[test]
fn canonical_json_sorts_nested_objects_escapes_to_ascii_and_bounds_lf() -> Result<()> {
    let value = json!({"z": [{"b": "é𝄞\u{7f}", "a": true}], "a": 4});
    assert_eq!(
        canonical(&value)?,
        b"{\"a\":4,\"z\":[{\"a\":true,\"b\":\"\\u00e9\\ud834\\udd1e\\u007f\"}]}\n"
    );
    let accepted = canonical(&Value::String("x".repeat(MAX_INPUT_BYTES - 3)))?;
    assert_eq!(accepted.len(), MAX_INPUT_BYTES);
    assert_eq!(accepted.last(), Some(&b'\n'));
    refusal(
        canonical(&Value::String("x".repeat(MAX_INPUT_BYTES - 2))),
        "limit_exceeded",
    )?;
    Ok(())
}
