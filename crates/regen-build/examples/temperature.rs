// SPDX-License-Identifier: Apache-2.0
//! `cargo run --offline --locked -p regen-build --example temperature`
//! Add `-- --stdin` to read one three-byte record instead of the example input.
//! Replace the profile, codec and independent examples together. The host chooses
//! the operation and media types; the packet cannot select code or a destination.
use regen_build::{Evaluation, ExecutionIdentity, ProviderRegistry};
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, Cancellation, CommonContract, Error,
    InvocationContext, NeverCancel, OperationProvider, OutputSink, ReadError, Result, SinkError,
    contracts::{
        AdapterDescriptor, AdapterDescriptorContractMajor, AdapterDescriptorFormat,
        AdapterDescriptorMinorMax, AdapterDescriptorMinorMin, ArtifactPort, Bool, BoundDocument,
        BuildNode, BuildNodeKind, BuildPlan, BuildPlanFormat, ByteBinding, Digest, Dimension,
        Disposition, EquivalencePolicy, EquivalencePolicyAbsence, EquivalencePolicyDatetime,
        EquivalencePolicyMultiplicity, EquivalencePolicyNan, EquivalencePolicyNegativeZero,
        EquivalencePolicyNumber, EquivalencePolicyObjectOrder, EquivalencePolicyRecordOrder,
        EquivalencePolicyTrivia, EquivalencePolicyUnicode, EvaluationPolicy,
        EvaluationPolicyIsolation, ExpectedOutput, ExpectedOutputKind, Id, Implementation,
        InstallDestination, InverseMode, Limits, MediaProfile, Operation, OperationBinding,
        OperationDescriptor, OperationDescriptorDeterminism, OutputDeclaration,
        OutputDeclarationKind, Path, Resource, ResourceKind, ResourceSet, ResourceSetFormat,
        ResourceSetResolution, Version,
    },
    sha256, with_artifact_views,
};
use std::io::{self, Read, Write};

const PACKET: &str = "application/x-temperature";
const LINE: &str = "text/plain";
const PROFILE: &[u8] =
    b"Temperature/1: ASCII T then one little-endian i16 in hundredths of a degree C. \
    Text: the same integer in minimal decimal ASCII followed by LF. Both configs are empty.";
const MAX_LINE: usize = 7; // -32768 and LF

fn decode(packet: &[u8]) -> Result<i16, Disposition> {
    let [b'T', low, high] = packet else {
        return Err(Disposition::InvalidInput);
    };
    Ok(i16::from_le_bytes([*low, *high]))
}

fn validate_line(bytes: &[u8]) -> Result<(), Disposition> {
    let token = str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.strip_suffix('\n'))
        .ok_or(Disposition::InvalidInput)?;
    if token != "0" && (token.starts_with(['+', '0']) || token.starts_with("-0")) {
        return Err(Disposition::InvalidInput);
    }
    token
        .parse::<i16>()
        .map(|_| ())
        .map_err(|_not_an_i16| Disposition::InvalidInput)
}

struct Temperature<'a> {
    descriptor: AdapterDescriptor<'a>,
    output: OutputDeclaration<'a>,
}

impl OperationProvider for Temperature<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        &self.descriptor
    }

    fn invoke(&self, cx: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        match self.execute(cx, sink) {
            Ok(()) => Disposition::Completed,
            Err(disposition) => disposition,
        }
    }
}

