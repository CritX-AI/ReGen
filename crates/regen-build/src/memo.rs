// SPDX-License-Identifier: Apache-2.0
//! Explicit, persistent, content-addressed memo of node outputs.
//!
//! A memo key is the SHA-256 of a canonical key record of everything a node
//! declares as its input: its plan inputs, configuration, resources and
//! limits, and what the host declares beside them ([`InputDeclaration`]).
//! The evaluator cannot observe what a provider reads, so the guarantee is
//! about declarations, not reads: a node without a host declaration
//! (`inputs_undeclared`) and a node run by an executable provider
//! (`executable_provider`) are never reused; a compiled provider's
//! declaration is the host's assertion, and an input it omits is not keyed,
//! so a stale output can then be reused.
//!
//! A stored entry is verified on read (exact key bytes, every object's length
//! and digest) and its bytes are reproduced into the new stage through the
//! ordinary sink, never by touching a previous output. An entry that cannot be
//! read or verified, and a key record over the control bound, recreate the
//! node instead of failing the build. The store lives only in a directory the
//! host names; there is no implicit location.
use crate::{AcceptedArtifact, DeclarationStorage, ExecutionObservation, StagingSink};
use regen_core::{Cancellation, Error, OutputSink, Result, contracts::*};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// Format of the canonical key record of a build-plan node.
pub const KEY_FORMAT: &str = "regen.memo-key/1";
/// Format of a stored entry.
pub const ENTRY_FORMAT: &str = "regen.memo-entry/1";
const MAX_ENTRY: u64 = 16 * 1024 * 1024;
const CHUNK: usize = 65_536;

fn io(error: std::io::Error) -> Error {
    Error::new(Disposition::ProviderError, "memo_io", error.to_string())
}

/// One stored output: an id meaningful to the producer, the exact bytes by
/// digest, and optional producer metadata carried beside them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StoredOutput {
    pub id: String,
    pub sha256: String,
    pub bytes: u64,
    pub metadata: serde_json::Value,
}

/// The canonical key record bytes and their SHA-256.
#[derive(Clone, Debug)]
pub struct Key {
    pub sha256: String,
    pub bytes: Vec<u8>,
}
impl Key {
    /// Compact serde serialization of `record`; the field order is the
    /// declaration order of the serialized types, never a map iteration order.
    pub fn of(record: &impl Serialize, maximum: u64) -> Result<Self> {
        let bytes = crate::bounded_json(record, maximum)?;
        Ok(Self {
            sha256: regen_core::sha256(&bytes),
            bytes,
        })
    }
}

/// The result of a verified read.
#[derive(Debug)]
pub enum Lookup {
    Hit(Vec<StoredOutput>),
    Miss,
    /// An entry exists but its key bytes or an object failed verification.
    Unverified,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    format: String,
    key_sha256: String,
    key: Box<serde_json::value::RawValue>,
    outputs: Vec<StoredOutput>,
}

