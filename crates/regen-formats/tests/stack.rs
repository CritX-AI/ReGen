// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "workload")]

use regen_formats::stack::review;
use serde_json::{Value, json};

type Test = Result<(), Box<dyn std::error::Error>>;
const POD: &str = concat!(
    r#"{"apiVersion":"v1","kind":"Pod","metadata":{"name":"reviewer"},"spec":{"containers":[{"args":["scan","--style=brief"],"env":[{"name":"PUBLIC_THEME","value":"Amber"}],"image":"quay.io/orchid/checker@sha256:"#,
    "c5c5c5c5c5c5c5c5",
    "c5c5c5c5c5c5c5c5",
    "c5c5c5c5c5c5c5c5",
    "c5c5c5c5c5c5c5c5",
    r#"","name":"main"}],"restartPolicy":"Never"}}"#,
    "\n",
);

fn inventory() -> Value {
    json!({
        "format": "critx.stack-review/1",
        "mode": "inventory-only",
        "source": {"authority": "orchid-east", "namespace": "pond", "snapshot": 23},
        "launchRef": {"profile": "critx.public-workload/1", "fixture": "source.pod.json"},
        "resources": [
            {
                "kind": "ConfigMap", "apiVersion": "v1", "namespace": "pond", "name": "route-config",
                "revision": 13, "keys": ["route.txt"], "material": "handles-only"
            }, {
                "kind": "Secret", "apiVersion": "v1", "namespace": "pond", "name": "cert-cache",
                "revision": 16, "keys": ["leaf-pem", "pin.digest"], "material": "handles-only"
            }, {
                "kind": "Service", "apiVersion": "v1", "namespace": "pond", "name": "bridge",
                "revision": 19, "selectorApp": "nest", "port": 81, "targetPort": 9090, "serial": 22,
                "expectedBackend": {"kind": "Deployment", "namespace": "pond", "name": "reviewer", "revision": 11}
            }, {
                "kind": "Deployment", "apiVersion": "apps/v1", "namespace": "pond", "name": "reviewer",
                "revision": 11, "launch": "reviewer", "templateApp": "nest", "replicas": 4, "containerPort": 9090,
                "update": {"maxSurge": 2, "maxUnavailable": 1}, "placement": "distinct-hosts",
                "readiness": {"path": "/alive/check", "port": 9090, "successThreshold": 3},
                "bindings": [
                    {
                        "serial": 41, "key": "leaf-pem", "required": true,
                        "target": {"kind": "Secret", "namespace": "pond", "name": "cert-cache", "revision": 16}
                    }, {
                        "serial": 7, "key": "route.txt", "required": true,
                        "target": {"kind": "ConfigMap", "namespace": "pond", "name": "route-config", "revision": 13}
                    }
                ]
            }
        ],
        "requested": ["service", "image", "replicas", "argv"],
        "targets": ["quadlet", "nixos"]
    })
}

fn blocked_route(target: &str) -> Value {
    json!({
        "target": target,
        "status": "BLOCKED",
        "reason": "no-stack-adapter",
        "unresolved": [
            {"need": "configBinding", "basis": "key-update-and-delivery"},
            {"need": "credentials", "basis": "binding-and-authorization"},
            {"need": "launchPolicy", "basis": "controller-reconciliation"},
            {"need": "placement", "basis": "host-spread"},
            {"need": "readiness", "basis": "probe-history"},
            {"need": "replicas", "basis": "controller-count"},
            {"need": "rollout", "basis": "surge-and-availability"},
            {"need": "service", "basis": "routing-and-membership"}
        ],
        "candidate": null,
        "applied": false
    })
}

fn set(input: &mut Value, path: &str, value: Value) -> Test {
    *input
        .pointer_mut(path)
        .ok_or("test fixture path is absent")? = value;
    Ok(())
}

fn refuse(input: &[u8], launch: &[u8], code: &str) -> Test {
    let error = review(input, launch)
        .err()
        .ok_or("unsupported inventory earned a verdict")?;
    assert_eq!(error.code, code);
    assert!(!format!("{error:?}").contains("raw-payload-marker"));
    Ok(())
}

