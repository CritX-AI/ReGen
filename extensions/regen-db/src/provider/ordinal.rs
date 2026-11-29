// SPDX-License-Identifier: Apache-2.0
//! Explicit positional transport only; decoded references never gain ambient reads.
use super::*;
use regen_core::{ArtifactReader, ReadError};
use std::borrow::Cow;

#[derive(Default, PartialEq, Eq, serde::Deserialize)]
pub(super) enum DecodeLayout {
    #[default]
    #[serde(skip)]
    Sealed,
    #[serde(rename = "codec-ordinals/1")]
    Ordinals,
}
#[derive(Clone, Copy, serde::Deserialize)]
pub(super) enum Layout {
    #[serde(rename = "sealed-package/1")]
    Sealed,
    #[serde(rename = "codec-ordinals/1")]
    Ordinals,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InputSide {
    layout: Layout,
    artifacts: Vec<String>,
    #[serde(skip)]
    indices: Vec<usize>,
}

fn ordinal_id(id: &str, prefix: &str, index: usize) -> bool {
    let Some(value) = id.strip_prefix(prefix) else {
        return false;
    };
    if value == "0" {
        return index == 0;
    }
    value
        .as_bytes()
        .first()
        .is_some_and(|byte| matches!(*byte, b'1'..=b'9'))
        && value.parse::<usize>().ok() == Some(index)
}

/// Bind capability inventories before any package/policy/schema payload read.
pub(super) fn bind(context: &InvocationContext<'_>, config: &mut Config) -> Result<()> {
    bind_inputs(context.invocation.inputs, context.invocation.limits, config)
}

pub(super) fn bind_inputs(
    inputs: &[&ArtifactRef<'_>],
    limits: &regen_core::contracts::Limits,
    config: &mut Config,
) -> Result<()> {
    if config.action == "encode" {
        if config.output_layout != DecodeLayout::Ordinals {
            return Err(invalid(
                "canonicalization_mismatch",
                "explicit forward ordinal layout required",
            ));
        }
    } else if config.output_layout != DecodeLayout::Sealed {
        return Err(invalid(
            "canonicalization_mismatch",
            "forward layout is encode-only",
        ));
    }
    if config.action != "compare" {
        let count = inputs.len();
        if count < 3 || config.outputs.len() != count + 2 + standard_report_count(config)? {
            return Err(invalid(
                "inconsistent_snapshot",
                "complete codec output occurrence closure required",
            ));
        }
        if config.action == "decode" && config.snapshots[0] != inputs[count - 1].id.0 {
            return Err(invalid(
                "inconsistent_snapshot",
                "decode snapshot must be last",
            ));
        }
        let prefix = if config.action == "encode" {
            "codec-"
        } else {
            "reconstructed-"
        };
        for (index, declaration) in config.outputs[..count].iter().enumerate() {
            if !ordinal_id(&declaration.id, prefix, index) || declaration.kind != "primary_required"
            {
                return Err(invalid(
                    "canonicalization_mismatch",
                    "ordered distinct output occurrences required",
                ));
            }
        }
        if config.outputs[count].role != "logical-inventory"
            || config.outputs[count + 1].role != "output-metadata"
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "codec reports must follow primary package",
            ));
        }
    }
    if config.input_layout == DecodeLayout::Ordinals {
        if config.action != "decode" || inputs.len() < 3 {
            return Err(invalid(
                "inconsistent_snapshot",
                "ordinal transport is decode-only",
            ));
        }
        for (index, artifact) in inputs.iter().enumerate() {
            if !ordinal_id(artifact.id.0, "codec-", index) || artifact.display_name.is_some() {
                return Err(invalid(
                    "inconsistent_snapshot",
                    "decode requires unnamed codec ordinals in emitted order",
                ));
            }
        }
        if config.snapshots[0] != inputs.last().unwrap().id.0 {
            return Err(invalid(
                "inconsistent_snapshot",
                "ordinal snapshot must be last",
            ));
        }
    }
    if config.action != "compare" {
        if !config.comparison_inputs.is_empty() {
            return Err(invalid(
                "inconsistent_snapshot",
                "comparison inventories are compare-only",
            ));
        }
        return Ok(());
    }
    if config.comparison_inputs.len() != 2 {
        return Err(invalid(
            "inconsistent_snapshot",
            "two explicit comparison inventories required",
        ));
    }
    let mut ids = BTreeSet::new();
    for (number, side) in config.comparison_inputs.iter_mut().enumerate() {
        if side.artifacts.len() < 3
            || side.artifacts.len() as u64 > limits.artifacts
            || side.artifacts.last().unwrap() != &config.snapshots[number]
        {
            return Err(invalid(
                "inconsistent_snapshot",
                "closed side snapshot/order/count",
            ));
        }
        side.indices
            .try_reserve_exact(side.artifacts.len())
            .map_err(|_| limit())?;
        for id in &side.artifacts {
            if !ids.insert(id.as_str()) {
                return Err(invalid("duplicate_identity", "comparison sides overlap"));
            }
            let index = inputs
                .iter()
                .position(|a| a.id.0 == id.as_str())
                .ok_or_else(|| invalid("inconsistent_snapshot", "comparison alias absent"))?;
            side.indices.push(index);
        }
    }
    if ids.len() != inputs.len() {
        return Err(invalid(
            "inconsistent_snapshot",
            "comparison inventories are not the exact disjoint input union",
        ));
    }
    Ok(())
}

