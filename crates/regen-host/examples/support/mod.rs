// SPDX-License-Identifier: Apache-2.0
//! Public local-process consumer harness, not a TLS/session implementation or release attestation.
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, Error, ReadError, Result,
    contracts::ArtifactRef,
};
use regen_host::{
    AdminOperation, Authentication, Host, Issuer, Limits, NativeObservation, backend::Store,
    model::Models, time::Clock,
};
use regen_state::{Declaration, DeclarationKind, Observations, Registry, example, wire};
use std::{collections::BTreeSet, sync::Mutex};
pub struct Reader(pub Vec<(ArtifactStorage, Vec<u8>)>);
impl ArtifactReader for Reader {
    fn read_at(
        &self,
        a: &ArtifactRef<'_>,
        offset: u64,
        out: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let (m, b) = self
            .0
            .iter()
            .find(|(m, _)| m.id() == a.id.0)
            .ok_or(ReadError::UnknownHandle)?;
        if !m.matches(a) {
            return Err(ReadError::ChangedBytes);
        }
        let offset = usize::try_from(offset).map_err(|_| ReadError::OutOfBounds)?;
        if offset > b.len() {
            return Err(ReadError::OutOfBounds);
        }
        let n = out.len().min(b.len() - offset);
        out[..n].copy_from_slice(&b[offset..offset + n]);
        Ok(n)
    }
}
pub fn binding(id: &str, bytes: &[u8]) -> BindingStorage {
    BindingStorage::new(id, "1.0.0", regen_core::sha256(bytes)).unwrap()
}
pub fn read_observation(path: &std::path::Path, maximum: usize) -> Result<Vec<u8>> {
    use std::io::Read;
    let file =
        std::fs::File::open(path).map_err(|e| Error::invalid("observation", e.to_string()))?;
    if !file
        .metadata()
        .map_err(|e| Error::invalid("observation", e.to_string()))?
        .is_file()
    {
        return Err(Error::invalid(
            "observation",
            "regular native observation file required",
        ));
    }
    let mut bytes = Vec::new();
    file.take(maximum as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::invalid("observation", e.to_string()))?;
    if bytes.len() > maximum {
        return Err(Error::limit("native observation bytes"));
    }
    Ok(bytes)
}
pub struct Prepared {
    pub identity: wire::Identity,
    pub resources: wire::Resources,
    pub reader: Reader,
    source: Vec<u8>,
    toolchain: Vec<u8>,
    native: Vec<u8>,
    dependencies: Vec<u8>,
}
impl Prepared {
    pub fn new(toolchain: &[u8]) -> Result<Self> {
        let native = read_observation(
            &std::env::current_exe().map_err(|e| Error::invalid("observation", e.to_string()))?,
            268_435_456,
        )?;
        let mut source = b"regen.example.observed-model-sources/1\n".to_vec();
        for (name, bytes) in [
            (
                "lib.rs",
                include_bytes!("../../../regen-state/src/lib.rs").as_slice(),
            ),
            (
                "contracts.rs",
                include_bytes!("../../../regen-state/src/contracts.rs").as_slice(),
            ),
            (
                "wire.rs",
                include_bytes!("../../../regen-state/src/wire.rs").as_slice(),
            ),
            (
                "example.rs",
                include_bytes!("../../../regen-state/src/example.rs").as_slice(),
            ),
            (
                "rejection.rs",
                include_bytes!("../../../regen-state/src/rejection.rs").as_slice(),
            ),
            (
                "revisions.rs",
                include_bytes!("../../../regen-state/src/revisions.rs").as_slice(),
            ),
            (
                "store.rs",
                include_bytes!("../../../regen-state/src/store.rs").as_slice(),
            ),
            (
                "store_contracts.rs",
                include_bytes!("../../../regen-state/src/store_contracts.rs").as_slice(),
            ),
        ] {
            source.extend_from_slice(&(name.len() as u32).to_le_bytes());
            source.extend_from_slice(name.as_bytes());
            source.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            source.extend_from_slice(bytes);
        }
        let dependencies = include_bytes!("../../../../Cargo.lock").to_vec();
        let identity = wire::Identity {
            model: binding("regen.example.two-channel", example::MODEL),
            state_schema: binding("urn:regen:example:state:1", example::STATE_SCHEMA),
            command_schema: binding("urn:regen:example:command:1", example::COMMAND_SCHEMA),
            projection_schema: binding(
                "urn:regen:example:projection:1",
                example::PROJECTION_SCHEMA,
            ),
            snapshot_schema: binding("urn:regen:example:snapshots:1", example::SNAPSHOT_SCHEMA),
            source: Some(wire::BytesIdentity::capture(&source)),
            toolchain: Some(binding("regen.example.observed-toolchain-bytes", toolchain)),
            native_provider: Some(binding("regen.example.running-local-consumer", &native)),
            wasm_module: None,
            abi: "regen.model.linear-memory/1".into(),
            numeric_policy: binding("regen.example.integer-policy", example::NUMERIC),
            dependency_inventory: Some(wire::BytesIdentity::capture(&dependencies)),
        };
        let mut artifacts = Vec::new();
        let mut resources = Vec::new();
        let common = binding(
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        );
        for (name, schema, bytes) in [
            (
                "state-schema",
                &identity.state_schema,
                example::STATE_SCHEMA,
            ),
            (
                "command-schema",
                &identity.command_schema,
                example::COMMAND_SCHEMA,
            ),
            (
                "projection-schema",
                &identity.projection_schema,
                example::PROJECTION_SCHEMA,
            ),
            (
                "snapshot-schema",
                &identity.snapshot_schema,
                example::SNAPSHOT_SCHEMA,
            ),
            ("common-schema", &common, regen_core::COMMON_SCHEMA_BYTES),
            ("model-contract", &identity.model, example::MODEL),
            ("numeric-policy", &identity.numeric_policy, example::NUMERIC),
        ] {
            let artifact = ArtifactStorage::capture(
                name,
                "model-resource",
                "application/json",
                schema.clone(),
                bytes,
            )?;
            artifacts.push((artifact.clone(), bytes.to_vec()));
            resources.push(wire::Resource {
                logical_id: name.into(),
                artifact,
                kind: wire::Kind::Schema,
                base: None,
            });
        }
        for (name, role, profile) in [
            ("state", "model-state", &identity.state_schema),
            (
                "projection",
                "model-projection",
                &identity.projection_schema,
            ),
            ("snapshots", "model-snapshots", &identity.snapshot_schema),
            ("result", "model-result", &identity.model),
        ] {
            let declaration = Declaration {
                id: format!("output-{name}"),
                role: role.into(),
                media_type: "application/json".into(),
                profile: profile.clone(),
                kind: if name == "result" {
                    DeclarationKind::Report
                } else {
                    DeclarationKind::PrimaryOptional
                },
                maximum_bytes: 8_388_608,
            };
            let bytes = serde_json::to_vec(&declaration).map_err(wire::json_error)?;
            let name = format!("declare-{name}");
            let artifact = ArtifactStorage::capture(
                &name,
                "output-declaration",
                "application/json",
                common.clone(),
                &bytes,
            )?;
            artifacts.push((artifact.clone(), bytes));
            resources.push(wire::Resource {
                logical_id: name,
                artifact,
                kind: wire::Kind::Data,
                base: None,
            });
        }
        let mut resources = wire::Resources {
            format: "regen.resources/1".into(),
            resolution: "portable-relative-exact/1".into(),
            resources,
            closure_sha256: String::new(),
        };
        resources.closure_sha256 = resources.with_view(regen_state::resource_closure)??;
        Ok(Self {
            identity,
            resources,
            reader: Reader(artifacts),
            source,
            toolchain: toolchain.to_vec(),
            native,
            dependencies,
        })
    }
    pub fn with_host<B: Store, T>(
        &self,
        store: B,
        auth: &dyn Authentication,
        clock: &dyn Clock,
        issuer: Issuer,
        limits: Limits,
        f: impl FnOnce(Host<'_, B>) -> T,
    ) -> Result<T> {
        self.identity.with_view(|identity| {
            let model = example::TwoChannel::new(identity)?;
            let mut registry = Registry::default();
            registry.register(
                &model,
                &Observations {
                    model: example::MODEL,
                    state_schema: example::STATE_SCHEMA,
                    command_schema: example::COMMAND_SCHEMA,
                    projection_schema: example::PROJECTION_SCHEMA,
                    snapshot_schema: example::SNAPSHOT_SCHEMA,
                    source: &self.source,
                    toolchain: &self.toolchain,
                    native_provider: &self.native,
                    wasm_module: None,
                    numeric_policy: example::NUMERIC,
                    dependency_inventory: &self.dependencies,
                },
            )?;
            Ok(f(Host {
                store,
                models: Models {
                    registry: &registry,
                    resources: &self.resources,
                    reader: &self.reader,
                },
                auth,
                clock,
                issuer,
                limits,
            }))
        })?
    }
}
/// Exact in-process request allowlist. The executable's explicit caller owns its selected root
/// and admits these requests. This demonstrates the seam, not authenticated network sessions.
pub struct LocalAuthority {
    pub issuer: Issuer,
    pub capability: BindingStorage,
    requests: Mutex<BTreeSet<String>>,
    pub enabled: std::sync::atomic::AtomicBool,
    pub actor_evidence: Vec<u8>,
    pub session_evidence: Vec<u8>,
}
impl LocalAuthority {
    pub fn new(issuer: Issuer) -> Self {
        // This explicitly admitted local invocation is the principal/scope. These are
        // actual process/issuer observations, not fixed wire actor/session labels.
        let actor_evidence = format!(
            "regen.example.local-process-principal/1\npid:{}\nboot:{}\n",
            std::process::id(),
            issuer.boot
        )
        .into_bytes();
        let session_evidence = format!(
            "regen.example.local-process-scope/1\npid:{}\nboot:{}\ngeneration:{}\n",
            std::process::id(),
            issuer.boot,
            issuer.generation
        )
        .into_bytes();
        Self {
            issuer,
            capability: binding(
                "regen.example.local-state-write",
                b"explicit local process authority, no engine effects\n",
            ),
            requests: Mutex::new(BTreeSet::new()),
            enabled: std::sync::atomic::AtomicBool::new(true),
            actor_evidence,
            session_evidence,
        }
    }
    pub fn admit(&self, bytes: &[u8]) {
        self.requests
            .lock()
            .unwrap()
            .insert(regen_core::sha256(bytes));
    }
}
impl Authentication for LocalAuthority {
    fn observe(
        &self,
        c: &regen_state::store::Command,
        digest: &str,
        now: u64,
    ) -> Result<NativeObservation> {
        if !self.enabled.load(std::sync::atomic::Ordering::SeqCst)
            || !self.requests.lock().unwrap().contains(digest)
            || c.capability != self.capability
            || c.actor_correlation != "local-actor"
            || c.session_correlation != "local-session"
        {
            return Err(Error::invalid(
                "unauthorized",
                "request not independently admitted by local native harness",
            ));
        }
        Ok(NativeObservation {
            actor: wire::BytesIdentity::capture(&self.actor_evidence),
            session: wire::BytesIdentity::capture(&self.session_evidence),
            request_sha256: digest.into(),
            workspace: c.expected_head.workspace.clone(),
            epoch: c.expected_head.epoch.clone(),
            capability: self.capability.clone(),
            actor_correlation: "local-actor".into(),
            session_correlation: "local-session".into(),
            issuer: self.issuer.clone(),
            not_after: now + 60,
        })
    }
    fn admin(
        &self,
        _: AdminOperation,
        _: &str,
        _: Option<&regen_state::store::Head>,
        _: u64,
    ) -> Result<()> {
        if self.enabled.load(std::sync::atomic::Ordering::SeqCst) {
            Ok(())
        } else {
            Err(Error::invalid("unauthorized", "local authority withdrawn"))
        }
    }
}
pub fn command(
    head: &regen_state::store::Head,
    auth: &LocalAuthority,
    request: &str,
    payload: &[u8],
    now: u64,
) -> Vec<u8> {
    use regen_state::store::{Command, CommandFormat};
    let document =
        regen_host::model::document("host-command-payload", &head.model.command_schema, payload)
            .unwrap();
    let command = Command {
        format: CommandFormat::Value,
        request_id: request.into(),
        expected_head: head.clone(),
        capability: auth.capability.clone(),
        payload: document,
        payload_sha256: regen_core::sha256(payload),
        request_window: auth.issuer.window(now).unwrap(),
        actor_correlation: "local-actor".into(),
        session_correlation: "local-session".into(),
    };
    let bytes = regen_state::metadata_json(&command).unwrap();
    auth.admit(&bytes);
    bytes
}
