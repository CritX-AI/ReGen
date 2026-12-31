// SPDX-License-Identifier: Apache-2.0
use regen_build::{
    self as build,
    assurance::{self, metadata::*},
};
use regen_core::{contracts::*, *};
use serde_json::{Value, json};

// Test binaries are immutable for the run. Observe their actual bytes once;
// each fixture still binds its own descriptor and runtime/configuration closure.
static PACKAGE: std::sync::LazyLock<build::PackageIdentity> = std::sync::LazyLock::new(|| {
    let executable = std::env::current_exe().unwrap();
    build::host::HostRoot::authorize(executable.parent().unwrap())
        .unwrap()
        .observe_package(
            executable.file_name().unwrap().to_str().unwrap(),
            Limits::bounded().stream_bytes,
            &NeverCancel,
        )
        .unwrap()
});

fn unit(a: &ArtifactStorage, universe: Universe, tag: &[u8]) -> UnitStorage {
    let mut identity = StreamHasher::default();
    identity.update(b"regen.fixture.boolean-unit/1\n");
    let zero = 0u64.to_be_bytes();
    let end = a.len().to_be_bytes();
    // Frame all actual frozen fields, including owned span, occurrence and the
    // empty grammar-root path. IDs remain opaque to the host and checker.
    let fields: [&[u8]; 11] = [
        a.id().as_bytes(),
        a.digest().as_bytes(),
        tag,
        b"1.0.0",
        b"present",
        a.id().as_bytes(),
        a.digest().as_bytes(),
        &zero,
        &end,
        &zero,
        &zero,
    ];
    for field in fields {
        identity.update(&(field.len() as u64).to_be_bytes());
        identity.update(field);
    }
    UnitStorage {
        id: identity.finish(),
        universe,
        universe_version: std::sync::Arc::new("1.0.0".into()),
        occurrence: 0,
        span: Some(SpanStorage::new(a.id(), a.digest(), 0, a.len())),
        path: vec![].into(),
    }
}
fn units(a: &ArtifactStorage) -> Vec<UnitStorage> {
    if a.profile().id() == "example-domain" {
        let mut obligation = unit(a, Universe::DomainObligations, b"domain_obligations");
        obligation.span = Some(SpanStorage::new(
            a.id(),
            a.digest(),
            a.len() - 6,
            a.len() - 1,
        ));
        obligation.path = std::sync::Arc::new(vec![if a.len() == 17 {
            "enabled".into()
        } else {
            "unrelated".into()
        }]);
        obligation.id = sha256(&serde_json::to_vec(&obligation).unwrap());
        vec![unit(a, Universe::SourceBytes, b"source_bytes"), obligation]
    } else {
        [
            (Universe::SourceBytes, b"source_bytes".as_slice()),
            (Universe::LexicalTrivia, b"lexical_trivia"),
            (Universe::Syntax, b"syntax"),
            (Universe::TypedValues, b"typed_values"),
        ]
        .into_iter()
        .map(|(u, tag)| unit(a, u, tag))
        .collect()
    }
}
fn bytes(context: &InvocationContext<'_>, artifact: &ArtifactRef<'_>) -> Result<Vec<u8>> {
    let mut bytes = vec![0; artifact.bytes as usize];
    let mut offset = 0;
    while offset < bytes.len() {
        let n = context
            .reader
            .read_at(artifact, offset as u64, &mut bytes[offset..])
            .map_err(|_| Error::missing("read"))?;
        if n == 0 {
            return Err(Error::missing("short read"));
        }
        offset += n;
    }
    Ok(bytes)
}
struct BooleanProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    original: &'a ArtifactStorage,
    denied: &'a std::cell::Cell<bool>,
    forward_calls: &'a std::cell::Cell<usize>,
    failure_mode: &'a str,
}
impl OperationProvider for BooleanProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        let mut execute = || -> Result<()> {
            let invocation = context.invocation;
            let mut declarations = Vec::new();
            for resource in invocation
                .resources
                .resources
                .iter()
                .filter(|r| r.artifact.role.0 == "output-declaration")
            {
                declarations.push(build::DeclarationStorage::from_json(&bytes(
                    context,
                    resource.artifact,
                )?)?);
            }
            let emit = |role: &str, content: &[u8], sink: &mut dyn OutputSink| -> Result<()> {
                let declaration = declarations
                    .iter()
                    .find(|d| d.with_view(|view| view.role.0 == role))
                    .ok_or_else(|| Error::missing(role))?;
                let stream = declaration
                    .with_view(|d| sink.begin(d))
                    .map_err(|_| Error::limit("begin"))?;
                if !content.is_empty() {
                    sink.write(stream, content)
                        .map_err(|_| Error::limit("write"))?;
                }
                sink.end(stream).map_err(|_| Error::invalid("end", "end"))?;
                Ok(())
            };
            let input = invocation.inputs[0];
            let original = bytes(context, input)?;
            if ![
                b"false".as_slice(),
                b"true",
                br#"{"enabled":false}"#,
                br#"{"unrelated":false}"#,
            ]
            .contains(&original.as_slice())
            {
                return Err(Error::invalid(
                    "boolean_grammar",
                    "strict fixture grammar rejection",
                ));
            }
            let config: Value =
                serde_json::from_slice(&bytes(context, invocation.operation.config.artifact)?)
                    .unwrap();
            match invocation.operation.operation {
                Operation::Index => {
                    let mut inventory = Vec::new();
                    for artifact in invocation.inputs {
                        let data = bytes(context, artifact)?;
                        if ![
                            b"false".as_slice(),
                            b"true",
                            br#"{"enabled":false}"#,
                            br#"{"unrelated":false}"#,
                        ]
                        .contains(&data.as_slice())
                        {
                            return Err(Error::invalid(
                                "boolean_grammar",
                                "invalid original, not a recovered substitute",
                            ));
                        }
                        inventory.extend(units(&ArtifactStorage::from_view(artifact)?));
                    }
                    if (self.failure_mode == "extractor-wrong-owner" && input.id.0 == "original")
                        || (self.failure_mode == "output-extractor-wrong-owner"
                            && input.id.0 == "primary")
                        || (self.failure_mode == "reconstruction-extractor-wrong-owner"
                            && input.id.0 == "reconstructed")
                    {
                        let span = inventory[0].span.as_mut().unwrap();
                        *span =
                            SpanStorage::new("foreign-owner", span.digest(), span.start, span.end);
                    }
                    emit(
                        "source-units",
                        &serde_json::to_vec(&inventory).unwrap(),
                        sink,
                    )?;
                    if declarations
                        .iter()
                        .any(|d| d.with_view(|v| v.role.0 == "empty-inventories"))
                    {
                        let mut empty = json!({
                            "format":"regen.empty-source-inventories/1",
                            "artifact":input,
                            "configuration":invocation.operation.config.artifact,
                            "universes":[{"universe":"program_branches","universe_version":"2.1.0"}]
                        });
                        match self.failure_mode {
                            "empty-replay" => empty["artifact"]["sha256"] = json!(sha256(b"true")),
                            "empty-config" => {
                                empty["configuration"]["sha256"] = json!(sha256(b"stale"))
                            }
                            "empty-duplicate" => {
                                let row = empty["universes"][0].clone();
                                empty["universes"].as_array_mut().unwrap().push(row);
                            }
                            _ => {}
                        }
                        emit(
                            "empty-inventories",
                            &serde_json::to_vec(&empty).unwrap(),
                            sink,
                        )?;
                    }
                }
                Operation::Compare => {
                    if self.failure_mode.starts_with("comparator-diagnostic") {
                        let diagnostic = Diagnostic {
                            code: &Id("comparison_warning"),
                            severity: DiagnosticSeverity::Warning,
                            message: &Text("native comparison warning"),
                            phase: DiagnosticPhase::Input,
                            related_ids: &[],
                            spans: &[],
                            units: &[],
                        };
                        let _ = sink.diagnostic(&diagnostic);
                        if self.failure_mode != "comparator-diagnostics" {
                            let _ = sink.diagnostic(&Diagnostic {
                                code: &Id(
                                    if self.failure_mode == "comparator-diagnostic-protocol" {
                                        "bad id"
                                    } else {
                                        "comparison_failure"
                                    },
                                ),
                                severity: DiagnosticSeverity::Error,
                                ..diagnostic
                            });
                            return Err(Error::invalid(
                                "comparison_failure",
                                "native comparator failure",
                            ));
                        }
                    }
                    let right = bytes(context, invocation.inputs[1])?;
                    let equal = if config["policy"]["id"]["id"] == "constant-true-policy" {
                        true
                    } else {
                        original == right
                    };
                    let contextual = declarations
                        .iter()
                        .any(|d| d.with_view(|view| view.role.0 == "checked-mappings"));
                    let dimension = if contextual {
                        Dimension::StructuralPreservation
                    } else if invocation.evaluation.expected_relation.is_some() {
                        Dimension::ForwardDomainValidation
                    } else {
                        Dimension::SemanticRoundTrip
                    };
                    let verdict = if equal { Verdict::Pass } else { Verdict::Fail };
                    let reason = Text("actual two-input comparison under pinned policy");
                    let result = DimensionResult {
                        dimension: &dimension,
                        verdict: &verdict,
                        reason: &reason,
                        evidence: &[],
                        comparison_artifacts: invocation.inputs,
                        expected_relation: invocation.evaluation.expected_relation,
                    };
                    emit("comparison", &serde_json::to_vec(&result).unwrap(), sink)?;
                    if contextual {
                        let source = ArtifactStorage::from_view(invocation.inputs[0])?;
                        let target = ArtifactStorage::from_view(invocation.inputs[1])?;
                        let source_units = units(&source);
                        let target_units = units(&target);
                        for (role, expected) in [
                            ("mapping-source-units", &source_units),
                            ("mapping-output-units", &target_units),
                        ] {
                            let supplied = invocation
                                .inputs
                                .iter()
                                .find(|a| a.role.0 == role)
                                .ok_or_else(|| Error::missing(role))?;
                            let actual: Vec<UnitStorage> =
                                serde_json::from_slice(&bytes(context, supplied)?).unwrap();
                            if &actual != expected {
                                return Err(Error::invalid(
                                    "independent_units",
                                    "supplied occurrence ledger differs from independently re-extracted Boolean grammar",
                                ));
                            }
                        }
                        let requested = invocation
                            .inputs
                            .iter()
                            .find(|a| a.role.0 == "mapping-dispositions")
                            .unwrap();
                        let requested: Vec<DispositionStorage> =
                            serde_json::from_slice(&bytes(context, requested)?).unwrap();
                        let edges: Vec<_> = if equal {
                            source_units.iter().zip(&target_units).filter(|(a,_)|requested.iter().any(|r|r.unit==**a&&matches!(r.disposition,DispositionRecordDisposition::Mapped|DispositionRecordDisposition::Passthrough))).map(|(a,b)|json!({"output":{"kind":"known","selector":{"span":b.span,"json_pointer":null},"unit":b},"sources":[{"kind":"known","selector":{"span":a.span,"json_pointer":null},"unit":a}],"relation":"copy","operation":invocation.operation,"reason":"independent exact Boolean occurrence comparison"})).collect()
                        } else {
                            Vec::new()
                        };
                        emit("checked-mappings",&serde_json::to_vec(&json!({"format":"regen.provenance/1","invocation_sha256":sha256(&serde_json::to_vec(invocation).unwrap()),"edges":edges})).unwrap(),sink)?;
                    }
                }
                Operation::Parse => {
                    if matches!(
                        self.failure_mode,
                        "parser-failure-report" | "parser-timeout-report"
                    ) {
                        emit("dispositions", b"[]", sink)?;
                        if self.failure_mode == "parser-timeout-report" {
                            std::thread::sleep(std::time::Duration::from_millis(
                                invocation.limits.wall_ms + 5,
                            ));
                            return Err(Error::new(
                                Disposition::Timeout,
                                "fixture_timeout",
                                "parser deadline expired after completed prefix report",
                            ));
                        }
                        return Err(Error::invalid(
                            "fixture_parse",
                            "strict parse rejected with completed prefix report",
                        ));
                    }
                }
                Operation::Transform | Operation::Serialize => {
                    if *invocation.operation.operation == Operation::Transform {
                        self.forward_calls.set(self.forward_calls.get() + 1);
                    }
                    if config["mode"] == "probe-original" {
                        self.original.with_view(|a| {
                            let mut b = [0; 8];
                            self.denied
                                .set(context.reader.read_at(a, 0, &mut b).is_err());
                        });
                    }
                    let output = match config["mode"].as_str().unwrap() {
                        "flip" | "mapped-flip" | "implementation-oracle-flip" => {
                            if original == b"false" {
                                b"true".to_vec()
                            } else {
                                b"false".to_vec()
                            }
                        }
                        "false" => b"false".to_vec(),
                        "malformed" => br#"{"x":"#.to_vec(),
                        "domain-shift" => br#"{"unrelated":false}"#.to_vec(),
                        _ => original.clone(),
                    };
                    let declaration = declarations
                        .iter()
                        .find(|d| d.with_view(|view| view.role.0 == "source"))
                        .unwrap();
                    let metadata = declaration.with_view(|d| {
                        ArtifactStorage::capture(
                            d.id.0,
                            d.role.0,
                            d.media_type,
                            BindingStorage::new(
                                d.profile.id.0,
                                d.profile.version.0,
                                d.profile.sha256.0,
                            )?,
                            &output,
                        )
                    })?;
                    emit("source", &output, sink)?;
                    if *invocation.operation.operation == Operation::Transform {
                        let original_metadata = ArtifactStorage::from_view(input)?;
                        let originals = units(&original_metadata);
                        let outputs = units(&metadata);
                        let selected_loss = if config["mode"] == "excluded-identity" {
                            let artifact = invocation
                                .resources
                                .resources
                                .iter()
                                .find(|r| r.artifact.role.0 == "loss-policy")
                                .ok_or_else(|| Error::missing("selected test loss"))?
                                .artifact;
                            Some(BindingStorage::new(
                                artifact.id.0,
                                artifact.profile.version.0,
                                artifact.sha256.0,
                            )?)
                        } else {
                            None
                        };
                        let mapped = matches!(
                            config["mode"].as_str(),
                            Some("mapped-flip" | "mapped-identity" | "domain-shift")
                        );
                        let mut dispositions:Vec<_>=originals.iter().zip(&outputs).map(|(a,b)|DispositionStorage{unit:a.clone(),disposition:if selected_loss.is_some(){DispositionRecordDisposition::Excluded}else if mapped{DispositionRecordDisposition::Mapped}else if original==output{DispositionRecordDisposition::Passthrough}else{DispositionRecordDisposition::Failed},outputs:if selected_loss.is_none()&&(original==output||mapped){vec![b.clone()]}else{vec![]},policy:selected_loss.clone(),reason:"observed Boolean source relation; selection is not independent authorization".into()}).collect();
                        let mut provenance = json!({"format":"regen.provenance/1","invocation_sha256":sha256(&serde_json::to_vec(invocation).unwrap()),"edges":originals.iter().zip(&outputs).map(|(a,b)|json!({"output":{"kind":"known","selector":{"span":b.span,"json_pointer":null},"unit":b},"sources":[{"kind":"known","selector":{"span":a.span,"json_pointer":null},"unit":a}],"relation":if original==output{"copy"}else{"derived"},"operation":invocation.operation,"reason":"actual Boolean operation contributor"})).collect::<Vec<_>>()});
                        let mut inventory = json!({"format":"regen.outputs/1","request_id":invocation.request_id,"entries":[{"artifact":metadata,"kind":"primary_required"}],"inverse_mode":invocation.evaluation.inverse_mode,"disclosure_state":"complete","disclosures":[],"source_carrying_codec":false});
                        match self.failure_mode {
                            "completed-inventory-request" => {
                                inventory["request_id"] = json!("foreign-request")
                            }
                            "completed-inventory-output" => {
                                inventory["entries"][0]["artifact"]["sha256"] =
                                    json!(sha256(b"true"))
                            }
                            "completed-disclosure-resource" | "completed-bound-resource" => {
                                let disclosed = if self.failure_mode == "completed-bound-resource" {
                                    invocation
                                        .resources
                                        .resources
                                        .iter()
                                        .find(|r| r.artifact.role.0 == "structural-source")
                                        .unwrap()
                                        .artifact
                                        .id
                                        .0
                                } else {
                                    "foreign-resource"
                                };
                                inventory["disclosures"] = json!([{
                                    "source":{"artifact_id":disclosed,"sha256":input.sha256,"start":0,"end":input.bytes},
                                    "destination":{"span":{"artifact_id":metadata.id(),"sha256":metadata.digest(),"start":0,"end":metadata.len()},"json_pointer":null},
                                    "kind":"raw_source_copy","extent":"full",
                                    "encoding":{"id":"identity","version":"1.0.0","sha256":sha256(b"identity")},
                                    "purpose":"bounded fixture source disclosure","required_for_inverse":false
                                }]);
                                inventory["source_carrying_codec"] = json!(true);
                            }
                            "completed-provenance-invocation" => {
                                provenance["invocation_sha256"] =
                                    json!(sha256(b"foreign-invocation"))
                            }
                            "completed-provenance-owner" => {
                                provenance["edges"][0]["sources"][0]["selector"]["span"]["artifact_id"] =
                                    json!("foreign-resource");
                            }
                            "completed-disposition-count" => {
                                dispositions.pop();
                            }
                            "completed-invalid-report" => provenance = json!({}),
                            _ => {}
                        }
                        emit(
                            "output-inventory",
                            &serde_json::to_vec(&inventory).unwrap(),
                            sink,
                        )?;
                        emit(
                            "dispositions",
                            &serde_json::to_vec(&dispositions).unwrap(),
                            sink,
                        )?;
                        if self.failure_mode == "failure-incomplete-report" {
                            let declaration = declarations
                                .iter()
                                .find(|declaration| {
                                    declaration.with_view(|view| view.role.0 == "provenance")
                                })
                                .unwrap();
                            let stream = declaration
                                .with_view(|declaration| sink.begin(declaration))
                                .unwrap();
                            sink.write(stream, &serde_json::to_vec(&provenance).unwrap())
                                .unwrap();
                        } else {
                            emit(
                                "provenance",
                                &if self.failure_mode == "failure-invalid-report" {
                                    b"{}".to_vec()
                                } else {
                                    serde_json::to_vec(&provenance).unwrap()
                                },
                                sink,
                            )?;
                        }
                        if self.failure_mode.starts_with("effective-report-") {
                            // The root array is one extra control value beyond
                            // this invocation's actual selected units ceiling.
                            let audit = vec![0u8; invocation.limits.units as usize];
                            emit("audit", &serde_json::to_vec(&audit).unwrap(), sink)?;
                            if self.failure_mode == "effective-report-failed" {
                                return Err(Error::missing(
                                    "failure after oversized control-value report",
                                ));
                            }
                        }
                        if self.failure_mode == "failure-timeout-report" {
                            std::thread::sleep(std::time::Duration::from_millis(
                                invocation.limits.wall_ms + 5,
                            ));
                            return Err(Error::new(
                                Disposition::Timeout,
                                "fixture_timeout",
                                "transform deadline expired after completed reports",
                            ));
                        }
                        if self.failure_mode.starts_with("failure-") {
                            return Err(Error::missing(
                                "fixture transform failed after staged output/report emission",
                            ));
                        }
                    }
                }
                _ => {
                    return Err(Error::new(
                        Disposition::Unsupported,
                        "operation",
                        "operation",
                    ));
                }
            }
            Ok(())
        };
        execute().map_or_else(|e| e.disposition, |()| Disposition::Completed)
    }
}
pub struct Mapping<'a> {
    pub stage: &'a str,
    pub result_schema: Option<&'a [u8]>,
    #[cfg(feature = "executable")]
    pub native: Option<&'a build::executable::ExecutableProvider<'a>>,
}
impl std::fmt::Debug for Mapping<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mapping")
            .field("stage", &self.stage)
            .finish_non_exhaustive()
    }
}
pub fn run<T>(
    forward_mode: &str,
    inverse_mode: &str,
    constant_true: bool,
    use_result: impl FnOnce(assurance::AssuranceEvaluation) -> T,
) -> Result<T> {
    run_configured(forward_mode, inverse_mode, constant_true, None, use_result)
}
pub fn run_configured<T>(
    forward_mode: &str,
    inverse_mode: &str,
    constant_true: bool,
    mapping: Option<Mapping<'_>>,
    use_result: impl FnOnce(assurance::AssuranceEvaluation) -> T,
) -> Result<T> {
    with_fixture(
        forward_mode,
        inverse_mode,
        constant_true,
        mapping,
        |_| {},
        |plan, plan_bytes, reader, registry, _| {
            let evaluation = assurance::evaluate_bound(
                plan,
                plan_bytes,
                "boolean-experiment",
                reader,
                registry,
                &NeverCancel,
            )?;
            Ok(use_result(evaluation))
        },
    )
}
pub fn with_fixture<T>(
    forward_mode: &str,
    inverse_mode: &str,
    constant_true: bool,
    mapping: Option<Mapping<'_>>,
    mutate: impl FnOnce(&mut Value),
    use_plan: impl FnOnce(
        &BuildPlan<'_>,
        &[u8],
        &dyn ArtifactReader,
        &build::ProviderRegistry<'_>,
        &std::cell::Cell<usize>,
    ) -> Result<T>,
) -> Result<T> {
    with_fixture_provider(
        forward_mode,
        inverse_mode,
        constant_true,
        mapping,
        mutate,
        |plan, bytes, reader, registry, calls, _| use_plan(plan, bytes, reader, registry, calls),
    )
}
pub fn with_fixture_provider<T>(
    forward_mode: &str,
    inverse_mode: &str,
    constant_true: bool,
    mapping: Option<Mapping<'_>>,
    mutate: impl FnOnce(&mut Value),
    use_plan: impl FnOnce(
        &BuildPlan<'_>,
        &[u8],
        &dyn ArtifactReader,
        &build::ProviderRegistry<'_>,
        &std::cell::Cell<usize>,
        &dyn OperationProvider,
    ) -> Result<T>,
) -> Result<T> {
    let limits = Limits::bounded();
    let observed_package = &*PACKAGE;
    let grammar: &[u8] = if forward_mode == "domain-shift" {
        b"exact JSON objects {enabled:false} and {unrelated:false}; required enabled field obligation"
    } else {
        b"false | true; exact ASCII Boolean token; no whitespace or recovery"
    };
    let custom_schema=br#"{"$id":"urn:example:boolean-config:1","type":"object","properties":{"mode":{"type":"string","enum":["identity","flip","false","probe-original","mapped-flip","mapped-identity","excluded-identity","malformed","domain-shift","oracle-identity","invalid-original","implementation-oracle","implementation-oracle-flip","failure-report","failure-incomplete-report","failure-invalid-report","parser-failure-report","failure-timeout-report","parser-timeout-report"]},"loss_policy":{"$ref":"urn:regen:contract:common:1#/$defs/BoundDocument"}},"required":["mode"],"additionalProperties":false}"#;
    let result_schema=br#"{"$id":"urn:example:boolean-results:1","oneOf":[{"$ref":"urn:regen:contract:common:1#/$defs/OutputInventory"},{"$ref":"urn:regen:contract:common:1#/$defs/ProvenanceMap"},{"$ref":"urn:regen:contract:common:1#/$defs/DimensionResult"},{"type":"array","items":{"oneOf":[{"$ref":"urn:regen:contract:common:1#/$defs/UnitRef"},{"$ref":"urn:regen:contract:common:1#/$defs/DispositionRecord"}]},"minItems":0,"maxItems":1000000}]}"#;
    let mut custom_schema: Value = serde_json::from_slice(custom_schema).unwrap();
    custom_schema["properties"]["mode"]["enum"]
        .as_array_mut()
        .unwrap()
        .extend(
            [
                "empty-branches",
                "empty-missing",
                "empty-replay",
                "empty-config",
                "empty-duplicate",
                "extractor-wrong-owner",
                "output-extractor-wrong-owner",
                "reconstruction-extractor-wrong-owner",
                "completed-inventory-request",
                "completed-inventory-output",
                "completed-disclosure-resource",
                "completed-bound-resource",
                "completed-provenance-invocation",
                "completed-provenance-owner",
                "completed-disposition-count",
                "completed-invalid-report",
                "bound-resource-inverse",
                "effective-report-completed",
                "effective-report-failed",
                "comparator-diagnostics",
                "comparator-diagnostic-failure",
                "comparator-diagnostic-limit",
                "comparator-diagnostic-protocol",
            ]
            .map(|mode| json!(mode)),
        );
    let custom_schema = serde_json::to_vec(&custom_schema).unwrap();
    let custom_schema = custom_schema.as_slice();
    let mut result_schema: Value = serde_json::from_slice(result_schema).unwrap();
    result_schema["oneOf"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::from_slice(EMPTY_INVENTORIES_SCHEMA_BYTES).unwrap());
    if forward_mode.starts_with("effective-report-") {
        result_schema["oneOf"].as_array_mut().unwrap().push(json!({
            "type": "array", "items": {"type": "integer"}, "minItems": 1
        }));
    }
    let result_schema = serde_json::to_vec(&result_schema).unwrap();
    let result_schema = result_schema.as_slice();
    let profile = BindingStorage::new(
        if forward_mode == "domain-shift" {
            "example-domain"
        } else {
            "example-boolean"
        },
        "1.0.0",
        sha256(grammar),
    )?;
    let common = BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        build::COMMON_SCHEMA_SHA256,
    )?;
    let custom = BindingStorage::new(
        "urn:example:boolean-config:1",
        "1.0.0",
        sha256(custom_schema),
    )?;
    let results = BindingStorage::new(
        "urn:example:boolean-results:1",
        "1.0.0",
        sha256(result_schema),
    )?;
    profile.with_view(|profile|common.with_view(|common|custom.with_view(|custom|results.with_view(|results|{
        let data=MediaProfile{media_type:"application/x-boolean",profile};let reports=MediaProfile{media_type:"application/json",profile:common};let media=[&data,&reports];let streaming=Bool(false);
        let operation_ids=[Operation::Transform,Operation::Serialize,Operation::Index,Operation::Compare,Operation::Parse];
        let mut provider_limits = limits;
        if forward_mode.starts_with("effective-report-") { provider_limits.units = 1000; }
        let operations:Vec<_>=operation_ids.iter().map(|operation|OperationDescriptor{operation,inputs:&media,outputs:&media,config_schema:if [Operation::Transform,Operation::Serialize].contains(operation){custom}else{common},result_schema:results,determinism:OperationDescriptorDeterminism::PureDeterministic,inverse_relations:&[],limits:if *operation==Operation::Transform{&provider_limits}else{&limits},required_capabilities:&[],streaming:&streaming}).collect();
        let operations:Vec<_>=operations.iter().collect();let id=Id("example.boolean");let version=Version("1.0.0");let package_hash=observed_package.sha256();let package_digest=Digest(package_hash);let target=Id("compiled-pure");let targets=[&target];
        let descriptor=AdapterDescriptor{format:AdapterDescriptorFormat,id:&id,version:&version,package_sha256:&package_digest,contract_major:AdapterDescriptorContractMajor,minor_min:AdapterDescriptorMinorMin,minor_max:AdapterDescriptorMinorMax,operations:&operations,license_expression:"Apache-2.0",notices:&[],dependencies:&[],targets:&targets};
        let descriptor_bytes=build::descriptor_json(&descriptor,limits.control_bytes)?;let runtime=b"{\"format\":\"example.boolean.runtime/1\",\"ambient\":false}";
        let identity=build::ExecutionIdentity{adapter_id:id.0,version:version.0,package:observed_package,descriptor:&descriptor_bytes,runtime_closure:runtime};
        let original_bytes:&[u8]=match forward_mode{"domain-shift"=>br#"{"enabled":false}"#,"invalid-original"=>b"{",_=>b"false"};
        let original=ArtifactStorage::capture("original","source","application/x-boolean",BindingStorage::new(profile.id.0,profile.version.0,profile.sha256.0)?,original_bytes)?;
        let denied=std::cell::Cell::new(false);let forward_calls=std::cell::Cell::new(0);
        let provider=BooleanProvider{descriptor:&descriptor,original:&original,denied:&denied,forward_calls:&forward_calls,failure_mode:forward_mode};let mut registry=build::ProviderRegistry::default();registry.register(None,&provider,&identity,&limits)?;
        #[cfg(feature="executable")]
        let native_identity=mapping.as_ref().and_then(|m|m.native).map(|provider|provider.identity());
        #[cfg(feature="executable")]
        if let Some(native)=mapping.as_ref().and_then(|m|m.native){registry.register_executable(None,native,native_identity.as_ref().unwrap(),&limits)?;}
        let implementation=json!({"adapter_id":id.0,"version":version.0,"package_sha256":package_hash,"descriptor_sha256":sha256(&descriptor_bytes),"runtime_closure":{"sha256":sha256(runtime),"bytes":runtime.len()}});
        let mut blobs:Vec<(ArtifactStorage,Vec<u8>)>=vec![(original.clone(),original_bytes.to_vec())];
        let mut add=|id:&str,role:&str,profile:&Binding<'_>,data:Vec<u8>|->Result<Value>{let artifact=ArtifactStorage::capture(id,role,if ["expected-output","source","structural-source"].contains(&role){"application/x-boolean"}else{"application/json"},BindingStorage::new(profile.id.0,profile.version.0,profile.sha256.0)?,&data)?;let value=serde_json::to_value(&artifact).unwrap();blobs.push((artifact,data));Ok(value)};
        let schema_common=add("common-schema","schema",common,COMMON_SCHEMA_BYTES.to_vec())?;let schema_custom=add("custom-schema","schema",custom,custom_schema.to_vec())?;let schema_results=add("result-schema","schema",results,result_schema.to_vec())?;
        let mapping_schema=if let Some(bytes)=mapping.as_ref().and_then(|m|m.result_schema){let binding=BindingStorage::new("urn:regen:fixture:mapping-results:1","1.0.0",sha256(bytes))?;Some(binding.with_view(|binding|add("mapping-result-schema","schema",binding,bytes.to_vec()))?)}else{None};
        let loss_schema_bytes=br#"{"$id":"urn:example:loss:1","type":"object","properties":{"format":{"const":"example.loss/1"},"permission":{"const":"requires-independent-checker"}},"required":["format","permission"],"additionalProperties":false}"#;
        let loss_binding=BindingStorage::new("urn:example:loss:1","1.0.0",sha256(loss_schema_bytes))?;
        let(loss_schema,loss_artifact)=loss_binding.with_view(|binding|Ok((add("loss-schema","schema",binding,loss_schema_bytes.to_vec())?,add("declared-loss","loss-policy",binding,br#"{"format":"example.loss/1","permission":"requires-independent-checker"}"#.to_vec())?)))?;
        let mut forward_config=json!({"mode":forward_mode});
        if forward_mode=="excluded-identity"{forward_config["loss_policy"]=json!({"artifact":loss_artifact,"schema":loss_binding});}
        let config_forward=add("forward-config","config",custom,serde_json::to_vec(&forward_config).unwrap())?;let config_inverse=add("inverse-config","config",custom,serde_json::to_vec(&json!({"mode":inverse_mode})).unwrap())?;
        let included_source = match forward_mode {
            "completed-bound-resource" => Some(add("included-source", "structural-source", profile, b"false".to_vec())?),
            "bound-resource-inverse" => Some(add("included-source", "structural-source", profile, b"true".to_vec())?),
            _ => None,
        };
        let extract=json!({"format":"regen.extract-config/1","profile":profile,"universes":if forward_mode=="domain-shift"{vec!["source_bytes","domain_obligations"]}else if forward_mode.starts_with("empty-"){vec!["source_bytes","lexical_trivia","syntax","typed_values","program_branches"]}else{vec!["source_bytes","lexical_trivia","syntax","typed_values"]},"include_unexecuted_branches":true,"malformed_intervals":"retain_unknown"});let config_extract=add("extract-config","config",common,serde_json::to_vec(&extract).unwrap())?;
        let config_parse=add("parse-config","config",common,serde_json::to_vec(&json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"})).unwrap())?;
        let grammar_resource=add("boolean-grammar","schema",profile,grammar.to_vec())?;
        let equivalence=json!({"id":{"id":if constant_true{"constant-true-policy"}else{"boolean-equality"},"version":"1.0.0","sha256":sha256(grammar)},"object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"kind_equal","unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved","trivia":"significant","datetime":"typed_components","allowed_losses":if forward_mode=="excluded-identity"{vec!["declared-loss"]}else{vec![]}});
        let config_compare=add("compare-config","config",common,serde_json::to_vec(&json!({"format":"regen.compare-config/1","policy":equivalence,"expected_relation":null})).unwrap())?;
        let mut oracle_resources=Vec::new();
        let relation=if forward_mode=="oracle-identity" {
            let selected=add("selected-oracle","source",profile,b"false".to_vec())?;
            let unused=add("unused-oracle","expected-output",profile,b"true".to_vec())?;
            let manifest=add("oracle-manifest","expected-manifest",common,serde_json::to_vec(&vec![selected.clone()]).unwrap())?;
            oracle_resources.extend([selected.clone(),unused,manifest.clone(),config_compare.clone()]);
            json!({"id":{"id":"boolean-domain","version":"1.0.0","sha256":sha256(grammar)},"specification":{"sha256":sha256(grammar),"bytes":grammar.len()},"policy":{"artifact":config_compare,"schema":common},"oracle":{"kind":"expected_artifacts","manifest":manifest,"artifacts":[selected]},"selection_manifest":manifest})
        }else if forward_mode.starts_with("implementation-oracle") {
            let oracle=json!({"implementation":implementation,"operation":"compare","profile":profile,"config":{"artifact":config_compare,"schema":common}});
            let selection=add("oracle-selection","relation-selection",common,serde_json::to_vec(&json!({"operation":oracle,"policy":equivalence})).unwrap())?;
            let unused=add("unused-oracle","expected-output",profile,b"false".to_vec())?;
            oracle_resources.push(unused);
            oracle_resources.extend([selection.clone(),config_compare.clone()]);
            json!({"id":{"id":"boolean-domain","version":"1.0.0","sha256":sha256(grammar)},"specification":{"sha256":sha256(grammar),"bytes":grammar.len()},"policy":{"artifact":config_compare,"schema":common},"oracle":{"kind":"implementation","operation":oracle},"selection_manifest":selection})
        }else{Value::Null};
        let operation=|kind:&str,artifact:&Value,schema:&Binding<'_>|json!({"implementation":implementation,"operation":kind,"profile":profile,"config":{"artifact":artifact,"schema":schema}});
        let forward=operation("transform",&config_forward,custom);let inverse=operation("serialize",&config_inverse,custom);let extractor=operation("index",&config_extract,common);let comparator=operation("compare",&config_compare,common);
        let parser=operation("parse",&config_parse,common);
        #[cfg(feature="executable")]
        let extractor=if mapping.as_ref().is_some_and(|m|m.stage=="native-extractor") {
            let native=native_identity.as_ref().unwrap();let mut extractor=extractor;
            extractor["implementation"]=json!({"adapter_id":native.adapter_id,"version":native.version,"package_sha256":native.package.sha256(),"descriptor_sha256":sha256(native.descriptor),"runtime_closure":{"sha256":sha256(native.runtime_closure),"bytes":native.runtime_closure.len()}});extractor
        }else{extractor};
        #[cfg(feature="executable")]
        let parser=if mapping.as_ref().is_some_and(|m|m.stage=="native-parser") {
            let native=native_identity.as_ref().unwrap();let mut parser=parser;
            parser["implementation"]=json!({"adapter_id":native.adapter_id,"version":native.version,"package_sha256":native.package.sha256(),"descriptor_sha256":sha256(native.descriptor),"runtime_closure":{"sha256":sha256(native.runtime_closure),"bytes":native.runtime_closure.len()}});parser
        }else{parser};
        let mapping_operation=comparator.clone();
        #[cfg(feature="executable")]
        let mapping_operation=if let Some(native)=native_identity.as_ref(){let mut operation=mapping_operation;operation["implementation"]=json!({"adapter_id":native.adapter_id,"version":native.version,"package_sha256":native.package.sha256(),"descriptor_sha256":sha256(native.descriptor),"runtime_closure":{"sha256":sha256(native.runtime_closure),"bytes":native.runtime_closure.len()}});operation}else{mapping_operation};
        let validator=add("boolean-validator","format-validator",common,serde_json::to_vec(&parser).unwrap())?;
        let policy=json!({"dimensions":["format_validity","structural_reconciliation","structural_preservation","semantic_round_trip","host_byte_round_trip","forward_domain_validation","input_isolation","determinism_observation"],"equivalence":equivalence,"inverse_mode":"primary_output_only","inverse":inverse,"comparator":comparator,"extractor":extractor,"expected_relation":relation,"isolation":"trusted_in_process","payload_disclosure_required":true});let policy_bytes=serde_json::to_vec(&policy).unwrap();let policy_artifact=add("policy","evaluation-policy",common,policy_bytes.clone())?;
        let platform=add("platform","platform",common,serde_json::to_vec(&json!({"os":"linux","architecture":"x86_64","target":"test-only-local","toolchain":{"id":"rustc","version":"1.99.1","sha256":sha256(b"declared-test-toolchain")},"runtime_closure":{"sha256":sha256(runtime),"bytes":runtime.len()},"environment_sha256":sha256(b"explicit-test-environment"),"isolation":{"requested":"trusted_in_process","actual":"input_isolation_not_enforced","controls":[],"ambient_capabilities":[],"limitations":["in-process test; not native confinement qualification"]}})).unwrap())?;
        let resource=|artifact:Value,kind:&str|json!({"logical_id":format!("{}.json",artifact["id"].as_str().unwrap()),"kind":kind,"artifact":artifact,"base":null});
        let mut nodes=Vec::new();
        let mut stages=vec![
            ("forward",&forward,vec!["original"],vec!["source","output-inventory","dispositions","provenance"]),
            ("extractor",&extractor,vec!["original"],vec!["source-units"]),
            ("output-extractor",&extractor,vec!["primary"],vec!["source-units"]),
            ("inverse",&inverse,vec!["codec-0"],vec!["source"]),
            ("reconstruction-extractor",&extractor,vec!["reconstructed"],vec!["source-units"]),
            ("comparator",&comparator,vec!["original","reconstructed"],vec!["comparison"]),
        ];
        if forward_mode.starts_with("effective-report-") { stages[0].3.push("audit"); }
        if included_source.is_some() {
            stages.push(("extractor-1", &extractor, vec!["included-source"], vec!["source-units"]));
        }
        if forward_mode.starts_with("empty-") && forward_mode != "empty-missing" {
            for (_, operation, _, roles) in &mut stages {
                if operation["operation"] == "index" { roles.push("empty-inventories"); }
            }
        }
        if forward_mode.starts_with("implementation-oracle"){stages.push(("oracle",&comparator,vec!["original","primary"],vec!["comparison"]));}
        if let Some(mapping)=&mapping && !["native-parser","native-extractor"].contains(&mapping.stage){stages.push((mapping.stage,&mapping_operation,vec!["original","primary","mapping-source-units-0","mapping-output-units-0","mapping-dispositions","mapping-provenance","mapping-manifest"],vec!["comparison","checked-mappings"]));}
        for(stage,op,input_ids,roles)in stages{
            let mut resources=vec![resource(schema_common.clone(),"schema"),resource(schema_custom.clone(),"schema"),resource(schema_results.clone(),"schema")];let mut outputs=Vec::new();
            if (stage=="mapping-comparator" || (op["operation"]=="index" && mapping.as_ref().is_some_and(|m|m.stage=="native-extractor"))) && let Some(schema)=&mapping_schema{resources.push(resource(schema.clone(),"schema"));}
            for role in roles{let report=role!="source";let output_id=if role=="source"{if stage=="forward"{"primary".into()}else{"reconstructed".into()}}else{format!("{stage}-{role}")};let declaration=json!({"id":output_id,"role":role,"media_type":if report{"application/json"}else{"application/x-boolean"},"profile":if report{serde_json::to_value(common).unwrap()}else{serde_json::to_value(profile).unwrap()},"kind":if report{"report"}else{"primary_required"},"maximum_bytes":65536});let artifact=add(&format!("decl-{stage}-{role}"),"output-declaration",common,serde_json::to_vec(&declaration).unwrap())?;resources.push(resource(artifact,"data"));outputs.push(json!({"role":role,"minimum":1,"maximum":1,"media_profiles":[{"media_type":declaration["media_type"],"profile":declaration["profile"]}],"kind":declaration["kind"]}));}
            if stage == "forward" && let Some(artifact) = &included_source {
                resources.push(resource(artifact.clone(), "data"));
            }
            if stage=="forward"{resources.push(resource(policy_artifact.clone(),"data"));resources.push(resource(platform.clone(),"data"));}
            if stage=="forward"{resources.extend(oracle_resources.iter().cloned().map(|artifact|resource(artifact,"data")));}
            if stage=="forward"&&forward_mode=="excluded-identity"{resources.extend([resource(loss_schema.clone(),"schema"),resource(loss_artifact.clone(),"data")]);}
            if ["forward","inverse"].contains(&stage) { resources.extend([resource(grammar_resource.clone(),"schema"),resource(config_parse.clone(),"data"),resource(validator.clone(),"data")]); }
            let resources=json!({"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)});
            let mapping_roles=["mapping-original","mapping-output","mapping-source-units","mapping-output-units","mapping-dispositions","mapping-provenance","mapping-manifest"];
            nodes.push(json!({"id":stage,"kind":"adapter","operation":op,"inputs":input_ids.iter().enumerate().map(|(index,id)|json!({"role":if stage=="mapping-comparator"{mapping_roles[index]}else if *id=="included-source"{"structural-source"}else{"source"},"artifact_id":id})).collect::<Vec<_>>(),"resources":resources,"outputs":outputs,"depends_on":[]}));
        }
        drop(add);registry.bind_policy_bytes("forward",&policy_bytes,&limits)?;
        let mut plan_value=json!({"format":"regen.build-plan/1","inputs":[original],"nodes":nodes,"destinations":[],"limits":limits});
        mutate(&mut plan_value);
        let provisional=serde_json::to_vec(&plan_value).unwrap();
        let provisional_document=regen_formats::json::Document::parse(&provisional,&limits)?;
        build::wire::with_plan(&provisional_document,|plan| {
            for (i,node) in plan.nodes.iter().enumerate() {
                plan_value["nodes"][i]["resources"]["closure_sha256"]=json!(build::resource_closure_sha256(node.resources)?);
            }
            Ok(())
        })?;
        let plan_bytes=serde_json::to_vec(&plan_value).unwrap();
        let mut reader=BorrowedReader::default();for(a,b)in &blobs{reader.insert(a,b)?;}
        let document=regen_formats::json::Document::parse(&plan_bytes,&limits)?;
        let result=build::wire::with_plan(&document,|plan|use_plan(plan,&plan_bytes,&reader,&registry,&forward_calls,&provider))?;
        if inverse_mode=="probe-original"{assert!(denied.get(),"inverse reader must not expose an original handle even in process");}
        Ok(result)
    }))))
}