/// A persistent store in one explicitly selected directory.
#[derive(Debug)]
pub struct MemoStore {
    root: PathBuf,
}
static NEXT: AtomicU64 = AtomicU64::new(0);
impl MemoStore {
    /// Open, or create, the explicitly named directory. A symlink or a
    /// non-directory is refused.
    pub fn open(directory: &Path) -> Result<Self> {
        match fs::symlink_metadata(directory) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(Error::invalid(
                    "memo_store",
                    "memo cache must be a real directory",
                ));
            }
            Ok(_) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir_all(directory).map_err(io)?
            }
            Err(error) => return Err(io(error)),
        }
        let root = fs::canonicalize(directory).map_err(io)?;
        for name in ["objects", "entries", "nodes", "tmp"] {
            let path = root.join(name);
            match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                    return Err(Error::invalid(
                        "memo_store",
                        "memo cache layout is not a real directory",
                    ));
                }
                Ok(_) => (),
                Err(_) => fs::create_dir(&path).map_err(io)?,
            }
        }
        Ok(Self { root })
    }
    pub fn path(&self) -> &Path {
        &self.root
    }
    fn object(&self, digest: &str) -> Result<PathBuf> {
        if !regen_core::valid_digest(digest) {
            return Err(Error::invalid("memo_digest", "invalid object digest"));
        }
        Ok(self.root.join("objects").join(digest))
    }
    fn write_new(&self, target: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let temporary = self.root.join("tmp").join(format!(
            "{}-{}-{nanos}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let result = (|| {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temporary)
                .map_err(io)?;
            write(&mut file)?;
            file.sync_all().map_err(io)?;
            fs::rename(&temporary, target).map_err(io)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
    /// Stream one stored object, checking its length and digest. `write`
    /// receives the bytes in order; the error after the last chunk means they
    /// did not verify.
    pub fn read_object(
        &self,
        output: &StoredOutput,
        cancel: &dyn Cancellation,
        mut write: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        let path = self.object(&output.sha256)?;
        let metadata = fs::symlink_metadata(&path).map_err(io)?;
        if !metadata.is_file() || metadata.len() != output.bytes {
            return Err(Error::invalid(
                "memo_object",
                "stored object length differs",
            ));
        }
        let mut file = File::open(&path).map_err(io)?;
        let mut hash = regen_core::StreamHasher::default();
        let mut buffer = vec![0; CHUNK];
        let mut total = 0u64;
        loop {
            crate::check_cancel(cancel)?;
            let n = file.read(&mut buffer).map_err(io)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > output.bytes {
                return Err(Error::invalid("memo_object", "stored object grew"));
            }
            hash.update(&buffer[..n]);
            write(&buffer[..n])?;
        }
        if total != output.bytes || hash.finish() != output.sha256 {
            return Err(Error::invalid(
                "changed_bytes",
                "stored object differs from its digest",
            ));
        }
        Ok(())
    }
    /// Read one stored object into memory, verified.
    pub fn read_object_bytes(
        &self,
        output: &StoredOutput,
        maximum: u64,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        if output.bytes > maximum {
            return Err(Error::limit("memo object bytes"));
        }
        let mut bytes = Vec::with_capacity(output.bytes as usize);
        self.read_object(output, cancel, |chunk| {
            bytes.extend_from_slice(chunk);
            Ok(())
        })?;
        Ok(bytes)
    }
    fn verify_object(&self, output: &StoredOutput, cancel: &dyn Cancellation) -> bool {
        self.read_object(output, cancel, |_| Ok(())).is_ok()
    }
    /// Look up `key`, verifying the entry's exact key bytes and every object.
    pub fn lookup(&self, key: &Key, cancel: &dyn Cancellation) -> Result<Lookup> {
        let path = self
            .root
            .join("entries")
            .join(format!("{}.json", key.sha256));
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Lookup::Miss),
            Err(_) => return Ok(Lookup::Unverified),
        };
        if !metadata.is_file() || metadata.len() > MAX_ENTRY {
            return Ok(Lookup::Unverified);
        }
        // An unreadable entry is not usable; the node is recreated.
        let Ok(bytes) = fs::read(&path) else {
            return Ok(Lookup::Unverified);
        };
        let Ok(entry) = serde_json::from_slice::<Entry>(&bytes) else {
            return Ok(Lookup::Unverified);
        };
        if entry.format != ENTRY_FORMAT
            || entry.key_sha256 != key.sha256
            || entry.key.get().as_bytes() != key.bytes.as_slice()
            || regen_core::sha256(entry.key.get().as_bytes()) != key.sha256
            || entry
                .outputs
                .iter()
                .any(|output| !self.verify_object(output, cancel))
        {
            crate::check_cancel(cancel)?;
            return Ok(Lookup::Unverified);
        }
        Ok(Lookup::Hit(entry.outputs))
    }
    /// Store the objects, then the entry naming them. Objects already present
    /// with the right bytes are kept; a corrupt one is replaced.
    pub fn store(
        &self,
        key: &Key,
        outputs: &[StoredOutput],
        mut read_at: impl FnMut(usize, u64, &mut [u8]) -> Result<usize>,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        for (index, output) in outputs.iter().enumerate() {
            if self.verify_object(output, cancel) {
                continue;
            }
            let target = self.object(&output.sha256)?;
            self.write_new(&target, |file| {
                let mut hash = regen_core::StreamHasher::default();
                let mut buffer = vec![0; CHUNK];
                let mut offset = 0u64;
                while offset < output.bytes {
                    crate::check_cancel(cancel)?;
                    let count = (output.bytes - offset).min(CHUNK as u64) as usize;
                    let n = read_at(index, offset, &mut buffer[..count])?;
                    if n == 0 || n > count {
                        return Err(Error::invalid("memo_store", "output ended early"));
                    }
                    file.write_all(&buffer[..n]).map_err(io)?;
                    hash.update(&buffer[..n]);
                    offset += n as u64;
                }
                if hash.finish() != output.sha256 {
                    return Err(Error::invalid(
                        "changed_bytes",
                        "output differs from its digest",
                    ));
                }
                Ok(())
            })?;
        }
        let key_value = serde_json::value::RawValue::from_string(
            String::from_utf8(key.bytes.clone())
                .map_err(|e| Error::invalid("memo_key", e.to_string()))?,
        )
        .map_err(|e| Error::invalid("memo_key", e.to_string()))?;
        let entry = serde_json::to_vec(&Entry {
            format: ENTRY_FORMAT.into(),
            key_sha256: key.sha256.clone(),
            key: key_value,
            outputs: outputs.to_vec(),
        })
        .map_err(|e| Error::invalid("memo_entry", e.to_string()))?;
        let target = self
            .root
            .join("entries")
            .join(format!("{}.json", key.sha256));
        self.write_new(&target, |file| file.write_all(&entry).map_err(io))
    }
    /// Store outputs held in memory.
    pub fn store_bytes(
        &self,
        key: &Key,
        outputs: &[(StoredOutput, &[u8])],
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        let stored: Vec<_> = outputs.iter().map(|(output, _)| output.clone()).collect();
        self.store(
            key,
            &stored,
            |index, offset, buffer| {
                let bytes = outputs[index].1;
                let start = usize::try_from(offset)
                    .map_err(|_| Error::limit("memo offset"))?
                    .min(bytes.len());
                let n = buffer.len().min(bytes.len() - start);
                buffer[..n].copy_from_slice(&bytes[start..start + n]);
                Ok(n)
            },
            cancel,
        )
    }
    /// The top-level fields of `key` that differ from the key last recorded
    /// for `scope` (for example a node ID), then record `key` for it. This
    /// only explains a miss; it never decides reuse.
    pub fn changed_since_last(&self, scope: &str, key: &Key) -> Vec<String> {
        let path = self
            .root
            .join("nodes")
            .join(format!("{}.json", regen_core::sha256(scope.as_bytes())));
        let previous = fs::read(&path)
            .ok()
            .filter(|bytes| bytes.len() as u64 <= MAX_ENTRY)
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        let current: Option<serde_json::Value> = serde_json::from_slice(&key.bytes).ok();
        let changed = match (
            previous.as_ref().and_then(|v| v.as_object()),
            current.as_ref().and_then(|v| v.as_object()),
        ) {
            (Some(previous), Some(current)) => {
                let mut names: Vec<String> = current
                    .iter()
                    .filter(|(name, value)| previous.get(*name) != Some(*value))
                    .map(|(name, _)| name.clone())
                    .chain(
                        previous
                            .keys()
                            .filter(|name| !current.contains_key(*name))
                            .cloned(),
                    )
                    .collect();
                names.sort();
                names.dedup();
                names
            }
            _ => Vec::new(),
        };
        if previous.as_ref() != current.as_ref() {
            let _ = self.write_new(&path, |file| file.write_all(&key.bytes).map_err(io));
        }
        changed
    }
}

