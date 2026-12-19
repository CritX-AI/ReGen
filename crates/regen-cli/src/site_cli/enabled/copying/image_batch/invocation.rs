// SPDX-License-Identifier: Apache-2.0
use super::{Input, RECIPE_FORMAT, RECIPE_SCHEMA, RECORD, encode, variant_id};
use regen_build::{
    OUTPUT_DECLARATION_ROLE,
    executable::ExecutableProvider,
    host::{CopyStage, HostRoot},
    resource_closure_sha256,
};
use regen_core::{
    ArtifactReader, ArtifactStorage, BindingStorage, BorrowedReader, Cancellation, CommonContract,
    Error, InvocationContext, OutputSink, ReadError, Result, SinkError, StreamHandle, contracts::*,
    with_artifact_views,
};
use regen_render::site::ImageRecipe;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path as FsPath,
};

pub(super) struct Plan<'a> {
    pub(super) recipe: &'a ImageRecipe,
    pub(super) widths: &'a [u32],
    pub(super) limits: Limits,
    output: &'a Value,
    jpeg: &'a MediaProfile<'a>,
    png: &'a MediaProfile<'a>,
    variant: &'a MediaProfile<'a>,
    record: &'a MediaProfile<'a>,
    schema: &'a Binding<'a>,
    common: BindingStorage,
}

pub(super) struct Batch<'a> {
    pub(super) inputs: &'a [Input],
    pub(super) recipe: Vec<u8>,
    declarations: Vec<Declaration>,
}

struct Declaration {
    id: String,
    destination: Option<String>,
    bytes: Vec<u8>,
}

impl Plan<'_> {
    fn recipe_bytes(&self, inputs: &[Input]) -> Result<Vec<u8>> {
        let originals: Vec<_> = inputs.iter().map(|input| input.name.as_str()).collect();
        encode(
            &json!({"format": RECIPE_FORMAT, "name": self.recipe.name, "originals": originals,
            "widths": self.widths, "output": self.output, "on_failure": "refuse_original"}),
        )
    }

    fn record_maximum(&self) -> u64 {
        self.limits
            .report_bytes
            .min(self.limits.stream_bytes)
            .min(self.limits.output_bytes)
    }

    fn count_overflow(&self, originals: u64) -> Option<(&'static str, u64, u64)> {
        let variants = originals * self.widths.len() as u64;
        let streams = originals + 2 * variants + 4;
        [
            ("recipe originals", originals, 1024),
            ("artifacts", originals + 1, self.limits.artifacts),
            ("diagnostics", originals, self.limits.diagnostics),
            ("resources", variants + 2, self.limits.resources),
            ("outputs", variants + 1, self.limits.outputs),
            ("streams", streams, self.limits.streams),
            ("minimum frames", 5 + 2 * streams, self.limits.frames),
        ]
        .into_iter()
        .find(|&(_, observed, admitted)| observed > admitted)
    }
}

impl<'a> Plan<'a> {
    pub(super) fn new(
        recipe: &'a ImageRecipe,
        widths: &'a [u32],
        output: &'a Value,
        operation: &'a OperationDescriptor<'a>,
        contract: CommonContract,
        limits: Limits,
    ) -> Result<Self> {
        let media = |profiles: &[&'a MediaProfile<'a>], media: &str| {
            profiles
                .iter()
                .copied()
                .find(|item| item.media_type == media)
                .ok_or_else(|| Error::missing(format!("image helper did not register {media}")))
        };
        if limits.open_streams < 2 {
            return Err(Error::limit(format!(
                "site image streaming open streams: required 2, admitted {}; use a helper allowing at least two open streams",
                limits.open_streams
            )));
        }
        Ok(Self {
            recipe,
            widths,
            output,
            limits,
            jpeg: media(operation.inputs, "image/jpeg")?,
            png: media(operation.inputs, "image/png")?,
            variant: media(operation.outputs, recipe.output.media_type())?,
            record: media(operation.outputs, "application/json")?,
            schema: operation.config_schema,
            common: contract.binding()?,
        })
    }

