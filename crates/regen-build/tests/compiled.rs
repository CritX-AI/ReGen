// SPDX-License-Identifier: Apache-2.0
//! This target is intentionally usable with regen-build --no-default-features.
//! Only the frozen control/declaration metadata is JSON; data and configs are not.
use regen_build::{
    DeclarationStorage, ExecutionIdentity, ProviderRegistry, descriptor_json, evaluate,
    resource_closure_sha256,
};
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, InvocationContext, NeverCancel,
    OperationProvider, OutputSink, Result, contracts::*, sha256, with_artifact_views,
};
use std::{cell::Cell, mem::size_of};

const COMMON_REPORT: &[u8] = include_bytes!("fixtures/ordinary-common-report.json");
const CUSTOM_REPORT: &[u8] = include_bytes!("fixtures/ordinary-custom-report.json");
const REPORT_SCHEMA: &[u8] = include_bytes!("fixtures/ordinary-custom-report.schema.json");

struct BytesProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    reverse: bool,
    poison: bool,
    corrupt: bool,
    report: Option<&'a [u8]>,
    metadata: Option<Case>,
    calls: &'a Cell<u32>,
    omit_output: bool,
    diagnostic: Option<Case>,
}
impl OperationProvider for BytesProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        self.calls.set(self.calls.get() + 1);
        let mut invoke = || -> Result<()> {
            let invocation = context.invocation;
            assert_eq!(invocation.inputs.len(), 1);
            let a = invocation.inputs[0];
            if !matches!(invocation.operation.operation, Operation::Parse)
                && matches!(
                    self.diagnostic,
                    Some(Case::DiagnosticRejectedLimit | Case::DiagnosticRejectedProtocol)
                )
            {
                let diagnostic = Diagnostic {
                    code: &Id("failure_prefix"),
                    severity: DiagnosticSeverity::Warning,
                    message: &Text("admitted before rejected failure diagnostic"),
                    phase: DiagnosticPhase::Operation,
                    related_ids: &[],
                    spans: &[],
                    units: &[],
                };
                let _ = sink.diagnostic(&diagnostic);
                let _ = sink.diagnostic(&Diagnostic {
                    code: &Id(
                        if self.diagnostic == Some(Case::DiagnosticRejectedProtocol) {
                            "bad id"
                        } else {
                            "failure_cause"
                        },
                    ),
                    ..diagnostic
                });
                return Err(regen_core::Error::invalid(
                    "provider_input",
                    "provider ignores sink rejection",
                ));
            }
            if let Some(case) = self.diagnostic {
                let parse = *invocation.operation.operation == Operation::Parse;
                let fails = matches!(
                    case,
                    Case::DiagnosticFailure
                        | Case::DiagnosticCancelled
                        | Case::DiagnosticQuota
                        | Case::DiagnosticProtocol
                ) && !parse
                    || matches!(
                        case,
                        Case::DiagnosticInputFailure | Case::DiagnosticUnboundIdentity
                    ) && parse
                        && a.id.0 == "input"
                    || case == Case::DiagnosticOutputFailure && parse && a.id.0 == "middle";
                if case == Case::DiagnosticUnboundIdentity {
                    assert!(
                        serde_json::to_vec(invocation).unwrap().len() as u64
                            > invocation.limits.control_bytes
                    );
                }
                let span = Span {
                    artifact_id: a.id,
                    sha256: a.sha256,
                    start: 0,
                    end: a.bytes,
                };
                let unit = UnitRef {
                    id: &Id("opaque-unit"),
                    universe: &Universe::SourceBytes,
                    universe_version: &Version("1.0.0"),
                    span: Some(&span),
                    occurrence: &Count(7),
                    path: &[&Text("native 😀 path")],
                };
                let large_message =
                    (case == Case::DiagnosticReportEnvelope).then(|| "w".repeat(12_000));
                let diagnostic = Diagnostic {
                    code: &Id(if fails {
                        "opaque_failure"
                    } else {
                        "opaque_warning"
                    }),
                    severity: if fails {
                        DiagnosticSeverity::Error
                    } else {
                        DiagnosticSeverity::Warning
                    },
                    message: &Text(large_message.as_deref().unwrap_or(if fails {
                        "native opaque failure cause"
                    } else {
                        "native opaque warning"
                    })),
                    // Deliberately independent of the host stage/phase.
                    phase: DiagnosticPhase::Input,
                    related_ids: &[a.id],
                    spans: &[&span],
                    units: &[&unit],
                };
                if fails {
                    let warning = Diagnostic {
                        code: &Id("opaque_warning"),
                        severity: DiagnosticSeverity::Warning,
                        message: &Text("native warning before failure"),
                        ..diagnostic
                    };
                    if sink.diagnostic(&warning).is_err() {
                        return Ok(());
                    }
                }
                if sink.diagnostic(&diagnostic).is_err() {
                    return Ok(());
                }
                if case == Case::DiagnosticMalformed && !parse {
                    let _ = sink.diagnostic(&Diagnostic {
                        code: &Id("bad id"),
                        ..diagnostic
                    });
                    return Ok(());
                }
                if fails {
                    let disposition = match case {
                        Case::DiagnosticCancelled => Disposition::Cancelled,
                        Case::DiagnosticQuota => Disposition::LimitExceeded,
                        Case::DiagnosticProtocol => Disposition::ProtocolError,
                        _ => Disposition::InvalidInput,
                    };
                    return Err(regen_core::Error::new(
                        disposition,
                        "opaque_failure",
                        "native opaque failure cause",
                    ));
                }
            }
            let mut bytes = vec![0; a.bytes as usize];
            let count = context.reader.read_at(a, 0, &mut bytes).unwrap();
            assert_eq!(count, bytes.len());
            let mut config = [0u8; 32];
            let count = context
                .reader
                .read_at(invocation.operation.config.artifact, 0, &mut config)
                .unwrap();
            if *invocation.operation.operation == Operation::Parse {
                if self.metadata.is_some() && a.id.0 == "middle" {
                    assert_eq!(a.display_name, Some("Opaque 😀"));
                }
                if &config[..count] != b"contains-ff/1" || !bytes.contains(&0xff) {
                    return Err(regen_core::Error::invalid(
                        "opaque_format",
                        "opaque sequence must contain an FF octet under the supplied grammar",
                    ));
                }
                if invocation.expected_outputs.iter().all(|e| e.maximum == 0) {
                    return Ok(());
                }
            }
            assert_eq!(
                &config[..count],
                if self.reverse {
                    b"reverse".as_slice()
                } else {
                    b"append-A".as_slice()
                }
            );
            if *invocation.operation.operation != Operation::Parse {
                if self.reverse {
                    bytes.reverse();
                } else {
                    bytes.push(b'A');
                }
            }
            if let Some(report) = self.report {
                bytes.clear();
                bytes.extend_from_slice(report);
            }
            if self.omit_output {
                return Ok(());
            }
            if self.corrupt {
                bytes.retain(|b| *b != 0xff);
            }
            let declaration = invocation
                .resources
                .resources
                .iter()
                .find(|r| r.artifact.role.0 == "output-declaration")
                .unwrap()
                .artifact;
            let mut metadata = vec![0; declaration.bytes as usize];
            assert_eq!(
                context
                    .reader
                    .read_at(declaration, 0, &mut metadata)
                    .unwrap(),
                metadata.len()
            );
            let declaration = DeclarationStorage::from_json(&metadata)?;
            let stream = declaration
                .with_view(|d| sink.begin(d))
                .map_err(|_| regen_core::Error::limit("begin"))?;
            if self.poison {
                let _ = sink.write(regen_core::StreamHandle(u32::MAX), b"ignored");
                return Ok(());
            }
            sink.write(stream, &bytes)
                .map_err(|_| regen_core::Error::limit("write"))?;
            sink.end(stream)
                .map_err(|_| regen_core::Error::invalid("end", "end"))?;
            if let Some(case) = self.metadata {
                let desired = declaration
                    .with_view(|d| {
                        ArtifactStorage::capture(
                            d.id.0,
                            d.role.0,
                            d.media_type,
                            BindingStorage::new(
                                d.profile.id.0,
                                d.profile.version.0,
                                d.profile.sha256.0,
                            )?,
                            &bytes,
                        )
                    })?
                    .with_display_name(Some("Opaque 😀".into()))?;
                let mut body = serde_json::json!({
                    "format":"regen.outputs/1","request_id":invocation.request_id.0,
                    "entries":[{"artifact":desired,"kind":"primary_required"}],
                    "inverse_mode":"primary_output_only","disclosure_state":"unknown",
                    "disclosures":[],"source_carrying_codec":false,
                });
                if case == Case::NamesWrongHash {
                    body["entries"][0]["artifact"]["sha256"] = "0".repeat(64).into();
                }
                if case == Case::NamesReplayed {
                    body["request_id"] = "earlier-request".into();
                }
                let names = invocation
                    .resources
                    .resources
                    .iter()
                    .filter(|r| r.artifact.role.0 == "output-declaration")
                    .map(|resource| {
                        let mut bytes = vec![0; resource.artifact.bytes as usize];
                        assert_eq!(
                            context
                                .reader
                                .read_at(resource.artifact, 0, &mut bytes)
                                .unwrap(),
                            bytes.len()
                        );
                        DeclarationStorage::from_json(&bytes).unwrap()
                    })
                    .find(|declaration| declaration.with_view(|d| d.role.0 == "output-metadata"))
                    .unwrap();
                let stream = names
                    .with_view(|d| sink.begin(d))
                    .map_err(|_| regen_core::Error::limit("names begin"))?;
                sink.write(stream, &serde_json::to_vec(&body).unwrap())
                    .map_err(|_| regen_core::Error::limit("names write"))?;
                sink.end(stream)
                    .map_err(|_| regen_core::Error::limit("names end"))?;
            }
            Ok(())
        };
        match invoke() {
            Ok(()) => Disposition::Completed,
            Err(error) => error.disposition,
        }
    }
}
fn with_descriptor<T>(
    id: &str,
    package: &regen_build::PackageIdentity,
    profile: &Binding<'_>,
    limits: &Limits,
    report: Option<&Binding<'_>>,
    mixed: bool,
    use_descriptor: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> T {
    let id = Id(id);
    let version = Version("1.0.0");
    let digest = Digest(package.sha256());
    let media = MediaProfile {
        media_type: "application/x-opaque",
        profile,
    };
    let media_refs = [&media];
    let report_media = MediaProfile {
        media_type: "application/json",
        profile: report.unwrap_or(profile),
    };
    let report_refs = [&report_media];
    let mixed_refs = [&media, &report_media];
    let streaming = Bool(false);
    let transform = OperationDescriptor {
        operation: &Operation::Transform,
        inputs: &media_refs,
        outputs: if mixed {
            &mixed_refs
        } else if report.is_some() {
            &report_refs
        } else {
            &media_refs
        },
        config_schema: profile,
        result_schema: report.unwrap_or(profile),
        determinism: OperationDescriptorDeterminism::PureDeterministic,
        inverse_relations: &[],
        limits,
        required_capabilities: &[],
        streaming: &streaming,
    };
    let parse = OperationDescriptor {
        operation: &Operation::Parse,
        inputs: &media_refs,
        outputs: &media_refs,
        config_schema: profile,
        result_schema: profile,
        determinism: OperationDescriptorDeterminism::PureDeterministic,
        inverse_relations: &[],
        limits,
        required_capabilities: &[],
        streaming: &streaming,
    };
    let operations = [&transform, &parse];
    let target = Id("compiled-pure");
    let targets = [&target];
    use_descriptor(&AdapterDescriptor {
        format: AdapterDescriptorFormat,
        id: &id,
        version: &version,
        package_sha256: &digest,
        contract_major: AdapterDescriptorContractMajor,
        minor_min: AdapterDescriptorMinorMin,
        minor_max: AdapterDescriptorMinorMax,
        operations: &operations,
        license_expression: "Apache-2.0",
        notices: &[],
        dependencies: &[],
        targets: &targets,
    })
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    Success,
    SilentReuse,
    PrettyPolicy,
    OneProvider,
    NamedOutputs,
    NamesWrongHash,
    NamesReplayed,
    DuplicateRegistration,
    MissingRegistration,
    MissingValidator,
    WrongValidator,
    WrongPackage,
    WrongProfile,
    WrongSchema,
    OutputBound,
    TotalStreamBound,
    Poison,
    ChangedBytes,
    UnsupportedPolicy,
    UnboundPolicy,
    InvalidFormat,
    InvalidOutput,
    CommonReport,
    CustomReport,
    WrongCommonReport,
    WrongCustomReport,
    MalformedReport,
    DuplicateKeyReport,
    MissingReportSchema,
    InvalidReportSchema,
    ProviderReportBound,
    MissingReportOutput,
    ReportCardinality,
    DiagnosticWarnings,
    DiagnosticReportEnvelope,
    DiagnosticUnboundIdentity,
    DiagnosticFailure,
    DiagnosticInputFailure,
    DiagnosticOutputFailure,
    DiagnosticMalformed,
    DiagnosticCount,
    DiagnosticReuse,
    DiagnosticCancelled,
    DiagnosticQuota,
    DiagnosticProtocol,
    DiagnosticUnconsumed,
    DiagnosticRejectedLimit,
    DiagnosticMetadataBound,
    DiagnosticRejectedProtocol,
}
impl Case {
    fn named(self) -> bool {
        matches!(
            self,
            Self::NamedOutputs | Self::NamesWrongHash | Self::NamesReplayed
        )
    }
    fn diagnostic(self) -> bool {
        matches!(
            self,
            Self::DiagnosticWarnings
                | Self::DiagnosticReportEnvelope
                | Self::DiagnosticUnboundIdentity
                | Self::DiagnosticFailure
                | Self::DiagnosticInputFailure
                | Self::DiagnosticOutputFailure
                | Self::DiagnosticMalformed
                | Self::DiagnosticCount
                | Self::DiagnosticReuse
                | Self::DiagnosticCancelled
                | Self::DiagnosticQuota
                | Self::DiagnosticProtocol
                | Self::DiagnosticUnconsumed
                | Self::DiagnosticRejectedLimit
                | Self::DiagnosticRejectedProtocol
                | Self::DiagnosticMetadataBound
        )
    }
    fn report(self) -> bool {
        matches!(
            self,
            Self::CommonReport
                | Self::CustomReport
                | Self::WrongCommonReport
                | Self::WrongCustomReport
                | Self::MalformedReport
                | Self::DuplicateKeyReport
                | Self::MissingReportSchema
                | Self::InvalidReportSchema
                | Self::ProviderReportBound
                | Self::MissingReportOutput
                | Self::ReportCardinality
        )
    }
}
fn run(case: Case) -> Result<regen_build::Evaluation> {
    run_counted(case, &Cell::new(0))
}
fn run_counted(case: Case, calls: &Cell<u32>) -> Result<regen_build::Evaluation> {
    run_observed(case, calls, |_, _| {})
}
fn run_observed(
    case: Case,
    calls: &Cell<u32>,
    mut observe: impl FnMut(&Result<regen_build::Evaluation>, &ProviderRegistry<'_>),
) -> Result<regen_build::Evaluation> {
    run_bounded(case, calls, None, &mut observe)
}
fn run_bounded(
    case: Case,
    calls: &Cell<u32>,
    report_maximum: Option<u64>,
    mut observe: impl FnMut(&Result<regen_build::Evaluation>, &ProviderRegistry<'_>),
) -> Result<regen_build::Evaluation> {
    static PACKAGE: std::sync::LazyLock<regen_build::PackageIdentity> =
        std::sync::LazyLock::new(|| {
            let executable = std::env::current_exe().unwrap();
            regen_build::host::HostRoot::authorize(executable.parent().unwrap())
                .unwrap()
                .observe_package(
                    executable.file_name().unwrap().to_str().unwrap(),
                    Limits::bounded().stream_bytes,
                    &NeverCancel,
                )
                .unwrap()
        });
    let package = &*PACKAGE;
    let schema_bytes =
        b"opaque sequence: byte string containing at least one FF octet; append/reverse; edition 1";
    let profile = BindingStorage::new("opaque-sequence", "1.0.0", sha256(schema_bytes))?;
    let common = BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        regen_build::COMMON_SCHEMA_SHA256,
    )?;
    let result_bytes = if case == Case::InvalidReportSchema {
        b"{".as_slice()
    } else {
        REPORT_SCHEMA
    };
    let result_profile = BindingStorage::new("opaque-report", "1.0.0", sha256(result_bytes))?;
    let report_profile =
        if matches!(case, Case::CommonReport | Case::WrongCommonReport) || case.named() {
            &common
        } else {
            &result_profile
        };
    let one_provider = case == Case::OneProvider || case.report() || case.named();
    let first_declaration = if case.report() {
        DeclarationStorage::from_json(
            &serde_json::to_vec(&serde_json::json!({
                "id": "middle", "role": "primary", "media_type": "application/json",
                "profile": report_profile, "kind": "report", "maximum_bytes": 1024
            }))
            .unwrap(),
        )?
    } else {
        DeclarationStorage::new(
            "middle",
            "primary",
            "application/x-opaque",
            profile.clone(),
            1024,
        )?
    };
    let input = if case == Case::InvalidFormat {
        b"no-ff-octet".to_vec()
    } else {
        b"\x00\xffnot-json\r\n".to_vec()
    };
    let declarations = [
        first_declaration,
        DeclarationStorage::new(
            "final",
            "primary",
            "application/x-opaque",
            profile.clone(),
            1024,
        )?,
    ];
    let declaration_bytes = [
        serde_json::to_vec(&declarations[0]).unwrap(),
        serde_json::to_vec(&declarations[1]).unwrap(),
    ];
    let mut bytes = vec![
        input,
        b"append-A".to_vec(),
        b"reverse".to_vec(),
        schema_bytes.to_vec(),
        regen_core::COMMON_SCHEMA_BYTES.to_vec(),
        declaration_bytes[0].clone(),
        declaration_bytes[1].clone(),
        b"contains-ff/1".to_vec(),
        result_bytes.to_vec(),
    ];
    let mut metadata = Vec::new();
    for (i, (id, role, media)) in [
        ("input", "input", "application/x-opaque"),
        ("first-config", "configuration", "application/x-opaque"),
        ("second-config", "configuration", "application/x-opaque"),
        ("opaque-schema", "schema", "application/x-opaque"),
        ("common", "schema", "application/json"),
        (
            "first-declaration",
            "output-declaration",
            "application/json",
        ),
        (
            "second-declaration",
            "output-declaration",
            "application/json",
        ),
        (
            "parse-config",
            "parser-configuration",
            "application/x-opaque",
        ),
        ("report-schema", "schema", "application/json"),
    ]
    .into_iter()
    .enumerate()
    {
        metadata.push(ArtifactStorage::capture(
            id,
            role,
            media,
            if i == 8 {
                result_profile.clone()
            } else if (4..=6).contains(&i) {
                common.clone()
            } else {
                profile.clone()
            },
            &bytes[i],
        )?);
    }
    if case.named() {
        let names = DeclarationStorage::from_json(
            &serde_json::to_vec(&serde_json::json!({
                "id":"names","role":"output-metadata","media_type":"application/json",
                "profile":common,"kind":"report","maximum_bytes":8192,
            }))
            .unwrap(),
        )?;
        let body = serde_json::to_vec(&names).unwrap();
        metadata.push(ArtifactStorage::capture(
            "names-declaration",
            "output-declaration",
            "application/json",
            common.clone(),
            &body,
        )?);
        bytes.push(body);
        metadata[0] = metadata[0]
            .clone()
            .with_display_name(Some("Original source".into()))?;
    }
    if case == Case::ChangedBytes {
        bytes[0][0] = 1;
    }
    let refs: Vec<_> = metadata.iter().collect();
    with_artifact_views(&refs, |artifacts| {
        profile.with_view(|profile| {
        let mut limits=Limits::bounded();
        if let Some(maximum) = report_maximum { limits.report_bytes = maximum; }
        if case==Case::OutputBound {limits.output_bytes=12;}
        if case==Case::TotalStreamBound {limits.streams=1;}
        if matches!(case, Case::DiagnosticCount | Case::DiagnosticRejectedLimit) { limits.diagnostics = 1; }
        if case == Case::DiagnosticUnconsumed { limits.diagnostics = 6; }
        let mut descriptor_limits=Limits::bounded();
        if case==Case::ProviderReportBound {descriptor_limits.report_bytes=32;}
        if case == Case::DiagnosticUnboundIdentity { descriptor_limits.control_bytes = 4096; }
        let report_profile = if matches!(case, Case::CommonReport | Case::WrongCommonReport) || case.named() {
            artifacts[4].profile
        } else {
            artifacts[8].profile
        };
        with_descriptor("append",package,profile,&descriptor_limits,(case.report()||case.named()).then_some(report_profile),case.named(),|first_descriptor| with_descriptor("reverse",package,profile,&descriptor_limits,None,false,|second_descriptor| {
            let first_descriptor_bytes=descriptor_json(first_descriptor,limits.control_bytes)?;let second_descriptor_bytes=descriptor_json(second_descriptor,limits.control_bytes)?;
            let runtime=b"compiled test process; runtime custody is not independently qualified";
            let wrong_package=regen_build::PackageIdentity::from_bytes(b"wrong",limits.stream_bytes,&NeverCancel)?;
            let first_identity=ExecutionIdentity {adapter_id:"append",version:"1.0.0",package:if case==Case::WrongPackage {&wrong_package} else {package},descriptor:&first_descriptor_bytes,runtime_closure:runtime};
            let second_identity=ExecutionIdentity {adapter_id:"reverse",version:"1.0.0",package,descriptor:&second_descriptor_bytes,runtime_closure:runtime};
            let first_hash=sha256(&first_descriptor_bytes);let second_hash=sha256(&second_descriptor_bytes);let package_hash=package.sha256();let runtime_hash=sha256(runtime);
            let package_digest=Digest(package_hash);let first_digest=Digest(&first_hash);let second_digest=Digest(&second_hash);let runtime_digest=Digest(&runtime_hash);let runtime_binding=ByteBinding {sha256:&runtime_digest,bytes:runtime.len() as u64};
            let first_id=Id("append");let second_id=Id("reverse");let version=Version("1.0.0");
            let implementations=[Implementation {adapter_id:&first_id,version:&version,package_sha256:&package_digest,descriptor_sha256:&first_digest,runtime_closure:&runtime_binding},Implementation {adapter_id:&second_id,version:&version,package_sha256:&package_digest,descriptor_sha256:&second_digest,runtime_closure:&runtime_binding}];
            let wrong_id=Id("other-profile");let wrong_profile=Binding {id:&wrong_id,version:profile.version,sha256:profile.sha256};
            let configs=[BoundDocument {artifact:&artifacts[1],schema:if case==Case::WrongSchema {&wrong_profile} else {profile}},BoundDocument {artifact:&artifacts[2],schema:profile}];
            let bindings=[OperationBinding {implementation:&implementations[0],operation:&Operation::Transform,profile:if case==Case::WrongProfile {&wrong_profile} else {profile},config:&configs[0]},OperationBinding {implementation:&implementations[1],operation:&Operation::Transform,profile,config:&configs[1]}];
            let parse_config=BoundDocument {artifact:&artifacts[7],schema:profile};
            let extractors:[OperationBinding<'_>;2]=std::array::from_fn(|i| OperationBinding {implementation:&implementations[if one_provider {0} else {1-i}],operation:&Operation::Parse,profile,config:&parse_config});
            let equivalence=EquivalencePolicy {id:profile,object_order:EquivalencePolicyObjectOrder::Significant,number:EquivalencePolicyNumber::ExactSpelling,negative_zero:EquivalencePolicyNegativeZero::Distinct,nan:EquivalencePolicyNan::Unsupported,unicode:EquivalencePolicyUnicode,absence:EquivalencePolicyAbsence,record_order:EquivalencePolicyRecordOrder,multiplicity:EquivalencePolicyMultiplicity,trivia:EquivalencePolicyTrivia::Significant,datetime:EquivalencePolicyDatetime::TypedComponents,allowed_losses:&[]};let dimensions=[if case==Case::UnsupportedPolicy {&Dimension::SemanticRoundTrip} else {&Dimension::FormatValidity}];let disclosure=Bool(false);
            let policies:[EvaluationPolicy<'_>;2]=std::array::from_fn(|i| EvaluationPolicy {dimensions:&dimensions,equivalence:&equivalence,inverse_mode:&InverseMode::PrimaryOutputOnly,inverse:None,comparator:None,extractor:&extractors[i],expected_relation:None,isolation:EvaluationPolicyIsolation::TrustedInProcess,payload_disclosure_required:&disclosure});
            let mut policy_bytes=vec![regen_build::policy_json(&policies[0],limits.control_bytes)?,regen_build::policy_json(&policies[1],limits.control_bytes)?,regen_build::operation_json(&extractors[0],limits.control_bytes)?,regen_build::operation_json(&extractors[1],limits.control_bytes)?];
            if case==Case::UnboundPolicy {let mut changed:serde_json::Value=serde_json::from_slice(&policy_bytes[0]).unwrap();changed["equivalence"]["trivia"]="ignored".into();policy_bytes[0]=serde_json::to_vec(&changed).unwrap();}
            if case==Case::PrettyPolicy {let value:serde_json::Value=serde_json::from_slice(&policy_bytes[0]).unwrap();policy_bytes[0]=serde_json::to_vec_pretty(&value).unwrap();}
            if case==Case::WrongValidator {let mut value:serde_json::Value=serde_json::from_slice(&policy_bytes[2]).unwrap();value["implementation"]["version"]="9.9.9".into();policy_bytes[2]=serde_json::to_vec(&value).unwrap();}
            let policy_metadata=[ArtifactStorage::capture("first-policy","evaluation-policy","application/json",common.clone(),&policy_bytes[0])?,ArtifactStorage::capture("second-policy","evaluation-policy","application/json",common.clone(),&policy_bytes[1])?,ArtifactStorage::capture("first-validator","format-validator","application/json",common.clone(),&policy_bytes[2])?,ArtifactStorage::capture("second-validator","format-validator","application/json",common.clone(),&policy_bytes[3])?];
            with_artifact_views(&policy_metadata.iter().collect::<Vec<_>>(),|policy_artifacts| {
            let paths=[Path("opaque.schema"),Path("common.schema.json"),Path("output.json"),Path("parser.config"),Path("evaluation.json"),Path("validator.json"),Path("report.schema.json"),Path("names.json")];
            let mut first_resources=vec![Resource {logical_id:&paths[0],artifact:&artifacts[3],kind:ResourceKind::Schema,base:None},Resource {logical_id:&paths[1],artifact:&artifacts[4],kind:ResourceKind::Schema,base:None},Resource {logical_id:&paths[2],artifact:&artifacts[5],kind:ResourceKind::Data,base:None},Resource {logical_id:&paths[3],artifact:&artifacts[7],kind:ResourceKind::Data,base:None},Resource {logical_id:&paths[4],artifact:&policy_artifacts[0],kind:ResourceKind::Data,base:None},Resource {logical_id:&paths[5],artifact:&policy_artifacts[2],kind:ResourceKind::Data,base:None},Resource {logical_id:&paths[6],artifact:&artifacts[8],kind:ResourceKind::Schema,base:None}];
            if case.named() { first_resources.push(Resource {logical_id:&paths[7],artifact:&artifacts[9],kind:ResourceKind::Data,base:None}); }
            let second_resources=[Resource {logical_id:&paths[0],artifact:&artifacts[3],kind:ResourceKind::Schema,base:None},Resource {logical_id:&paths[1],artifact:&artifacts[4],kind:ResourceKind::Schema,base:None},Resource {logical_id:&paths[2],artifact:&artifacts[6],kind:ResourceKind::Data,base:None},Resource {logical_id:&paths[3],artifact:&artifacts[7],kind:ResourceKind::Data,base:None},Resource {logical_id:&paths[4],artifact:&policy_artifacts[1],kind:ResourceKind::Data,base:None},Resource {logical_id:&paths[5],artifact:&policy_artifacts[3],kind:ResourceKind::Data,base:None}];
            let resource_refs=[first_resources.iter().filter(|r| {
                !((case==Case::MissingValidator || case.report()) && r.artifact.role.0=="format-validator"
                    || (case==Case::MissingReportSchema || !case.report()) && r.artifact.id.0=="report-schema")
            }).collect::<Vec<_>>(),second_resources.iter().collect::<Vec<_>>()];let zero=Digest("0000000000000000000000000000000000000000000000000000000000000000");
            let closure_hashes:[String;2]=std::array::from_fn(|i| resource_closure_sha256(&ResourceSet {format:ResourceSetFormat,resolution:ResourceSetResolution,resources:&resource_refs[i],closure_sha256:&zero}).unwrap());
            let closure_digests=[Digest(&closure_hashes[0]),Digest(&closure_hashes[1])];
            let resources:[ResourceSet<'_>;2]=std::array::from_fn(|i| ResourceSet {format:ResourceSetFormat,resolution:ResourceSetResolution,resources:&resource_refs[i],closure_sha256:&closure_digests[i]});
            let primary=Id("primary");
            let media=MediaProfile {
                media_type:if case.report() {"application/json"} else {"application/x-opaque"},
                profile:if case.report() {report_profile} else {profile},
            };
            let media_refs=[&media];
            let expected=ExpectedOutput {
                role:&primary,
                kind:if case.report() {ExpectedOutputKind::Report} else {ExpectedOutputKind::PrimaryRequired},
                minimum:if case==Case::ReportCardinality {2} else {1},
                maximum:if case==Case::ReportCardinality {2} else {1},
                media_profiles:&media_refs,
            };
            let names_role=Id("output-metadata");let names_media=MediaProfile{media_type:"application/json",profile:artifacts[4].profile};let names_media_refs=[&names_media];
            let names_expected=ExpectedOutput{role:&names_role,kind:ExpectedOutputKind::Report,minimum:1,maximum:1,media_profiles:&names_media_refs};
            let expected_refs=if case.named(){vec![&expected,&names_expected]}else{vec![&expected]};
            let node_ids=[Id("append-node"),Id("reverse-node")];let input_id=Id("input");let middle_id=Id("middle");let final_id=Id("final");let input_role=Id("input");
            let ports=[ArtifactPort {artifact_id:&input_id,role:&input_role},ArtifactPort {artifact_id:&middle_id,role:&input_role}];let port_refs=[vec![&ports[0]],vec![&ports[1]]];let dependencies=[&node_ids[0]];
            let nodes=[BuildNode {id:&node_ids[0],kind:BuildNodeKind::Adapter,operation:&bindings[0],inputs:&port_refs[0],resources:&resources[0],outputs:&expected_refs,depends_on:&[]},BuildNode {id:&node_ids[1],kind:BuildNodeKind::Adapter,operation:&bindings[1],inputs:&port_refs[1],resources:&resources[1],outputs:&expected_refs,depends_on:&dependencies}];
            let node_refs=if one_provider {vec![&nodes[0]]} else {vec![&nodes[0],&nodes[1]]};let inputs=[&artifacts[0]];
            let names_id=Id("names");let output_paths=[Path("middle.bin"),Path("final.bin"),Path("names.json")];let destinations=[InstallDestination {artifact_id:&middle_id,relative_path:&output_paths[0]},InstallDestination {artifact_id:&final_id,relative_path:&output_paths[1]},InstallDestination{artifact_id:&names_id,relative_path:&output_paths[2]}];let destination_refs=if case.named(){vec![&destinations[0],&destinations[2]]}else if one_provider {vec![&destinations[0]]} else {vec![&destinations[0],&destinations[1]]};
            let plan=BuildPlan {format:BuildPlanFormat,inputs:&inputs,nodes:&node_refs,destinations:&destination_refs,limits:&limits};
            let report = match case {
                Case::CommonReport => Some(COMMON_REPORT),
                Case::WrongCommonReport => Some(CUSTOM_REPORT),
                Case::WrongCustomReport => Some(COMMON_REPORT),
                Case::MalformedReport => Some(b"{".as_slice()),
                Case::DuplicateKeyReport => Some(br#"{"format":"opaque.report/1","verdict":"pass","verdict":"fail"}"#.as_slice()),
                _ if case.report() => Some(CUSTOM_REPORT),
                _ => None,
            };
            let providers=[
                BytesProvider {descriptor:first_descriptor,reverse:false,poison:case==Case::Poison,corrupt:case==Case::InvalidOutput,report,metadata:case.named().then_some(case),calls,omit_output:case==Case::MissingReportOutput,diagnostic:case.diagnostic().then_some(case)},
                BytesProvider {descriptor:second_descriptor,reverse:true,poison:false,corrupt:false,report:None,metadata:None,calls,omit_output:false,diagnostic:case.diagnostic().then_some(case)},
            ];let mut registry=ProviderRegistry::default();
            registry.register(None,&providers[0],&first_identity,&limits)?;registry.bind_node("append-node",&policies[0],&limits)?;
            if case==Case::DuplicateRegistration {registry.register(None,&providers[0],&first_identity,&limits)?;}
            if !one_provider && case!=Case::MissingRegistration {registry.register(None,&providers[1],&second_identity,&limits)?;registry.bind_node("reverse-node",&policies[1],&limits)?;}
            let mut reader=BorrowedReader::default();for (metadata,bytes) in metadata.iter().zip(&bytes).chain(policy_metadata.iter().zip(&policy_bytes)) {reader.insert(metadata,bytes)?;}
            let result = evaluate(&plan,"compiled-regression",&reader,&registry,&NeverCancel);
            observe(&result, &registry);
            if case == Case::SilentReuse {
                for _ in 0..32 {
                    let next = evaluate(&plan, "silent-reused-request", &reader, &registry, &NeverCancel)?;
                    assert_eq!(next.generation.get("final").unwrap().read_bytes(1024, &NeverCancel)?.as_ref(), b"A\n\rnosj-ton\xff\x00");
                    assert!(next.provider_diagnostics.is_empty());
                    assert!(next.report_json()?.len() as u64 <= limits.report_bytes);
                    assert!(registry.provider_diagnostics().is_empty());
                }
            }
            if case == Case::DiagnosticMetadataBound {
                let held = result.as_ref().unwrap().provider_diagnostics.clone();
                let before = held.report_json(limits.report_bytes)?;
                let mut tight = limits;
                tight.report_bytes = 1;
                let tight_plan = BuildPlan {
                    format: BuildPlanFormat, inputs: plan.inputs, nodes: plan.nodes,
                    destinations: plan.destinations, limits: &tight,
                };
                let before_calls = calls.get();
                let rejected = evaluate(&tight_plan, "metadata-too-large", &reader, &registry, &NeverCancel);
                assert_eq!(rejected.err().unwrap().disposition, Disposition::LimitExceeded);
                assert!(calls.get() > before_calls, "retention is not an eager provider gate");
                assert_eq!(before, held.report_json(limits.report_bytes)?);
                assert_eq!(before, registry.provider_diagnostics().report_json(limits.report_bytes)?,
                    "metadata rejection cannot lose or replace the earlier admitted prefix");
            }
            if case == Case::DiagnosticReuse {
                let first = result.as_ref().unwrap();
                let before = first.provider_diagnostics.report_json(limits.report_bytes)?;
                let next = evaluate(&plan,"next-request",&reader,&registry,&NeverCancel)?;
                next.provider_diagnostics.with_records(|records| {
                    assert_eq!(records.len(), 6);
                    assert!(records.iter().all(|record| record.request_id == "next-request"));
                });
                assert_eq!(before, first.provider_diagnostics.report_json(limits.report_bytes)?);
                let taken = registry.take_provider_diagnostics();
                assert!(registry.provider_diagnostics().is_empty());
                taken.with_records(|records| assert_eq!(records.len(), 12));
                assert_eq!(before, first.provider_diagnostics.report_json(limits.report_bytes)?);
            }
            if case == Case::DiagnosticUnconsumed {
                let first = result.as_ref().unwrap();
                let before = first.provider_diagnostics.report_json(limits.report_bytes)?;
                let rejected = evaluate(&plan,"unconsumed-request",&reader,&registry,&NeverCancel);
                assert_eq!(rejected.as_ref().err().unwrap().disposition, Disposition::LimitExceeded);
                let taken = registry.take_provider_diagnostics();
                taken.with_records(|records| {
                    assert_eq!(records.len(), 7);
                    assert_eq!(records.last().unwrap().request_id, "unconsumed-request");
                    assert_eq!(records.last().unwrap().sink_rejection, Some("limit_exceeded"));
                    assert_eq!(records.iter().map(|record|record.diagnostics.len()).sum::<usize>(), 6);
                });
                let fresh = evaluate(&plan,"fresh-request",&reader,&registry,&NeverCancel)?;
                fresh.provider_diagnostics.with_records(|records| {
                    assert_eq!(records.len(), 6);
                    assert!(records.iter().all(|record|record.request_id == "fresh-request"));
                });
                assert_eq!(before, first.provider_diagnostics.report_json(limits.report_bytes)?);
            }
            result
            })
        }))
    })
    })
}

#[test]
fn ordinary_diagnostics_retain_warnings_and_isolate_invocation_identity() {
    let evaluation = run(Case::DiagnosticWarnings).unwrap();
    let report: serde_json::Value =
        serde_json::from_slice(&evaluation.report_json().unwrap()).unwrap();
    let records = report["provider_diagnostics"].as_array().unwrap();
    assert_eq!(records.len(), 6);
    assert_eq!(records[0]["stage"], "original_format_validity");
    assert_eq!(records[1]["stage"], "provider_operation");
    assert_eq!(records[2]["stage"], "forward_output_format_validity");
    assert_eq!(records[1]["operation"]["operation"], "transform");
    assert_eq!(records[2]["operation"]["operation"], "parse");
    assert_eq!(records[0]["node_id"], "append-node");
    assert_eq!(records[3]["node_id"], "reverse-node");
    assert_ne!(
        records[0]["invocation_sha256"],
        records[1]["invocation_sha256"]
    );
    assert_eq!(records[1]["phase"], "operation");
    let diagnostic = &records[1]["diagnostics"][0];
    assert_eq!(diagnostic["phase"], "input");
    assert_eq!(diagnostic["severity"], "warning");
    assert_eq!(diagnostic["related_ids"][0], "input");
    assert_eq!(diagnostic["spans"][0]["start"], 0);
    assert_eq!(diagnostic["units"][0]["occurrence"], 7);
    assert_eq!(diagnostic["units"][0]["path"][0], "native 😀 path");
    assert_eq!(evaluation.generation.outputs().len(), 2);
    run(Case::DiagnosticReuse).unwrap();
    run(Case::DiagnosticUnconsumed).unwrap();
}

#[test]
fn ordinary_failures_expose_native_causes_without_accepting_primary_outputs() {
    for (case, stage, disposition) in [
        (
            Case::DiagnosticFailure,
            "provider_operation",
            Disposition::InvalidInput,
        ),
        (
            Case::DiagnosticCancelled,
            "provider_operation",
            Disposition::Cancelled,
        ),
        (
            Case::DiagnosticQuota,
            "provider_operation",
            Disposition::LimitExceeded,
        ),
        (
            Case::DiagnosticProtocol,
            "provider_operation",
            Disposition::ProtocolError,
        ),
        (
            Case::DiagnosticInputFailure,
            "original_format_validity",
            Disposition::InvalidInput,
        ),
        (
            Case::DiagnosticOutputFailure,
            "forward_output_format_validity",
            Disposition::InvalidInput,
        ),
        (
            Case::DiagnosticMalformed,
            "provider_operation",
            Disposition::ProtocolError,
        ),
        (
            Case::DiagnosticCount,
            "provider_operation",
            Disposition::LimitExceeded,
        ),
    ] {
        let result = run_observed(case, &Cell::new(0), |result, registry| {
            assert_eq!(result.as_ref().err().unwrap().disposition, disposition);
            let held = registry.take_provider_diagnostics();
            assert!(registry.provider_diagnostics().is_empty());
            held.with_records(|records| {
                let last = records.last().unwrap();
                assert_eq!(last.stage, stage);
                assert_eq!(last.request_id, "compiled-regression");
                assert_eq!(last.node_id, "append-node");
                if case == Case::DiagnosticCount {
                    assert!(last.diagnostics.is_empty());
                    assert_eq!(last.sink_rejection, Some("limit_exceeded"));
                    assert_eq!(records[0].diagnostics.len(), 1);
                } else {
                    let diagnostic: serde_json::Value =
                        serde_json::from_str(last.diagnostics.last().unwrap().get()).unwrap();
                    assert_eq!(
                        last.diagnostics.len(),
                        if case == Case::DiagnosticMalformed {
                            1
                        } else {
                            2
                        }
                    );
                    assert_eq!(
                        diagnostic["message"],
                        if case == Case::DiagnosticMalformed {
                            "native opaque warning"
                        } else {
                            "native opaque failure cause"
                        }
                    );
                    assert_eq!(
                        last.sink_rejection,
                        if case == Case::DiagnosticMalformed {
                            Some("protocol_error")
                        } else {
                            None
                        }
                    );
                }
            });
        });
        assert!(result.is_err());
    }
}

#[test]
fn host_sink_rejection_precedes_failed_provider_without_rewriting_actual_disposition() {
    for (case, effective, rejection, prefix) in [
        (
            Case::DiagnosticRejectedLimit,
            Disposition::LimitExceeded,
            "limit_exceeded",
            0,
        ),
        (
            Case::DiagnosticRejectedProtocol,
            Disposition::ProtocolError,
            "protocol_error",
            1,
        ),
    ] {
        let result = run_observed(case, &Cell::new(0), |result, registry| {
            assert_eq!(result.as_ref().err().unwrap().disposition, effective);
            registry.provider_diagnostics().with_records(|records| {
                let record = records.last().unwrap();
                assert_eq!(record.disposition, Disposition::InvalidInput);
                assert_eq!(record.effective_disposition, effective);
                assert_eq!(record.sink_rejection, Some(rejection));
                assert_eq!(record.diagnostics.len(), prefix);
                assert_eq!(record.invocation_identity, "compiled_common_serialize");
                assert!(record.invocation_sha256.is_some());
            });
        });
        assert!(result.is_err());
    }
}

#[test]
fn unavailable_validation_identity_is_not_a_malformed_failure_carrier() {
    let result = run_observed(
        Case::DiagnosticUnboundIdentity,
        &Cell::new(0),
        |result, registry| {
            let error = result.as_ref().err().unwrap();
            assert_eq!(error.disposition, Disposition::InvalidInput);
            assert_eq!(error.phase, DiagnosticPhase::Input);
            assert_eq!(error.code, "validation_provenance_unavailable");
            registry.provider_diagnostics().with_records(|records| {
                let record = records.last().unwrap();
                assert_eq!(record.stage, "original_format_validity");
                assert_eq!(record.invocation_identity, "actual_invocation_unavailable");
                assert!(record.invocation_sha256.is_none());
            });
        },
    );
    assert!(result.is_err());
}

#[test]
fn silent_calls_do_not_retain_telemetry_and_complete_report_is_admitted_before_success() {
    let silent = run_bounded(Case::SilentReuse, &Cell::new(0), Some(65_536), |_, _| {}).unwrap();
    assert!(silent.provider_diagnostics.is_empty());
    assert!(silent.report_json().unwrap().len() <= 65_536);
    let complete = run(Case::DiagnosticReportEnvelope)
        .unwrap()
        .report_json()
        .unwrap();
    // Keep the existing node-observation admission envelope satisfied while
    // admitting all warnings but not their complete final report plus body.
    let budget = complete.len() as u64 - 256;
    let result =
        run_bounded(
            Case::DiagnosticReportEnvelope,
            &Cell::new(0),
            Some(budget),
            |result, registry| {
                assert_eq!(
                    result.as_ref().err().unwrap().disposition,
                    Disposition::LimitExceeded
                );
                registry.provider_diagnostics().with_records(|records| {
                    assert_eq!(
                        records.len(),
                        6,
                        "complete warning prefix survives final report rejection"
                    );
                    assert!(
                        records.iter().all(|record| record.diagnostics.len() == 1
                            && record.sink_rejection.is_none())
                    );
                });
            },
        );
    assert!(
        result.is_err(),
        "a base report and diagnostics cannot each spend the whole envelope"
    );
    run_bounded(
        Case::DiagnosticWarnings,
        &Cell::new(0),
        Some(65_536),
        |result, _| {
            assert!(result.as_ref().unwrap().report_json().unwrap().len() <= 65_536);
        },
    )
    .unwrap();
    run(Case::DiagnosticMetadataBound).unwrap();
}
#[test]
fn supplied_compiled_provider_transforms_real_opaque_bytes() {
    let evaluation = run(Case::OneProvider).unwrap();
    assert_eq!(
        evaluation
            .generation
            .get("middle")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"\x00\xffnot-json\r\nA"
    );
    assert_eq!(evaluation.generation.outputs().len(), 1);
}
#[test]
fn distinct_compiled_providers_pipeline_non_json_without_a_value_ir() {
    let evaluation = run(Case::Success).unwrap();
    assert_eq!(
        evaluation
            .generation
            .get("final")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"A\n\rnosj-ton\xff\x00"
    );
    assert_eq!(evaluation.nodes[0].implementation.adapter_id, "append");
    assert_eq!(evaluation.nodes[1].implementation.adapter_id, "reverse");
    assert_ne!(
        evaluation.nodes[0].implementation.descriptor_sha256,
        evaluation.nodes[1].implementation.descriptor_sha256
    );
    let inventory: serde_json::Value =
        serde_json::from_slice(&evaluation.generation.inventory_json().unwrap()).unwrap();
    assert_eq!(inventory["disclosure_state"], "unknown");
    assert_eq!(inventory["source_carrying_codec"], false);
}
#[test]
fn incomplete_duplicate_mismatched_or_unsupported_registrations_fail_closed() {
    for case in [
        Case::DuplicateRegistration,
        Case::MissingRegistration,
        Case::MissingValidator,
        Case::WrongValidator,
        Case::WrongPackage,
        Case::WrongProfile,
        Case::WrongSchema,
        Case::ChangedBytes,
        Case::UnsupportedPolicy,
        Case::UnboundPolicy,
        Case::InvalidFormat,
        Case::InvalidOutput,
    ] {
        assert!(run(case).is_err());
    }
}
#[test]
fn custom_outputs_obey_total_stream_and_per_stream_limits_and_poisoning() {
    for case in [Case::OutputBound, Case::TotalStreamBound, Case::Poison] {
        assert!(run(case).is_err());
    }
}

#[test]
fn custom_sink_enforces_each_byte_bound_and_total_stream_count() {
    let profile =
        BindingStorage::new("custom-binary", "1.0.0", sha256(b"custom-binary-profile")).unwrap();
    let declarations = [
        DeclarationStorage::new(
            "one",
            "primary",
            "application/x-binary",
            profile.clone(),
            1024,
        )
        .unwrap(),
        DeclarationStorage::new("two", "primary", "application/x-binary", profile, 1024).unwrap(),
    ];
    for per_stream in [true, false] {
        let mut limits = Limits::bounded();
        if per_stream {
            limits.stream_bytes = 3;
        } else {
            limits.output_bytes = 3;
        }
        let mut sink = regen_build::StagingSink::new(&declarations, &limits).unwrap();
        let first = declarations[0].with_view(|d| sink.begin(d)).unwrap();
        sink.write(first, b"ab").unwrap();
        if per_stream {
            assert!(sink.write(first, b"cd").is_err());
        } else {
            sink.end(first).unwrap();
            let second = declarations[1].with_view(|d| sink.begin(d)).unwrap();
            assert!(sink.write(second, b"cd").is_err());
        }
        assert!(sink.finish("bounded-custom").is_err());
    }
    let mut limits = Limits::bounded();
    limits.streams = 1;
    let mut sink = regen_build::StagingSink::new(&declarations, &limits).unwrap();
    let first = declarations[0].with_view(|d| sink.begin(d)).unwrap();
    sink.write(first, b"ab").unwrap();
    sink.end(first).unwrap();
    assert!(declarations[1].with_view(|d| sink.begin(d)).is_err());
    assert!(sink.finish("bounded-custom").is_err());
}

#[test]
fn policy_byte_binding_preserves_valid_noncanonical_metadata_encoding() {
    let evaluation = run(Case::PrettyPolicy).unwrap();
    assert_eq!(
        evaluation
            .generation
            .get("final")
            .unwrap()
            .read_bytes(16_777_216, &regen_core::NeverCancel)
            .unwrap()
            .as_ref(),
        b"A\n\rnosj-ton\xff\x00"
    );
    let policy = &evaluation.nodes[0];
    assert!(policy.policy.get().contains('\n'));
    assert_eq!(
        policy.evaluation_policy.digest(),
        sha256(policy.policy.get().as_bytes())
    );
}

#[test]
fn ordinary_reports_use_selected_schema_without_a_metadata_data_parser() {
    for (case, body) in [
        (Case::CommonReport, COMMON_REPORT),
        (Case::CustomReport, CUSTOM_REPORT),
    ] {
        let calls = Cell::new(0);
        let evaluation = run_counted(case, &calls).unwrap();
        // Only opaque input Parse and the actual Transform run. No JSON/common
        // data parser or output format-validator is registered for these Reports.
        assert_eq!(calls.get(), 2);
        assert_eq!(evaluation.generation.outputs().len(), 1);
        let report = evaluation.generation.get("middle").unwrap();
        assert_eq!(
            report
                .read_bytes(16_777_216, &regen_core::NeverCancel)
                .unwrap()
                .as_ref(),
            body
        );
        assert_eq!(report.metadata.digest(), sha256(body));
        assert_eq!(report.metadata.media_type(), "application/json");
        assert_eq!(
            evaluation.destinations,
            vec![("middle".to_owned(), "middle.bin".to_owned())]
        );
        let inventory: serde_json::Value =
            serde_json::from_slice(&evaluation.generation.inventory_json().unwrap()).unwrap();
        assert_eq!(inventory["entries"].as_array().unwrap().len(), 1);
        assert_eq!(inventory["entries"][0]["kind"], "report");
        assert_eq!(
            inventory["entries"][0]["artifact"],
            serde_json::to_value(&report.metadata).unwrap()
        );
    }
}

#[test]
fn ordinary_reports_reject_wrong_schema_and_malformed_bodies_in_output_phase() {
    for case in [
        Case::WrongCommonReport,
        Case::WrongCustomReport,
        Case::MalformedReport,
        Case::DuplicateKeyReport,
    ] {
        let calls = Cell::new(0);
        let error = run_counted(case, &calls).err().unwrap();
        assert_eq!(calls.get(), 2);
        assert_eq!(error.disposition, Disposition::ProtocolError);
        assert_eq!(error.code, "protocol_error");
        assert_eq!(error.phase, DiagnosticPhase::Output);
    }
}

#[test]
fn ordinary_report_schema_and_cardinality_are_admitted_before_any_invocation() {
    for (case, disposition, code) in [
        (
            Case::MissingReportSchema,
            Disposition::DependencyIncomplete,
            "dependency_incomplete",
        ),
        (
            Case::InvalidReportSchema,
            Disposition::InvalidInput,
            "protocol_error",
        ),
        (
            Case::ReportCardinality,
            Disposition::InvalidInput,
            "output_cardinality",
        ),
    ] {
        let calls = Cell::new(0);
        let error = run_counted(case, &calls).err().unwrap();
        assert_eq!(calls.get(), 0);
        assert_eq!(error.disposition, disposition);
        assert_eq!(error.code, code);
        assert_eq!(error.phase, DiagnosticPhase::Admission);
    }
}

#[test]
fn ordinary_reports_obey_effective_provider_bound_and_actual_cardinality() {
    let calls = Cell::new(0);
    let error = run_counted(Case::ProviderReportBound, &calls)
        .err()
        .unwrap();
    assert_eq!(calls.get(), 2);
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(error.code, "limit_exceeded");
    assert_eq!(error.phase, DiagnosticPhase::Output);

    let calls = Cell::new(0);
    let error = run_counted(Case::MissingReportOutput, &calls)
        .err()
        .unwrap();
    assert_eq!(calls.get(), 2);
    assert_eq!(error.disposition, Disposition::InvalidInput);
    assert_eq!(error.code, "output_cardinality");
}

#[test]
fn ordinary_names_finalize_before_real_opaque_format_validation() {
    let calls = Cell::new(0);
    let evaluation = run_counted(Case::NamedOutputs, &calls).unwrap();
    assert_eq!(calls.get(), 3); // Original Parse, actual Transform, named-output Parse.
    let output = evaluation.generation.get("middle").unwrap();
    output
        .metadata
        .with_view(|a| assert_eq!(a.display_name, Some("Opaque 😀")));
    assert_eq!(
        output.read_bytes(1024, &NeverCancel).unwrap().as_ref(),
        b"\x00\xffnot-json\r\nA"
    );
    assert_eq!(evaluation.generation.outputs().len(), 2);
    let inventory: serde_json::Value =
        serde_json::from_slice(&evaluation.generation.inventory_json().unwrap()).unwrap();
    assert_eq!(
        inventory["entries"][0]["artifact"],
        serde_json::to_value(&output.metadata).unwrap()
    );
    assert_eq!(
        evaluation.nodes[0].format_validity,
        "actual_inputs_and_outputs_checked_by_registered_parser"
    );
}

#[test]
fn ordinary_metadata_tamper_and_replay_reject_before_output_parser() {
    for case in [Case::NamesWrongHash, Case::NamesReplayed] {
        let calls = Cell::new(0);
        let error = run_counted(case, &calls).err().unwrap();
        assert_eq!(error.phase, DiagnosticPhase::Output);
        assert_eq!(calls.get(), 2); // Never validates or accepts a contradictory primary.
    }
}

#[test]
fn direct_diagnostics_enforce_byte_memory_and_frozen_semantic_bounds_before_retention() {
    let valid = Diagnostic {
        code: &Id("bounded_warning"),
        severity: DiagnosticSeverity::Warning,
        message: &Text("bounded original warning"),
        phase: DiagnosticPhase::Operation,
        related_ids: &[],
        spans: &[],
        units: &[],
    };
    let bytes = serde_json::to_vec(&valid).unwrap().len() as u64;
    for memory in [false, true] {
        let mut limits = Limits::bounded();
        if memory {
            limits.memory_bytes =
                8 * (4 * bytes + 8 * size_of::<Box<serde_json::value::RawValue>>() as u64);
        } else {
            limits.report_bytes = bytes + 1;
        }
        let mut sink = regen_build::StagingSink::new(&[], &limits).unwrap();
        sink.diagnostic(&valid).unwrap();
        assert!(matches!(
            sink.diagnostic(&valid),
            Err(regen_core::SinkError::LimitExceeded)
        ));
        assert_eq!(sink.diagnostics().len(), 1);
        assert_eq!(
            sink.diagnostics()[0].get(),
            String::from_utf8(serde_json::to_vec(&valid).unwrap()).unwrap()
        );
        assert!(sink.finish("failed-diagnostic").is_err());
    }
    for mutation in 0..10 {
        let digest = sha256(b"source");
        let span = Span {
            artifact_id: &Id("source"),
            sha256: &Digest(if mutation == 2 { "bad" } else { &digest }),
            start: if mutation == 3 { 3 } else { 0 },
            end: if mutation == 4 { 2_147_483_649 } else { 2 },
        };
        let long = "x".repeat(16_385);
        let part = Text("path");
        let path = vec![&part; if mutation == 7 { 65 } else { 1 }];
        let unit = UnitRef {
            id: &Id(if mutation == 5 { "bad id" } else { "unit" }),
            universe: &Universe::Syntax,
            universe_version: &Version(if mutation == 6 {
                "not-version"
            } else {
                "1.0.0"
            }),
            occurrence: &Count(if mutation == 8 {
                9_007_199_254_740_992
            } else {
                0
            }),
            span: Some(&span),
            path: &path,
        };
        let repeated = Id("repeated");
        let related = [&repeated, &repeated];
        let invalid = Diagnostic {
            code: &Id(if mutation == 0 { "bad id" } else { "valid" }),
            message: &Text(if mutation == 9 {
                &long
            } else {
                "original cause"
            }),
            related_ids: if mutation == 1 { &related } else { &[] },
            spans: &[&span],
            units: &[&unit],
            ..valid
        };
        let mut sink = regen_build::StagingSink::new(&[], &Limits::bounded()).unwrap();
        sink.diagnostic(&valid).unwrap();
        assert!(sink.diagnostic(&invalid).is_err(), "mutation {mutation}");
        assert_eq!(
            sink.diagnostics().len(),
            1,
            "no rejected diagnostic retained"
        );
        assert!(sink.diagnostic(&valid).is_err(), "poisoned invocation");
        assert!(sink.finish("invalid-diagnostic").is_err());
    }
}
