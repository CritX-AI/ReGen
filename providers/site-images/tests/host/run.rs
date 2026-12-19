// SPDX-License-Identifier: Apache-2.0
//! Run one batch through the real `regen` executable transport, the way a site
//! build calls the helper: write the descriptor for the built helper, register
//! it with its runtime closure, supply the originals, the recipe, the recipe
//! schema and one output declaration per possible variant plus the record,
//! and invoke. Linux x86-64 only (the host's confined process cell).
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use regen_build::{
    descriptor_json,
    executable::{DescriptorStorage, ExecutableProvider},
    resource_closure_sha256,
};
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, InvocationContext, NeverCancel,
    OperationProvider, OutputSink, SinkError, StreamHandle,
    contracts::{
        Bool, BoundDocument, ByteBinding, Diagnostic, Digest, Dimension, Disposition,
        EquivalencePolicy, EquivalencePolicyAbsence, EquivalencePolicyDatetime,
        EquivalencePolicyMultiplicity, EquivalencePolicyNan, EquivalencePolicyNegativeZero,
        EquivalencePolicyNumber, EquivalencePolicyObjectOrder, EquivalencePolicyRecordOrder,
        EquivalencePolicyTrivia, EquivalencePolicyUnicode, EvaluationPolicy,
        EvaluationPolicyIsolation, ExpectedOutput, ExpectedOutputKind, Id, Implementation,
        InverseMode, Invocation, InvocationContractMajor, InvocationContractMinor,
        InvocationFormat, Limits, MediaProfile, Operation, OperationBinding, OutputDeclaration,
        Resource, ResourceKind, ResourceSet, ResourceSetFormat, ResourceSetResolution, Version,
    },
    sha256, with_artifact_views,
};
use regen_site_images::{descriptor, record};

pub type Failure = Box<dyn std::error::Error>;

