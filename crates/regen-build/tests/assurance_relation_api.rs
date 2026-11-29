// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "json")]
use regen_build::{
    self as build,
    assurance::metadata::{DimensionStorage, RelationStorage},
};
use regen_core::{contracts::*, *};
#[path = "support/assurance.rs"]
pub mod fixture;

struct DomainProvider<'a> {
    descriptor: &'a dyn OperationProvider,
}
impl OperationProvider for DomainProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor.descriptor()
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        let actual = || -> Result<DimensionStorage> {
            let invocation = context.invocation;
            let read = |artifact: &ArtifactRef<'_>| -> Result<Vec<u8>> {
                let mut bytes = vec![0; artifact.bytes as usize];
                let mut offset = 0;
                while offset < bytes.len() {
                    let count = context
                        .reader
                        .read_at(artifact, offset as u64, &mut bytes[offset..])
                        .map_err(|_| Error::missing("actual domain input"))?;
                    if count == 0 {
                        return Err(Error::missing("short domain input"));
                    }
                    offset += count;
                }
                Ok(bytes)
            };
            let left = read(invocation.inputs[0])?;
            let right = read(invocation.inputs[1])?;
            let result = DimensionStorage::new(
                Dimension::ForwardDomainValidation,
                if left == right {
                    Verdict::Pass
                } else {
                    Verdict::Fail
                },
                "actual independently selected Boolean domain relation comparison",
                invocation
                    .inputs
                    .iter()
                    .map(|a| ArtifactStorage::from_view(a))
                    .collect::<Result<_>>()?,
            );
            result.with_expected_relation(
                invocation
                    .evaluation
                    .expected_relation
                    .ok_or_else(|| Error::missing("selected domain relation"))?,
                invocation.limits,
            )
        };
        let emit = || -> Result<()> {
            let result = actual()?;
            let resource = context
                .invocation
                .resources
                .resources
                .iter()
                .find(|r| r.artifact.role.0 == "output-declaration")
                .ok_or_else(|| Error::missing("domain declaration"))?;
            let mut bytes = vec![0; resource.artifact.bytes as usize];
            let count = context
                .reader
                .read_at(resource.artifact, 0, &mut bytes)
                .map_err(|_| Error::missing("domain declaration bytes"))?;
            if count != bytes.len() {
                return Err(Error::missing("short domain declaration"));
            }
            let declaration = build::DeclarationStorage::from_json(&bytes)?;
            let stream = declaration
                .with_view(|d| sink.begin(d))
                .map_err(|_| Error::limit("domain begin"))?;
            sink.write(stream, &serde_json::to_vec(&result).unwrap())
                .map_err(|_| Error::limit("domain report"))?;
            sink.end(stream)
                .map_err(|_| Error::invalid("domain_end", "domain sink end"))?;
            Ok(())
        };
        let mut emit = emit;
        emit().map_or_else(|error| error.disposition, |()| Disposition::Completed)
    }
}
struct PairReader<'a> {
    base: &'a dyn ArtifactReader,
    right: &'a ArtifactStorage,
    bytes: &'a [u8],
}
impl ArtifactReader for PairReader<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        if self.right.matches(artifact) {
            let start = usize::try_from(offset).map_err(|_| ReadError::LimitExceeded)?;
            let bytes = self.bytes.get(start..).ok_or(ReadError::UnknownHandle)?;
            let count = bytes.len().min(buffer.len());
            buffer[..count].copy_from_slice(&bytes[..count]);
            Ok(count)
        } else {
            self.base.read_at(artifact, offset, buffer)
        }
    }
}
#[test]
fn supplied_provider_emits_real_domain_comparison_with_public_borrowed_relation_api() {
    let relation: RelationStorage =
        fixture::run("oracle-identity", "identity", false, |evaluation| {
            evaluation
                .dimensions
                .into_iter()
                .find(|d| d.dimension == Dimension::ForwardDomainValidation)
                .unwrap()
                .expected_relation
                .unwrap()
        })
        .unwrap();
    fixture::with_fixture_provider(
        "identity",
        "identity",
        false,
        None,
        |_| {},
        |plan, _, reader, _, _, selected| {
            let node = plan.nodes.iter().find(|n| n.id.0 == "comparator").unwrap();
            let declarations: Vec<_> = node
                .resources
                .resources
                .iter()
                .filter(|r| r.artifact.role.0 == "output-declaration")
                .map(|r| {
                    let mut bytes = vec![0; r.artifact.bytes as usize];
                    assert_eq!(
                        reader.read_at(r.artifact, 0, &mut bytes).unwrap(),
                        bytes.len()
                    );
                    build::DeclarationStorage::from_json(&bytes).unwrap()
                })
                .collect();
            let id = BindingStorage::new(
                "boolean-equality",
                "1.0.0",
                sha256(b"false | true; exact ASCII Boolean token; no whitespace or recovery"),
            )?;
            id.with_view(|id| {
                relation.with_view(|relation| {
                    // from_view is public and independently validates an owning binding;
                    // a real provider below attaches the same borrowed frozen relation.
                    let owning = RelationStorage::from_view(relation, plan.limits)?;
                    owning.with_view(|view| {
                        assert_eq!(
                            serde_json::to_value(view).unwrap(),
                            serde_json::to_value(relation).unwrap()
                        )
                    });
                    let equivalence = EquivalencePolicy {
                        id,
                        object_order: EquivalencePolicyObjectOrder::Significant,
                        number: EquivalencePolicyNumber::ExactSpelling,
                        negative_zero: EquivalencePolicyNegativeZero::Distinct,
                        nan: EquivalencePolicyNan::KindEqual,
                        unicode: EquivalencePolicyUnicode,
                        absence: EquivalencePolicyAbsence,
                        record_order: EquivalencePolicyRecordOrder,
                        multiplicity: EquivalencePolicyMultiplicity,
                        trivia: EquivalencePolicyTrivia::Significant,
                        datetime: EquivalencePolicyDatetime::TypedComponents,
                        allowed_losses: &[],
                    };
                    let dimensions = [&Dimension::ForwardDomainValidation];
                    let disclosure = Bool(false);
                    let policy = EvaluationPolicy {
                        dimensions: &dimensions,
                        equivalence: &equivalence,
                        inverse_mode: &InverseMode::PrimaryOutputOnly,
                        inverse: None,
                        comparator: Some(node.operation),
                        extractor: node.operation,
                        expected_relation: Some(relation),
                        isolation: EvaluationPolicyIsolation::TrustedInProcess,
                        payload_disclosure_required: &disclosure,
                    };
                    for (bytes, verdict) in [
                        (b"false".as_slice(), Verdict::Pass),
                        (b"true".as_slice(), Verdict::Fail),
                    ] {
                        let profile = plan.inputs[0].profile;
                        let right = ArtifactStorage::capture(
                            "actual-output",
                            "source",
                            "application/x-boolean",
                            BindingStorage::new(profile.id.0, profile.version.0, profile.sha256.0)?,
                            bytes,
                        )?;
                        right.with_view(|right_view| -> Result<()> {
                            let inputs = [plan.inputs[0], right_view];
                            let invocation = Invocation {
                                format: InvocationFormat,
                                request_id: &Id("domain-comparison"),
                                contract_major: InvocationContractMajor,
                                contract_minor: InvocationContractMinor,
                                operation: node.operation,
                                inputs: &inputs,
                                resources: node.resources,
                                limits: plan.limits,
                                expected_outputs: node.outputs,
                                evaluation: &policy,
                            };
                            let reader = PairReader {
                                base: reader,
                                right: &right,
                                bytes,
                            };
                            let context = InvocationContext {
                                invocation: &invocation,
                                reader: &reader,
                                cancellation: &NeverCancel,
                            };
                            let mut sink = build::StagingSink::new(&declarations, plan.limits)?;
                            assert_eq!(
                                DomainProvider {
                                    descriptor: selected
                                }
                                .invoke(&context, &mut sink),
                                Disposition::Completed
                            );
                            let result = sink.finish("domain-comparison")?;
                            let result: DimensionStorage = serde_json::from_slice(
                                result.outputs()[0]
                                    .read_bytes(16_777_216, &regen_core::NeverCancel)
                                    .unwrap()
                                    .as_ref(),
                            )
                            .unwrap();
                            assert_eq!(result.dimension, Dimension::ForwardDomainValidation);
                            assert_eq!(result.verdict, verdict);
                            result.expected_relation.unwrap().with_view(|view| {
                                assert_eq!(
                                    serde_json::to_value(view).unwrap(),
                                    serde_json::to_value(relation).unwrap()
                                )
                            });
                            Ok(())
                        })?;
                    }
                    Ok(())
                })
            })
        },
    )
    .unwrap();
}

#[test]
fn implementation_oracle_uses_acyclic_config_and_actual_independent_comparison() {
    for (mode, expected) in [
        ("implementation-oracle", Verdict::Pass),
        ("implementation-oracle-flip", Verdict::Fail),
    ] {
        fixture::run(mode, "flip", false, |evaluation| {
            let domain = evaluation
                .dimensions
                .iter()
                .find(|d| d.dimension == Dimension::ForwardDomainValidation)
                .unwrap();
            assert_eq!(domain.verdict, expected);
            assert!(domain.expected_relation.is_some());
            assert!(
                evaluation
                    .evidence
                    .iter()
                    .any(|a| a.metadata.role() == "invocation")
            );
        })
        .unwrap();
    }
}