pub(super) struct Side<'a, 'b> {
    pub snapshot: Json,
    references: Vec<ArtifactStorage>,
    aliases: Cow<'a, [&'a ArtifactRef<'b>]>,
    reader: &'a dyn ArtifactReader,
}
fn compatible(expected: &ArtifactStorage, actual: &ArtifactRef<'_>, layout: Layout) -> bool {
    match layout {
        Layout::Sealed => expected.matches(actual),
        Layout::Ordinals => expected.with_view(|reference| {
            expected.matches(&ArtifactRef {
                id: reference.id,
                display_name: reference.display_name,
                ..*actual
            })
        }),
    }
}
impl<'a, 'b> Side<'a, 'b> {
    pub(super) fn load(
        reader: &'a dyn ArtifactReader,
        aliases: Cow<'a, [&'a ArtifactRef<'b>]>,
        layout: Layout,
        budget: &Budget<'_>,
    ) -> Result<Self> {
        if aliases.len() < 3
            || aliases.len() as u64 > budget.limits.artifacts
            || (aliases.len() as u64).saturating_mul(4096) > budget.working_bytes()? / 8
        {
            return Err(limit());
        }
        for alias in aliases.iter() {
            regen_core::validate_artifact(alias)?;
        }
        let snapshot_alias = aliases[aliases.len() - 1];
        let snapshot = crate::json::parse(
            &codec::read_artifact(reader, snapshot_alias, budget, budget.limits.control_bytes)?,
            budget,
            false,
        )?;
        closed_snapshot(&snapshot)?;
        let tables = snapshot.get("tables")?.as_array()?;
        if tables.len() as u64 > budget.limits.tables {
            return Err(limit());
        }
        if tables.len().saturating_add(3) > aliases.len() {
            return Err(invalid(
                "inconsistent_snapshot",
                "too few positional package members",
            ));
        }
        let receipt_ref = codec::artifact(snapshot.get("capture_receipt")?)?;
        let receipt_alias = aliases[aliases.len() - 2];
        if !compatible(&receipt_ref, receipt_alias, layout) {
            return Err(invalid(
                "inconsistent_snapshot",
                "positional receipt binding differs",
            ));
        }
        let reserved = snapshot
            .memory_bytes()
            .checked_add((aliases.len() as u64) * 4096)
            .ok_or_else(limit)?;
        let receipt_budget = budget.with_reserved(reserved)?;
        let receipt = crate::json::parse(
            &codec::read_artifact(
                reader,
                receipt_alias,
                &receipt_budget,
                budget.limits.control_bytes,
            )?,
            &receipt_budget,
            false,
        )?;
        let evidence_count = receipt.get("native_evidence")?.as_array()?.len().min(128);
        let metadata_budget = receipt_budget.with_reserved(
            receipt
                .memory_bytes()
                .saturating_add((evidence_count as u64 + 2) * 4096),
        )?;
        let evidence = crate::records::receipt(&receipt, &metadata_budget)?;
        if tables.len() + evidence.len() + 3 != aliases.len() {
            return Err(invalid(
                "inconsistent_snapshot",
                "missing/extra positional package member",
            ));
        }
        let mut references = Vec::new();
        references
            .try_reserve_exact(aliases.len() - 1)
            .map_err(|_| limit())?;
        references.push(codec::artifact(snapshot.get("schema")?)?);
        for table in tables {
            references.push(codec::artifact(table.get("artifact")?)?);
        }
        references.extend(evidence);
        references.push(receipt_ref);
        let mut ids = BTreeSet::new();
        for (reference, alias) in references.iter().zip(aliases.iter()) {
            if !ids.insert(reference.id()) || !compatible(reference, alias, layout) {
                return Err(invalid(
                    "inconsistent_snapshot",
                    "reordered/duplicate/different positional package member",
                ));
            }
        }
        // A snapshot cannot encode its own ArtifactRef/name. Its actual held
        // transport binding remains authoritative; no self-name is invented.
        if snapshot_alias.media_type != "application/json"
            || snapshot_alias.role.0 != "snapshot"
            || !references[0].with_view(|schema| {
                schema.profile.id.0 == snapshot_alias.profile.id.0
                    && schema.profile.version.0 == snapshot_alias.profile.version.0
                    && schema.profile.sha256.0 == snapshot_alias.profile.sha256.0
            })
        {
            return Err(invalid(
                "inconsistent_snapshot",
                "snapshot transport role/media/profile",
            ));
        }
        Ok(Self {
            snapshot,
            references,
            aliases,
            reader,
        })
    }
    pub fn memory_bytes(&self) -> u64 {
        self.snapshot
            .memory_bytes()
            .saturating_add((self.references.len() as u64) * 4096)
    }
    pub fn verify(&self, budget: &Budget<'_>) -> Result<(Schema, Json, crate::cell::Losses)> {
        let metadata = self.references.iter().collect::<Vec<_>>();
        regen_core::with_artifact_views(&metadata, |views| {
            let views = views.iter().collect::<Vec<_>>();
            codec::verify_package(&self.snapshot, &views, self, budget)
        })
    }
}
impl ArtifactReader for Side<'_, '_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let index = self
            .references
            .iter()
            .position(|reference| reference.id() == artifact.id.0)
            .ok_or(ReadError::UnknownHandle)?;
        if !self.references[index].matches(artifact) {
            return Err(ReadError::ChangedBytes);
        }
        // Only the prebound alias, never an ambient reference/id lookup.
        self.reader.read_at(self.aliases[index], offset, buffer)
    }
}

