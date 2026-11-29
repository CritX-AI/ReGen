// SPDX-License-Identifier: Apache-2.0
//! Explicit byte/artifact inventory layouts. No owning-format semantic qualification.
use crate::service::{File, Inventory, Limits};
use regen_build::host::HostRoot;
use regen_core::{Error, Result, sha256};
use serde::Deserialize;
use std::collections::BTreeMap;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bytes {
    bytes: u64,
    sha256: String,
}
/// Load a selected complete flat files object and explicit entrypoint object.
/// Additional owning metadata is retained unchanged, not semantically admitted.
pub fn byte_inventory(host: &HostRoot, path: &str, limits: &Limits) -> Result<Inventory> {
    byte_inventory_with_entrypoints(host, path, limits, None)
}
pub fn byte_inventory_with_entrypoints(
    host: &HostRoot,
    path: &str,
    limits: &Limits,
    selected_entrypoints: Option<Vec<String>>,
) -> Result<Inventory> {
    let (bytes, mut value) = capture_metadata(host, path, limits)?;
    let files: BTreeMap<String, Bytes> = serde_json::from_value(
        value
            .as_object_mut()
            .and_then(|v| v.remove("files"))
            .ok_or_else(|| Error::missing("explicit flat files object"))?,
    )
    .map_err(|_| Error::invalid("inspection_layout", "flat byte bindings required"))?;
    if files.len() > limits.files {
        return Err(Error::limit("inspection inventory files"));
    }
    let entrypoints = if let Some(selected) = selected_entrypoints {
        selected
    } else {
        match value.get("entrypoints") {
            Some(serde_json::Value::Object(entries)) => entries
                .values()
                .map(|v| {
                    v.as_str().map(str::to_owned).ok_or_else(|| {
                        Error::invalid("inspection_layout", "string entrypoint required")
                    })
                })
                .collect::<Result<Vec<_>>>()?,
            Some(serde_json::Value::Array(entries)) => entries
                .iter()
                .map(|v| {
                    v.as_str().map(str::to_owned).ok_or_else(|| {
                        Error::invalid("inspection_layout", "string entrypoint required")
                    })
                })
                .collect::<Result<Vec<_>>>()?,
            _ => return Err(Error::missing("explicit inventory entrypoints")),
        }
    };
    let mut selected = files
        .into_iter()
        .map(|(path, b)| {
            Ok(File {
                media_type: media(&path)?.into(),
                path,
                bytes: b.bytes,
                sha256: b.sha256,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    include_manifest(&mut selected, path, &bytes)?;
    Ok(Inventory {
        files: selected,
        entrypoints,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtifactFile {
    destination: String,
    artifact: regen_core::ArtifactStorage,
}
/// Generic native artifact records, not semantic admission of the outer manifest.
/// Every destination is explicitly relative to the selected HTTP/source root.
pub fn artifact_inventory(
    host: &HostRoot,
    path: &str,
    limits: &Limits,
    selected_entrypoints: Option<Vec<String>>,
) -> Result<Inventory> {
    let (bytes, mut value) = capture_metadata(host, path, limits)?;
    let entries = value
        .as_object_mut()
        .and_then(|v| v.remove("files"))
        .ok_or_else(|| Error::missing("explicit artifact files array"))?;
    if entries
        .as_array()
        .is_none_or(|entries| entries.len() > limits.files)
    {
        return Err(Error::invalid(
            "inspection_layout",
            "bounded artifact files array required",
        ));
    }
    let entries: Vec<ArtifactFile> = serde_json::from_value(entries).map_err(|_| {
        Error::invalid(
            "inspection_layout",
            "closed destination/artifact records required",
        )
    })?;
    let mut files = Vec::with_capacity(entries.len() + 1);
    for entry in entries {
        entry.artifact.validate()?;
        files.push(File {
            path: entry.destination,
            bytes: entry.artifact.len(),
            sha256: entry.artifact.digest().into(),
            media_type: entry.artifact.media_type().into(),
        });
    }
    include_manifest(&mut files, path, &bytes)?;
    Ok(Inventory {
        files,
        entrypoints: selected_entrypoints.unwrap_or_else(|| vec!["index.html".into()]),
    })
}
fn capture_metadata(
    host: &HostRoot,
    path: &str,
    limits: &Limits,
) -> Result<(Vec<u8>, serde_json::Value)> {
    crate::service::validate_path(path)?;
    let bytes = host.capture(path, limits.control_bytes)?;
    // Native duplicate-free JSON parser, never last-key-wins JSON admission.
    let native = regen_core::contracts::Limits::bounded();
    regen_formats::json::Document::parse(&bytes, &native)?;
    let value = serde_json::from_slice(&bytes)
        .map_err(|_| Error::invalid("inspection_layout", "invalid inventory JSON"))?;
    Ok((bytes, value))
}
fn include_manifest(files: &mut Vec<File>, path: &str, bytes: &[u8]) -> Result<()> {
    let digest = sha256(bytes);
    if let Some(existing) = files.iter().find(|file| file.path == path) {
        if existing.bytes != bytes.len() as u64
            || existing.sha256 != digest
            || existing.media_type != "application/json"
        {
            return Err(Error::invalid(
                "inspection_layout",
                "self inventory binding differs",
            ));
        }
    } else {
        files.push(File {
            path: path.into(),
            bytes: bytes.len() as u64,
            sha256: digest,
            media_type: "application/json".into(),
        });
    }
    Ok(())
}
/// Closed MIME policy owned by this explicit byte-inventory layout, not disk sniffing.
pub fn media(path: &str) -> Result<&'static str> {
    if matches!(path.rsplit('/').next(), Some("LICENSE" | "NOTICE")) {
        return Ok("text/plain");
    }
    Ok(
        match path
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "html" | "htm" => "text/html",
            "css" => "text/css",
            "js" | "mjs" => "application/javascript",
            "json" => "application/json",
            "md" => "text/markdown",
            "txt" | "rs" | "toml" | "yaml" | "yml" | "lock" | "csv" => "text/plain",
            "svg" => "image/svg+xml",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "ico" => "image/x-icon",
            "webm" => "video/webm",
            "mp4" => "video/mp4",
            "vtt" => "text/vtt",
            "woff2" => "font/woff2",
            "woff" => "font/woff",
            "pdf" => "application/pdf",
            "zip" => "application/zip",
            "gz" => "application/gzip",
            "wasm" => "application/wasm",
            "bin" | "bundle" => "application/octet-stream",
            "xml" => "application/xml",
            _ => {
                return Err(Error::invalid(
                    "inspection_mime",
                    "layout has no selected MIME for resource",
                ));
            }
        },
    )
}