/// Host-observed identities that every memoised node keys on.
#[derive(Clone, Debug)]
pub struct MemoContext {
    /// SHA-256 of the running executable that evaluates the plan.
    pub executable_sha256: String,
    /// The compile-time feature selection of that executable.
    pub features: Vec<String>,
    /// Exact toolchain identity (for example `rustc -vV`, `cargo -vV` and
    /// `rustdoc -vV` output), when the host observed one.
    pub toolchain: Option<String>,
}

/// What a node reads besides its plan-declared inputs, configuration and
/// resources. The host observes the values; the evaluator reads no environment.
#[derive(Clone, Debug, Default)]
pub struct InputDeclaration {
    /// Every environment variable the node reads, with its observed value
    /// (`None` when unset).
    pub environment: BTreeMap<String, Option<String>>,
    /// The node depends on the toolchain identity of the context.
    pub toolchain: bool,
}
impl InputDeclaration {
    /// A node whose provider reads nothing beyond its plan-declared inputs.
    pub fn pure() -> Self {
        Self::default()
    }
    /// Observe the named variables in this process. A value that is not UTF-8
    /// is recorded as `bytes:` and the lowercase hex of its bytes.
    pub fn observe_environment(names: &[&str]) -> BTreeMap<String, Option<String>> {
        names
            .iter()
            .map(|name| {
                let value = std::env::var_os(name).map(|value| match value.into_string() {
                    Ok(text) => text,
                    Err(raw) => format!(
                        "bytes:{}",
                        raw.as_encoded_bytes()
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>()
                    ),
                });
                ((*name).to_owned(), value)
            })
            .collect()
    }
}

