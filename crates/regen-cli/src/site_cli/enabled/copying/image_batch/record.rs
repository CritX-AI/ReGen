// SPDX-License-Identifier: Apache-2.0
use super::{
    RECORD_SCHEMA,
    invocation::{Batch, Plan},
    variant_id,
};
use regen_core::{CopyBinding, Error, Result, contracts::Disposition, sha256};
use serde_json::Value;
use std::{collections::BTreeMap, fmt::Write};

pub(super) fn invalid(reason: impl std::fmt::Display) -> Error {
    Error::new(
        Disposition::ProtocolError,
        "site_images_record",
        format!("regen-site-images record: {reason}"),
    )
}

pub(super) fn check(
    bytes: Vec<u8>,
    descriptor: &str,
    spec_sha: &str,
    plan: &Plan<'_>,
    batch: &Batch<'_>,
    streamed: &[CopyBinding],
) -> Result<Vec<Value>> {
    regen_build::validate_report_schema(RECORD_SCHEMA, &bytes, &plan.limits).map_err(invalid)?;
    let mut record: Value = serde_json::from_slice(&bytes).map_err(invalid)?;
    drop(bytes);
    if record.pointer("/recipe/name").and_then(Value::as_str) != Some(plan.recipe.name.as_str())
        || record.pointer("/recipe/sha256").and_then(Value::as_str)
            != Some(sha256(&batch.recipe).as_str())
        || record
            .pointer("/recipe/variants_sha256")
            .and_then(Value::as_str)
            != Some(spec_sha)
        || record
            .pointer("/provider/descriptor_sha256")
            .and_then(Value::as_str)
            != Some(descriptor)
    {
        return Err(invalid(
            "recipe or registered descriptor identity does not match",
        ));
    }
    let Some(Value::Array(rows)) = record
        .as_object_mut()
        .and_then(|object| object.remove("originals"))
    else {
        return Err(invalid("missing originals"));
    };
    if rows.len() != batch.inputs.len() {
        return Err(invalid(
            "the reported original count does not match the batch",
        ));
    }
    let mut bindings: BTreeMap<_, _> = streamed
        .iter()
        .map(|binding| (binding.resource.as_str(), binding))
        .collect();
    if bindings.len() != streamed.len() {
        return Err(invalid("duplicate streamed variant destination"));
    }
    let mut refusals = String::new();
    let mut refused = 0;
    let mut limited = false;
    for (index, (input, row)) in batch.inputs.iter().zip(&rows).enumerate() {
        if row.get("name").and_then(Value::as_str) != Some(input.name.as_str())
            || row.get("sha256").and_then(Value::as_str) != Some(input.sha256.as_str())
            || row.get("bytes").and_then(Value::as_u64) != Some(input.length)
            || row.get("key").and_then(Value::as_str) != Some(input.key.as_str())
        {
            return Err(invalid(format_args!(
                "original binding does not match {}",
                input.name
            )));
        }
        let variants = row
            .get("variants")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("missing variants"))?;
        let refusal = row
            .get("refusal")
            .ok_or_else(|| invalid("missing original refusal field"))?;
        if !refusal.is_null() {
            if !variants.is_empty()
                || !row.get("width").is_some_and(Value::is_null)
                || !row.get("height").is_some_and(Value::is_null)
            {
                return Err(invalid(format_args!(
                    "refused original {} also reports derived images or dimensions",
                    input.name
                )));
            }
            refused += 1;
            limited |= refusal.get("limit").is_some_and(Value::is_string);
            if refused <= crate::MAX_NOTICES {
                append_refusal(&mut refusals, &input.name, refusal)?;
            }
            continue;
        }
        let width = dimension(row, "width")
            .filter(|_| dimension(row, "height").is_some())
            .ok_or_else(|| {
                invalid(format_args!(
                    "{} has invalid oriented dimensions",
                    input.name
                ))
            })?;
        verify_variants(variants, &mut bindings, plan, index, &input.name, width)?;
    }
    if let Some((destination, _)) = bindings.first_key_value() {
        return Err(invalid(format_args!(
            "streamed variant {destination} has no record entry"
        )));
    }
    if !refusals.is_empty() {
        let message = format!("regen-site-images refused {refused} originals: {refusals}");
        // The helper completed the batch. A refused original still prevents site installation.
        return Err(Error::invalid(
            "site_images_refusal",
            if limited {
                regen_core::diagnostic::size_message(&message)
            } else {
                message
            },
        ));
    }
    Ok(rows)
}

fn dimension(row: &Value, field: &str) -> Option<u32> {
    u32::try_from(row.get(field)?.as_u64()?)
        .ok()
        .filter(|n| *n != 0)
}

fn append_refusal(out: &mut String, name: &str, refusal: &Value) -> Result<()> {
    let quantity = |field: &str| {
        refusal
            .get(field)
            .and_then(Value::as_u64)
            .map_or_else(|| "not reported".into(), |n| n.to_string())
    };
    let text = |field: &str| {
        refusal
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .escape_debug()
    };
    write!(out, "{name}: {}: {}", text("code"), text("message")).map_err(invalid)?;
    if refusal.get("limit").is_some_and(|limit| !limit.is_null()) {
        write!(
            out,
            "; {}: observed {}, allowed {}",
            text("limit"),
            quantity("observed"),
            quantity("allowed")
        )
        .map_err(invalid)?;
    }
    writeln!(out, "; remedy: {}", text("remedy")).map_err(invalid)
}

fn verify_variants(
    variants: &[Value],
    bindings: &mut BTreeMap<&str, &CopyBinding>,
    plan: &Plan<'_>,
    index: usize,
    original: &str,
    oriented_width: u32,
) -> Result<()> {
    let media = plan.recipe.output.media_type();
    let extension = if media == "image/png" { "png" } else { "jpg" };
    let mut rows = variants.iter();
    let mut last_width = 0;
    for &slot in plan.widths {
        let width = slot.min(oriented_width);
        if width == last_width {
            break;
        }
        last_width = width;
        let artifact = variant_id(index, slot);
        let name = format!("{original}-{width}w.{extension}");
        let destination = plan.recipe.destination(original, slot);
        let variant = rows
            .next()
            .ok_or_else(|| invalid(format_args!("missing variant {name}")))?;
        if variant.get("artifact").and_then(Value::as_str) != Some(artifact.as_str())
            || variant.get("name").and_then(Value::as_str) != Some(name.as_str())
            || variant.get("media_type").and_then(Value::as_str) != Some(media)
            || dimension(variant, "width") != Some(width)
            || dimension(variant, "height").is_none()
        {
            return Err(invalid(format_args!(
                "unexpected or duplicate variant; expected {name} ({artifact})"
            )));
        }
        let binding = bindings
            .remove(destination.as_str())
            .ok_or_else(|| invalid(format_args!("recorded variant {name} did not stream")))?;
        if binding.destination != destination
            || variant.get("bytes").and_then(Value::as_u64) != Some(binding.length)
            || variant.get("sha256").and_then(Value::as_str) != Some(binding.sha256.as_str())
        {
            return Err(invalid(format_args!(
                "variant {name} length or SHA-256 does not match streamed bytes"
            )));
        }
    }
    if rows.next().is_some() {
        return Err(invalid(format_args!("extra variant for {original}")));
    }
    Ok(())
}
