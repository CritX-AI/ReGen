// SPDX-License-Identifier: Apache-2.0
use super::{
    ArtifactStorage, BindingStorage, BorrowedReader, CONFIG_SCHEMA, DeclarationStorage,
    DescriptorStorage, ExecutableProvider, InvocationContext, NeverCancel, OperationProvider,
    resource_closure_sha256, root, sha256, with_artifact_views, with_implementation,
};
use regen_build::{
    StagingSink,
    host::{CopyStage, HostRoot, InstallOutcome, NoFault},
};
use regen_core::{ArtifactReader, OutputSink, ReadError, contracts::*};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    process::{Command, Stdio},
};

const ITEM_BYTES: usize = 1 << 20;
const CHILD_COUNT: &str = "REGEN_STREAMING_COPY_COUNT";
type Test<T = (), E = Box<dyn std::error::Error>> = Result<T, E>;

struct Work(PathBuf);
impl Work {
    fn new(label: &str) -> std::io::Result<Self> {
        let path = root().join(format!("stage-{label}-{}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Reader<'a>(BorrowedReader<'a>);
impl ArtifactReader for Reader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> Result<usize, ReadError> {
        let Some(index) = artifact.id.0.strip_prefix("input-") else {
            return self.0.read_at(artifact, offset, buffer);
        };
        let Ok(byte) = index.parse() else {
            return Err(ReadError::UnknownHandle);
        };
        let length = artifact
            .bytes
            .checked_sub(offset)
            .ok_or(ReadError::OutOfBounds)?;
        let count = buffer
            .len()
            .min(usize::try_from(length).unwrap_or(usize::MAX));
        buffer
            .get_mut(..count)
            .ok_or(ReadError::OutOfBounds)?
            .fill(byte);
        Ok(count)
    }
}

struct Fixture {
    inputs: Vec<ArtifactStorage>,
    config: ArtifactStorage,
    resources: Vec<(ArtifactStorage, Vec<u8>)>,
    destinations: Vec<(String, String)>,
}
impl Fixture {
    fn new(count: u8) -> Test<Self> {
        let profile = BindingStorage::new("opaque-conformance", "1.0.0", sha256(super::PROFILE))?;
        let schema =
            BindingStorage::new("urn:regen:fixture:config:1", "1.0.0", sha256(CONFIG_SCHEMA))?;
        let config = ArtifactStorage::capture(
            "config",
            "configuration",
            "application/json",
            schema.clone(),
            b"{}",
        )?;
        let schema_artifact = ArtifactStorage::capture(
            "config-schema",
            "schema",
            "application/json",
            schema.clone(),
            CONFIG_SCHEMA,
        )?;
        let mut resources = vec![(schema_artifact, CONFIG_SCHEMA.to_vec())];
        let mut inputs = Vec::new();
        let mut destinations = Vec::new();
        let mut bytes = vec![0; ITEM_BYTES];
        for n in 0..count {
            bytes.fill(n);
            let input = format!("input-{n}");
            inputs.push(ArtifactStorage::capture(
                &input,
                "input",
                "application/octet-stream",
                profile.clone(),
                &bytes,
            )?);
            let output = format!("result-{n}");
            let declaration = DeclarationStorage::new(
                &output,
                "primary",
                "application/octet-stream",
                profile.clone(),
                ITEM_BYTES as u64,
            )?;
            let encoded = serde_json::to_vec(&declaration)?;
            let metadata = ArtifactStorage::capture(
                &format!("declaration-{n}"),
                "output-declaration",
                "application/json",
                schema.clone(),
                &encoded,
            )?;
            resources.push((metadata, encoded));
            destinations.push((output, format!("assets/{n}.bin")));
        }
        Ok(Self {
            inputs,
            config,
            resources,
            destinations,
        })
    }

    fn invoke(
        &self,
        provider: &ExecutableProvider<'_>,
        stage: &mut CopyStage<'_>,
        limits: &Limits,
    ) -> Test<Disposition> {
        let mut reader = BorrowedReader::default();
        reader.insert(&self.config, b"{}")?;
        for (resource, bytes) in &self.resources {
            reader.insert(resource, bytes)?;
        }
        let reader = Reader(reader);
        let artifacts: Vec<_> = std::iter::once(&self.config)
            .chain(self.resources.iter().map(|(resource, _)| resource))
            .chain(&self.inputs)
            .collect();
        let paths: BTreeMap<_, _> = self
            .destinations
            .iter()
            .zip(&self.inputs)
            .map(|((id, destination), input)| (id.as_str(), (input.id(), destination.as_str())))
            .collect();
        let mut sink = stage.output_sink(&paths, &NeverCancel);
        with_artifact_views(&artifacts, |views| {
            let (config, tail) = views.split_first().ok_or("configuration missing")?;
            let (assets, input) = tail.split_at(self.resources.len());
            let schema = assets.first().ok_or("configuration schema missing")?;
            let document = BoundDocument {
                artifact: config,
                schema: schema.profile,
            };
            let logical: Vec<_> = views.iter().map(|artifact| Path(artifact.id.0)).collect();
            // Config also occurs as a resource, and the schema also occurs as an input.
            let resources: Vec<_> = views
                .iter()
                .zip(&logical)
                .take(1 + assets.len())
                .map(|(artifact, logical_id)| Resource {
                    logical_id,
                    artifact,
                    kind: if artifact.id.0 == schema.id.0 {
                        ResourceKind::Schema
                    } else {
                        ResourceKind::Data
                    },
                    base: None,
                })
                .collect();
            let resource_refs: Vec<_> = resources.iter().collect();
            let mut resources = ResourceSet {
                format: ResourceSetFormat,
                resolution: ResourceSetResolution,
                resources: &resource_refs,
                closure_sha256: config.sha256,
            };
            let digest = resource_closure_sha256(&resources)?;
            let digest = Digest(&digest);
            resources.closure_sha256 = &digest;
            let inputs: Vec<_> = input.iter().chain(std::iter::once(schema)).collect();
            invoke_transform(
                provider, &document, &inputs, &resources, &reader, limits, &mut sink,
            )
        })
    }

    fn install(self, stage: CopyStage<'_>, work: &Work, limits: &Limits) -> Test {
        assert_eq!(stage.bindings().len(), self.inputs.len());
        for ((copy, artifact), (_, destination)) in stage
            .bindings()
            .iter()
            .zip(&self.inputs)
            .zip(&self.destinations)
        {
            assert_eq!(copy.resource, artifact.id());
            assert_eq!(&copy.destination, destination);
            assert_eq!(copy.length, artifact.len());
            assert_eq!(copy.sha256, artifact.digest());
        }
        let empty = StagingSink::new(&[], limits)?.finish("streaming-copy-fixture")?;
        assert_eq!(
            stage
                .install(&empty, &[], &[], &NeverCancel, &NoFault)?
                .outcome,
            InstallOutcome::New
        );
        for (index, (_, destination)) in self.destinations.iter().enumerate() {
            let bytes = fs::read(work.0.join("out").join(destination))?;
            assert_eq!(bytes.len(), ITEM_BYTES);
            assert!(
                bytes.iter().all(|byte| usize::from(*byte) == index),
                "changed copy: {destination}"
            );
        }
        Ok(())
    }
}

fn invoke_transform(
    provider: &ExecutableProvider<'_>,
    document: &BoundDocument<'_>,
    inputs: &[&ArtifactRef<'_>],
    resources: &ResourceSet<'_>,
    reader: &dyn ArtifactReader,
    limits: &Limits,
    sink: &mut dyn OutputSink,
) -> Test<Disposition> {
    let profile = inputs.first().ok_or("fixture input missing")?.profile;
    with_implementation(&provider.identity(), |implementation| {
        let operation = OperationBinding {
            implementation,
            operation: &Operation::Transform,
            profile,
            config: document,
        };
        let equivalence = equivalence(profile);
        let policy = EvaluationPolicy {
            dimensions: &[&Dimension::FormatValidity],
            equivalence: &equivalence,
            inverse_mode: &InverseMode::PrimaryOutputOnly,
            inverse: None,
            comparator: None,
            extractor: &operation,
            expected_relation: None,
            isolation: EvaluationPolicyIsolation::TrustedInProcess,
            payload_disclosure_required: &Bool(false),
        };
        let media = MediaProfile {
            media_type: "application/octet-stream",
            profile,
        };
        let count = inputs
            .iter()
            .filter(|input| input.role.0 == "input")
            .count() as u64;
        let expected = ExpectedOutput {
            role: &Id("primary"),
            kind: ExpectedOutputKind::PrimaryRequired,
            minimum: count,
            maximum: count,
            media_profiles: &[&media],
        };
        let invocation = Invocation {
            format: InvocationFormat,
            request_id: &Id("streaming-copy-fixture"),
            contract_major: InvocationContractMajor,
            contract_minor: InvocationContractMinor,
            operation: &operation,
            inputs,
            resources,
            expected_outputs: &[&expected],
            evaluation: &policy,
            limits,
        };
        Ok(provider.invoke(
            &InvocationContext {
                invocation: &invocation,
                reader,
                cancellation: &NeverCancel,
            },
            sink,
        ))
    })
}

fn equivalence<'a>(profile: &'a Binding<'a>) -> EquivalencePolicy<'a> {
    EquivalencePolicy {
        id: profile,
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
    }
}

fn run(mode: &str, count: u8, open_streams: u64, expected: Disposition) -> Test<(u64, u64)> {
    let limits = Limits {
        open_streams,
        frame_bytes: 65_536,
        credit_bytes: 65_536,
        wall_ms: 60_000,
        ..Limits::bounded()
    };
    let work = Work::new(mode)?;
    let host = HostRoot::authorize(&work.0)?;
    let mut stage = host.stage_copies("out", &Limits::bounded())?;
    let registration = fs::read(root().join(format!("{mode}.registration.json")))?;
    let descriptor = fs::read(root().join(format!("{mode}.descriptor.json")))?;
    let storage = DescriptorStorage::from_json(&descriptor, &limits)?;
    let fixture = Fixture::new(count)?;
    storage.with_view(|view| {
        let provider = ExecutableProvider::new(view, &registration, &descriptor, &limits)?;
        let disposition = fixture.invoke(&provider, &mut stage, &limits)?;
        let process = provider.observation();
        assert_eq!(
            disposition,
            expected,
            "{mode}: {:?}",
            process
                .as_ref()
                .map(|o| (&o.failure_message, &o.stderr_utf8_lossy))
        );
        if expected == Disposition::LimitExceeded {
            assert!(process.is_none(), "one-slot streaming operation launched");
            assert!(provider.transport_observation().is_none());
        } else if expected == Disposition::Completed {
            let observation = process.as_ref().ok_or("process observation missing")?;
            let provider = number(&observation.stderr_utf8_lossy, "fixture:peak-rss-kib:")?;
            let host = number(&fs::read_to_string("/proc/self/status")?, "VmHWM:")?;
            fixture.install(stage, &work, &Limits::bounded())?;
            return Ok((host, provider));
        } else {
            let observation = process.as_ref().ok_or("process observation missing")?;
            if expected == Disposition::ProtocolError {
                assert_eq!(
                    observation.failure_message.as_deref(),
                    Some("nonstreaming operation produced early output")
                );
            } else {
                assert_eq!(observation.exit_code, Some(1));
                assert!(observation.input_bytes_sent > limits.frame_bytes);
            }
        }
        assert_eq!(stage.bindings(), &[]);
        assert_eq!(
            fs::read_dir(work.0.join(".regen-stage-out.copies"))?.count(),
            1,
            "partial output survived"
        );
        Ok((0, 0))
    })
}

fn number(log: &str, prefix: &str) -> Test<u64> {
    Ok(log
        .lines()
        .find_map(|line| line.strip_prefix(prefix))
        .and_then(|line| line.split_whitespace().next())
        .ok_or("peak RSS missing")?
        .parse()?)
}

#[test]
#[ignore = "requires explicit parent fixture preparation and native supervision"]
fn streaming_copy_reserves_output_capacity_and_bounds_memory() -> Test {
    if let Ok(count) = std::env::var(CHILD_COUNT) {
        let (host, provider) = run("streaming-copy", count.parse()?, 2, Disposition::Completed)?;
        println!("\npeak-rss-host: {host}\npeak-rss-provider: {provider}");
        return Ok(());
    }
    let measure = |count: u8| -> Test<(u64, u64)> {
        let output = Command::new(std::env::current_exe()?)
            .args([
                "--ignored",
                "--exact",
                "streaming::streaming_copy_reserves_output_capacity_and_bounds_memory",
                "--nocapture",
            ])
            .env(CHILD_COUNT, count.to_string())
            .stdin(Stdio::null())
            .output()?;
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{log}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok((
            number(&log, "peak-rss-host:")?,
            number(&log, "peak-rss-provider:")?,
        ))
    };
    let (host_one, provider_one) = measure(1)?;
    let (host_many, provider_many) = measure(50)?;
    eprintln!(
        "peak RSS KiB, 1 vs 50 MiB: host {host_one} -> {host_many}, provider {provider_one} -> {provider_many}"
    );
    // Allow room for the larger INVOKE/inventory, not retention of 49 MiB of payload.
    assert!(host_many <= host_one + 8192);
    assert!(provider_many <= provider_one + 8192);
    Ok(())
}

#[test]
#[ignore = "requires explicit parent fixture preparation and native supervision"]
fn streaming_copy_refuses_impossible_duplex_and_discards_aborted_output() -> Test {
    run("streaming-copy", 1, 1, Disposition::LimitExceeded)?;
    run("nonstreaming-output", 1, 1, Disposition::ProtocolError)?;
    run("streaming-abort", 1, 2, Disposition::ProviderError)?;
    Ok(())
}