/// The memo of one evaluation: a store, the context and the per-node input
/// declarations. A node without a declaration is never memoised; a
/// declaration is the host's assertion of everything the provider reads.
pub struct Memo {
    store: MemoStore,
    context: MemoContext,
    declarations: BTreeMap<String, InputDeclaration>,
}
impl std::fmt::Debug for Memo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Memo")
            .field("declarations", &self.declarations.len())
            .finish_non_exhaustive()
    }
}
impl Memo {
    pub fn new(store: MemoStore, context: MemoContext) -> Self {
        Self {
            store,
            context,
            declarations: BTreeMap::new(),
        }
    }
    /// Declare everything node `node_id` reads besides its plan inputs. The
    /// evaluator does not check the declaration against the provider's reads:
    /// an omitted input is not keyed, and a stale output is then reused.
    pub fn declare(&mut self, node_id: &str, declaration: InputDeclaration) {
        self.declarations.insert(node_id.to_owned(), declaration);
    }
    pub fn store(&self) -> &MemoStore {
        &self.store
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Reused,
    Recreated,
}
/// Per-node outcome record, emitted with the node observation.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct NodeOutcome {
    pub outcome: Outcome,
    /// The memo key, absent when the node's inputs are not declared.
    pub key_sha256: Option<String>,
    /// `verified_entry` for reuse; otherwise why the node was recreated:
    /// `no_entry`, `entry_unverified`, `inputs_undeclared`,
    /// `executable_provider`, `toolchain_identity_unavailable` or
    /// `key_unavailable` (the key record exceeds the control bound).
    pub reason: &'static str,
    /// Key fields that differ from the key last recorded for this node ID
    /// in this store (an explanation of a miss, not a reuse criterion).
    pub changed: Vec<String>,
    /// Whether this evaluation stored the node's outputs under its key.
    pub stored: bool,
}

#[derive(Serialize)]
struct EnvironmentValue<'a> {
    name: &'a str,
    value: Option<&'a str>,
}
#[derive(Serialize)]
struct InputRecord<'a> {
    artifact: &'a regen_core::ArtifactStorage,
    role: &'a str,
}
#[derive(Serialize)]
struct OperationRecord<'a> {
    implementation: &'a Implementation<'a>,
    kind: BuildNodeKind,
    operation: &'a Operation,
    profile: &'a Binding<'a>,
}
/// Canonical key record of a build-plan node. Fields are in ASCII order.
#[derive(Serialize)]
struct KeyRecord<'a> {
    configuration: &'a BoundDocument<'a>,
    environment: Vec<EnvironmentValue<'a>>,
    executable_sha256: &'a str,
    expected_outputs: &'a [&'a ExpectedOutput<'a>],
    features: &'a [String],
    format: &'static str,
    implementation: &'a ExecutionObservation,
    inputs: Vec<InputRecord<'a>>,
    limits: &'a Limits,
    node_id: &'a str,
    operation: OperationRecord<'a>,
    policy_sha256: &'a str,
    request_id: &'a str,
    resources_sha256: &'a str,
    toolchain: Option<&'a str>,
}

