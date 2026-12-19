// SPDX-License-Identifier: Apache-2.0
#![cfg(all(
    feature = "executable",
    any(
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
))]
use regen_build::executable::{self, RawInvocation, Registration};
use regen_core::{NeverCancel, contracts::Limits, sha256};
use serde_json::{Value, json};

fn record(limits: &Limits) -> Value {
    // Decoding never opens this member. Invalid envelope tests must fail before
    // any filesystem lookup, rather than being credited for a custody failure.
    let path = std::env::current_exe()
        .unwrap()
        .with_file_name("unopened-native-memory-member");
    json!({
        "format": "regen.local-executable/2",
        "adapter_id": "memory-boundary",
        "executable": path.to_str().unwrap(),
        "argv": [],
        "descriptor_sha256": sha256(b"memory authorization only"),
        "target": executable::TARGET,
        "isolation": executable::ISOLATION,
        "address_space_bytes": if cfg!(target_os = "windows") { None } else { Some(limits.memory_bytes) },
        "members": [{"path": path.to_str().unwrap(), "kind": "executable", "bytes": 0, "sha256": sha256(b"")}]
    })
}
fn decode(record: &Value, limits: &Limits) -> regen_core::Result<Registration> {
    Registration::from_json(&serde_json::to_vec(record).unwrap(), limits)
}
fn reject_before_custody(record: &Value, limits: &Limits) {
    assert_eq!(
        decode(record, limits).unwrap_err().code,
        "native_memory_envelope"
    );
    // Direct typed callers must encounter the same authorization boundary.
    let registration: Registration = serde_json::from_value(record.clone()).unwrap();
    let error = match RawInvocation::open(&registration, limits, &NeverCancel) {
        Ok(_) => panic!("invalid memory envelope reached custody"),
        Err(error) => error,
    };
    assert_eq!(error.code, "native_memory_envelope");
}

#[test]
fn nullable_memory_key_is_required_in_every_owning_decoder() {
    let limits = Limits::bounded();
    let mut value = record(&limits);
    assert!(decode(&value, &limits).is_ok());
    value.as_object_mut().unwrap().remove("address_space_bytes");
    assert_eq!(decode(&value, &limits).unwrap_err().code, "registration");
    assert!(serde_json::from_value::<Registration>(value).is_err());
}

#[test]
fn exact_counter_tokens_and_closed_registration_reject() {
    let limits = Limits::bounded();
    let mut value = record(&limits);
    value["address_space_bytes"] = json!(268_435_456);
    let encoded = serde_json::to_string(&value).unwrap();
    for token in [
        "268435456.0",
        "2.68435456e8",
        "-1",
        "\"268435456\"",
        "true",
        "18446744073709551616",
    ] {
        let bytes = encoded.replace(
            "\"address_space_bytes\":268435456",
            &format!("\"address_space_bytes\":{token}"),
        );
        assert!(
            Registration::from_json(bytes.as_bytes(), &limits).is_err(),
            "accepted {token}"
        );
    }
    let duplicate = encoded.replacen('{', "{\"address_space_bytes\":null,", 1);
    assert_eq!(
        Registration::from_json(duplicate.as_bytes(), &limits)
            .unwrap_err()
            .code,
        "protocol_error"
    );
    value["unknown_memory_override"] = json!(true);
    assert_eq!(decode(&value, &limits).unwrap_err().code, "registration");
}

#[test]
fn legacy_records_and_unavailable_selectors_never_downgrade() {
    let limits = Limits::bounded();
    let mut value = record(&limits);
    value["format"] = json!("regen.local-executable/1");
    assert_eq!(decode(&value, &limits).unwrap_err().code, "registration");
    value["format"] = json!("regen.local-executable/2");
    for isolation in [
        "linux-landlock-seccomp/1",
        "linux-landlock-seccomp/2",
        "macos-seatbelt/1",
        "macos-seatbelt/2",
        "macos-seatbelt/3",
        "macos-seatbelt/4",
        "unavailable",
    ] {
        value["isolation"] = json!(isolation);
        assert_eq!(
            decode(&value, &limits).unwrap_err().code,
            "isolation_unavailable"
        );
    }
}

