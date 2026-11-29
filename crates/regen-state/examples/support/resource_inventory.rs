// SPDX-License-Identifier: Apache-2.0
//! Explicit native-example resource acquisition, shared by preparation and Studio.
//! This module is not linked into the pure model or its WASM implementation.
use regen_core::{ArtifactStorage, Error, Result};
use regen_state::wire;
use serde::Deserialize;
use std::{collections::BTreeSet, path::Path};

pub const RESOURCE_BYTES: u64 = 1_048_576;
pub const TOTAL_BYTES: u64 = 8_388_608;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    format: String,
    resources: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    logical_id: String,
    artifact: ArtifactStorage,
    kind: wire::Kind,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    base: Option<String>,
    path: String,
}

pub struct LoadedResource {
    pub resource: wire::Resource,
    pub bytes: Vec<u8>,
}

#[cfg(unix)]
pub fn read(path: &Path, maximum: u64) -> Result<Vec<u8>> {
    use rustix::fs::{Mode, OFlags};
    use std::{fs::File, io::Read, os::unix::fs::MetadataExt, path::Component};
    fn denied() -> Error {
        Error::invalid(
            "studio_resource_custody",
            "owner-custodied regular file and nonsymlink, non-writable ancestors required",
        )
    }
    fn io(_: std::io::Error) -> Error {
        denied()
    }
    /// Device, inode, length, modification and change times, mode and owner.
    type Fingerprint = (u64, u64, u64, i64, i64, i64, i64, u32, u32);
    fn fingerprint(file: &File) -> Result<Fingerprint> {
        let m = file.metadata().map_err(io)?;
        Ok((
            m.dev(),
            m.ino(),
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
            m.mode(),
            m.uid(),
        ))
    }
    if !path.is_absolute() {
        return Err(denied());
    }
    // Never canonicalize away a caller-supplied symlink before admission.
    let mut file = File::from(
        rustix::fs::open(
            "/",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
        )
        .map_err(|_| denied())?,
    );
    let mut parts = path.components().skip(1).peekable();
    if parts.peek().is_none() {
        return Err(denied());
    }
    let uid = rustix::process::geteuid().as_raw();
    while let Some(component) = parts.next() {
        let Component::Normal(name) = component else {
            return Err(denied());
        };
        let last = parts.peek().is_none();
        let mut flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        if !last {
            flags |= OFlags::DIRECTORY;
        }
        let next = File::from(
            rustix::fs::openat(&file, name, flags, Mode::empty()).map_err(|_| denied())?,
        );
        let meta = next.metadata().map_err(io)?;
        if (meta.uid() != 0 && meta.uid() != uid)
            || meta.mode() & 0o022 != 0
            || (last && (meta.uid() != uid || !meta.is_file()))
        {
            return Err(denied());
        }
        file = next;
    }
    let before = fingerprint(&file)?;
    if before.2 > maximum {
        return Err(Error::limit("Studio resource byte bound"));
    }
    let length =
        usize::try_from(before.2).map_err(|_| Error::limit("Studio resource allocation"))?;
    let mut bytes = Vec::with_capacity(length);
    file.by_ref()
        .take(
            maximum
                .checked_add(1)
                .ok_or_else(|| Error::limit("Studio resource byte bound"))?,
        )
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() != length || fingerprint(&file)? != before {
        return Err(denied());
    }
    Ok(bytes)
}
#[cfg(not(unix))]
pub fn read(_: &Path, _: u64) -> Result<Vec<u8>> {
    Err(Error::invalid(
        "studio_resource_platform",
        "supplied-resource custody requires a qualified Unix native host",
    ))
}

pub fn load(path: &Path, existing: &[wire::Resource]) -> Result<Vec<LoadedResource>> {
    let inventory: Inventory = wire::decode(&read(path, RESOURCE_BYTES)?)?;
    if inventory.format != "regen.four-part-resource-inventory/1"
        || inventory.resources.is_empty()
        || existing.len().saturating_add(inventory.resources.len()) > 32
    {
        return Err(Error::invalid(
            "studio_resource_inventory",
            "closed nonempty resource inventory required",
        ));
    }
    {
        let mut logical = BTreeSet::new();
        let mut artifacts = BTreeSet::new();
        let mut total = 0u64;
        for entry in existing {
            entry.artifact.validate()?;
            if !regen_core::valid_id(&entry.logical_id)
                || !logical.insert(entry.logical_id.as_str())
                || !artifacts.insert(entry.artifact.id())
            {
                return Err(Error::invalid(
                    "studio_resource_inventory",
                    "invalid or repeated existing resource",
                ));
            }
            total = total
                .checked_add(entry.artifact.len())
                .ok_or_else(|| Error::limit("Studio resource sum"))?;
        }
        if total > TOTAL_BYTES {
            return Err(Error::limit("Studio resource aggregate"));
        }
        for entry in &inventory.resources {
            entry.artifact.validate()?;
            let maximum = if matches!(entry.kind, wire::Kind::Data) {
                TOTAL_BYTES
            } else {
                RESOURCE_BYTES
            };
            if !regen_core::valid_id(&entry.logical_id)
                || !logical.insert(entry.logical_id.as_str())
                || !artifacts.insert(entry.artifact.id())
                || entry.artifact.len() > maximum
                || entry
                    .base
                    .as_deref()
                    .is_some_and(|base| !regen_core::portable_path(base))
            {
                return Err(Error::invalid(
                    "studio_resource_inventory",
                    "invalid, repeated or oversized resource",
                ));
            }
            total = total
                .checked_add(entry.artifact.len())
                .ok_or_else(|| Error::limit("Studio resource sum"))?;
            if total > TOTAL_BYTES {
                return Err(Error::limit("Studio resource aggregate"));
            }
        }
    }
    let mut result = Vec::with_capacity(inventory.resources.len());
    for entry in inventory.resources {
        let maximum = if matches!(entry.kind, wire::Kind::Data) {
            TOTAL_BYTES
        } else {
            RESOURCE_BYTES
        };
        let bytes = read(Path::new(&entry.path), maximum)?;
        entry.artifact.verify(&bytes)?;
        result.push(LoadedResource {
            resource: wire::Resource {
                logical_id: entry.logical_id,
                artifact: entry.artifact,
                kind: entry.kind,
                base: entry.base,
            },
            bytes,
        });
    }
    Ok(result)
}