    pub(super) fn batch<'b>(
        &self,
        inputs: &'b [Input],
        cancel: &dyn Cancellation,
    ) -> Result<Batch<'b>> {
        let record = Declaration::new(RECORD.into(), None, self.record, self.record_maximum())?;
        let metadata_max = self
            .limits
            .stream_bytes
            .min(self.limits.control_bytes)
            .min(self.limits.memory_bytes / 128);
        let mut config_bytes = self.recipe_bytes(&[])?.len() as u64;
        let mut total = config_bytes;
        for bytes in [RECIPE_SCHEMA.len() as u64, record.bytes.len() as u64] {
            if bytes > metadata_max {
                return Err(Error::limit(format!(
                    "site image batch metadata bytes: observed {bytes}, allowed {metadata_max}"
                )));
            }
            total += bytes;
        }
        let mut declarations = vec![record];
        let mut count = 0;
        for (index, input) in inputs.iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(Error::new(
                    Disposition::Cancelled,
                    "cancelled",
                    "cancelled while preparing image inputs",
                ));
            }
            if let Some((what, observed, admitted)) = self.count_overflow(index as u64 + 1) {
                if count == 0 {
                    return Err(Error::limit(format!(
                        "{}: image batch {what}: observed {observed}, admitted {admitted}; reduce recipe widths or use a helper that admits the batch",
                        input.name
                    )));
                }
                break;
            }
            if input.length > self.limits.stream_bytes {
                return Err(Error::limit(format!(
                    "{}: image input stream_bytes: observed {}, allowed {}; reduce the original file size",
                    input.name, input.length, self.limits.stream_bytes
                )));
            }
            // Appending a JSON name replaces no bytes in the empty array and otherwise adds a comma.
            let name_bytes = encode(&input.name)?.len() as u64 + u64::from(index != 0);
            let candidate_start = declarations.len();
            let mut observed = total + input.length + name_bytes;
            for &width in self.widths {
                let slot = Declaration::new(
                    variant_id(index, width),
                    Some(self.recipe.destination(&input.name, width)),
                    self.variant,
                    self.limits.stream_bytes.min(self.limits.output_bytes),
                )?;
                observed += slot.bytes.len() as u64;
                declarations.push(slot);
            }
            let reason = if observed > self.limits.input_resource_bytes {
                Some((
                    "input_resource_bytes",
                    observed,
                    self.limits.input_resource_bytes,
                ))
            } else if config_bytes + name_bytes > metadata_max {
                Some((
                    "recipe metadata bytes",
                    config_bytes + name_bytes,
                    metadata_max,
                ))
            } else {
                None
            };
            if let Some((limit, observed, allowed)) = reason {
                if count == 0 {
                    return Err(Error::limit(format!(
                        "{}: image batch {limit}: observed {observed}, allowed {allowed}; reduce the original file size or recipe width count",
                        input.name
                    )));
                }
                declarations.truncate(candidate_start);
                break;
            }
            total = observed;
            config_bytes += name_bytes;
            count += 1;
        }
        let (inputs, _) = inputs.split_at(count);
        Ok(Batch {
            recipe: self.recipe_bytes(inputs)?,
            inputs,
            declarations,
        })
    }
}

impl Declaration {
    fn new(
        id: String,
        destination: Option<String>,
        media: &MediaProfile<'_>,
        maximum: u64,
    ) -> Result<Self> {
        let (role, kind) = if destination.is_some() {
            ("variant", OutputDeclarationKind::PrimaryOptional)
        } else {
            (RECORD, OutputDeclarationKind::PrimaryRequired)
        };
        let bytes = encode(&OutputDeclaration {
            id: &Id(&id),
            role: &Id(role),
            media_type: media.media_type,
            profile: media.profile,
            kind,
            maximum_bytes: maximum,
        })?;
        Ok(Self {
            id,
            destination,
            bytes,
        })
    }
}