#[test]
fn target_memory_authorization_checks_selected_limits_and_ceiling() {
    let limits = Limits::bounded();
    let mut value = record(&limits);
    if cfg!(target_os = "windows") {
        assert!(
            decode(&value, &limits)
                .unwrap()
                .address_space_bytes
                .is_none()
        );
        for bytes in [0, limits.memory_bytes, 8_589_934_592] {
            value["address_space_bytes"] = json!(bytes);
            reject_before_custody(&value, &limits);
        }
    } else {
        value["address_space_bytes"] = Value::Null;
        reject_before_custody(&value, &limits);
        let ceiling = if cfg!(target_os = "macos") {
            84 << 30
        } else {
            8 << 30
        };
        for bytes in [0, limits.memory_bytes - 1, ceiling + 1] {
            value["address_space_bytes"] = json!(bytes);
            reject_before_custody(&value, &limits);
        }
        for bytes in [limits.memory_bytes, limits.memory_bytes + 1, ceiling] {
            value["address_space_bytes"] = json!(bytes);
            assert_eq!(
                decode(&value, &limits).unwrap().address_space_bytes,
                Some(bytes)
            );
        }
        let mut smaller = limits;
        smaller.memory_bytes /= 2;
        value["address_space_bytes"] = json!(smaller.memory_bytes);
        let registration = decode(&value, &smaller).unwrap();
        // Admission under a smaller budget cannot be reused to launch with a
        // larger effective payload/private-data selection.
        let error = match RawInvocation::open(&registration, &limits, &NeverCancel) {
            Ok(_) => panic!("launch silently enlarged the selected envelope"),
            Err(error) => error,
        };
        assert_eq!(error.code, "native_memory_envelope");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn darwin_charges_the_shared_region_to_the_selected_budget()
-> Result<(), Box<dyn std::error::Error>> {
    use executable::{RuntimeKind, RuntimeMember};
    use regen_build::PackageIdentity;

    let limits = Limits::bounded();
    let path = std::env::current_exe()?.canonicalize()?;
    let mut file = std::fs::File::open(&path)?;
    let bytes = file.metadata()?.len();
    let identity =
        PackageIdentity::from_reader(&mut file, bytes, limits.stream_bytes, &NeverCancel)?;
    let path = path.to_str().ok_or("non-UTF-8 test path")?;
    let registration = |budget| Registration {
        format: "regen.local-executable/2".into(),
        adapter_id: "native-memory".into(),
        executable: path.into(),
        argv: vec!["--list".into()],
        descriptor_sha256: sha256(b"native memory probe"),
        target: executable::TARGET.into(),
        isolation: executable::ISOLATION.into(),
        address_space_bytes: Some(budget),
        members: vec![RuntimeMember {
            path: path.into(),
            kind: RuntimeKind::Executable,
            bytes,
            sha256: identity.sha256().into(),
        }],
    };
    let large = registration(84 << 30);
    let small = registration(4 << 30);
    let mut session = RawInvocation::open_workers(&[&large, &small], &limits, &NeverCancel)?;
    let output = session.run_worker(0, b"", 4096, 4096).inspect_err(|_| {
        // Report the launcher's virtual footprint, not its resident memory.
        if let Ok(ps) = std::process::Command::new("/bin/ps")
            .args(["-o", "vsz=", "-p", &std::process::id().to_string()])
            .output()
            && ps.status.success()
        {
            eprintln!(
                "launcher virtual size (KiB): {}",
                String::from_utf8_lossy(&ps.stdout).trim()
            );
        }
    })?;
    assert!(
        output.completed,
        "helper exit {:?}, {} stdout bytes; stderr: {}",
        output.exit_code,
        output.stdout.len(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(std::str::from_utf8(&output.stdout)?.contains("darwin_charges_the_shared_region"));
    // The 6 GiB shared region already exceeds this second budget. Adding the
    // parent process's current map instead of the fixed carveouts would pass.
    let Err(error) = session.run_worker(1, b"", 4096, 4096) else {
        return Err("a 4 GiB registration must not acquire a larger budget".into());
    };
    assert_eq!(error.code, "macos_confined_launch");
    assert!(error.message.contains("setrlimit(RLIMIT_AS"), "{error:?}");
    let [accepted, refused] = session.observations() else {
        return Err("missing native process observations".into());
    };
    assert_eq!(accepted.address_space_bytes, large.address_space_bytes);
    assert_eq!(refused.address_space_bytes, small.address_space_bytes);
    assert!(accepted.completed && !refused.completed);
    assert_eq!(refused.failure_code, Some(error.code));
    Ok(())
}

#[cfg(not(target_os = "windows"))]
#[test]
fn selected_envelope_is_bound_in_exact_versioned_closure_identity() {
    let limits = Limits::bounded();
    let value = record(&limits);
    let mut registration = decode(&value, &limits).unwrap();
    let first = registration.closure_bytes(&limits).unwrap();
    registration.address_space_bytes = Some(limits.memory_bytes + 1);
    assert_ne!(
        sha256(&first),
        sha256(&registration.closure_bytes(&limits).unwrap())
    );
}
