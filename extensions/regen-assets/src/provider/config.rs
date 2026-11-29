// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::inventory::FilePlan;
use serde_json::{Value, json};

pub(super) fn load(
    context: &InvocationContext<'_>,
    language: Language,
) -> Result<(Config, Option<Vec<Universe>>)> {
    let invocation = context.invocation;
    let raw = read(
        context,
        invocation.operation.config.artifact,
        invocation.limits.control_bytes,
    )?;
    regen_formats::json::Document::parse_with_cancel(
        &raw,
        invocation.limits,
        context.cancellation,
    )?;
    let value: Value =
        serde_json::from_slice(&raw).map_err(|e| Error::invalid("asset_config", e.to_string()))?;
    let operation = *invocation.operation.operation;
    let generic = operation != Operation::Transform;
    let expected_schema = if generic {
        regen_core::COMMON_SCHEMA_BYTES
    } else {
        include_bytes!("../../contracts/config.schema.json").as_slice()
    };
    let schema = invocation.operation.config.schema;
    if schema.version.0 != "1.0.0"
        || schema.sha256.0 != regen_core::sha256(expected_schema)
        || schema.id.0
            != if generic {
                "urn:regen:contract:common:1"
            } else {
                "regen.assets-config/1"
            }
    {
        return Err(Error::invalid(
            "asset_schema",
            "operation does not bind the exact frozen configuration schema",
        ));
    }
    let supplied = invocation
        .resources
        .resources
        .iter()
        .find(|r| r.kind == ResourceKind::Schema && r.artifact.sha256.0 == schema.sha256.0)
        .ok_or_else(|| Error::missing("offline configuration schema"))?;
    if read(context, supplied.artifact, invocation.limits.control_bytes)? != expected_schema {
        return Err(Error::invalid(
            "asset_schema",
            "supplied schema bytes differ",
        ));
    }
    let mut selected = None;
    if generic {
        let expected = match operation {
            Operation::Parse => {
                json!({"format":"regen.parse-config/1","profile":invocation.operation.profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"})
            }
            Operation::Index => {
                let universes: Vec<Universe> = serde_json::from_value(
                    value
                        .get("universes")
                        .cloned()
                        .ok_or_else(|| Error::missing("selected universes"))?,
                )
                .map_err(|e| Error::invalid("extract_universes", e.to_string()))?;
                if universes.is_empty()
                    || universes.len() > 6
                    || universes
                        .iter()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                        != universes.len()
                    || (language == Language::Copy
                        && universes.iter().any(|u| {
                            !matches!(u, Universe::SourceBytes | Universe::DomainObligations)
                        }))
                {
                    return Err(Error::invalid(
                        "extract_universes",
                        "invalid selected asset universe",
                    ));
                }
                let expected = json!({"format":"regen.extract-config/1","profile":invocation.operation.profile,"universes":universes,"include_unexecuted_branches":true,"malformed_intervals":"retain_unknown"});
                selected = Some(universes);
                expected
            }
            Operation::Compare => {
                json!({"format":"regen.compare-config/1","policy":invocation.evaluation.equivalence,"expected_relation":invocation.evaluation.expected_relation})
            }
            _ => {
                return Err(Error::new(
                    Disposition::Unsupported,
                    "asset_operation",
                    "unsupported asset operation",
                ));
            }
        };
        if value != expected {
            return Err(Error::invalid(
                "asset_config",
                "configuration differs from the frozen operation contract",
            ));
        }
    }
    let mut policy: Config = if generic {
        let logical_id = policy_logical_id(invocation.operation.implementation.adapter_id.0)?;
        let mut policies = invocation.resources.resources.iter().filter(|r| {
            r.kind == ResourceKind::Data
                && r.artifact.role.0 == "asset-policy"
                && r.logical_id.0 == logical_id
        });
        let policy = policies.next().ok_or_else(|| {
            Error::missing("asset-policy resource scoped to the exact selected adapter ID")
        })?;
        if policies.next().is_some() {
            return Err(Error::invalid("asset_policy", "ambiguous asset policy"));
        }
        let policy_schema = include_bytes!("../../contracts/config.schema.json");
        if policy.artifact.profile.id.0 != "regen.assets-config/1"
            || policy.artifact.profile.version.0 != "1.0.0"
            || policy.artifact.profile.sha256.0 != regen_core::sha256(policy_schema)
        {
            return Err(Error::invalid(
                "asset_policy",
                "asset-policy artifact profile must bind its exact closed schema",
            ));
        }
        let raw = read(context, policy.artifact, invocation.limits.control_bytes)?;
        regen_formats::json::Document::parse_with_cancel(
            &raw,
            invocation.limits,
            context.cancellation,
        )?;
        serde_json::from_slice(&raw).map_err(|e| Error::invalid("asset_policy", e.to_string()))?
    } else {
        serde_json::from_value(value).map_err(|e| Error::invalid("asset_config", e.to_string()))?
    };
    if generic {
        let mut files = Vec::with_capacity(invocation.inputs.len());
        for input in invocation.inputs {
            let mut matches = policy.files.iter().filter(|f| {
                f.artifact == input.id.0
                    || f.output_id.as_deref() == Some(input.id.0)
                    || f.source_support_id.as_deref() == Some(input.id.0)
            });
            let mut file = if let Some(file) = matches.next() {
                if matches.next().is_some() {
                    return Err(Error::invalid(
                        "asset_policy",
                        "ambiguous exact artifact ownership",
                    ));
                }
                let mut selected = file.clone();
                if selected.output_id.as_deref() == Some(input.id.0) {
                    selected.path = selected
                        .output_path
                        .clone()
                        .ok_or_else(|| Error::missing("declared output path"))?;
                }
                selected
            } else {
                let resource = invocation
                    .resources
                    .resources
                    .iter()
                    .find(|r| {
                        r.artifact.id.0 == input.id.0
                            && matches!(r.kind, ResourceKind::Import | ResourceKind::Partial)
                    })
                    .ok_or_else(|| {
                        Error::missing("actual input has no explicit asset policy owner")
                    })?;
                let plan = policy
                    .resources
                    .iter()
                    .find(|p| p.logical_id == resource.logical_id.0)
                    .ok_or_else(|| Error::missing("actual source resource has no policy owner"))?;
                FilePlan {
                    artifact: input.id.0.into(),
                    path: plan.logical_id.clone(),
                    output_id: None,
                    output_path: None,
                    source_support_id: None,
                    mode: plan.mode.clone(),
                    minify: false,
                    stage_owner: invocation.operation.implementation.adapter_id.0.into(),
                    notices: vec![],
                    dependencies: plan.dependencies.clone(),
                }
            };
            file.artifact = input.id.0.into();
            file.output_id = None;
            file.output_path = None;
            file.source_support_id = None;
            file.minify = false;
            files.push(file);
        }
        policy.files = files;
        policy.loss_policy = None;
        if operation != Operation::Compare {
            policy.comparison = "not_requested".into();
        }
    }
    Ok((policy, selected))
}
