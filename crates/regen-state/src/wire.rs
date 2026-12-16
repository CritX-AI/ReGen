// SPDX-License-Identifier: Apache-2.0
use crate::contracts::*;
use regen_core::{ArtifactStorage, BindingStorage, Error, Result, required_nullable};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BytesIdentity {
    pub sha256: String,
    pub bytes: u64,
}
impl BytesIdentity {
    pub fn capture(bytes: &[u8]) -> Self {
        Self {
            sha256: regen_core::sha256(bytes),
            bytes: bytes.len() as u64,
        }
    }
    pub fn verify(&self, bytes: &[u8]) -> Result<()> {
        if self != &Self::capture(bytes) {
            return Err(mismatch());
        }
        Ok(())
    }
}
pub fn mismatch() -> Error {
    Error::invalid(
        "model_mismatch",
        "registered model identity differs from observed bytes",
    )
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub model: BindingStorage,
    pub state_schema: BindingStorage,
    pub command_schema: BindingStorage,
    pub projection_schema: BindingStorage,
    pub snapshot_schema: BindingStorage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<BytesIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<BindingStorage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_provider: Option<BindingStorage>,
    #[serde(deserialize_with = "required_nullable")]
    pub wasm_module: Option<BytesIdentity>,
    pub abi: String,
    pub numeric_policy: BindingStorage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_inventory: Option<BytesIdentity>,
}
impl Identity {
    pub fn from_view(value: &ModelIdentity<'_>) -> Result<Self> {
        let binding = |b: &Binding<'_>| BindingStorage::new(b.id.0, b.version.0, b.sha256.0);
        let bytes = |b: &ByteBinding<'_>| BytesIdentity {
            sha256: b.sha256.0.to_owned(),
            bytes: b.bytes,
        };
        let identity = Self {
            model: binding(value.model)?,
            state_schema: binding(value.state_schema)?,
            command_schema: binding(value.command_schema)?,
            projection_schema: binding(value.projection_schema)?,
            snapshot_schema: binding(value.snapshot_schema)?,
            source: value.source.map(bytes),
            toolchain: value.toolchain.map(binding).transpose()?,
            native_provider: value.native_provider.map(binding).transpose()?,
            wasm_module: value.wasm_module.map(bytes),
            abi: value.abi.as_str().to_owned(),
            numeric_policy: binding(value.numeric_policy)?,
            dependency_inventory: value.dependency_inventory.map(bytes),
        };
        identity.validate()?;
        Ok(identity)
    }
    pub fn with_view<T>(&self, f: impl FnOnce(&ModelIdentity<'_>) -> T) -> Result<T> {
        fn optional<T>(
            value: Option<&BindingStorage>,
            f: impl FnOnce(Option<&Binding<'_>>) -> T,
        ) -> T {
            match value {
                Some(b) => b.with_view(|v| f(Some(v))),
                None => f(None),
            }
        }
        self.validate()?;
        // Stack-backed sibling views avoid a deeply nested callback expression and any clones.
        let bindings = [
            &self.model,
            &self.state_schema,
            &self.command_schema,
            &self.projection_schema,
            &self.snapshot_schema,
            &self.numeric_policy,
        ];
        let ids = bindings.map(|binding| Id(binding.id()));
        let versions = bindings.map(|binding| Version(binding.version()));
        let digests = bindings.map(|binding| Digest(binding.digest()));
        let views: [Binding<'_>; 6] = std::array::from_fn(|i| Binding {
            id: &ids[i],
            version: &versions[i],
            sha256: &digests[i],
        });
        let source_digest = self.source.as_ref().map(|b| Digest(b.sha256.as_str()));
        let source = self
            .source
            .as_ref()
            .zip(source_digest.as_ref())
            .map(|(b, sha256)| ByteBinding {
                sha256,
                bytes: b.bytes,
            });
        let dependency_digest = self
            .dependency_inventory
            .as_ref()
            .map(|b| Digest(b.sha256.as_str()));
        let dependency_inventory = self
            .dependency_inventory
            .as_ref()
            .zip(dependency_digest.as_ref())
            .map(|(b, sha256)| ByteBinding {
                sha256,
                bytes: b.bytes,
            });
        let wasm_digest = self
            .wasm_module
            .as_ref()
            .map(|bytes| Digest(bytes.sha256.as_str()));
        let wasm_module =
            self.wasm_module
                .as_ref()
                .zip(wasm_digest.as_ref())
                .map(|(bytes, sha256)| ByteBinding {
                    sha256,
                    bytes: bytes.bytes,
                });
        Ok(optional(self.toolchain.as_ref(), |toolchain| {
            optional(self.native_provider.as_ref(), |native_provider| {
                f(&ModelIdentity {
                    model: &views[0],
                    state_schema: &views[1],
                    command_schema: &views[2],
                    projection_schema: &views[3],
                    snapshot_schema: &views[4],
                    source: source.as_ref(),
                    toolchain,
                    native_provider,
                    wasm_module: wasm_module.as_ref(),
                    abi: ModelIdentityAbi,
                    numeric_policy: &views[5],
                    dependency_inventory: dependency_inventory.as_ref(),
                })
            })
        }))
    }
    pub fn validate(&self) -> Result<()> {
        for binding in [
            &self.model,
            &self.state_schema,
            &self.command_schema,
            &self.projection_schema,
            &self.snapshot_schema,
            &self.numeric_policy,
        ]
        .into_iter()
        .chain(self.toolchain.iter())
        .chain(self.native_provider.iter())
        {
            binding.validate()?;
        }
        for bytes in self
            .source
            .iter()
            .chain(self.dependency_inventory.iter())
            .chain(self.wasm_module.iter())
        {
            if !regen_core::valid_digest(&bytes.sha256) || bytes.bytes > 2_147_483_648 {
                return Err(mismatch());
            }
        }
        if self.abi != "regen.model.linear-memory/1"
            || (self.wasm_module.is_none()
                && (self.source.is_none()
                    || self.dependency_inventory.is_none()
                    || self.native_provider.is_none()
                    || self.toolchain.is_none()))
        {
            return Err(mismatch());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub artifact: ArtifactStorage,
    pub schema: BindingStorage,
}
impl Document {
    pub fn with_view<T>(&self, f: impl FnOnce(&BoundDocument<'_>) -> T) -> T {
        self.artifact.with_view(|artifact| {
            self.schema
                .with_view(|schema| f(&BoundDocument { artifact, schema }))
        })
    }
    pub fn from_view(d: &BoundDocument<'_>) -> Result<Self> {
        Ok(Self {
            artifact: ArtifactStorage::from_view(d.artifact)?,
            schema: BindingStorage::new(d.schema.id.0, d.schema.version.0, d.schema.sha256.0)?,
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resource {
    pub logical_id: String,
    pub artifact: ArtifactStorage,
    pub kind: Kind,
    #[serde(deserialize_with = "required_nullable")]
    pub base: Option<String>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Template,
    Include,
    Import,
    Partial,
    Schema,
    Locale,
    Model,
    Data,
    Seed,
    Time,
}
impl Kind {
    fn view(self) -> ResourceKind {
        match self {
            Self::Template => ResourceKind::Template,
            Self::Include => ResourceKind::Include,
            Self::Import => ResourceKind::Import,
            Self::Partial => ResourceKind::Partial,
            Self::Schema => ResourceKind::Schema,
            Self::Locale => ResourceKind::Locale,
            Self::Model => ResourceKind::Model,
            Self::Data => ResourceKind::Data,
            Self::Seed => ResourceKind::Seed,
            Self::Time => ResourceKind::Time,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resources {
    pub format: String,
    pub resolution: String,
    pub resources: Vec<Resource>,
    pub closure_sha256: String,
}
impl Resources {
    pub fn with_view<T>(&self, f: impl FnOnce(&ResourceSet<'_>) -> T) -> Result<T> {
        if self.format != "regen.resources/1" || self.resolution != "portable-relative-exact/1" {
            return Err(Error::invalid(
                "resources_format",
                "unknown resource protocol",
            ));
        }
        let artifacts: Vec<_> = self.resources.iter().map(|r| &r.artifact).collect();
        Ok(regen_core::with_artifact_views(&artifacts, |artifacts| {
            let names: Vec<_> = self
                .resources
                .iter()
                .map(|r| (Path(&r.logical_id), r.base.as_deref().map(Path)))
                .collect();
            let resources: Vec<_> = self
                .resources
                .iter()
                .zip(artifacts)
                .zip(&names)
                .map(|((r, a), (p, b))| crate::contracts::Resource {
                    logical_id: p,
                    artifact: a,
                    kind: r.kind.view(),
                    base: b.as_ref(),
                })
                .collect();
            let refs: Vec<_> = resources.iter().collect();
            let digest = Digest(&self.closure_sha256);
            f(&ResourceSet {
                format: ResourceSetFormat,
                resolution: ResourceSetResolution,
                resources: &refs,
                closure_sha256: &digest,
            })
        }))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub format: String,
    pub operation: ModelCallOperation,
    pub model: Identity,
    pub state: Document,
    #[serde(deserialize_with = "required_nullable")]
    pub command: Option<Document>,
    #[serde(deserialize_with = "required_nullable")]
    pub prior_snapshot: Option<Document>,
    pub resources: Resources,
    pub limits: Limits,
}
impl Call {
    pub fn with_view<T>(&self, f: impl FnOnce(&ModelCall<'_>) -> T) -> Result<T> {
        if self.format != "regen.model-call/1" {
            return Err(Error::invalid(
                "model_call_format",
                "unknown model protocol",
            ));
        }
        self.model.with_view(|model| {
            self.state.with_view(|state| {
                self.resources.with_view(|resources| {
                    let invoke =
                        |command: Option<&BoundDocument<'_>>,
                         prior_snapshot: Option<&BoundDocument<'_>>| {
                            f(&ModelCall {
                                format: ModelCallFormat,
                                operation: self.operation,
                                model,
                                state,
                                command,
                                prior_snapshot,
                                resources,
                                limits: &self.limits,
                            })
                        };
                    match (&self.command, &self.prior_snapshot) {
                        (Some(c), Some(s)) => {
                            c.with_view(|c| s.with_view(|s| invoke(Some(c), Some(s))))
                        }
                        (Some(c), None) => c.with_view(|c| invoke(Some(c), None)),
                        (None, Some(s)) => s.with_view(|s| invoke(None, Some(s))),
                        (None, None) => invoke(None, None),
                    }
                })
            })
        })?
    }
}
/// Read only the fixed-size selected policy before allocating the strict metadata tree.
pub(crate) fn decode_call(bytes: &[u8]) -> Result<Call> {
    #[derive(Deserialize)]
    struct Policy<'a> {
        #[serde(borrow)]
        limits: &'a serde_json::value::RawValue,
    }
    #[derive(Deserialize)]
    struct Memory<'a> {
        #[serde(borrow)]
        memory_bytes: &'a serde_json::value::RawValue,
    }
    if bytes.len() > crate::MAX_CONTROL {
        return Err(Error::limit("metadata byte bound"));
    }
    // RawValue/ignored fields scan JSON without materializing the untrusted resource tree.
    let policy: Policy<'_> = serde_json::from_slice(bytes).map_err(json_error)?;
    let memory: Memory<'_> = serde_json::from_str(policy.limits.get()).map_err(json_error)?;
    let mut admission = Limits::bounded();
    admission.memory_bytes =
        regen_core::unsigned_integer_token(memory.memory_bytes.get(), admission.memory_bytes)?;
    let limits: Limits = decode_limited(policy.limits.get().as_bytes(), &admission)?;
    limits.validate()?;
    if bytes.len() as u64 > limits.control_bytes {
        return Err(Error::limit("selected metadata bound"));
    }
    decode_limited(bytes, &limits)
}
pub fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    decode_limited(bytes, &Limits::bounded())
}
pub fn decode_limited<T: serde::de::DeserializeOwned>(bytes: &[u8], limits: &Limits) -> Result<T> {
    decode_with_max(
        bytes,
        limits,
        crate::MAX_BUNDLE,
        &regen_core::NeverCancel,
        32 * 1024 * 1024,
    )
}
/// Frozen whole-state metadata has a separate 16 MiB ceiling. Payloads remain exact
/// artifact strings in a leaf storage envelope, never decoded through this metadata policy.
pub fn decode_storage_limited<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn regen_core::Cancellation,
) -> Result<T> {
    decode_with_max(bytes, limits, 16_777_216, cancel, 32 * 1024 * 1024)
}
/// Explicit native-selected domain payload decoding. This does not widen control
/// metadata or storage-envelope defaults; common memory accounting still applies.
pub fn decode_payload_limited<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    limits: &Limits,
    maximum: usize,
) -> Result<T> {
    limits.validate()?;
    let maximum = maximum
        .min(limits.stream_bytes as usize)
        .min(limits.memory_bytes as usize);
    decode_with_max(
        bytes,
        limits,
        maximum,
        &regen_core::NeverCancel,
        limits.memory_bytes,
    )
}
fn decode_with_max<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    limits: &Limits,
    maximum: usize,
    cancel: &dyn regen_core::Cancellation,
    tree_memory: u64,
) -> Result<T> {
    use regen_formats::json::{Document as Json, Kind, Node};
    fn numbers(node: &Node<'_>, changes: &mut Vec<(std::ops::Range<usize>, String)>) -> Result<()> {
        match &node.kind {
            Kind::Number(token) => {
                if token.contains(['.', 'e', 'E']) || *token == "-0" {
                    let (negative, magnitude) = token
                        .strip_prefix('-')
                        .map_or((false, *token), |s| (true, s));
                    let maximum = if negative {
                        (i64::MAX as u64) + 1
                    } else {
                        u64::MAX
                    };
                    let value = regen_core::unsigned_integer_token(magnitude, maximum)?;
                    let canonical = if negative && value != 0 {
                        format!("-{value}")
                    } else {
                        value.to_string()
                    };
                    changes.push((node.span.clone(), canonical));
                }
            }
            Kind::String(value) if value.contains('\0') => {
                return Err(Error::invalid("nul", "NUL is not admitted"));
            }
            Kind::Array(values) => {
                for value in values {
                    numbers(value, changes)?;
                }
            }
            Kind::Object(members) => {
                for member in members {
                    if member.key.contains('\0') {
                        return Err(Error::invalid("nul", "NUL field name"));
                    }
                    numbers(&member.value, changes)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
    if bytes.len() > maximum {
        return Err(Error::limit("JSON byte bound"));
    }
    let mut effective = *limits;
    effective.memory_bytes = effective.memory_bytes.min(tree_memory);
    let document = Json::parse_with_cancel(bytes, &effective, cancel)?;
    let mut changes = Vec::new();
    numbers(document.root(), &mut changes)?;
    if changes.is_empty() {
        drop(document);
        return serde_json::from_slice(bytes).map_err(json_error);
    }
    // Only a temporary typed decoding view is normalized. Artifact identity always binds source bytes.
    let normalized_length = changes
        .iter()
        .try_fold(bytes.len(), |length, (span, number)| {
            length
                .checked_sub(span.len())
                .and_then(|n| n.checked_add(number.len()))
        })
        .ok_or_else(|| Error::limit("normalized metadata size"))?;
    if normalized_length > maximum
        || (normalized_length as u64)
            .checked_add(bytes.len() as u64)
            .is_none_or(|n| n > effective.memory_bytes)
    {
        return Err(Error::limit("normalized metadata memory"));
    }
    drop(document);
    let mut normalized = Vec::with_capacity(normalized_length);
    let mut end = 0;
    for (span, number) in changes {
        normalized.extend_from_slice(&bytes[end..span.start]);
        normalized.extend_from_slice(number.as_bytes());
        end = span.end;
    }
    normalized.extend_from_slice(&bytes[end..]);
    if normalized.len() > maximum {
        return Err(Error::limit("normalized metadata bound"));
    }
    serde_json::from_slice(&normalized).map_err(json_error)
}
pub fn json_error(e: serde_json::Error) -> Error {
    Error::invalid("json", e.to_string())
}