pub(super) fn comparison_sides<'a, 'b>(
    context: &'a InvocationContext<'b>,
    config: &Config,
    budget: &Budget<'_>,
) -> Result<[Side<'a, 'b>; 2]> {
    let load = |side: &InputSide, budget: &Budget<'_>| {
        Side::load(
            context.reader,
            Cow::Owned(
                side.indices
                    .iter()
                    .map(|i| context.invocation.inputs[*i])
                    .collect(),
            ),
            side.layout,
            budget,
        )
    };
    let left = load(&config.comparison_inputs[0], budget)?;
    let right_budget = budget.with_reserved(left.memory_bytes())?;
    let right = load(&config.comparison_inputs[1], &right_budget)?;
    Ok([left, right])
}

fn reconstruct(
    reference: &ArtifactRef<'_>,
    reader: &dyn ArtifactReader,
    declaration: &Declaration,
    snapshot: bool,
    sink: &mut dyn OutputSink,
    budget: &Budget<'_>,
) -> Result<ArtifactStorage> {
    let output = declaration
        .artifact(reference.bytes, reference.sha256.0.into())?
        .with_display_name(if snapshot {
            None
        } else {
            reference.display_name.map(str::to_owned)
        })?;
    if !output.with_view(|observed| {
        output.matches(&ArtifactRef {
            id: observed.id,
            display_name: observed.display_name,
            ..*reference
        })
    }) {
        return Err(invalid(
            "inconsistent_snapshot",
            "reconstruction declaration role/media/profile differs",
        ));
    }
    let stream = declaration.with_view(|d| sink.begin(d).map_err(sink_error))?;
    let mut input = ArtifactStream::new(reader, reference, budget)?;
    let mut bytes = [0; 65_536];
    loop {
        budget.check()?;
        let n = input.read_checked(&mut bytes)?;
        if n == 0 {
            break;
        }
        sink.write(stream, &bytes[..n]).map_err(sink_error)?;
    }
    input.finish()?;
    sink.end(stream).map_err(sink_error)?;
    Ok(output)
}

// Decode uses the same complete mapping for sealed inputs and host ordinals;
// only the input identity admission differs.
pub(super) fn decode(
    context: &InvocationContext<'_>,
    config: &Config,
    sink: &mut dyn OutputSink,
    budget: &Budget<'_>,
) -> Result<()> {
    let side = Side::load(
        context.reader,
        Cow::Borrowed(context.invocation.inputs),
        if config.input_layout == DecodeLayout::Ordinals {
            Layout::Ordinals
        } else {
            Layout::Sealed
        },
        budget,
    )?;
    let package_budget = budget.with_reserved(side.memory_bytes())?;
    policy_binding(&side.snapshot, context, config, &package_budget)?;
    let (_, inventory, losses) = side.verify(&package_budget)?;
    let reconstruction_budget = package_budget.with_reserved(inventory.memory_bytes())?;
    let budget = &reconstruction_budget;
    let count = side.aliases.len();
    if config.outputs.len() != count + 2 + standard_report_count(config)? {
        return Err(invalid(
            "canonicalization_mismatch",
            "exact ordinal reconstruction output closure required",
        ));
    }
    let mut desired = Vec::new();
    desired.try_reserve_exact(count).map_err(|_| limit())?;
    for (index, declaration) in config.outputs[..count].iter().enumerate() {
        if !ordinal_id(&declaration.id, "reconstructed-", index)
            || declaration.kind != "primary_required"
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "source-neutral reconstruction declarations required in order",
            ));
        }
        let output = if index + 1 == count {
            reconstruct(
                side.aliases[index],
                context.reader,
                declaration,
                true,
                sink,
                budget,
            )?
        } else {
            side.references[index].with_view(|reference| {
                reconstruct(reference, &side, declaration, false, sink, budget)
            })?
        };
        desired.push(output);
    }
    emit(
        sink,
        find(config, "logical-inventory")?,
        &inventory.canonical(budget.limits.control_bytes)?,
        budget,
    )?;
    output_metadata(
        context,
        config,
        &desired,
        context.invocation.inputs,
        None,
        sink,
        budget,
    )?;
    if losses.nan_payload {
        loss_diagnostic(sink)?;
    }
    Ok(())
}
