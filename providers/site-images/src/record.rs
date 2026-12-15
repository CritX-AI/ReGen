// SPDX-License-Identifier: Apache-2.0
//! The result a site build hands to templates, and the key it reuses
//! variant sets by.
//!
//! Record (`regen.site-images.record/1`, schema `contracts/record.schema.json`),
//! compact JSON in this key order:
//!
//! ```json
//! {"format": "regen.site-images.record/1",
//!  "recipe": {"name": "gallery", "sha256": "<normalized recipe>", "variants_sha256": "<variant specification>"},
//!  "provider": {"descriptor_sha256": "<descriptor>",
//!               "description": "regen-site-images/2.1.0 pipeline/2 target/linux-x86_64 regen-vendor-image/0.25.10-regen.1 ..."},
//!  "originals": [
//!   {"name": "photos/a.jpg", "sha256": "<original>", "bytes": 812345, "key": "<key>",
//!    "width": 1920, "height": 1280,
//!    "variants": [{"name": "photos/a.jpg-480w.jpg", "artifact": "variant/0/480", "width": 480,
//!                  "height": 320, "media_type": "image/jpeg", "bytes": 41234, "sha256": "<variant>"}],
//!    "refusal": null}]}
//! ```
//!
//! Originals keep the recipe's order; variants are in ascending width. A
//! refused original has `width`, `height` null, no variants and a `refusal`
//! with `code`, `limit`, `observed`, `allowed`, `message` and `remedy`.
//! Only a verified successful set is reusable under its key; a refusal describes this invocation.
//! `width` and `height` are the original's, with its orientation applied.
//! The record decides no markup: alternative text, `sizes`, lazy loading and
//! any lightbox stay with the site's author.
//!
//! Key: SHA-256 of the length-framed parts `regen.site-images.key/1`, the
//! original's SHA-256 (64 lowercase hexadecimal characters), the normalized
//! variant specification and the SHA-256 of the helper's registered
//! descriptor (64 lowercase hexadecimal characters), each part preceded by
//! its length in bytes as an unsigned 64-bit big-endian integer. No file name
//! and no modification time enter the key; the recipe's name, its list of
//! originals and its failure policy do not either, since none of them
//! changes a variant's bytes.
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::{
    recipe::{Recipe, VariantSpec, hex},
    refusal::Refusal,
};

pub const RECORD_FORMAT: &str = "regen.site-images.record/1";
pub const KEY_DOMAIN: &str = "regen.site-images.key/1";

/// The key of one original's variant set; `descriptor_sha256` is the SHA-256
/// of the helper's registered descriptor.
#[must_use]
pub fn key(original_sha256: &str, spec: &VariantSpec, descriptor_sha256: &str) -> String {
    let mut hasher = Sha256::new();
    for part in [
        KEY_DOMAIN.as_bytes(),
        original_sha256.as_bytes(),
        &spec.normalized(),
        descriptor_sha256.as_bytes(),
    ] {
        hasher.update(u64::try_from(part.len()).unwrap_or(u64::MAX).to_be_bytes());
        hasher.update(part);
    }
    hex(&hasher.finalize())
}

/// The identifier of the output that carries the variant for recipe width
/// `width` of original number `index` (counted from 0 in the recipe's order).
/// A variant capped at the original's own width is carried by the output of
/// the smallest recipe width at or above it, so a host declares one output per
/// original and recipe width and never needs the original's size in advance.
#[must_use]
pub fn variant_output_id(index: usize, width: u32) -> String {
    format!("variant/{index}/{width}")
}

/// The identifier of the output that carries the record.
pub const RECORD_OUTPUT_ID: &str = "record";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantEntry {
    pub name: String,
    pub artifact: String,
    pub width: u32,
    pub height: u32,
    pub media_type: &'static str,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalEntry {
    pub name: String,
    pub sha256: String,
    pub bytes: u64,
    pub key: String,
    pub outcome: Result<(u32, u32, Vec<VariantEntry>), Refusal>,
}

/// Serialize within the host's record declaration.
///
/// # Errors
/// Returns the attempted size if the next write exceeds the declaration.
pub fn record(
    recipe: &Recipe,
    descriptor_sha256: &str,
    originals: &[OriginalEntry],
    maximum: u64,
) -> Result<Vec<u8>, Refusal> {
    use std::io::Write;
    let mut identity = Map::new();
    identity.insert("name".into(), recipe.name.clone().into());
    identity.insert("sha256".into(), recipe.sha256().into());
    identity.insert(
        "variants_sha256".into(),
        hex(&Sha256::digest(recipe.spec.normalized())).into(),
    );
    let mut writer = crate::engine::Bounded::new(maximum);
    let mut provider = Map::new();
    provider.insert("descriptor_sha256".into(), descriptor_sha256.into());
    provider.insert("description".into(), crate::identity::description().into());
    let result = (|| -> std::io::Result<()> {
        writer.write_all(b"{\"format\":")?;
        serde_json::to_writer(&mut writer, RECORD_FORMAT)?;
        writer.write_all(b",\"recipe\":")?;
        serde_json::to_writer(&mut writer, &identity)?;
        writer.write_all(b",\"provider\":")?;
        serde_json::to_writer(&mut writer, &provider)?;
        writer.write_all(b",\"originals\":[")?;
        for (index, original) in originals.iter().enumerate() {
            if index != 0 {
                writer.write_all(b",")?;
            }
            let mut entry = Map::new();
            entry.insert("name".into(), original.name.clone().into());
            entry.insert("sha256".into(), original.sha256.clone().into());
            entry.insert("bytes".into(), original.bytes.into());
            entry.insert("key".into(), original.key.clone().into());
            match &original.outcome {
                Ok((width, height, variants)) => {
                    entry.insert("width".into(), (*width).into());
                    entry.insert("height".into(), (*height).into());
                    entry.insert(
                        "variants".into(),
                        variants
                            .iter()
                            .map(|variant| {
                                let mut item = Map::new();
                                item.insert("name".into(), variant.name.clone().into());
                                item.insert("artifact".into(), variant.artifact.clone().into());
                                item.insert("width".into(), variant.width.into());
                                item.insert("height".into(), variant.height.into());
                                item.insert("media_type".into(), variant.media_type.into());
                                item.insert("bytes".into(), variant.bytes.into());
                                item.insert("sha256".into(), variant.sha256.clone().into());
                                Value::Object(item)
                            })
                            .collect(),
                    );
                    entry.insert("refusal".into(), Value::Null);
                }
                Err(refusal) => {
                    entry.insert("width".into(), Value::Null);
                    entry.insert("height".into(), Value::Null);
                    entry.insert("variants".into(), Value::Array(Vec::new()));
                    entry.insert("refusal".into(), refusal.value());
                }
            }
            serde_json::to_writer(&mut writer, &entry)?;
        }
        writer.write_all(b"]}")
    })();
    let bytes = writer.finish().map_err(|observed| {
        Refusal::limit(
            "declared_output_bytes",
            observed,
            maximum,
            "the record exceeds its output declaration",
            "raise the record declaration's maximum_bytes",
        )
    })?;
    result.map_err(|e| Refusal::protocol(format!("cannot serialize the record: {e}")))?;
    Ok(bytes)
}