#[test]
fn scoped_review_is_blocked_with_unobserved_edges_and_exact_policy() -> Test {
    let input = inventory().to_string();
    let config = json!(["orchid-east", 23, "pond", "ConfigMap", "route-config", 13]);
    let app = json!(["orchid-east", 23, "pond", "Deployment", "reviewer", 11]);
    let secret = json!(["orchid-east", 23, "pond", "Secret", "cert-cache", 16]);
    let service = json!(["orchid-east", 23, "pond", "Service", "bridge", 19]);
    assert_eq!(
        review(input.as_bytes(), POD.as_bytes())?,
        json!({
            "format": "critx.stack-verdict/1",
            "status": "BLOCKED",
            "input_sha256": regen_core::sha256(input.as_bytes()),
            "launch_fixture_sha256": regen_core::sha256(POD.as_bytes()),
            "profile": "critx.public-workload/1",
            "scope": {"authority": "orchid-east", "namespace": "pond", "snapshot": 23},
            "objects": [config, app, secret, service],
            "edges": [
                {"serial": 7, "provider": config, "consumer": app, "condition": "required-key-availability", "evidence": "unobserved"},
                {"serial": 22, "provider": app, "consumer": service, "condition": "traffic-readiness", "evidence": "unobserved"},
                {"serial": 41, "provider": secret, "consumer": app, "condition": "required-key-availability", "evidence": "unobserved"}
            ],
            "policy": {"desired": 4, "extra": 2, "floor": 3, "distinct_hosts_at_full_overlap": 6},
            "shared_fields": ["logical", "image", "argv", "env"],
            "requested": ["argv", "image", "replicas", "service"],
            "routes": [blocked_route("nixos"), blocked_route("quadlet")]
        })
    );
    Ok(())
}

#[test]
fn narrower_claim_cannot_waive_mandatory_obligations() -> Test {
    let mut input = inventory();
    set(&mut input, "/requested", json!(["image"]))?;
    let report = review(input.to_string().as_bytes(), POD.as_bytes())?;
    assert_eq!(
        report["routes"],
        json!([blocked_route("nixos"), blocked_route("quadlet")])
    );
    assert_eq!(report["requested"], json!(["image"]));
    Ok(())
}

#[test]
fn additive_owner_claims_keep_their_own_basis_and_order() -> Test {
    let mut input = inventory();
    set(
        &mut input,
        "/requested",
        json!(["storage", "service", "isolation", "image"]),
    )?;
    set(&mut input, "/targets", json!(["quadlet"]))?;
    let mut route = blocked_route("quadlet");
    let needs = route["unresolved"]
        .as_array_mut()
        .ok_or("test fixture has no obligations")?;
    needs.insert(2, json!({"need": "isolation", "basis": "owner-required"}));
    needs.push(json!({"need": "storage", "basis": "owner-required"}));
    let report = review(input.to_string().as_bytes(), POD.as_bytes())?;
    assert_eq!(report["routes"], json!([route]));
    assert_eq!(
        report["requested"],
        json!(["image", "isolation", "service", "storage"])
    );
    Ok(())
}

#[test]
fn presentation_order_changes_only_the_input_digest() -> Test {
    let mut input = inventory();
    let mut original = review(input.to_string().as_bytes(), POD.as_bytes())?;
    for path in [
        "/resources/3/bindings",
        "/resources/1/keys",
        "/resources",
        "/requested",
        "/targets",
    ] {
        input
            .pointer_mut(path)
            .and_then(Value::as_array_mut)
            .ok_or("test fixture array is absent")?
            .reverse();
    }
    let mut reordered = review(input.to_string().as_bytes(), POD.as_bytes())?;
    assert_ne!(original["input_sha256"], reordered["input_sha256"]);
    set(&mut original, "/input_sha256", Value::Null)?;
    set(&mut reordered, "/input_sha256", Value::Null)?;
    assert_eq!(original, reordered);
    Ok(())
}

