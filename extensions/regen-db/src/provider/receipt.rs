// SPDX-License-Identifier: Apache-2.0
//! Pure original invocation selection/package binding, without codec execution.
use super::*;
use regen_core::{ArtifactReader, contracts::BuildPlan};
use std::borrow::Cow;

/// Shared original config admission for execution and supplied receipt binding.
/// The reader remains the caller's closed supplied artifact capability.
pub(super) fn read_config(
    op: &OperationBinding<'_>,
    expected_relation_present: bool,
    reader: &dyn ArtifactReader,
    budget: &Budget<'_>,
) -> Result<Config> {
    if !binding_matches(op.config.schema, "regen.db.config/1", CONFIG_SCHEMA_BYTES) {
        return Err(invalid(
            "canonicalization_mismatch",
            "exact DB config schema binding required",
        ));
    }
    let bytes = codec::read_artifact(
        reader,
        op.config.artifact,
        budget,
        budget.limits.control_bytes,
    )?;
    crate::json::parse(&bytes, budget, false)?;
    let config: Config = serde_json::from_slice(&bytes)
        .map_err(|e| invalid("canonicalization_mismatch", e.to_string()))?;
    let comparator = *op.operation == Operation::Compare;
    if config.format != "regen.db.config/1"
        || config.action
            != if comparator {
                "compare"
            } else if *op.operation == Operation::Parse {
                "decode"
            } else {
                "encode"
            }
        || config.snapshots.len() != if comparator { 2 } else { 1 }
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "DB action/input contract",
        ));
    }
    if comparator {
        if !matches!(
            config.comparison_dimension.as_deref(),
            Some("semantic_round_trip" | "forward_domain_validation")
        ) {
            return Err(invalid(
                "canonicalization_mismatch",
                "explicit comparator dimension required",
            ));
        }
        if config.comparison_dimension.as_deref() == Some("forward_domain_validation")
            && !expected_relation_present
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "forward comparator requires bound expected relation",
            ));
        }
    } else if config.comparison_dimension.is_some() {
        return Err(invalid(
            "canonicalization_mismatch",
            "codec does not select comparison dimension",
        ));
    }
    Ok(config)
}

/// Verify that the original forward DB invocation actually selected these policy
/// bytes and original snapshots, including complete native DB package closure.
/// Uses the same config, ordinal transport, snapshot/policy and package admission
/// as the DB owner. No provider callback, Scratch, transform, comparison, capture,
/// import, process, database or network operation is invoked. This establishes
/// supplied binding/content admission only, not a reported assurance outcome.
pub fn validate_receipt_binding<'a>(
    plan: &BuildPlan<'a>,
    policy: &Binding<'_>,
    reader: &dyn ArtifactReader,
    budget: &Budget<'_>,
) -> Result<&'a ArtifactRef<'a>> {
    budget.check()?;
    plan.limits.validate()?;
    let mut nodes = plan.nodes.iter().copied().filter(|n| n.id.0 == "forward");
    let forward = nodes
        .next()
        .ok_or_else(|| invalid("inconsistent_snapshot", "original forward DB node missing"))?;
    if nodes.next().is_some() {
        return Err(invalid("duplicate_identity", "original forward DB node"));
    }
    if !matches!(
        *forward.operation.operation,
        Operation::Parse | Operation::Serialize
    ) {
        return Err(unsupported(
            "unsupported_type",
            "receipt forward operation is not a native DB codec",
        ));
    }
    let mut config = read_config(forward.operation, false, reader, budget)?;
    if config.common_projection {
        return Err(unsupported(
            "unsupported_type",
            "codec receipt cannot select comparator-only common projection",
        ));
    }
    let selected_policy = forward
        .resources
        .resources
        .iter()
        .find(|r| r.artifact.id.0 == config.codec_policy)
        .map(|r| r.artifact)
        .ok_or_else(|| regen_core::Error::missing("original selected DB policy resource"))?;
    if policy.id.0 != "regen.db.codec-policy/1"
        || policy.version.0 != "1.0.0"
        || selected_policy.sha256.0 != policy.sha256.0
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "receipt policy differs from original native DB config selection",
        ));
    }
    if forward.inputs.len() as u64 > budget.limits.artifacts
        || forward.inputs.len() != plan.inputs.len()
    {
        return Err(limit());
    }
    let mut inputs = Vec::new();
    inputs
        .try_reserve_exact(forward.inputs.len())
        .map_err(|_| limit())?;
    for port in forward.inputs {
        let artifact = plan
            .inputs
            .iter()
            .copied()
            .find(|a| a.id.0 == port.artifact_id.0)
            .ok_or_else(|| {
                invalid(
                    "inconsistent_snapshot",
                    "original DB input capability missing",
                )
            })?;
        if artifact.role.0 != port.role.0
            || inputs
                .iter()
                .any(|a: &&ArtifactRef<'_>| a.id.0 == artifact.id.0)
        {
            return Err(invalid(
                "duplicate_identity",
                "original DB input role/occurrence differs",
            ));
        }
        inputs.push(artifact);
    }
    ordinal::bind_inputs(&inputs, plan.limits, &mut config)?;
    let policy_bytes =
        codec::read_artifact(reader, selected_policy, budget, budget.limits.control_bytes)?;
    let (_, profile_limits) = validate_codec_policy(&policy_bytes, budget)?;
    let limits =
        Limits::effective(plan.limits, config.limits, profile_limits)?.minimum(budget.limits);
    let mut selected = budget.with_reserved(policy_bytes.capacity() as u64)?;
    selected.limits = limits;
    if config.input_layout == ordinal::DecodeLayout::Ordinals {
        let side = ordinal::Side::load(
            reader,
            Cow::Borrowed(&inputs),
            ordinal::Layout::Ordinals,
            &selected,
        )?;
        validate_snapshot_policy(&side.snapshot, selected_policy, &policy_bytes, &selected)?;
        side.verify(&selected)?;
    } else {
        let snapshot_ref = inputs
            .iter()
            .copied()
            .find(|a| a.id.0 == config.snapshots[0])
            .ok_or_else(|| {
                invalid(
                    "inconsistent_snapshot",
                    "selected original DB snapshot absent",
                )
            })?;
        let bytes = codec::read_artifact(reader, snapshot_ref, &selected, limits.control_bytes)?;
        let snapshot = crate::json::parse(&bytes, &selected, false)?;
        closed_snapshot(&snapshot)?;
        validate_snapshot_policy(&snapshot, selected_policy, &policy_bytes, &selected)?;
        let package: Vec<_> = inputs
            .iter()
            .copied()
            .filter(|a| a.id.0 != snapshot_ref.id.0)
            .collect();
        let package_budget =
            selected.with_reserved(snapshot.memory_bytes() + bytes.capacity() as u64)?;
        codec::verify_package(&snapshot, &package, reader, &package_budget)?;
    }
    budget.check()?;
    Ok(selected_policy)
}
