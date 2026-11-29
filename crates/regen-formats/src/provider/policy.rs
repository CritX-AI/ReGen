// SPDX-License-Identifier: Apache-2.0
//! Exact offline F-policy decoding for a separately selected contextual C.
use super::{FormatProvider, binding_equal, bound_document, bounded_json, metadata_equal, read};
use crate::{
    Profile,
    json::{Document, Node},
};
use regen_core::{BindingStorage, Error, InvocationContext, Result, contracts::*};
pub(super) struct ForwardPolicy {
    pub mode: String,
    pub loss: BindingStorage,
}
impl ForwardPolicy {
    pub fn permits(&self, source: Profile, target: Profile) -> bool {
        match self.mode.as_str() {
            "same-profile" => source == target,
            mode => crate::data_conversions().any(|entry| *entry == (mode, source, target)),
        }
    }
    pub fn authorizes(&self, node: &Node<'_>, context: &InvocationContext<'_>) -> Result<bool> {
        if !context
            .invocation
            .evaluation
            .equivalence
            .allowed_losses
            .iter()
            .any(|id| id.0 == self.loss.id())
        {
            return Ok(false);
        }
        self.loss
            .with_view(|binding| binding_equal(node, binding))?;
        Ok(true)
    }
}
pub(super) fn forward(
    provider: &FormatProvider<'_>,
    context: &InvocationContext<'_>,
    operation: &Node<'_>,
) -> Result<Option<ForwardPolicy>> {
    if operation.field("operation")?.string()? != "serialize" {
        return Ok(None);
    }
    let binding = operation.field("config")?;
    binding.closed(&["artifact", "schema"])?;
    let expected = binding.field("artifact")?;
    let id = expected.field("id")?.string()?;
    let Some(resource) = context
        .invocation
        .resources
        .resources
        .iter()
        .find(|r| r.artifact.id.0 == id)
    else {
        return Ok(None);
    };
    let actual = bounded_json(resource.artifact, context.invocation.limits.control_bytes)?;
    let actual =
        Document::parse_with_cancel(&actual, context.invocation.limits, context.cancellation)?;
    if !metadata_equal(
        expected,
        actual.root(),
        context.invocation.evaluation.equivalence,
        context.cancellation,
    )? {
        return Err(Error::invalid(
            "mapping_forward_config",
            "C resource differs from exact F config artifact",
        ));
    }
    let schema = binding.field("schema")?;
    schema.closed(&["id", "version", "sha256"])?;
    let schema_digest = schema.field("sha256")?.string()?;
    let schema_resource = context
        .invocation
        .resources
        .resources
        .iter()
        .find(|r| r.kind == ResourceKind::Schema && r.artifact.sha256.0 == schema_digest)
        .ok_or_else(|| {
            Error::missing("exact F config schema must be independently supplied to contextual C")
        })?;
    let _schema_bytes = read(
        context,
        schema_resource.artifact,
        context.invocation.limits.control_bytes,
    )?;
    let bytes = read(
        context,
        resource.artifact,
        context.invocation.limits.control_bytes,
    )?;
    let config =
        Document::parse_with_cancel(&bytes, context.invocation.limits, context.cancellation)?;
    let root = config.root();
    root.closed(&[
        "format",
        "profile",
        "unsupported",
        "conversion_policy",
        "loss_policy",
        "final_newline",
    ])?;
    root.field("format")?.constant("regen.serialize-config/1")?;
    root.field("unsupported")?.constant("reject")?;
    root.field("final_newline")?.boolean()?;
    if !metadata_equal(
        root.field("profile")?,
        operation.field("profile")?,
        context.invocation.evaluation.equivalence,
        context.cancellation,
    )? {
        return Err(Error::invalid(
            "mapping_forward_profile",
            "F config profile differs from prebound F operation",
        ));
    }
    if operation.field("profile")?.field("id")?.string()? != provider.profile.id() {
        return Err(Error::invalid(
            "mapping_forward_profile",
            "C must be selected for the actual F output profile",
        ));
    }
    let (_, mode) = bound_document(
        context,
        root.field("conversion_policy")?,
        "urn:regen:formats:conversion:1",
        crate::CONVERSION_SCHEMA_BYTES,
        |policy| {
            policy.closed(&["format", "mode"])?;
            policy
                .field("format")?
                .constant("regen.format-conversion/1")?;
            let mode = policy.field("mode")?.string()?;
            if mode != "same-profile" && !crate::data_conversions().any(|(id, _, _)| *id == mode) {
                return Err(Error::invalid(
                    "mapping_conversion_policy",
                    "unsupported prebound conversion mode",
                ));
            }
            Ok(mode.to_owned())
        },
    )?;
    let (loss, ()) = bound_document(
        context,
        root.field("loss_policy")?,
        "urn:regen:formats:loss:1",
        crate::LOSS_SCHEMA_BYTES,
        |policy| {
            policy.closed(&["format", "normalization", "aliases", "references"])?;
            policy.field("format")?.constant("regen.format-loss/1")?;
            policy
                .field("normalization")?
                .constant("syntax-and-trivia")?;
            policy.field("aliases")?.constant("expand")?;
            policy.field("references")?.constant("inline")
        },
    )?;
    Ok(Some(ForwardPolicy { mode, loss }))
}