impl Temperature<'_> {
    fn execute(
        &self,
        cx: &InvocationContext<'_>,
        sink: &mut dyn OutputSink,
    ) -> Result<(), Disposition> {
        let [source] = cx.invocation.inputs else {
            return Err(Disposition::InvalidInput);
        };
        let binding = cx.invocation.operation;
        if binding.config.artifact.bytes != 0
            || (*binding.operation == Operation::Parse
                && cx
                    .invocation
                    .expected_outputs
                    .iter()
                    .any(|e| e.maximum != 0))
        {
            return Err(Disposition::Unsupported);
        }
        if cx.cancellation.is_cancelled() {
            return Err(Disposition::Cancelled);
        }
        let mut buffer = [0; MAX_LINE];
        let size =
            usize::try_from(source.bytes).map_err(|_too_large| Disposition::LimitExceeded)?;
        let bytes = buffer.get_mut(..size).ok_or(Disposition::LimitExceeded)?;
        match cx.reader.read_at(source, 0, bytes) {
            Ok(n) if n == size => {}
            Err(ReadError::Cancelled) => return Err(Disposition::Cancelled),
            Err(ReadError::LimitExceeded) => return Err(Disposition::LimitExceeded),
            _ => return Err(Disposition::DependencyIncomplete),
        }
        match (binding.operation, source.media_type) {
            (Operation::Parse, PACKET) => decode(bytes).map(|_| ()),
            (Operation::Parse, LINE) => validate_line(bytes),
            (Operation::Transform, PACKET) => {
                let reading = decode(bytes)?;
                let mut free = buffer.as_mut_slice();
                writeln!(free, "{reading}").map_err(|_| Disposition::LimitExceeded)?;
                let used = MAX_LINE - free.len();
                let line = buffer.get(..used).ok_or(Disposition::ProviderError)?;
                if cx.cancellation.is_cancelled() {
                    return Err(Disposition::Cancelled);
                }
                let stream = sink.begin(&self.output).map_err(sink_failure)?;
                sink.write(stream, line).map_err(sink_failure)?;
                sink.end(stream).map_err(sink_failure)
            }
            _ => Err(Disposition::Unsupported),
        }
    }
}

fn sink_failure(error: SinkError) -> Disposition {
    match error {
        SinkError::Cancelled => Disposition::Cancelled,
        SinkError::LimitExceeded => Disposition::LimitExceeded,
        SinkError::IoUncertain => Disposition::ProviderError,
        _ => Disposition::ProtocolError,
    }
}

// The remaining code is the trusted host. Bind the actual package and the exact
// declaration shared by the provider and the plan. No files are installed.
fn convert(packet: &[u8], cancel: &dyn Cancellation) -> Result<Evaluation> {
    if packet.len() > 3 {
        return Err(Error::limit(format!(
            "packet: observed {} bytes, maximum 3; supply one T record",
            packet.len()
        )));
    }
    let limits = Limits::bounded();
    let package = regen_build::host::observe_running_package(limits.stream_bytes)?;
    let profile = BindingStorage::new("temperature", "1.0.0", sha256(PROFILE))?;
    let parser = ArtifactStorage::capture("parser", "parser-configuration", LINE, profile, b"")?;
    parser.with_view(|config| {
        let profile = config.profile;
        let [input, output] = [PACKET, LINE].map(|media_type| MediaProfile {
            media_type,
            profile,
        });
        let transform = OperationDescriptor {
            operation: &Operation::Transform,
            inputs: &[&input],
            outputs: &[&output],
            config_schema: profile,
            result_schema: profile,
            determinism: OperationDescriptorDeterminism::PureDeterministic,
            inverse_relations: &[],
            limits: &limits,
            required_capabilities: &[],
            streaming: &Bool(false),
        };
        let parse = OperationDescriptor {
            operation: &Operation::Parse,
            inputs: &[&input, &output],
            outputs: &[&input, &output],
            ..transform
        };
        let provider = Temperature {
            descriptor: AdapterDescriptor {
                format: AdapterDescriptorFormat,
                id: &Id("temperature-reader"),
                version: &Version("1.0.0"),
                package_sha256: &Digest(package.sha256()),
                contract_major: AdapterDescriptorContractMajor,
                minor_min: AdapterDescriptorMinorMin,
                minor_max: AdapterDescriptorMinorMax,
                operations: &[&transform, &parse],
                license_expression: "Apache-2.0",
                notices: &[],
                dependencies: &[],
                targets: &[&Id("compiled-pure")],
            },
            output: OutputDeclaration {
                id: &Id("reading"),
                role: &Id("primary"),
                media_type: LINE,
                profile,
                kind: OutputDeclarationKind::PrimaryRequired,
                maximum_bytes: MAX_LINE as u64,
            },
        };
        let descriptor = provider.descriptor();
        let identity = ExecutionIdentity {
            adapter_id: descriptor.id.0,
            version: descriptor.version.0,
            package: &package,
            descriptor: &regen_build::descriptor_json(descriptor, limits.control_bytes)?,
            runtime_closure:
                b"compiled in process; no external resources; runtime custody unverified",
        };
        let implementation = Implementation {
            adapter_id: descriptor.id,
            version: descriptor.version,
            package_sha256: descriptor.package_sha256,
            descriptor_sha256: &Digest(&sha256(identity.descriptor)),
            runtime_closure: &ByteBinding {
                sha256: &Digest(&sha256(identity.runtime_closure)),
                bytes: identity.runtime_closure.len() as u64,
            },
        };
        let parser_config = BoundDocument {
            artifact: config,
            schema: profile,
        };
        with_validity(&implementation, &parser_config, |policy| {
            let mut registry = ProviderRegistry::default();
            registry.register(None, &provider, &identity, &limits)?;
            registry.bind_node("convert", policy, &limits)?;
            evaluate_packet(
                packet,
                &parser,
                &provider.output,
                policy,
                &registry,
                &limits,
                cancel,
            )
        })
    })
}