#[test]
fn rejects_inconsistent_scoped_bindings_and_operational_policy() -> Test {
    let repeated_provider = json!({
        "serial": 72, "key": "leaf-pem", "required": true,
        "target": {"kind": "Secret", "namespace": "pond", "name": "cert-cache", "revision": 16}
    });
    let backend =
        json!({"kind": "Secret", "namespace": "pond", "name": "cert-cache", "revision": 16});
    let app_ref =
        json!({"kind": "Deployment", "namespace": "pond", "name": "reviewer", "revision": 11});
    for (path, value, code) in [
        ("/resources/0/namespace", json!("other"), "scope_mismatch"),
        (
            "/resources/3/bindings/0/target/namespace",
            json!("other"),
            "cross_namespace",
        ),
        (
            "/resources/3/bindings/0/target/revision",
            json!(17),
            "stale_reference",
        ),
        (
            "/resources/3/bindings/0/target/name",
            json!("other"),
            "dangling_reference",
        ),
        (
            "/resources/3/bindings/0/target",
            app_ref,
            "wrong_provider_kind",
        ),
        (
            "/resources/3/bindings/1",
            repeated_provider,
            "incomplete_bindings",
        ),
        (
            "/resources/3/bindings/0/key",
            json!("absent"),
            "missing_key",
        ),
        (
            "/resources/1/keys",
            json!(["leaf-pem", "leaf-pem"]),
            "ambiguous_key",
        ),
        ("/resources/2/serial", json!(41), "serial_collision"),
        (
            "/resources/2/expectedBackend",
            backend,
            "wrong_service_owner",
        ),
        (
            "/resources/2/expectedBackend/revision",
            json!(12),
            "stale_reference",
        ),
        (
            "/resources/2/selectorApp",
            json!("other"),
            "selector_disagreement",
        ),
        ("/resources/2/targetPort", json!(9091), "service_port"),
        ("/resources/3/readiness/port", json!(9091), "probe_port"),
        (
            "/resources/3/update/maxUnavailable",
            json!(5),
            "rollout_bound",
        ),
        (
            "/resources/3/update",
            json!({"maxSurge": 0, "maxUnavailable": 0}),
            "rollout_bound",
        ),
    ] {
        let mut input = inventory();
        set(&mut input, path, value)?;
        refuse(input.to_string().as_bytes(), POD.as_bytes(), code)?;
    }
    let mut input = inventory();
    let records = input["resources"]
        .as_array_mut()
        .ok_or("test fixture has no catalog")?;
    records.retain(|record| record["kind"] != "Secret");
    refuse(
        input.to_string().as_bytes(),
        POD.as_bytes(),
        "dangling_reference",
    )?;

    let mut input = inventory();
    let records = input["resources"]
        .as_array_mut()
        .ok_or("test fixture has no catalog")?;
    records.retain(|record| record["kind"] != "Service");
    refuse(input.to_string().as_bytes(), POD.as_bytes(), "missing_root")?;

    for (name, code) in [
        ("bridge", "identity_collision"),
        ("other", "unsupported_cardinality"),
    ] {
        let mut input = inventory();
        let mut other = input
            .pointer("/resources/2")
            .ok_or("test fixture has no Service")?
            .clone();
        set(&mut other, "/name", json!(name))?;
        set(&mut other, "/revision", json!(20))?;
        input["resources"]
            .as_array_mut()
            .ok_or("test fixture has no catalog")?
            .push(other);
        refuse(input.to_string().as_bytes(), POD.as_bytes(), code)?;
    }
    Ok(())
}

#[test]
fn rejects_fields_types_signatures_and_selections_outside_profile() -> Test {
    for (path, value, code) in [
        ("/mode", json!("apply"), "closed_shape"),
        (
            "/launchRef/fixture",
            json!("../launch.json"),
            "closed_shape",
        ),
        ("/resources/2/apiVersion", json!("apps/v1"), "closed_shape"),
        ("/resources/3/apiVersion", json!("v1"), "closed_shape"),
        ("/resources/3/replicas", json!(true), "closed_shape"),
        ("/resources/3/replicas", json!("4"), "closed_shape"),
        ("/resources/3/replicas", json!(101), "closed_shape"),
        (
            "/resources/3/readiness",
            json!(["/ready", 9090, 3]),
            "closed_shape",
        ),
        (
            "/resources/3/readiness/path",
            json!("/ready\n"),
            "closed_shape",
        ),
        (
            "/resources/3/bindings/1/required",
            json!(false),
            "closed_shape",
        ),
        ("/resources/3/bindings", json!([]), "closed_shape"),
        ("/requested", json!(["networkMagic"]), "closed_shape"),
        (
            "/requested",
            json!(["image", "image"]),
            "duplicate_requested",
        ),
        ("/targets", json!(["pod"]), "closed_shape"),
        ("/targets", json!(["nixos", "nixos"]), "duplicate_targets"),
    ] {
        let mut input = inventory();
        set(&mut input, path, value)?;
        refuse(input.to_string().as_bytes(), POD.as_bytes(), code)?;
    }
    for field in ["data", "stringData", "raw-payload-marker"] {
        let mut input = inventory();
        let secret = input
            .pointer_mut("/resources/1")
            .and_then(Value::as_object_mut)
            .ok_or("test fixture has no Secret")?;
        secret.insert(field.to_owned(), json!({"leaf-pem": "raw-payload-marker"}));
        refuse(input.to_string().as_bytes(), POD.as_bytes(), "closed_shape")?;
    }
    let mut input = inventory();
    let root = input
        .as_object_mut()
        .ok_or("test fixture has no root object")?;
    root.remove("launchRef");
    refuse(input.to_string().as_bytes(), POD.as_bytes(), "closed_shape")
}

