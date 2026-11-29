// SPDX-License-Identifier: Apache-2.0
//! Pure admission shared by provider invocation and supplied-byte consumers.
use super::*;

/// Validate the real codec-policy grammar, frozen specification/schema bindings
/// and limits without a provider invocation, scratch directory or effects.
/// Returned Json is this format's native admitted storage, not a generic IR.
pub fn validate_codec_policy(bytes: &[u8], budget: &Budget<'_>) -> Result<(Json, Limits)> {
    budget.check()?;
    if bytes.len() as u64 > budget.limits.control_bytes {
        return Err(limit());
    }
    let policy = crate::json::parse(bytes, budget, false)?;
    policy.fields(&[
        "format",
        "canonicalization",
        "specification",
        "type_profile",
        "schemas",
        "ordering",
        "escaping",
        "numeric",
        "unicode",
        "permitted_losses",
        "reconstruction_support",
        "limits",
    ])?;
    for (key, expected) in [
        ("format", "regen.db.codec-policy/1"),
        ("canonicalization", crate::CANONICAL),
        (
            "ordering",
            "utf8_keys_tables_tuple_complete_row_bytes_duplicates_retained",
        ),
        (
            "escaping",
            "quote_backslash_controls_u00xx_other_scalars_literal",
        ),
        ("numeric", "tagged_exact_decimal_ieee_bits_canonical_nan"),
        ("unicode", "scalar_exact_no_normalization"),
        ("reconstruction_support", "primary_output_only"),
    ] {
        if policy.get(key)?.as_str()? != expected {
            return Err(invalid(
                "canonicalization_mismatch",
                "unknown codec-policy semantics/version",
            ));
        }
    }
    let spec = policy.get("specification")?;
    spec.fields(&["sha256", "bytes"])?;
    if spec.get("sha256")?.as_str()? != regen_core::sha256(SPECIFICATION_BYTES)
        || spec.get("bytes")?.as_i64()? != SPECIFICATION_BYTES.len() as i64
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "pinned DB specification differs",
        ));
    }
    let schemas = policy.get("schemas")?.as_array()?;
    if schemas.is_empty()
        || schemas.len() > 32
        || !schemas.iter().any(|s| {
            s.get("id")
                .and_then(Json::as_str)
                .is_ok_and(|id| id == "urn:regen:contract:common:1")
                && s.get("sha256")
                    .and_then(Json::as_str)
                    .is_ok_and(|h| h == regen_core::sha256(regen_core::COMMON_SCHEMA_BYTES))
        })
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "codec policy frozen schema binding absent",
        ));
    }
    for schema in schemas {
        let binding: BindingStorage =
            serde_json::from_slice(&schema.canonical(budget.limits.control_bytes)?)
                .map_err(|_| invalid("canonicalization_mismatch", "codec schema binding"))?;
        binding.validate()?;
        if binding.id() == "urn:regen:contract:common:1" && binding.version() != "1.0.0" {
            return Err(invalid(
                "canonicalization_mismatch",
                "common schema binding version",
            ));
        }
    }
    let allowed = policy.get("permitted_losses")?.as_array()?;
    if allowed.len() > 1
        || allowed
            .iter()
            .any(|v| !v.as_str().is_ok_and(|s| s == "nan_payload"))
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "unknown permitted loss",
        ));
    }
    let limits: Limits = serde_json::from_slice(
        &policy
            .get("limits")?
            .canonical(budget.limits.control_bytes)?,
    )
    .map_err(|_| invalid("canonicalization_mismatch", "DB policy limits"))?;
    limits.validate()?;
    crate::semantic_profile(policy.get("type_profile")?.as_str()?)?;
    budget.check()?;
    Ok((policy, limits))
}

/// Admit exact original policy bytes and their native snapshot binding. This
/// checks local data only; it neither verifies a native capture nor authorizes it.
pub fn validate_snapshot_policy(
    snapshot: &Json,
    artifact: &ArtifactRef<'_>,
    bytes: &[u8],
    budget: &Budget<'_>,
) -> Result<Limits> {
    regen_core::validate_artifact(artifact)?;
    if bytes.len() as u64 > budget.limits.control_bytes {
        return Err(limit());
    }
    if bytes.len() as u64 != artifact.bytes || regen_core::sha256(bytes) != artifact.sha256.0 {
        return Err(invalid(
            "inconsistent_snapshot",
            "codec policy artifact bytes changed",
        ));
    }
    let expected = snapshot.get("codec_policy")?;
    crate::records::binding(expected)?;
    if expected.get("id")?.as_str()? != "regen.db.codec-policy/1"
        || expected.get("version")?.as_str()? != "1.0.0"
        || expected.get("sha256")?.as_str()? != artifact.sha256.0
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "snapshot exact codec policy binding",
        ));
    }
    let (policy, limits) = validate_codec_policy(bytes, budget)?;
    if snapshot.get("profile")? != policy.get("type_profile")? {
        return Err(invalid(
            "canonicalization_mismatch",
            "snapshot/policy semantic profile/specification",
        ));
    }
    Ok(limits)
}
