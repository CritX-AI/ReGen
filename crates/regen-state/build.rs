// SPDX-License-Identifier: Apache-2.0
fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // Bind the owning crate's exact schema without embedding or rehashing its
    // complete document in every native/WASM output-declaration admission.
    println!(
        "cargo::rustc-env=REGEN_COMMON_SCHEMA_SHA256={}",
        regen_core::sha256(regen_core::COMMON_SCHEMA_BYTES)
    );
    if std::env::var("TARGET").as_deref() == Ok("wasm32-unknown-unknown") {
        for argument in [
            "-zstack-size=65536",
            "--initial-memory=1048576",
            if std::env::var_os("CARGO_FEATURE_MODEL_CAPACITY_LARGE").is_some() {
                "--max-memory=1073741824"
            } else {
                "--max-memory=67108864"
            },
            "--no-entry",
            "--export-memory",
        ] {
            println!("cargo::rustc-link-arg-cdylib={argument}");
        }
    }
}
