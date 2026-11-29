// SPDX-License-Identifier: Apache-2.0
#![cfg(all(
    feature = "executable",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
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
        "macos-seatbelt/1",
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
        for bytes in [0, limits.memory_bytes - 1, 8_589_934_593] {
            value["address_space_bytes"] = json!(bytes);
            reject_before_custody(&value, &limits);
        }
        for bytes in [limits.memory_bytes, limits.memory_bytes + 1, 8_589_934_592] {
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