// One explicit Parse binding covers both media under this single profile.
// Format validity alone cannot establish that the numeric value survived.
fn with_validity<T>(
    implementation: &Implementation<'_>,
    config: &BoundDocument<'_>,
    run: impl FnOnce(&EvaluationPolicy<'_>) -> T,
) -> T {
    let validator = OperationBinding {
        implementation,
        operation: &Operation::Parse,
        profile: config.artifact.profile,
        config,
    };
    let equivalence = EquivalencePolicy {
        id: validator.profile,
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
    run(&EvaluationPolicy {
        dimensions: &[&Dimension::FormatValidity],
        equivalence: &equivalence,
        inverse_mode: &InverseMode::PrimaryOutputOnly,
        inverse: None,
        comparator: None,
        extractor: &validator,
        expected_relation: None,
        isolation: EvaluationPolicyIsolation::TrustedInProcess,
        payload_disclosure_required: &Bool(false),
    })
}

fn evaluate_packet(
    packet: &[u8],
    parser: &ArtifactStorage,
    output: &OutputDeclaration<'_>,
    policy: &EvaluationPolicy<'_>,
    registry: &ProviderRegistry<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Evaluation> {
    let profile = parser.profile();
    let common = CommonContract::V1;
    let json = |id, role, bytes: &[u8]| {
        ArtifactStorage::capture(id, role, "application/json", common.binding()?, bytes)
    };
    let declaration = serde_json::to_vec(output)
        .map_err(|e| Error::invalid("output_declaration", e.to_string()))?;
    let evaluation = regen_build::policy_json(policy, limits.control_bytes)?;
    let validator = regen_build::operation_json(policy.extractor, limits.control_bytes)?;
    let input = ArtifactStorage::capture("sample", "input", PACKET, profile.clone(), packet)?;
    let config = ArtifactStorage::capture("config", "configuration", LINE, profile.clone(), b"")?;
    let schema = ArtifactStorage::capture("profile", "schema", LINE, profile.clone(), PROFILE)?;
    let contract = json("common", "schema", common.bytes())?;
    let target = json("output", "output-declaration", &declaration)?;
    let rules = json("policy", "evaluation-policy", &evaluation)?;
    let check = json("validator", "format-validator", &validator)?;
    let originals: [(&ArtifactStorage, &[u8]); 8] = [
        (&input, packet),
        (&config, b""),
        (&schema, PROFILE),
        (&contract, common.bytes()),
        (parser, b""),
        (&target, &declaration),
        (&rules, &evaluation),
        (&check, &validator),
    ];
    let mut reader = BorrowedReader::default();
    for (metadata, bytes) in originals {
        reader.insert(metadata, bytes)?;
    }
    with_artifact_views(&originals.map(|(artifact, _)| artifact), |views| {
        let [source, config, schema, common, parser, target, rules, check] = views else {
            return Err(Error::missing("incomplete temperature plan"));
        };
        let resource = |logical_id, artifact, kind| Resource {
            logical_id,
            artifact,
            kind,
            base: None,
        };
        let set = ResourceSet {
            format: ResourceSetFormat,
            resolution: ResourceSetResolution,
            resources: &[
                &resource(&Path("profile"), schema, ResourceKind::Schema),
                &resource(&Path("common"), common, ResourceKind::Schema),
                &resource(&Path("parser"), parser, ResourceKind::Data),
                &resource(&Path("output"), target, ResourceKind::Data),
                &resource(&Path("policy"), rules, ResourceKind::Data),
                &resource(&Path("validator"), check, ResourceKind::Data),
            ],
            closure_sha256: &Digest(""), // excluded from the digest
        };
        let resources = ResourceSet {
            closure_sha256: &Digest(&regen_build::resource_closure_sha256(&set)?),
            ..set
        };
        let node = BuildNode {
            id: &Id("convert"),
            kind: BuildNodeKind::Adapter,
            operation: &OperationBinding {
                implementation: policy.extractor.implementation,
                operation: &Operation::Transform,
                profile: source.profile,
                config: &BoundDocument {
                    artifact: config,
                    schema: config.profile,
                },
            },
            inputs: &[&ArtifactPort {
                artifact_id: source.id,
                role: source.role,
            }],
            resources: &resources,
            outputs: &[&ExpectedOutput {
                role: output.role,
                kind: ExpectedOutputKind::PrimaryRequired,
                minimum: 1,
                maximum: 1,
                media_profiles: &[&MediaProfile {
                    media_type: output.media_type,
                    profile: output.profile,
                }],
            }],
            depends_on: &[],
        };
        let plan = BuildPlan {
            format: BuildPlanFormat,
            inputs: &[source],
            nodes: &[&node],
            destinations: &[&InstallDestination {
                artifact_id: output.id,
                relative_path: &Path("reading.txt"),
            }],
            limits,
        };
        regen_build::evaluate(&plan, "temperature-example", &reader, registry, cancel)
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut input = [0; 4];
    let packet: &[u8] = match args.next() {
        None => b"T\x83\xff",
        Some(flag) if flag == "--stdin" && args.next().is_none() => {
            // Read one byte past the record to reject trailing input without buffering a stream.
            let mut reader = io::stdin().lock();
            let mut used = 0;
            while let Some(rest) = input.get_mut(used..).filter(|s| !s.is_empty()) {
                let read = reader.read(rest)?;
                if read == 0 {
                    break;
                }
                used += read;
            }
            input.get(..used).ok_or("record length overflow")?
        }
        Some(_) => return Err("usage: temperature [--stdin]".into()),
    };
    let result = convert(packet, &NeverCancel)?;
    let reading = result
        .generation
        .get("reading")
        .ok_or_else(|| Error::missing("reading"))?;
    io::stdout()
        .lock()
        .write_all(&reading.read_bytes(MAX_LINE as u64, &NeverCancel)?)?;
    Ok(())
}

#[test]
fn exact_readings() -> Result<()> {
    // Hand-computed signed little-endian values, not generated by the codec.
    for (packet, expected) in [
        (b"T\x83\xff", "-125\n"),
        (b"T\x00\x80", "-32768\n"),
        (b"T\x01\x02", "513\n"),
    ] {
        let result = convert(packet, &NeverCancel)?;
        let output = result
            .generation
            .get("reading")
            .ok_or_else(|| Error::missing("reading"))?;
        assert_eq!(
            output.read_bytes(7, &NeverCancel)?.as_ref(),
            expected.as_bytes()
        );
    }
    Ok(())
}

#[test]
fn refused_before_acceptance() {
    struct Cancel;
    impl Cancellation for Cancel {
        fn is_cancelled(&self) -> bool {
            true
        }
    }

    let refusal = |packet: &[u8], cancel: &dyn Cancellation| {
        convert(packet, cancel)
            .err()
            .map(|e| (e.disposition, e.code))
    };
    let invalid = Some((Disposition::InvalidInput, "original_format_validity"));
    assert_eq!(refusal(b"T\x83", &NeverCancel), invalid);
    assert_eq!(refusal(b"X\x83\xff", &NeverCancel), invalid);
    assert_eq!(
        refusal(b"T\x83\xff\0", &NeverCancel),
        Some((Disposition::LimitExceeded, "limit_exceeded"))
    );
    assert_eq!(
        refusal(b"T\x83\xff", &Cancel),
        Some((Disposition::Cancelled, "cancelled"))
    );
}