#[test]
fn refuses_duplicate_decoded_names_invalid_numbers_and_parser_limits() -> Test {
    let input = inventory().to_string();
    let duplicate = input.replacen(r#""revision":13"#, r#""revision":13,"revisi\u006fn":13"#, 1);
    refuse(duplicate.as_bytes(), POD.as_bytes(), "duplicate_json_key")?;
    refuse(
        br#"{"raw-payload-marker":1,"raw-payload-marker":1}"#,
        POD.as_bytes(),
        "duplicate_json_key",
    )?;
    for token in ["4.0", "4e0", "400000000"] {
        let input = input.replacen(r#""replicas":4"#, &format!(r#""replicas":{token}"#), 1);
        refuse(input.as_bytes(), POD.as_bytes(), "number_syntax")?;
    }
    refuse(b"\xff", POD.as_bytes(), "invalid_json")?;
    refuse(&vec![b' '; 32_769], POD.as_bytes(), "input_size")?;
    let nested = format!("{}null{}", "[".repeat(32), "]".repeat(32));
    refuse(nested.as_bytes(), POD.as_bytes(), "json_budget")
}

#[test]
fn symbolic_launch_ref_binds_the_supplied_pod_workload() -> Test {
    let input = inventory().to_string();
    let different_pod = POD.replace("reviewer", "auditor");
    refuse(input.as_bytes(), different_pod.as_bytes(), "launch_link")?;
    let changed_public_launch = POD.replace("Amber", "Plum");
    let report = review(input.as_bytes(), changed_public_launch.as_bytes())?;
    assert_eq!(
        report["launch_fixture_sha256"],
        json!(regen_core::sha256(changed_public_launch.as_bytes()))
    );
    assert_eq!(
        report["routes"],
        json!([blocked_route("nixos"), blocked_route("quadlet")])
    );
    Ok(())
}

#[test]
fn deployment_and_launch_must_both_bind_the_supplied_workload() -> Test {
    for id in ["ledger", "a1234567890123456789012345678901"] {
        let pod = POD.replace("reviewer", id);
        let mut input: Value =
            serde_json::from_str(&inventory().to_string().replace("reviewer", id))?;
        set(&mut input, "/launchRef/fixture", json!("ledger.pod.json"))?;
        set(&mut input, "/resources/3/templateApp", json!(id))?;
        set(&mut input, "/resources/2/selectorApp", json!(id))?;
        let report = review(input.to_string().as_bytes(), pod.as_bytes())?;
        assert_eq!(report["status"], "BLOCKED");
        assert_eq!(
            report["routes"],
            json!([blocked_route("nixos"), blocked_route("quadlet")])
        );
        set(&mut input, "/resources/3/launch", json!("reviewer"))?;
        refuse(input.to_string().as_bytes(), pod.as_bytes(), "launch_link")?;
        refuse(input.to_string().as_bytes(), POD.as_bytes(), "launch_link")?;
    }
    Ok(())
}

#[test]
fn fixture_is_a_bounded_symbolic_filename() -> Test {
    let mut input = inventory();
    set(&mut input, "/launchRef/fixture", json!("x".repeat(128)))?;
    review(input.to_string().as_bytes(), POD.as_bytes())?;
    for name in [
        "",
        ".",
        "a..b",
        "a/b",
        "a\\b",
        "a\nb",
        "x\u{7f}",
        "é",
        &"x".repeat(129),
    ] {
        set(&mut input, "/launchRef/fixture", json!(name))?;
        refuse(input.to_string().as_bytes(), POD.as_bytes(), "closed_shape")?;
    }
    Ok(())
}
