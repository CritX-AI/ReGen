// SPDX-License-Identifier: Apache-2.0
//! Owning backing for the existing frozen OperationBinding metadata shape.
//! This is fixed control metadata, never a data-format intermediate tree.
use regen_core::{ArtifactStorage, BindingStorage, Error, Result, contracts::*};
use serde::{Deserialize, Serialize};
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Bytes {
    sha256: String,
    #[serde(deserialize_with = "crate::declaration_maximum")]
    bytes: u64,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImplementationStorage {
    adapter_id: String,
    version: String,
    package_sha256: String,
    descriptor_sha256: String,
    runtime_closure: Bytes,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DocumentStorage {
    artifact: ArtifactStorage,
    schema: BindingStorage,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OperationStorage {
    implementation: ImplementationStorage,
    operation: Operation,
    profile: BindingStorage,
    config: DocumentStorage,
}
impl OperationStorage {
    pub(crate) fn from_json(bytes: &[u8], maximum: u64) -> Result<Self> {
        if bytes.len() as u64 > maximum {
            return Err(Error::limit("format validator metadata"));
        }
        let operation: Self = serde_json::from_slice(bytes)
            .map_err(|e| Error::invalid("format_validator", e.to_string()))?;
        operation.validate()?;
        Ok(operation)
    }
    pub(crate) fn validate(&self) -> Result<()> {
        let i = &self.implementation;
        if !regen_core::valid_id(&i.adapter_id)
            || !regen_core::valid_version(&i.version)
            || !regen_core::valid_digest(&i.package_sha256)
            || !regen_core::valid_digest(&i.descriptor_sha256)
            || !regen_core::valid_digest(&i.runtime_closure.sha256)
            || i.runtime_closure.bytes > 1_073_741_824
        {
            return Err(Error::invalid(
                "implementation_binding",
                "invalid frozen implementation binding",
            ));
        }
        self.config.artifact.validate()?;
        self.profile.with_view(crate::validate_binding)?;
        self.config.schema.with_view(crate::validate_binding)
    }
    pub(crate) fn with_view<T>(&self, use_binding: impl FnOnce(&OperationBinding<'_>) -> T) -> T {
        let i = &self.implementation;
        let id = Id(&i.adapter_id);
        let version = Version(&i.version);
        let package = Digest(&i.package_sha256);
        let descriptor = Digest(&i.descriptor_sha256);
        let runtime = Digest(&i.runtime_closure.sha256);
        let runtime = ByteBinding {
            sha256: &runtime,
            bytes: i.runtime_closure.bytes,
        };
        let implementation = Implementation {
            adapter_id: &id,
            version: &version,
            package_sha256: &package,
            descriptor_sha256: &descriptor,
            runtime_closure: &runtime,
        };
        self.profile.with_view(|profile| {
            self.config.schema.with_view(|schema| {
                self.config.artifact.with_view(|artifact| {
                    let config = BoundDocument { artifact, schema };
                    use_binding(&OperationBinding {
                        implementation: &implementation,
                        operation: &self.operation,
                        profile,
                        config: &config,
                    })
                })
            })
        })
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EquivalenceStorage {
    id: BindingStorage,
    object_order: EquivalencePolicyObjectOrder,
    number: EquivalencePolicyNumber,
    negative_zero: EquivalencePolicyNegativeZero,
    nan: EquivalencePolicyNan,
    unicode: String,
    absence: String,
    record_order: String,
    multiplicity: String,
    trivia: EquivalencePolicyTrivia,
    datetime: EquivalencePolicyDatetime,
    allowed_losses: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PolicyStorage {
    dimensions: Vec<Dimension>,
    equivalence: EquivalenceStorage,
    inverse_mode: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    inverse: Option<OperationStorage>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    comparator: Option<OperationStorage>,
    extractor: OperationStorage,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    expected_relation: Option<RelationStorage>,
    isolation: EvaluationPolicyIsolation,
    payload_disclosure_required: bool,
}
impl PolicyStorage {
    pub(crate) fn from_json(bytes: &[u8], maximum: u64) -> Result<Self> {
        if bytes.len() as u64 > maximum {
            return Err(Error::limit("evaluation policy metadata"));
        }
        let policy: Self = serde_json::from_slice(bytes)
            .map_err(|e| Error::invalid("evaluation_policy", e.to_string()))?;
        if policy.dimensions.is_empty()
            || policy.dimensions.len() > 8
            || policy
                .dimensions
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != policy.dimensions.len()
            || ![
                "primary_output_only",
                "primary_plus_declared_inverse_support",
            ]
            .contains(&policy.inverse_mode.as_str())
            || (policy.isolation == EvaluationPolicyIsolation::ConfinedProcess
                && !cfg!(feature = "executable"))
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "evaluation_policy",
                "invalid dimension selection, codec mode, or unavailable confined execution",
            ));
        }
        let e = &policy.equivalence;
        if e.unicode != "scalar_exact"
            || e.absence != "distinct_from_null"
            || e.record_order != "significant"
            || e.multiplicity != "preserved"
            || e.allowed_losses.len() > 256
        {
            return Err(Error::invalid(
                "equivalence_policy",
                "invalid frozen equivalence policy",
            ));
        }
        policy.extractor.validate()?;
        if let Some(inverse) = &policy.inverse {
            inverse.validate()?;
        }
        if let Some(comparator) = &policy.comparator {
            comparator.validate()?;
        }
        if let Some(relation) = &policy.expected_relation {
            relation.validate()?;
        }
        policy.with_view(|view| {
            crate::validate_binding(view.equivalence.id)?;
            crate::validate_ids(view.equivalence.allowed_losses, 256)
        })?;
        Ok(policy)
    }
    pub(crate) fn with_view<T>(&self, use_policy: impl FnOnce(&EvaluationPolicy<'_>) -> T) -> T {
        let e = &self.equivalence;
        let ids: Vec<_> = e.allowed_losses.iter().map(|id| Id(id)).collect();
        let losses: Vec<_> = ids.iter().collect();
        let dimensions: Vec<_> = self.dimensions.iter().collect();
        let disclosure = Bool(self.payload_disclosure_required);
        e.id.with_view(|id| {
            self.extractor.with_view(|extractor| {
                let equivalence = EquivalencePolicy {
                    id,
                    object_order: e.object_order,
                    number: e.number,
                    negative_zero: e.negative_zero,
                    nan: e.nan,
                    unicode: EquivalencePolicyUnicode,
                    absence: EquivalencePolicyAbsence,
                    record_order: EquivalencePolicyRecordOrder,
                    multiplicity: EquivalencePolicyMultiplicity,
                    trivia: e.trivia,
                    datetime: e.datetime,
                    allowed_losses: &losses,
                };
                with_optional_operation(self.inverse.as_ref(), |inverse| {
                    with_optional_operation(self.comparator.as_ref(), |comparator| {
                        with_optional_relation(
                            self.expected_relation.as_ref(),
                            |expected_relation| {
                                use_policy(&EvaluationPolicy {
                                    dimensions: &dimensions,
                                    equivalence: &equivalence,
                                    inverse_mode: if self.inverse_mode == "primary_output_only" {
                                        &InverseMode::PrimaryOutputOnly
                                    } else {
                                        &InverseMode::PrimaryPlusDeclaredInverseSupport
                                    },
                                    inverse,
                                    comparator,
                                    extractor,
                                    expected_relation,
                                    isolation: self.isolation,
                                    payload_disclosure_required: &disclosure,
                                })
                            },
                        )
                    })
                })
            })
        })
    }
}

fn with_optional_operation<T>(
    operation: Option<&OperationStorage>,
    f: impl FnOnce(Option<&OperationBinding<'_>>) -> T,
) -> T {
    match operation {
        Some(operation) => operation.with_view(|view| f(Some(view))),
        None => f(None),
    }
}
fn with_optional_relation<T>(
    relation: Option<&RelationStorage>,
    f: impl FnOnce(Option<&ExpectedRelation<'_>>) -> T,
) -> T {
    match relation {
        Some(relation) => relation.with_view(|view| f(Some(view))),
        None => f(None),
    }
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RelationStorage {
    id: BindingStorage,
    specification: Bytes,
    policy: DocumentStorage,
    oracle: OracleStorage,
    selection_manifest: ArtifactStorage,
}
impl std::fmt::Debug for RelationStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelationStorage")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum OracleStorage {
    Implementation {
        operation: Box<OperationStorage>,
    },
    ExpectedArtifacts {
        manifest: Box<ArtifactStorage>,
        artifacts: Vec<ArtifactStorage>,
    },
}
impl<'de> Deserialize<'de> for OracleStorage {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "snake_case")]
        enum Field {
            Kind,
            Operation,
            Manifest,
            Artifacts,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Kind {
            Implementation,
            ExpectedArtifacts,
        }
        struct OracleVisitor;
        impl<'de> serde::de::Visitor<'de> for OracleVisitor {
            type Value = OracleStorage;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("one closed implementation or expected-artifacts oracle")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                use serde::de::Error;
                let (mut kind, mut operation, mut manifest, mut artifacts) =
                    (None, None, None, None);
                while let Some(field) = map.next_key::<Field>()? {
                    match field {
                        Field::Kind => {
                            if kind.is_some() {
                                return Err(M::Error::duplicate_field("kind"));
                            }
                            kind = Some(map.next_value::<Kind>()?);
                        }
                        Field::Operation => {
                            if operation.is_some() {
                                return Err(M::Error::duplicate_field("operation"));
                            }
                            operation = Some(map.next_value::<Box<OperationStorage>>()?);
                        }
                        Field::Manifest => {
                            if manifest.is_some() {
                                return Err(M::Error::duplicate_field("manifest"));
                            }
                            manifest = Some(map.next_value::<Box<ArtifactStorage>>()?);
                        }
                        Field::Artifacts => {
                            if artifacts.is_some() {
                                return Err(M::Error::duplicate_field("artifacts"));
                            }
                            artifacts = Some(map.next_value::<Vec<ArtifactStorage>>()?);
                        }
                    }
                }
                // Decode the closed variant directly, retaining duplicate-field
                // checks and exact unsigned metadata admission without serde's
                // internally tagged synthetic Content representation.
                match kind.ok_or_else(|| M::Error::missing_field("kind"))? {
                    Kind::Implementation if manifest.is_none() && artifacts.is_none() => {
                        Ok(OracleStorage::Implementation {
                            operation: operation
                                .ok_or_else(|| M::Error::missing_field("operation"))?,
                        })
                    }
                    Kind::ExpectedArtifacts if operation.is_none() => {
                        Ok(OracleStorage::ExpectedArtifacts {
                            manifest: manifest
                                .ok_or_else(|| M::Error::missing_field("manifest"))?,
                            artifacts: artifacts
                                .ok_or_else(|| M::Error::missing_field("artifacts"))?,
                        })
                    }
                    _ => Err(M::Error::custom(
                        "oracle contains fields belonging to another kind",
                    )),
                }
            }
        }
        deserializer.deserialize_map(OracleVisitor)
    }
}
impl RelationStorage {
    /// Own the frozen borrowed relation without exposing private backing types.
    pub fn from_view(relation: &ExpectedRelation<'_>, limits: &Limits) -> Result<Self> {
        let bytes = crate::bounded_json(relation, limits.control_bytes)?;
        let storage: Self =
            crate::assurance::metadata::decode(&bytes, limits, limits.control_bytes)?;
        storage.validate()?;
        Ok(storage)
    }
    pub fn validate(&self) -> Result<()> {
        self.id.validate()?;
        self.policy.schema.validate()?;
        self.policy.artifact.validate()?;
        self.selection_manifest.validate()?;
        if !regen_core::valid_digest(&self.specification.sha256) {
            return Err(Error::invalid(
                "expected_relation",
                "invalid specification digest",
            ));
        }
        match &self.oracle {
            OracleStorage::Implementation { operation } => operation.validate(),
            OracleStorage::ExpectedArtifacts {
                manifest,
                artifacts,
            } => {
                manifest.validate()?;
                if artifacts.is_empty() || artifacts.len() > 1024 {
                    return Err(Error::invalid(
                        "expected_relation",
                        "empty or oversized expected inventory",
                    ));
                }
                for artifact in artifacts {
                    artifact.validate()?;
                }
                Ok(())
            }
        }
    }
    pub fn with_view<T>(&self, f: impl FnOnce(&ExpectedRelation<'_>) -> T) -> T {
        self.id.with_view(|id| {
            self.policy.schema.with_view(|schema| {
                self.policy.artifact.with_view(|artifact| {
                    self.selection_manifest.with_view(|selection_manifest| {
                        let digest = Digest(&self.specification.sha256);
                        let specification = ByteBinding {
                            sha256: &digest,
                            bytes: self.specification.bytes,
                        };
                        let policy = BoundDocument { artifact, schema };
                        let use_oracle = |oracle: &Oracle<'_>| {
                            f(&ExpectedRelation {
                                id,
                                specification: &specification,
                                policy: &policy,
                                oracle,
                                selection_manifest,
                            })
                        };
                        match &self.oracle {
                            OracleStorage::Implementation { operation } => {
                                operation.with_view(|operation| {
                                    let implementation = ImplementationOracle {
                                        kind: ImplementationOracleKind,
                                        operation,
                                    };
                                    use_oracle(&Oracle::V0(&implementation))
                                })
                            }
                            OracleStorage::ExpectedArtifacts {
                                manifest,
                                artifacts,
                            } => manifest.with_view(|manifest| {
                                let metadata: Vec<_> = artifacts.iter().collect();
                                regen_core::with_artifact_views(&metadata, |views| {
                                    let refs: Vec<_> = views.iter().collect();
                                    let expected = ExpectedArtifactsOracle {
                                        kind: ExpectedArtifactsOracleKind,
                                        manifest,
                                        artifacts: &refs,
                                    };
                                    use_oracle(&Oracle::V1(&expected))
                                })
                            }),
                        }
                    })
                })
            })
        })
    }
}