/// One batch: the originals with their media types, the recipe bytes, the
/// recipe's normalized widths and output media type.
pub struct Batch {
    pub originals: Vec<(&'static str, Vec<u8>)>,
    pub recipe: Vec<u8>,
    pub widths: Vec<u32>,
    pub output: &'static str,
    pub workers: usize,
    pub memory_bytes: u64,
    pub open_streams: u64,
    pub declared_bytes: u64,
}

/// What the host observed.
pub struct Observed {
    pub disposition: Disposition,
    /// Output bytes by declaration identifier.
    pub outputs: BTreeMap<String, Vec<u8>>,
    pub diagnostics: Vec<String>,
    pub observation: serde_json::Value,
}

#[derive(Default)]
struct Collect {
    open: Vec<(String, Vec<u8>)>,
    done: BTreeMap<String, Vec<u8>>,
    diagnostics: Vec<String>,
}
impl OutputSink for Collect {
    fn begin(&mut self, declaration: &OutputDeclaration<'_>) -> Result<StreamHandle, SinkError> {
        self.open.push((declaration.id.0.to_owned(), Vec::new()));
        Ok(StreamHandle(
            u32::try_from(self.open.len() - 1).map_err(|_error| SinkError::LimitExceeded)?,
        ))
    }
    fn write(&mut self, stream: StreamHandle, bytes: &[u8]) -> Result<(), SinkError> {
        let index = usize::try_from(stream.0).map_err(|_error| SinkError::InvalidState)?;
        self.open
            .get_mut(index)
            .ok_or(SinkError::InvalidState)?
            .1
            .extend_from_slice(bytes);
        Ok(())
    }
    fn end(&mut self, stream: StreamHandle) -> Result<(), SinkError> {
        let index = usize::try_from(stream.0).map_err(|_error| SinkError::InvalidState)?;
        let (id, bytes) = self.open.get_mut(index).ok_or(SinkError::InvalidState)?;
        self.done.insert(id.clone(), std::mem::take(bytes));
        Ok(())
    }
    fn diagnostic(&mut self, diagnostic: &Diagnostic<'_>) -> Result<(), SinkError> {
        self.diagnostics
            .push(format!("{}: {}", diagnostic.code.0, diagnostic.message.0));
        Ok(())
    }
}

/// Every regular file the dynamic loader may open for the helper: the files
/// mapped into this test process (the same toolchain's runtime) and the
/// loader cache. A statically linked helper needs none of them.
fn runtime_members(skip: &Path) -> Result<Vec<PathBuf>, Failure> {
    let maps = std::fs::read_to_string("/proc/self/maps")?;
    let own = std::fs::canonicalize(std::env::current_exe()?)?;
    let mut paths: Vec<PathBuf> = maps
        .lines()
        .filter_map(|line| line.split_whitespace().nth(5))
        .filter(|path| path.starts_with('/'))
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .filter(|path| *path != own && path != skip)
        .collect();
    if Path::new("/etc/ld.so.cache").is_file() {
        paths.push(std::fs::canonicalize("/etc/ld.so.cache")?);
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

fn member(path: &Path, kind: &str) -> Result<serde_json::Value, Failure> {
    let bytes = std::fs::read(path)?;
    Ok(
        serde_json::json!({"path": path.to_str().ok_or("path")?, "kind": kind,
        "bytes": bytes.len(), "sha256": sha256(&bytes)}),
    )
}

/// Write the descriptor and the registration for `helper` into `scratch`.
pub fn register(
    helper: &Path,
    scratch: &Path,
    workers: usize,
    limits: &Limits,
) -> Result<(Vec<u8>, Vec<u8>), Failure> {
    let helper = std::fs::canonicalize(helper)?;
    std::fs::create_dir_all(scratch)?;
    let scratch = std::fs::canonicalize(scratch)?;
    let descriptor_bytes = descriptor::descriptor(&sha256(&std::fs::read(&helper)?));
    // The helper's own encoding is the host's canonical one.
    let storage = DescriptorStorage::from_json(&descriptor_bytes, limits)?;
    let canonical = storage.with_view(|view| descriptor_json(view, limits.control_bytes))?;
    if canonical != descriptor_bytes {
        return Err("the helper's descriptor encoding is not the host's canonical one".into());
    }
    let descriptor_path = scratch.join("regen-site-images.descriptor.json");
    std::fs::write(&descriptor_path, &descriptor_bytes)?;
    let mut members = vec![
        member(&helper, "executable")?,
        member(&descriptor_path, "asset")?,
    ];
    for path in runtime_members(&helper)? {
        members.push(member(&path, "runtime")?);
    }
    let registration = serde_json::json!({
        "format": "regen.local-executable/2",
        "adapter_id": regen_site_images::identity::ADAPTER_ID,
        "executable": helper.to_str().ok_or("path")?,
        "argv": [descriptor_path.to_str().ok_or("path")?, "--workers", workers.to_string()],
        "descriptor_sha256": sha256(&descriptor_bytes),
        "target": regen_build::executable::TARGET,
        "isolation": regen_build::executable::ISOLATION,
        "address_space_bytes": 4_294_967_296u64,
        "members": members,
    });
    Ok((descriptor_bytes, serde_json::to_vec(&registration)?))
}

fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage, Failure> {
    Ok(BindingStorage::new(
        id,
        descriptor::CONTRACT_VERSION,
        sha256(bytes),
    )?)
}

/// Run `batch` through the host's executable transport.
#[expect(
    clippy::too_many_lines,
    reason = "one invocation, assembled in the order the host reads it"
)]
pub fn run(helper: &Path, scratch: &Path, batch: &Batch) -> Result<Observed, Failure> {
    let mut limits = Limits::bounded();
    limits.memory_bytes = batch.memory_bytes;
    limits.open_streams = batch.open_streams;
    let (descriptor_bytes, registration) = register(helper, scratch, batch.workers, &limits)?;
    let storage = DescriptorStorage::from_json(&descriptor_bytes, &limits)?;
    let jpeg = binding(descriptor::JPEG_PROFILE_ID, descriptor::JPEG_PROFILE)?;
    let png = binding(descriptor::PNG_PROFILE_ID, descriptor::PNG_PROFILE)?;
    let recipe_schema = binding(descriptor::RECIPE_SCHEMA_ID, descriptor::RECIPE_SCHEMA)?;
    let record_schema = binding(descriptor::RECORD_SCHEMA_ID, descriptor::RECORD_SCHEMA)?;
    let common = BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        regen_build::COMMON_SCHEMA_SHA256,
    )?;
    let output_profile = if batch.output == "image/png" {
        &png
    } else {
        &jpeg
    };
    // Artifacts: originals, recipe, recipe schema, declarations.
    let mut artifacts = Vec::new();
    let mut bytes: Vec<Vec<u8>> = Vec::new();
    for (index, (media, data)) in batch.originals.iter().enumerate() {
        let profile = if *media == "image/png" { &png } else { &jpeg };
        artifacts.push(ArtifactStorage::capture(
            &format!("original-{index}"),
            "original",
            media,
            profile.clone(),
            data,
        )?);
        bytes.push(data.clone());
    }
    artifacts.push(ArtifactStorage::capture(
        "recipe",
        "configuration",
        "application/json",
        recipe_schema.clone(),
        &batch.recipe,
    )?);
    bytes.push(batch.recipe.clone());
    artifacts.push(ArtifactStorage::capture(
        "recipe-schema",
        "schema",
        "application/json",
        recipe_schema.clone(),
        descriptor::RECIPE_SCHEMA,
    )?);
    bytes.push(descriptor::RECIPE_SCHEMA.to_vec());
    let mut declared = 0u64;
    for index in 0..batch.originals.len() {
        for width in &batch.widths {
            let id = record::variant_output_id(index, *width);
            let declaration = serde_json::json!({"id": id, "role": "variant", "media_type": batch.output,
                "profile": output_profile, "kind": "primary_optional", "maximum_bytes": batch.declared_bytes});
            let data = serde_json::to_vec(&declaration)?;
            artifacts.push(ArtifactStorage::capture(
                &format!("declaration-{index}-{width}"),
                regen_build::OUTPUT_DECLARATION_ROLE,
                "application/json",
                common.clone(),
                &data,
            )?);
            bytes.push(data);
            declared += 1;
        }
    }
    let declaration = serde_json::json!({"id": record::RECORD_OUTPUT_ID, "role": "record",
        "media_type": "application/json", "profile": record_schema, "kind": "primary_required",
        "maximum_bytes": 16_777_216});
    let data = serde_json::to_vec(&declaration)?;
    artifacts.push(ArtifactStorage::capture(
        "declaration-record",
        regen_build::OUTPUT_DECLARATION_ROLE,
        "application/json",
        common.clone(),
        &data,
    )?);
    bytes.push(data);
    let originals = batch.originals.len();
    let mut reader = BorrowedReader::default();
    for (artifact, data) in artifacts.iter().zip(&bytes) {
        reader.insert(artifact, data)?;
    }
    let mut sink = Collect::default();
    let mut observation = serde_json::Value::Null;
    let disposition = storage.with_view(|descriptor_view| -> Result<Disposition, Failure> {
        let provider =
            ExecutableProvider::new(descriptor_view, &registration, &descriptor_bytes, &limits)?;
        let identity = provider.identity();
        let package = identity.package.sha256().to_owned();
        let descriptor_digest = sha256(identity.descriptor);
        let closure_digest = sha256(identity.runtime_closure);
        let (adapter, version) = (Id(identity.adapter_id), Version(identity.version));
        let (package, descriptor_digest, closure_digest) = (
            Digest(&package),
            Digest(&descriptor_digest),
            Digest(&closure_digest),
        );
        let closure = ByteBinding {
            sha256: &closure_digest,
            bytes: u64::try_from(identity.runtime_closure.len())?,
        };
        let implementation = Implementation {
            adapter_id: &adapter,
            version: &version,
            package_sha256: &package,
            descriptor_sha256: &descriptor_digest,
            runtime_closure: &closure,
        };
        let disposition = with_artifact_views(&artifacts.iter().collect::<Vec<_>>(), |views| {
            jpeg.with_view(|jpeg_view| {
                recipe_schema.with_view(|recipe_view| {
                    output_profile.with_view(|output_view| {
                        record_schema.with_view(|record_view| {
                            let inputs: Vec<_> = views.iter().take(originals).collect();
                            let config = views.get(originals).ok_or("recipe view")?;
                            let logical: Vec<String> = (0..views.len() - originals - 1)
                                .map(|i| format!("resource/{i}"))
                                .collect();
                            let paths: Vec<regen_core::contracts::Path<'_>> = logical
                                .iter()
                                .map(|p| regen_core::contracts::Path(p))
                                .collect();
                            let resources: Vec<Resource<'_>> = views
                                .iter()
                                .skip(originals + 1)
                                .zip(&paths)
                                .enumerate()
                                .map(|(i, (artifact, logical_id))| Resource {
                                    logical_id,
                                    artifact,
                                    kind: if i == 0 {
                                        ResourceKind::Schema
                                    } else {
                                        ResourceKind::Data
                                    },
                                    base: None,
                                })
                                .collect();
                            let resource_refs: Vec<_> = resources.iter().collect();
                            let zero = Digest(
                                "0000000000000000000000000000000000000000000000000000000000000000",
                            );
                            let closure_sha = resource_closure_sha256(&ResourceSet {
                                format: ResourceSetFormat,
                                resolution: ResourceSetResolution,
                                resources: &resource_refs,
                                closure_sha256: &zero,
                            })?;
                            let closure_sha = Digest(&closure_sha);
                            let resource_set = ResourceSet {
                                format: ResourceSetFormat,
                                resolution: ResourceSetResolution,
                                resources: &resource_refs,
                                closure_sha256: &closure_sha,
                            };
                            let document = BoundDocument {
                                artifact: config,
                                schema: recipe_view,
                            };
                            let operation = OperationBinding {
                                implementation: &implementation,
                                operation: &Operation::Transform,
                                profile: jpeg_view,
                                config: &document,
                            };
                            let variant_media = MediaProfile {
                                media_type: batch.output,
                                profile: output_view,
                            };
                            let record_media = MediaProfile {
                                media_type: "application/json",
                                profile: record_view,
                            };
                            let (variant_role, record_role) = (Id("variant"), Id("record"));
                            let variant_refs = [&variant_media];
                            let record_refs = [&record_media];
                            let expected_variant = ExpectedOutput {
                                role: &variant_role,
                                kind: ExpectedOutputKind::PrimaryOptional,
                                minimum: 0,
                                maximum: declared,
                                media_profiles: &variant_refs,
                            };
                            let expected_record = ExpectedOutput {
                                role: &record_role,
                                kind: ExpectedOutputKind::PrimaryRequired,
                                minimum: 1,
                                maximum: 1,
                                media_profiles: &record_refs,
                            };
                            let expected = [&expected_variant, &expected_record];
                            let equivalence = EquivalencePolicy {
                                id: recipe_view,
                                object_order: EquivalencePolicyObjectOrder::Significant,
                                number: EquivalencePolicyNumber::ExactSpelling,
                                negative_zero: EquivalencePolicyNegativeZero::Distinct,
                                nan: EquivalencePolicyNan::Unsupported,
                                unicode: EquivalencePolicyUnicode,
                                absence: EquivalencePolicyAbsence,
                                record_order: EquivalencePolicyRecordOrder,
                                multiplicity: EquivalencePolicyMultiplicity,
                                trivia: EquivalencePolicyTrivia::Significant,
                                datetime: EquivalencePolicyDatetime::TypedComponents,
                                allowed_losses: &[],
                            };
                            let extractor = OperationBinding {
                                implementation: &implementation,
                                operation: &Operation::Parse,
                                profile: output_view,
                                config: &document,
                            };
                            let dimensions = [&Dimension::FormatValidity];
                            let disclosure = Bool(false);
                            let policy = EvaluationPolicy {
                                dimensions: &dimensions,
                                equivalence: &equivalence,
                                inverse_mode: &InverseMode::PrimaryOutputOnly,
                                inverse: None,
                                comparator: None,
                                extractor: &extractor,
                                expected_relation: None,
                                isolation: EvaluationPolicyIsolation::TrustedInProcess,
                                payload_disclosure_required: &disclosure,
                            };
                            let request = Id("site-images-batch");
                            let invocation = Invocation {
                                format: InvocationFormat,
                                request_id: &request,
                                contract_major: InvocationContractMajor,
                                contract_minor: InvocationContractMinor,
                                operation: &operation,
                                inputs: &inputs,
                                resources: &resource_set,
                                expected_outputs: &expected,
                                evaluation: &policy,
                                limits: &limits,
                            };
                            let context = InvocationContext {
                                invocation: &invocation,
                                reader: &reader,
                                cancellation: &NeverCancel,
                            };
                            Ok::<_, Failure>(provider.invoke(&context, &mut sink))
                        })
                    })
                })
            })
        })?;
        observation = serde_json::to_value(&*provider.observation())?;
        Ok(disposition)
    })?;
    Ok(Observed {
        disposition,
        outputs: sink.done,
        diagnostics: sink.diagnostics,
        observation,
    })
}