impl Batch<'_> {
    pub(super) fn invoke(
        &self,
        provider: &ExecutableProvider<'_>,
        plan: &Plan<'_>,
        root: &HostRoot,
        stage: &mut CopyStage<'_>,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let files = self
            .inputs
            .iter()
            .enumerate()
            .map(|(index, input)| Source::open(root, index, input, plan))
            .collect::<Result<Vec<_>>>()?;
        let schema = binding(plan.schema)?;
        let config = ArtifactStorage::capture(
            "recipe",
            "configuration",
            "application/json",
            schema.clone(),
            &self.recipe,
        )?;
        let recipe_schema = ArtifactStorage::capture(
            "recipe-schema",
            "schema",
            "application/json",
            schema,
            RECIPE_SCHEMA,
        )?;
        let resources = self
            .declarations
            .iter()
            .enumerate()
            .map(|(index, output)| {
                ArtifactStorage::capture(
                    &format!("declaration-{index}"),
                    OUTPUT_DECLARATION_ROLE,
                    "application/json",
                    plan.common.clone(),
                    &output.bytes,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let mut inline = BorrowedReader::default();
        inline.insert(&config, &self.recipe)?;
        inline.insert(&recipe_schema, RECIPE_SCHEMA)?;
        for (artifact, output) in resources.iter().zip(&self.declarations) {
            inline.insert(artifact, &output.bytes)?;
        }
        let metadata: Vec<_> = files
            .iter()
            .map(|source| &source.artifact)
            .chain([&config, &recipe_schema])
            .chain(&resources)
            .collect();
        let reader = Reader {
            root,
            active: RefCell::new(None),
            files: &files,
            inline,
        };
        let paths = self
            .declarations
            .iter()
            .filter_map(|item| {
                let dest = item.destination.as_deref()?;
                Some((item.id.as_str(), (dest, dest)))
            })
            .collect();
        let mut sink = RecordSink {
            variants: stage.output_sink(&paths, cancel),
            record: Vec::new(),
            started: false,
            ended: false,
            maximum: plan.record_maximum(),
        };
        with_artifact_views(&metadata, |views| {
            let (inputs, suffix) = views.split_at(files.len());
            dispatch(provider, plan, inputs, suffix, &reader, &mut sink, cancel)
        })?;
        if !sink.ended {
            return Err(super::record::invalid(
                "the required record stream did not finish",
            ));
        }
        Ok(sink.record)
    }
}

fn binding(view: &Binding<'_>) -> Result<BindingStorage> {
    BindingStorage::new(view.id.0, view.version.0, view.sha256.0)
}

struct Source<'a> {
    artifact: ArtifactStorage,
    path: &'a FsPath,
    modified: Option<std::time::SystemTime>,
}

impl<'a> Source<'a> {
    fn open(root: &HostRoot, index: usize, input: &'a Input, plan: &Plan<'_>) -> Result<Self> {
        let io = |error: std::io::Error| {
            Error::invalid("site_images_input", format!("{}: {error}", input.name))
        };
        let mut file = root.open_regular_no_follow(FsPath::new(&input.source))?;
        let observed = file.metadata().map_err(io)?;
        if observed.len() != input.length {
            return Err(Error::invalid(
                "site_images_input",
                format!("{}: original length changed before streaming", input.name),
            ));
        }
        let mut prefix = [0; 8];
        let count = usize::try_from(observed.len().min(prefix.len() as u64)).unwrap_or_default();
        let bytes = prefix.split_at_mut(count).0;
        file.read_exact(bytes).map_err(io)?;
        let media = if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            || (!bytes.starts_with(b"\xff\xd8")
                && input
                    .name
                    .rsplit_once('.')
                    .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("png")))
        {
            plan.png
        } else {
            plan.jpeg
        };
        let artifact = ArtifactStorage::from_view(&ArtifactRef {
            id: &Id(&format!("original-{index}")),
            role: &Id("original"),
            media_type: media.media_type,
            profile: media.profile,
            bytes: input.length,
            sha256: &Digest(&input.sha256),
            display_name: None,
        })?;
        Ok(Self {
            artifact,
            path: FsPath::new(&input.source),
            modified: observed.modified().ok(),
        })
    }
}

struct Reader<'a> {
    root: &'a HostRoot,
    // The helper credits one original at a time. Do not retain a descriptor
    // per original just because its stream has been declared.
    active: RefCell<Option<(usize, File)>>,
    files: &'a [Source<'a>],
    inline: BorrowedReader<'a>,
}

