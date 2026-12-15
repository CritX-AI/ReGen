// SPDX-License-Identifier: Apache-2.0
//! The helper's static descriptor (`regen.adapter/1`) and the contract bytes
//! it binds.
//!
//! The descriptor binds the helper executable's SHA-256, so it is written
//! after the executable is built, by the packaging step, and registered by
//! the host beside the executable as an `asset` member. The helper's fixed
//! argument vector is `[<absolute descriptor path>]`, optionally followed by
//! `--workers <n>`.
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::{identity, recipe::hex};

/// Profile of the JPEG originals and variants.
pub const JPEG_PROFILE: &[u8] = include_bytes!("../contracts/jpeg.profile.txt");
/// Profile of the PNG originals and variants.
pub const PNG_PROFILE: &[u8] = include_bytes!("../contracts/png.profile.txt");
/// Schema of the recipe (the configuration), in the host's closed dialect.
pub const RECIPE_SCHEMA: &[u8] = include_bytes!("../contracts/recipe.schema.json");
/// Schema of the record (the `record` output's profile).
pub const RECORD_SCHEMA: &[u8] = include_bytes!("../contracts/record.schema.json");

pub const JPEG_PROFILE_ID: &str = "regen-site-images:jpeg";
pub const PNG_PROFILE_ID: &str = "regen-site-images:png";
pub const RECIPE_SCHEMA_ID: &str = "urn:regen:site-images:recipe:1";
pub const RECORD_SCHEMA_ID: &str = "urn:regen:site-images:record:1";
pub const CONTRACT_VERSION: &str = "1.0.0";
// This helper still processes v1 batches; a v2 site can send more than one batch.
pub(crate) const COMMON_CONTRACT_MAJOR: u64 = 1;

/// A binding `{id, version, sha256}` of contract bytes.
#[must_use]
fn binding(id: &str, bytes: &[u8]) -> Value {
    json!({"id": id, "version": CONTRACT_VERSION, "sha256": hex(&Sha256::digest(bytes))})
}

/// The limits the helper accepts: the host's bounded limits with up to
/// 1 GiB of memory. The host negotiates the elementwise minimum.
#[must_use]
fn limits() -> Value {
    let pairs: [(&str, u64); 29] = [
        ("control_bytes", 1_048_576),
        ("frame_bytes", 1_048_576),
        ("stream_bytes", 1_073_741_824),
        ("input_resource_bytes", 1_073_741_824),
        ("output_bytes", 1_073_741_824),
        ("report_bytes", 16_777_216),
        ("stderr_bytes", 65_536),
        ("spool_bytes", 2_147_483_648),
        ("memory_bytes", 1_073_741_824),
        ("artifacts", 1024),
        ("resources", 1024),
        ("outputs", 1024),
        ("streams", 2048),
        ("open_streams", 16),
        ("frames", 1_048_576),
        ("units", 1_000_000),
        ("diagnostics", 1024),
        ("depth", 64),
        ("dag_nodes", 4096),
        ("dag_edges", 16384),
        ("wall_ms", 300_000),
        ("cpu_ms", 300_000),
        ("cancel_grace_ms", 5000),
        ("kill_grace_ms", 2000),
        ("handshake_ms", 5000),
        ("credit_bytes", 4_194_304),
        ("queue_bytes", 8_388_608),
        ("expansion_nodes", 1_000_000),
        ("alias_depth", 32),
    ];
    Value::Object(
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), Value::from(*value)))
            .collect::<Map<_, _>>(),
    )
}

fn media(media_type: &str, profile: &Value) -> Value {
    json!({"media_type": media_type, "profile": profile})
}

/// The descriptor bytes for the helper executable whose SHA-256 is
/// `package_sha256`, in the host's canonical encoding.
#[must_use]
pub fn descriptor(package_sha256: &str) -> Vec<u8> {
    let jpeg = binding(JPEG_PROFILE_ID, JPEG_PROFILE);
    let png = binding(PNG_PROFILE_ID, PNG_PROFILE);
    let recipe = binding(RECIPE_SCHEMA_ID, RECIPE_SCHEMA);
    let record = binding(RECORD_SCHEMA_ID, RECORD_SCHEMA);
    let operation = json!({
        "operation": "transform",
        "inputs": [media("image/jpeg", &jpeg), media("image/png", &png)],
        "outputs": [media("image/jpeg", &jpeg), media("image/png", &png), media("application/json", &record)],
        "config_schema": recipe.clone(),
        "result_schema": recipe,
        "determinism": "pure_deterministic",
        "inverse_relations": [],
        "limits": limits(),
        "required_capabilities": [],
        "streaming": true,
    });
    json!({
        "format": "regen.adapter/1",
        "id": identity::ADAPTER_ID,
        "version": identity::VERSION,
        "package_sha256": package_sha256,
        "contract_major": COMMON_CONTRACT_MAJOR,
        "minor_min": 0,
        "minor_max": 0,
        "operations": [operation],
        "license_expression": "Apache-2.0",
        "notices": [],
        "dependencies": identity::CODECS.iter().map(|codec| json!({
            "id": codec.name, "version": codec.version, "sha256": codec.source_sha256,
            "license_expression": codec.license, "notices": [], "kind": "compiled"}))
            .collect::<Vec<_>>(),
        "targets": [identity::TARGET],
    })
    .to_string()
    .into_bytes()
}
