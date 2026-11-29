// SPDX-License-Identifier: Apache-2.0
//! Real ordinary host consumer. All package bytes, native receipts, policies and
//! expected relations come from the caller; this program fabricates none.
use regen_build::{ExecutionIdentity, PackageIdentity, ProviderRegistry, descriptor_json};
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, Error, NeverCancel, ReadError, Result,
    contracts::*,
};
use regen_db::{
    provider::{CodecProvider, ComparatorProvider, FormatValidator, VALIDATOR_CONFIG_SCHEMA_BYTES},
    sort::Scratch,
};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    format: String,
    artifacts: Vec<Entry>,
    policies: Vec<Policy>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    artifact: ArtifactStorage,
    path: PathBuf,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    node: String,
    artifact: String,
}
struct Files {
    entries: Vec<(ArtifactStorage, Mutex<File>)>,
}
impl ArtifactReader for Files {
    fn read_at(
        &self,
        a: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let (metadata, file) = self
            .entries
            .iter()
            .find(|(m, _)| m.id() == a.id.0)
            .ok_or(ReadError::UnknownHandle)?;
        if !metadata.matches(a) {
            return Err(ReadError::ChangedBytes);
        }
        if offset > a.bytes {
            return Err(ReadError::OutOfBounds);
        }
        let mut file = file.lock().map_err(|_| ReadError::Unavailable)?;
        if file.metadata().map_err(|_| ReadError::Unavailable)?.len() != a.bytes {
            return Err(ReadError::ChangedBytes);
        }
        file.seek(SeekFrom::Start(offset))
            .map_err(|_| ReadError::Unavailable)?;
        let n = buffer.len().min((a.bytes - offset) as usize);
        file.read(&mut buffer[..n])
            .map_err(|_| ReadError::Unavailable)
    }
}
fn err(e: std::io::Error) -> Error {
    Error::invalid("offline_io", e.to_string())
}
fn read(path: &Path, max: u64) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(err)?;
    let mut result = Vec::new();
    file.take(max + 1).read_to_end(&mut result).map_err(err)?;
    if result.len() as u64 > max {
        return Err(Error::limit("offline control"));
    }
    Ok(result)
}
// A final copy stays charged through file+parent synchronization. On failure,
// refund only after confirmed removal; otherwise dropping the lease poisons
// this logical scope. Earlier durable files are not a transaction rollback.
fn copy_file(
    path: &Path,
    size: u64,
    custody: &regen_core::ByteLedger,
    copy: impl FnOnce(&mut File) -> Result<()>,
) -> Result<()> {
    let lease = custody.reserve(size)?;
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(error) => {
            lease.release();
            return Err(err(error));
        }
    };
    let result = copy(&mut file)
        .and_then(|_| file.sync_all().map_err(err))
        .and_then(|_| sync_parent(path));
    drop(file);
    if result.is_ok() || (std::fs::remove_file(path).is_ok() && sync_parent(path).is_ok()) {
        lease.release();
    }
    result
}
fn sync_parent(path: &Path) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::invalid("offline_output", "missing parent"))?;
    regen_core::host_fs::sync_directory(parent).map_err(err)
}
fn write_reserved(path: &Path, bytes: &[u8], custody: &regen_core::ByteLedger) -> Result<()> {
    copy_file(path, bytes.len() as u64, custody, |file| {
        file.write_all(bytes).map_err(err)
    })
}
fn copy_artifact(
    path: &Path,
    artifact: &regen_build::AcceptedArtifact,
    custody: &regen_core::ByteLedger,
) -> Result<()> {
    copy_file(path, artifact.metadata.len(), custody, |file| {
        let mut offset = 0;
        let mut buffer = [0; 65_536];
        let mut hash = regen_core::StreamHasher::default();
        while offset < artifact.metadata.len() {
            let count = (artifact.metadata.len() - offset).min(buffer.len() as u64) as usize;
            let n = artifact
                .read_at(offset, &mut buffer[..count])
                .map_err(|e| Error::invalid("offline_payload", format!("{e:?}")))?;
            if n == 0 || n > count {
                return Err(Error::invalid(
                    "offline_payload",
                    "invalid held payload length",
                ));
            }
            file.write_all(&buffer[..n]).map_err(err)?;
            hash.update(&buffer[..n]);
            offset += n as u64;
        }
        if hash.finish() != artifact.metadata.digest() {
            return Err(Error::invalid(
                "offline_payload",
                "held payload digest changed",
            ));
        }
        Ok(())
    })
}
fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
    BindingStorage::new(id, "1.0.0", regen_core::sha256(bytes))
}
fn with_descriptor<T>(
    id: &str,
    package: &PackageIdentity,
    limits: &Limits,
    media: &[&MediaProfile<'_>],
    action: impl FnOnce(&AdapterDescriptor<'_>) -> Result<T>,
) -> Result<T> {
    let validator = id == "db-validator";
    let config = binding(
        if validator {
            "regen.db.validator-config/1"
        } else {
            "regen.db.config/1"
        },
        if validator {
            VALIDATOR_CONFIG_SCHEMA_BYTES
        } else {
            regen_db::provider::CONFIG_SCHEMA_BYTES
        },
    )?;
    let result = binding("regen.db.result/1", regen_db::provider::RESULT_SCHEMA_BYTES)?;
    config.with_view(|config| {
        result.with_view(|result| {
            let kinds = if id == "db-codec" {
                vec![Operation::Parse, Operation::Serialize]
            } else if validator {
                vec![Operation::Parse]
            } else {
                vec![Operation::Compare]
            };
            let streaming = Bool(true);
            let operations = kinds
                .iter()
                .map(|operation| OperationDescriptor {
                    operation,
                    inputs: media,
                    // Descriptor alternatives constrain types; invocation cardinalities
                    // still require this validator to emit no primary outputs.
                    outputs: media,
                    config_schema: config,
                    result_schema: result,
                    determinism: OperationDescriptorDeterminism::PureDeterministic,
                    inverse_relations: &[],
                    limits,
                    required_capabilities: &[],
                    streaming: &streaming,
                })
                .collect::<Vec<_>>();
            let operations = operations.iter().collect::<Vec<_>>();
            action(&AdapterDescriptor {
                format: AdapterDescriptorFormat,
                id: &Id(id),
                version: &Version(env!("CARGO_PKG_VERSION")),
                package_sha256: &Digest(package.sha256()),
                contract_major: AdapterDescriptorContractMajor,
                minor_min: AdapterDescriptorMinorMin,
                minor_max: AdapterDescriptorMinorMax,
                operations: &operations,
                license_expression: "Apache-2.0",
                notices: &[],
                dependencies: &[],
                targets: &[&Id("compiled-pure")],
            })
        })
    })
}
fn with_validator_media<T>(
    files: &Files,
    plan: &BuildPlan<'_>,
    budget: &regen_db::Budget<'_>,
    action: impl FnOnce(&[&MediaProfile<'_>]) -> Result<T>,
) -> Result<T> {
    #[derive(serde::Deserialize)]
    struct Pair {
        media_type: String,
        profile: BindingStorage,
    }
    let mut pairs = Vec::<Pair>::new();
    for (artifact, _) in &files.entries {
        if artifact.profile().id() != "regen.db.validator-config/1"
            || !plan
                .nodes
                .iter()
                .flat_map(|node| node.resources.resources.iter())
                .any(|resource| {
                    resource.kind == ResourceKind::Data && artifact.matches(resource.artifact)
                })
        {
            continue;
        }
        let bytes = artifact.with_view(|a| {
            regen_db::codec::read_artifact(files, a, budget, budget.limits.control_bytes)
        })?;
        regen_db::json::parse(&bytes, budget, false)?;
        let pair: Pair = serde_json::from_slice(&bytes)
            .map_err(|e| Error::invalid("validator_config", e.to_string()))?;
        pair.profile.validate()?;
        if !pairs
            .iter()
            .any(|p| p.media_type == pair.media_type && p.profile == pair.profile)
        {
            pairs.push(pair);
        }
    }
    if pairs.is_empty() {
        return Err(Error::missing(
            "explicit db-validator configurations in catalog",
        ));
    }
    let ids = pairs.iter().map(|p| Id(p.profile.id())).collect::<Vec<_>>();
    let versions = pairs
        .iter()
        .map(|p| Version(p.profile.version()))
        .collect::<Vec<_>>();
    let digests = pairs
        .iter()
        .map(|p| Digest(p.profile.digest()))
        .collect::<Vec<_>>();
    let bindings = (0..pairs.len())
        .map(|i| Binding {
            id: &ids[i],
            version: &versions[i],
            sha256: &digests[i],
        })
        .collect::<Vec<_>>();
    let media = pairs
        .iter()
        .zip(&bindings)
        .map(|(p, profile)| MediaProfile {
            media_type: &p.media_type,
            profile,
        })
        .collect::<Vec<_>>();
    action(&media.iter().collect::<Vec<_>>())
}
fn run() -> std::result::Result<(), regen_build::EvaluationFailure> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 6 {
        return Err(Error::invalid(
            "usage",
            "db_offline describe|run|assurance PLAN_JSON CATALOG_JSON NEW_DB_SORT_SCRATCH NEW_OUTPUT_DIRECTORY NEW_HOST_PAYLOAD_SPOOL",
        ).into());
    }
    let mode = args[0]
        .to_str()
        .ok_or_else(|| Error::invalid("usage", "mode must be UTF-8"))?;
    if !["describe", "run", "assurance"].contains(&mode) {
        return Err(Error::invalid("usage", "unknown mode").into());
    }
    let limits = Limits::bounded();
    let plan_bytes = read(Path::new(&args[1]), limits.control_bytes)?;
    let catalog_bytes = read(Path::new(&args[2]), limits.control_bytes)?;
    let budget = regen_db::Budget::new(regen_db::Limits::default(), &NeverCancel)?;
    regen_db::json::parse(&catalog_bytes, &budget, false)?;
    let catalog: Catalog = serde_json::from_slice(&catalog_bytes)
        .map_err(|e| Error::invalid("catalog", e.to_string()))?;
    if catalog.format != "regen.db.offline-catalog/1"
        || catalog.artifacts.len() as u64 > limits.artifacts
    {
        return Err(Error::invalid("catalog", "format/count").into());
    }
    let mut entries = Vec::new();
    let mut total = 0u64;
    let mut ids = std::collections::BTreeSet::new();
    for entry in catalog.artifacts {
        entry.artifact.validate()?;
        if !ids.insert(entry.artifact.id().to_owned()) {
            return Err(Error::invalid("catalog", "duplicate artifact ID").into());
        }
        if !entry.path.is_absolute() {
            return Err(Error::invalid(
                "catalog",
                "explicit absolute captured artifact paths required",
            )
            .into());
        }
        total = total
            .checked_add(entry.artifact.len())
            .ok_or_else(|| Error::limit("catalog overflow"))?;
        if total > limits.input_resource_bytes {
            return Err(Error::limit("catalog aggregate").into());
        }
        let mut file = File::open(&entry.path).map_err(err)?;
        let identity = PackageIdentity::from_reader(
            &mut file,
            entry.artifact.len(),
            limits.stream_bytes,
            &NeverCancel,
        )?;
        if identity.sha256() != entry.artifact.digest() {
            return Err(Error::invalid("catalog", "captured artifact SHA-256 mismatch").into());
        }
        entries.push((entry.artifact, Mutex::new(file)));
    }
    let files = Files { entries };
    let exe = std::env::current_exe().map_err(err)?;
    let mut executable = File::open(exe).map_err(err)?;
    let size = executable.metadata().map_err(err)?.len();
    let package =
        PackageIdentity::from_reader(&mut executable, size, limits.stream_bytes, &NeverCancel)?;
    let output = Path::new(&args[4]);
    std::fs::create_dir(output).map_err(err)?;
    let runtime = include_bytes!("../package.manifest.json");
    let document = regen_formats::json::Document::parse(&plan_bytes, &limits)?;
    let mut provider_diagnostics = regen_build::ProviderDiagnostics::default();
    let result = regen_build::wire::with_plan(&document, |plan| {
        let custody = regen_core::ByteLedger::new(
            plan.limits
                .spool_bytes
                .min(regen_db::Limits::default().spool_bytes),
        );
        let write = |path: &Path, bytes: &[u8]| write_reserved(path, bytes, &custody);
        let write_artifact = |path: &Path, artifact: &regen_build::AcceptedArtifact| {
            copy_artifact(path, artifact, &custody)
        };
        let spool_path = Path::new(&args[5]);
        let spool_parent = spool_path
            .parent()
            .ok_or_else(|| Error::invalid("usage", "explicit spool parent required"))?;
        let spool_name = spool_path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| Error::invalid("usage", "spool basename must be UTF-8"))?;
        let spool_root = regen_build::host::HostRoot::authorize(spool_parent)?;
        // Descriptor population is exact and offline, derived from the caller's
        // declared finite profile closure, never an implicit provider fallback.
        let input_media = plan
            .inputs
            .iter()
            .map(|a| MediaProfile {
                media_type: a.media_type,
                profile: a.profile,
            })
            .collect::<Vec<_>>();
        let mut media = input_media.iter().collect::<Vec<_>>();
        for node in plan.nodes {
            for output in node.outputs {
                media.extend(output.media_profiles.iter().copied());
            }
        }
        media.sort_unstable_by_key(|media| {
            (
                media.media_type,
                media.profile.id.0,
                media.profile.version.0,
                media.profile.sha256.0,
            )
        });
        media.dedup_by_key(|media| {
            (
                media.media_type,
                media.profile.id.0,
                media.profile.version.0,
                media.profile.sha256.0,
            )
        });
        let codec_media_len = media.len();
        // Common comparison semantics do not relabel either native operand.
        // Advertise this enabled comparator capability without inventing an input.
        let common_media = plan
            .nodes
            .iter()
            .find(|node| {
                cfg!(feature = "common-relational")
                    && node.operation.implementation.adapter_id.0 == "db-comparator"
                    && *node.operation.operation == Operation::Compare
                    && node.operation.profile.id.0 == regen_db::COMMON
            })
            .map(|node| MediaProfile {
                media_type: "application/json",
                profile: node.operation.profile,
            });
        if let Some(common) = &common_media
            && !media.iter().any(|existing| {
                existing.media_type == common.media_type
                    && existing.profile.id.0 == common.profile.id.0
                    && existing.profile.version.0 == common.profile.version.0
                    && existing.profile.sha256.0 == common.profile.sha256.0
            })
        {
            media.push(common);
        }
        with_descriptor(
            "db-codec",
            &package,
            &limits,
            &media[..codec_media_len],
            |codec_descriptor| {
                with_descriptor(
                    "db-comparator",
                    &package,
                    &limits,
                    &media,
                    |comparator_descriptor| {
                        with_validator_media(&files, plan, &budget, |validator_media| {
                            with_descriptor(
                                "db-validator",
                                &package,
                                &limits,
                                validator_media,
                                |validator_descriptor| {
                                    let codec_bytes =
                                        descriptor_json(codec_descriptor, limits.control_bytes)?;
                                    let comparator_bytes = descriptor_json(
                                        comparator_descriptor,
                                        limits.control_bytes,
                                    )?;
                                    let validator_bytes = descriptor_json(
                                        validator_descriptor,
                                        limits.control_bytes,
                                    )?;
                                    write(
                                        &output.join("db-validator.descriptor.json"),
                                        &validator_bytes,
                                    )?;
                                    write(&output.join("db-codec.descriptor.json"), &codec_bytes)?;
                                    write(
                                        &output.join("db-comparator.descriptor.json"),
                                        &comparator_bytes,
                                    )?;
                                    let identities = [
                                        ExecutionIdentity {
                                            adapter_id: "db-codec",
                                            version: env!("CARGO_PKG_VERSION"),
                                            package: &package,
                                            descriptor: &codec_bytes,
                                            runtime_closure: runtime,
                                        },
                                        ExecutionIdentity {
                                            adapter_id: "db-comparator",
                                            version: env!("CARGO_PKG_VERSION"),
                                            package: &package,
                                            descriptor: &comparator_bytes,
                                            runtime_closure: runtime,
                                        },
                                        ExecutionIdentity {
                                            adapter_id: "db-validator",
                                            version: env!("CARGO_PKG_VERSION"),
                                            package: &package,
                                            descriptor: &validator_bytes,
                                            runtime_closure: runtime,
                                        },
                                    ];
                                    let bindings=identities.iter().map(|i|serde_json::json!({"adapter_id":i.adapter_id,"version":i.version,"package_sha256":i.package.sha256(),"descriptor_sha256":regen_core::sha256(i.descriptor),"runtime_closure":{"sha256":regen_core::sha256(i.runtime_closure),"bytes":i.runtime_closure.len()}})).collect::<Vec<_>>();
                                    write(
                                        &output.join("implementations.json"),
                                        &serde_json::to_vec_pretty(&bindings).map_err(|e| {
                                            Error::invalid("identity", e.to_string())
                                        })?,
                                    )?;
                                    if mode == "describe" {
                                        return Ok(());
                                    }
                                    let codec = CodecProvider::new(
                                        codec_descriptor,
                                        Scratch::create_shared(
                                            Path::new(&args[3]),
                                            custody.clone(),
                                        )?,
                                        regen_db::Limits::default(),
                                    )?;
                                    let comparator = ComparatorProvider::new(
                                        comparator_descriptor,
                                        regen_db::Limits::default(),
                                    )?;
                                    let mut registry = ProviderRegistry::default();
                                    registry.register(None, &codec, &identities[0], &limits)?;
                                    registry.register(
                                        None,
                                        &comparator,
                                        &identities[1],
                                        &limits,
                                    )?;
                                    let validator = FormatValidator::new(
                                        validator_descriptor,
                                        regen_db::Limits::default(),
                                    )?;
                                    registry.register(None, &validator, &identities[2], &limits)?;
                                    registry.set_payload_store(spool_root.payload_store_shared(
                                        spool_name,
                                        plan.limits,
                                        custody.clone(),
                                    )?);
                                    for policy in &catalog.policies {
                                        let artifact = files
                                            .entries
                                            .iter()
                                            .find(|(a, _)| a.id() == policy.artifact)
                                            .ok_or_else(|| {
                                                Error::missing("catalog policy artifact")
                                            })?;
                                        let bytes = artifact.0.with_view(|a| {
                                            regen_db::codec::read_artifact(
                                                &files,
                                                a,
                                                &budget,
                                                limits.control_bytes,
                                            )
                                        })?;
                                        registry.bind_policy_bytes(
                                            &policy.node,
                                            &bytes,
                                            &limits,
                                        )?;
                                    }
                                    if mode == "assurance" {
                                        let attempt =
                                            regen_build::assurance::evaluate_bound_observed(
                                                plan,
                                                &plan_bytes,
                                                "offline-db",
                                                &files,
                                                &registry,
                                                &NeverCancel,
                                            );
                                        provider_diagnostics = attempt.provider_diagnostics;
                                        for (i, a) in attempt.rejection_evidence.iter().enumerate()
                                        {
                                            write_artifact(
                                                &output.join(format!("rejection-{i}.json")),
                                                a,
                                            )?;
                                        }
                                        let evaluation = attempt.result?;
                                        write(
                                            &output.join("provider-diagnostics.json"),
                                            &provider_diagnostics
                                                .report_json(plan.limits.report_bytes)?,
                                        )?;
                                        write(
                                            &output.join("assurance.json"),
                                            evaluation.report_json(),
                                        )?;
                                        for (i, a) in
                                            evaluation.forward.outputs().iter().enumerate()
                                        {
                                            write_artifact(
                                                &output.join(format!("artifact-{i}.bin")),
                                                a,
                                            )?;
                                        }
                                        write(
                                            &output.join("inventory.json"),
                                            &evaluation.forward.inventory_json()?,
                                        )?;
                                        if let Some(reconstruction) = evaluation.reconstruction {
                                            for (i, a) in
                                                reconstruction.outputs().iter().enumerate()
                                            {
                                                write_artifact(
                                                    &output.join(format!("reconstruction-{i}.bin")),
                                                    a,
                                                )?;
                                            }
                                            write(
                                                &output.join("reconstruction-inventory.json"),
                                                &reconstruction.inventory_json()?,
                                            )?;
                                        }
                                    } else {
                                        let result = regen_build::evaluate(
                                            plan,
                                            "offline-db",
                                            &files,
                                            &registry,
                                            &NeverCancel,
                                        );
                                        provider_diagnostics = registry.take_provider_diagnostics();
                                        let evaluation = result?;
                                        write(
                                            &output.join("evaluation.json"),
                                            &evaluation.report_json()?,
                                        )?;
                                        for (i, a) in
                                            evaluation.generation.outputs().iter().enumerate()
                                        {
                                            write_artifact(
                                                &output.join(format!("artifact-{i}.bin")),
                                                a,
                                            )?;
                                        }
                                        write(
                                            &output.join("inventory.json"),
                                            &evaluation.generation.inventory_json()?,
                                        )?;
                                    }
                                    Ok(())
                                },
                            )
                        })
                    },
                )
            },
        )
    });
    result.map_err(|error| regen_build::EvaluationFailure {
        error,
        provider_diagnostics,
    })
}
fn main() {
    if let Err(failure) = run() {
        eprintln!("{}: {}", failure.error.code, failure.error.message);
        if !failure.provider_diagnostics.is_empty() {
            match failure
                .provider_diagnostics
                .report_json(Limits::bounded().report_bytes)
            {
                Ok(bytes) => eprintln!(
                    "provider_diagnostics: {}",
                    std::str::from_utf8(&bytes).expect("native JSON serialization is UTF-8")
                ),
                Err(error) => eprintln!(
                    "provider_diagnostics_unavailable: {}: {}",
                    error.code, error.message
                ),
            }
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::ByteLedger;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fn directory() -> PathBuf {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!(
            "copy-custody-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }
    #[test]
    fn final_copy_overlap_rejects_before_creating_a_file() {
        let directory = directory();
        let custody = ByteLedger::new(10);
        let held = custody.reserve(6).unwrap();
        let path = directory.join("out");
        assert!(write_reserved(&path, b"12345", &custody).is_err());
        assert!(!path.exists());
        assert_eq!(custody.retained_bytes().unwrap(), 6);
        held.release();
        std::fs::remove_dir(directory).unwrap();
    }
    #[test]
    fn durable_copy_handoff_and_failed_copy_cleanup_are_explicit() {
        let directory = directory();
        let custody = ByteLedger::new(10);
        let path = directory.join("out");
        assert!(
            copy_file(&path, 7, &custody, |file| {
                file.write_all(b"prefix").map_err(err)?;
                assert_eq!(custody.retained_bytes().unwrap(), 7);
                Err(Error::new(
                    Disposition::Cancelled,
                    "cancelled",
                    "cancelled copy",
                ))
            })
            .is_err()
        );
        assert!(!path.exists());
        assert_eq!(custody.retained_bytes().unwrap(), 0);
        write_reserved(&path, b"durable", &custody).unwrap();
        assert_eq!(custody.retained_bytes().unwrap(), 0);
        assert_eq!(std::fs::read(&path).unwrap(), b"durable");
        std::fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn failed_copy_with_unresolved_cleanup_never_creates_capacity() {
        let directory = directory();
        let custody = ByteLedger::new(10);
        let path = directory.join("out");
        let retained = directory.join("retained");
        assert!(
            copy_file(&path, 7, &custody, |file| {
                file.write_all(b"prefix").map_err(err)?;
                std::fs::rename(&path, &retained).map_err(err)?;
                std::fs::create_dir(&path).map_err(err)?;
                Err(Error::new(
                    Disposition::Cancelled,
                    "cancelled",
                    "cancelled copy",
                ))
            })
            .is_err()
        );
        assert_eq!(custody.retained_bytes().unwrap(), 7);
        assert!(custody.reserve(1).is_err());
        assert_eq!(std::fs::read(retained).unwrap(), b"prefix");
        std::fs::remove_dir_all(directory).unwrap();
    }
}