impl ArtifactReader for Reader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let Some(index) = artifact.id.0.strip_prefix("original-") else {
            return self.inline.read_at(artifact, offset, buffer);
        };
        let index = index
            .parse::<usize>()
            .map_err(|_error| ReadError::UnknownHandle)?;
        let source = self.files.get(index).ok_or(ReadError::UnknownHandle)?;
        if !source.artifact.matches(artifact) {
            return Err(ReadError::ChangedBytes);
        }
        let remaining = artifact
            .bytes
            .checked_sub(offset)
            .ok_or(ReadError::OutOfBounds)?;
        let count = buffer
            .len()
            .min(usize::try_from(remaining).unwrap_or(usize::MAX));
        let mut active = self.active.borrow_mut();
        if active.as_ref().is_none_or(|(id, _)| *id != index) {
            // Drop the previous original before opening its replacement.
            *active = None;
            *active = Some((
                index,
                self.root
                    .open_regular_no_follow(source.path)
                    .map_err(|_error| ReadError::Unavailable)?,
            ));
        }
        let (_, file) = active.as_mut().ok_or(ReadError::Unavailable)?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|_error| ReadError::Unavailable)?;
        let bytes = file
            .read(buffer.split_at_mut(count).0)
            .map_err(|_error| ReadError::Unavailable)?;
        let observed = file.metadata().map_err(|_error| ReadError::Unavailable)?;
        if observed.len() != artifact.bytes || observed.modified().ok() != source.modified {
            return Err(ReadError::ChangedBytes);
        }
        Ok(bytes)
    }
}