pub(crate) struct Planned {
    key: Option<Key>,
    pub(crate) hit: Option<Vec<StoredOutput>>,
    pub(crate) outcome: NodeOutcome,
}
pub(crate) struct NodeInputs<'a> {
    pub node: &'a BuildNode<'a>,
    pub implementation: &'a ExecutionObservation,
    pub executable: bool,
    pub request_id: &'a str,
    pub inputs: &'a [&'a regen_core::ArtifactStorage],
    pub limits: &'a Limits,
    pub policy_sha256: &'a str,
}
impl Memo {
    pub(crate) fn plan(&self, node: &NodeInputs<'_>, cancel: &dyn Cancellation) -> Result<Planned> {
        let n = node.node;
        let recreated = |reason| Planned {
            key: None,
            hit: None,
            outcome: NodeOutcome {
                outcome: Outcome::Recreated,
                key_sha256: None,
                reason,
                changed: Vec::new(),
                stored: false,
            },
        };
        // An executable process can read anything; its inputs are never complete.
        if node.executable {
            return Ok(recreated("executable_provider"));
        }
        let Some(declaration) = self.declarations.get(n.id.0) else {
            return Ok(recreated("inputs_undeclared"));
        };
        let toolchain = if declaration.toolchain {
            match &self.context.toolchain {
                Some(toolchain) => Some(toolchain.as_str()),
                None => return Ok(recreated("toolchain_identity_unavailable")),
            }
        } else {
            None
        };
        let record = KeyRecord {
            configuration: n.operation.config,
            environment: declaration
                .environment
                .iter()
                .map(|(name, value)| EnvironmentValue {
                    name,
                    value: value.as_deref(),
                })
                .collect(),
            executable_sha256: &self.context.executable_sha256,
            expected_outputs: n.outputs,
            features: &self.context.features,
            format: KEY_FORMAT,
            implementation: node.implementation,
            inputs: n
                .inputs
                .iter()
                .zip(node.inputs)
                .map(|(port, artifact)| InputRecord {
                    artifact,
                    role: port.role.0,
                })
                .collect(),
            limits: node.limits,
            node_id: n.id.0,
            operation: OperationRecord {
                implementation: n.operation.implementation,
                kind: n.kind,
                operation: n.operation.operation,
                profile: n.operation.profile,
            },
            policy_sha256: node.policy_sha256,
            request_id: node.request_id,
            resources_sha256: n.resources.closure_sha256.0,
            toolchain,
        };
        // A key over the control bound only means no reuse, never a failed build.
        let Ok(key) = Key::of(&record, node.limits.control_bytes.min(MAX_ENTRY)) else {
            return Ok(recreated("key_unavailable"));
        };
        let changed = self.store.changed_since_last(n.id.0, &key);
        let (hit, reason) = match self.store.lookup(&key, cancel)? {
            Lookup::Hit(outputs) => (Some(outputs), "verified_entry"),
            Lookup::Miss => (None, "no_entry"),
            Lookup::Unverified => (None, "entry_unverified"),
        };
        Ok(Planned {
            outcome: NodeOutcome {
                outcome: if hit.is_some() {
                    Outcome::Reused
                } else {
                    Outcome::Recreated
                },
                key_sha256: Some(key.sha256.clone()),
                reason,
                changed: if hit.is_some() { Vec::new() } else { changed },
                stored: false,
            },
            key: Some(key),
            hit,
        })
    }
    /// Reproduce stored outputs into the node's sink, in their stored order,
    /// under the node's own declarations and bounds.
    pub(crate) fn replay(
        &self,
        outputs: &[StoredOutput],
        declarations: &[DeclarationStorage],
        sink: &mut StagingSink<'_>,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        let sink_error = |error: regen_core::SinkError| match error {
            regen_core::SinkError::LimitExceeded => Error::limit("memo replay"),
            other => Error::invalid(
                "memo_replay",
                format!("stored output was not accepted: {other:?}"),
            ),
        };
        for output in outputs {
            let declaration = declarations
                .iter()
                .find(|d| d.id() == output.id)
                .ok_or_else(|| {
                    Error::invalid("memo_replay", "stored output is not declared by the node")
                })?;
            let handle = declaration
                .with_view(|d| sink.begin(d))
                .map_err(sink_error)?;
            self.store.read_object(output, cancel, |chunk| {
                sink.write(handle, chunk).map_err(sink_error)
            })?;
            sink.end(handle).map_err(sink_error)?;
        }
        Ok(())
    }
    /// Check that a replayed generation holds exactly the stored bytes.
    pub(crate) fn readback(outputs: &[StoredOutput], accepted: &[AcceptedArtifact]) -> Result<()> {
        if outputs.len() != accepted.len()
            || outputs.iter().zip(accepted).any(|(stored, artifact)| {
                stored.id != artifact.metadata.id()
                    || stored.sha256 != artifact.metadata.digest()
                    || stored.bytes != artifact.metadata.len()
            })
        {
            return Err(Error::invalid(
                "changed_bytes",
                "reproduced outputs differ from the memo entry",
            ));
        }
        Ok(())
    }
    /// Store accepted outputs under the planned key.
    pub(crate) fn record(
        &self,
        planned: &mut Planned,
        accepted: &[AcceptedArtifact],
        cancel: &dyn Cancellation,
    ) {
        let Some(key) = &planned.key else { return };
        let outputs: Vec<_> = accepted
            .iter()
            .map(|artifact| StoredOutput {
                id: artifact.metadata.id().to_owned(),
                sha256: artifact.metadata.digest().to_owned(),
                bytes: artifact.metadata.len(),
                metadata: serde_json::Value::Null,
            })
            .collect();
        planned.outcome.stored = self
            .store
            .store(
                key,
                &outputs,
                |index, offset, buffer| {
                    accepted[index]
                        .read_at(offset, buffer)
                        .map_err(crate::payload::read_error)
                },
                cancel,
            )
            .is_ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::{ArtifactStorage, BindingStorage, NeverCancel};

    /// An executable provider can read anything, so its node is recreated on
    /// every build: with a host declaration, an explicit store and unchanged
    /// inputs, and even when the store holds a verified entry under the key
    /// the same node would have with a compiled provider. (A full evaluation
    /// with an executable adapter needs the parent-prepared native fixture of
    /// `tests/executable.rs`; the evaluator passes `registration_is_executable`
    /// into exactly this decision.)
    #[test]
    fn an_executable_provider_node_is_never_reused() {
        // Unit tests have no CARGO_TARGET_TMPDIR; stay inside the workspace's target/.
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!(
                "regen-memo-unit-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = fs::remove_dir_all(&directory);
        let store = MemoStore::open(&directory).unwrap();
        let mut memo = Memo::new(
            store,
            MemoContext {
                executable_sha256: "1".repeat(64),
                features: vec![],
                toolchain: None,
            },
        );
        memo.declare("node", InputDeclaration::pure());

        let digest = "2".repeat(64);
        let (adapter, version, digest_ref) = (Id("fixture"), Version("1.0.0"), Digest(&digest));
        let closure = ByteBinding {
            sha256: &digest_ref,
            bytes: 1,
        };
        let implementation = Implementation {
            adapter_id: &adapter,
            version: &version,
            package_sha256: &digest_ref,
            descriptor_sha256: &digest_ref,
            runtime_closure: &closure,
        };
        let binding = BindingStorage::new("fixture-profile", "1.0.0", &digest).unwrap();
        let config = ArtifactStorage::capture(
            "config",
            "config",
            "application/json",
            binding.clone(),
            b"{}",
        )
        .unwrap();
        let input =
            ArtifactStorage::capture("input", "input", "application/json", binding.clone(), b"[]")
                .unwrap();
        let limits = Limits::bounded();
        let observation = ExecutionObservation {
            adapter_id: "fixture".into(),
            version: "1.0.0".into(),
            package_sha256: digest.clone(),
            descriptor_sha256: digest.clone(),
            runtime_closure_sha256: digest.clone(),
            isolation: "fixture",
        };
        let plan = |executable: bool| {
            binding.with_view(|profile| {
                config.with_view(|artifact| {
                    let document = BoundDocument {
                        artifact,
                        schema: profile,
                    };
                    let operation = OperationBinding {
                        implementation: &implementation,
                        operation: &Operation::Transform,
                        profile,
                        config: &document,
                    };
                    let (input_id, role) = (Id("input"), Id("input"));
                    let port = ArtifactPort {
                        artifact_id: &input_id,
                        role: &role,
                    };
                    let resources = ResourceSet {
                        format: ResourceSetFormat,
                        resolution: ResourceSetResolution,
                        resources: &[],
                        closure_sha256: &digest_ref,
                    };
                    let id = Id("node");
                    let node = BuildNode {
                        id: &id,
                        kind: BuildNodeKind::Adapter,
                        operation: &operation,
                        inputs: &[&port],
                        resources: &resources,
                        outputs: &[],
                        depends_on: &[],
                    };
                    memo.plan(
                        &NodeInputs {
                            node: &node,
                            implementation: &observation,
                            executable,
                            request_id: "request",
                            inputs: &[&input],
                            limits: &limits,
                            policy_sha256: &digest,
                        },
                        &NeverCancel,
                    )
                    .unwrap()
                })
            })
        };

        // With a compiled provider the declared node keys and, once stored, is reused.
        let compiled = plan(false);
        let key = compiled.key.clone().unwrap();
        let output = StoredOutput {
            id: "out".into(),
            sha256: regen_core::sha256(b"[1]"),
            bytes: 3,
            metadata: serde_json::Value::Null,
        };
        memo.store
            .store_bytes(&key, &[(output, b"[1]".as_slice())], &NeverCancel)
            .unwrap();
        assert_eq!(plan(false).outcome.outcome, Outcome::Reused);
        // The same node with an executable provider is recreated on every build.
        for _ in 0..2 {
            let executable = plan(true);
            assert_eq!(
                (executable.outcome.outcome, executable.outcome.reason),
                (Outcome::Recreated, "executable_provider")
            );
            assert!(
                executable.key.is_none()
                    && executable.hit.is_none()
                    && executable.outcome.key_sha256.is_none()
            );
        }
        let _ = fs::remove_dir_all(&directory);
    }
}