fn dispatch(
    provider: &ExecutableProvider<'_>,
    plan: &Plan<'_>,
    inputs: &[ArtifactRef<'_>],
    controls: &[ArtifactRef<'_>],
    reader: &dyn ArtifactReader,
    sink: &mut dyn OutputSink,
    cancel: &dyn Cancellation,
) -> Result<()> {
    let (config, resources) = controls
        .split_first()
        .ok_or_else(|| Error::missing("image configuration artifact"))?;
    let input_refs: Vec<_> = inputs.iter().collect();
    let logical: Vec<_> = resources.iter().map(|item| Path(item.id.0)).collect();
    let resources: Vec<_> = resources
        .iter()
        .zip(&logical)
        .map(|(artifact, logical_id)| Resource {
            logical_id,
            artifact,
            kind: if artifact.role.0 == "schema" {
                ResourceKind::Schema
            } else {
                ResourceKind::Data
            },
            base: None,
        })
        .collect();
    let resource_refs: Vec<_> = resources.iter().collect();
    let mut resource_set = ResourceSet {
        format: ResourceSetFormat,
        resolution: ResourceSetResolution,
        resources: &resource_refs,
        closure_sha256: &Digest(""),
    };
    let closure = resource_closure_sha256(&resource_set)?;
    let digest = Digest(&closure);
    resource_set.closure_sha256 = &digest;
    let identity = provider.identity();
    let implementation = Implementation {
        adapter_id: &Id(identity.adapter_id),
        version: &Version(identity.version),
        package_sha256: &Digest(identity.package.sha256()),
        descriptor_sha256: &Digest(&regen_core::sha256(identity.descriptor)),
        runtime_closure: &ByteBinding {
            sha256: &Digest(&regen_core::sha256(identity.runtime_closure)),
            bytes: identity.runtime_closure.len() as u64,
        },
    };
    let document = BoundDocument {
        artifact: config,
        schema: plan.schema,
    };
    let operation = OperationBinding {
        implementation: &implementation,
        operation: &Operation::Transform,
        profile: plan.jpeg.profile,
        config: &document,
    };
    let extractor = OperationBinding {
        implementation: &implementation,
        operation: &Operation::Parse,
        profile: plan.variant.profile,
        config: &document,
    };
    let variant = ExpectedOutput {
        role: &Id("variant"),
        kind: ExpectedOutputKind::PrimaryOptional,
        minimum: 0,
        maximum: (inputs.len() * plan.widths.len()) as u64,
        media_profiles: &[plan.variant],
    };
    let record = ExpectedOutput {
        role: &Id(RECORD),
        kind: ExpectedOutputKind::PrimaryRequired,
        minimum: 1,
        maximum: 1,
        media_profiles: &[plan.record],
    };
    let equivalence = EquivalencePolicy {
        id: plan.schema,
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
    let policy = EvaluationPolicy {
        dimensions: &[&Dimension::FormatValidity],
        equivalence: &equivalence,
        inverse_mode: &InverseMode::PrimaryOutputOnly,
        inverse: None,
        comparator: None,
        extractor: &extractor,
        expected_relation: None,
        isolation: if regen_build::executable::ISOLATION_ENFORCED {
            EvaluationPolicyIsolation::ConfinedProcess
        } else {
            EvaluationPolicyIsolation::TrustedInProcess
        },
        payload_disclosure_required: &Bool(false),
    };
    let invocation = Invocation {
        format: InvocationFormat,
        request_id: &Id("site-images-batch"),
        contract_major: InvocationContractMajor::new(provider.contract()),
        contract_minor: InvocationContractMinor,
        operation: &operation,
        inputs: &input_refs,
        resources: &resource_set,
        expected_outputs: &[&variant, &record],
        evaluation: &policy,
        limits: &plan.limits,
    };
    let disposition = provider.invoke_checked(
        &InvocationContext {
            invocation: &invocation,
            reader,
            cancellation: cancel,
        },
        sink,
    )?;
    if disposition == Disposition::Completed {
        return Ok(());
    }
    let observation = provider.observation();
    let detail = observation
        .as_ref()
        .and_then(|seen| {
            seen.failure_message
                .as_deref()
                .or_else(|| seen.provider_diagnostics.first()?.get("message")?.as_str())
        })
        .unwrap_or("the helper did not complete its image batch");
    Err(Error::new(
        disposition,
        "site_images_batch",
        format!("regen-site-images: {detail}"),
    ))
}

struct RecordSink<S> {
    variants: S,
    record: Vec<u8>,
    started: bool,
    ended: bool,
    maximum: u64,
}

const RECORD_HANDLE: StreamHandle = StreamHandle(u32::MAX);

impl<S: OutputSink> OutputSink for RecordSink<S> {
    fn begin(
        &mut self,
        declaration: &OutputDeclaration<'_>,
    ) -> std::result::Result<StreamHandle, SinkError> {
        if declaration.id.0 != RECORD {
            return self.variants.begin(declaration);
        }
        if self.started {
            return Err(SinkError::DuplicateId);
        }
        self.started = true;
        Ok(RECORD_HANDLE)
    }

    fn write(&mut self, stream: StreamHandle, bytes: &[u8]) -> std::result::Result<(), SinkError> {
        if stream != RECORD_HANDLE {
            return self.variants.write(stream, bytes);
        }
        if !self.started || self.ended {
            return Err(SinkError::InvalidState);
        }
        if self.record.len() as u64 + bytes.len() as u64 > self.maximum {
            return Err(SinkError::LimitExceeded);
        }
        self.record.extend_from_slice(bytes);
        Ok(())
    }

    fn end(&mut self, stream: StreamHandle) -> std::result::Result<(), SinkError> {
        if stream != RECORD_HANDLE {
            return self.variants.end(stream);
        }
        if !self.started || self.ended {
            return Err(SinkError::InvalidState);
        }
        self.ended = true;
        Ok(())
    }

    fn diagnostic(&mut self, diagnostic: &Diagnostic<'_>) -> std::result::Result<(), SinkError> {
        self.variants.diagnostic(diagnostic)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    type Fallible<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    #[test]
    fn reader_releases_original_when_the_next_open_fails() -> Fallible {
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        let dir = std::env::temp_dir().join(format!("regen-handoff-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let fixture = Fixture(dir);
        let root = HostRoot::authorize(&fixture.0)?;
        let profile = CommonContract::V1.binding()?;
        let original = |id, name: &'static str, bytes: &[u8]| -> Fallible<Source<'static>> {
            let path = FsPath::new(name);
            let file = fixture.0.join(path);
            fs::write(&file, bytes)?;
            Ok(Source {
                artifact: ArtifactStorage::capture(
                    id,
                    "original",
                    "image/jpeg",
                    profile.clone(),
                    bytes,
                )?,
                path,
                modified: fs::metadata(file)?.modified().ok(),
            })
        };
        let first = original("original-0", "first.jpg", b"first")?;
        let second = original("original-1", "second.jpg", b"second")?;
        let files = [first, second];
        let reader = Reader {
            root: &root,
            active: RefCell::new(None),
            files: &files,
            inline: BorrowedReader::default(),
        };
        let [first, second] = &files;
        let mut bytes = [0; 5];
        assert!(matches!(
            first
                .artifact
                .with_view(|a| reader.read_at(a, 0, &mut bytes)),
            Ok(5)
        ));
        assert_eq!(&bytes, b"first");
        assert!(matches!(
            second
                .artifact
                .with_view(|a| reader.read_at(a, 1, &mut bytes)),
            Ok(5)
        ));
        assert_eq!(&bytes, b"econd");

        fs::remove_file(fixture.0.join(first.path))?;
        assert!(matches!(
            first
                .artifact
                .with_view(|a| reader.read_at(a, 0, &mut bytes)),
            Err(ReadError::Unavailable)
        ));
        assert!(reader.active.borrow().is_none());
        Ok(())
    }
}
