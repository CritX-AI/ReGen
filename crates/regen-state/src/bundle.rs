// SPDX-License-Identifier: Apache-2.0
//! Exact regen.model.linear-memory/1 framing, also used by the native runner.
use crate::{Emitted, Evaluation, contracts::*, wire};
use regen_core::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Status {
    Ok = 0,
    InvalidInput = 1,
    Unsupported = 2,
    LimitExceeded = 3,
    OutputCapacity = 4,
    ModelMismatch = 5,
    InternalError = 6,
}
pub fn status(error: &Error) -> Status {
    if error.code == "model_mismatch" {
        return Status::ModelMismatch;
    }
    match error.disposition {
        Disposition::LimitExceeded => Status::LimitExceeded,
        Disposition::Unsupported => Status::Unsupported,
        Disposition::InvalidInput => Status::InvalidInput,
        _ => Status::InternalError,
    }
}
#[derive(Debug)]
pub struct Frame<'a> {
    pub metadata: &'a [u8],
    pub artifacts: Vec<(&'a str, &'a [u8])>,
}
fn take<'a>(input: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    let bytes = input
        .get(..len)
        .ok_or_else(|| Error::invalid("bundle", "truncated bundle"))?;
    *input = &input[len..];
    Ok(bytes)
}
fn integer(input: &mut &[u8]) -> Result<usize> {
    let bytes: [u8; 4] = take(input, 4)?
        .try_into()
        .map_err(|_| Error::invalid("bundle", "u32 framing"))?;
    Ok(u32::from_le_bytes(bytes) as usize)
}
pub fn decode(bytes: &[u8]) -> Result<Frame<'_>> {
    decode_with_profile(bytes, crate::capacity::CapacityProfile::BoundedV1)
}
pub fn decode_with_profile(
    mut bytes: &[u8],
    capacity: crate::capacity::CapacityProfile,
) -> Result<Frame<'_>> {
    if bytes.len() > capacity.bundle_bytes() {
        return Err(Error::limit("bundle byte bound"));
    }
    let metadata_length = integer(&mut bytes)?;
    if metadata_length > crate::MAX_CONTROL {
        return Err(Error::limit("metadata byte bound"));
    }
    let metadata = take(&mut bytes, metadata_length)?;
    let count = integer(&mut bytes)?;
    if count > 1024 {
        return Err(Error::limit("artifact count"));
    }
    let mut artifacts = Vec::with_capacity(count);
    let mut ids = BTreeSet::new();
    for _ in 0..count {
        let id_length = integer(&mut bytes)?;
        if id_length > 128 {
            return Err(Error::invalid("bundle_id", "ID byte bound"));
        }
        let id = std::str::from_utf8(take(&mut bytes, id_length)?)
            .map_err(|_| Error::invalid("bundle_id", "ID UTF-8"))?;
        if !regen_core::valid_id(id) || !ids.insert(id) {
            return Err(Error::invalid(
                "bundle_id",
                "invalid or repeated artifact ID",
            ));
        }
        let content_length = integer(&mut bytes)?;
        artifacts.push((id, take(&mut bytes, content_length)?));
    }
    if !bytes.is_empty() {
        return Err(Error::invalid("bundle", "trailing bytes"));
    }
    Ok(Frame {
        metadata,
        artifacts,
    })
}
pub fn encode(metadata: &[u8], artifacts: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    encode_with_profile(
        metadata,
        artifacts,
        crate::capacity::CapacityProfile::BoundedV1,
    )
}
pub fn encode_with_profile(
    metadata: &[u8],
    artifacts: &[(&str, &[u8])],
    capacity: crate::capacity::CapacityProfile,
) -> Result<Vec<u8>> {
    if metadata.len() > crate::MAX_CONTROL || artifacts.len() > 1024 {
        return Err(Error::limit("bundle metadata/count"));
    }
    let mut size = 8usize
        .checked_add(metadata.len())
        .ok_or_else(|| Error::limit("bundle overflow"))?;
    let mut ids = BTreeSet::new();
    for (id, bytes) in artifacts {
        if !regen_core::valid_id(id) || !ids.insert(*id) {
            return Err(Error::invalid("bundle_id", "invalid or duplicate ID"));
        }
        size = size
            .checked_add(8)
            .and_then(|n| n.checked_add(id.len()))
            .and_then(|n| n.checked_add(bytes.len()))
            .ok_or_else(|| Error::limit("bundle overflow"))?;
    }
    if size > capacity.bundle_bytes() {
        return Err(Error::limit("bundle byte bound"));
    }
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
    out.extend_from_slice(metadata);
    out.extend_from_slice(&(artifacts.len() as u32).to_le_bytes());
    for (id, bytes) in artifacts {
        out.extend_from_slice(&(id.len() as u32).to_le_bytes());
        out.extend_from_slice(id.as_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    Ok(out)
}
/// The expected identity MUST come from the host's admitted observation, not from input metadata.
/// The bare module cannot independently observe its own final bytes; browser host admission supplies this boundary.
pub fn evaluate(input: &[u8], expected: &wire::Identity) -> Result<Vec<u8>> {
    evaluate_with_profile(input, expected, crate::capacity::CapacityProfile::BoundedV1)
}
pub fn evaluate_with_profile(
    input: &[u8],
    expected: &wire::Identity,
    capacity: crate::capacity::CapacityProfile,
) -> Result<Vec<u8>> {
    expected.validate()?;
    let frame = decode_with_profile(input, capacity)?;
    let call = wire::decode_call(frame.metadata)?;
    if &call.model != expected {
        return Err(wire::mismatch());
    }
    evaluate_frame(frame, call, capacity)
}
pub(crate) fn evaluate_frame(
    frame: Frame<'_>,
    call: wire::Call,
    capacity: crate::capacity::CapacityProfile,
) -> Result<Vec<u8>> {
    if call.format != "regen.model-call/1"
        || call.resources.format != "regen.resources/1"
        || call.resources.resolution != "portable-relative-exact/1"
    {
        return Err(Error::invalid("format", "unknown contract version"));
    }
    if frame.metadata.len() as u64 > call.limits.control_bytes {
        return Err(Error::limit("selected metadata bound"));
    }
    let supplied: BTreeMap<_, _> = frame.artifacts.iter().copied().collect();
    let metadata: Vec<_> = std::iter::once(&call.state.artifact)
        .chain(call.command.iter().map(|d| &d.artifact))
        .chain(call.prior_snapshot.iter().map(|d| &d.artifact))
        .chain(call.resources.resources.iter().map(|r| &r.artifact))
        .collect();
    if metadata.len() != supplied.len() || metadata.len() as u64 > call.limits.artifacts {
        return Err(Error::invalid(
            "bundle_closure",
            "all and only referenced artifacts must occur once",
        ));
    }
    let mut reader = regen_core::BorrowedReader::default();
    for a in metadata {
        let bytes = supplied
            .get(a.id())
            .ok_or_else(|| Error::invalid("bundle_closure", "referenced artifact missing"))?;
        reader.insert(a, bytes)?;
    }
    let evaluation = call.with_view(|view| match call.model.model.id() {
        "regen.example.two-channel" => {
            let model = crate::example::TwoChannel::new(view.model)?;
            evaluate_bound(view, &reader, capacity, |declarations| {
                model.run(view, &reader, &regen_core::NeverCancel, declarations)
            })
        }
        "regen.logo.cut-aperture" => {
            let model = crate::logo::Logo::new(view.model)?;
            evaluate_bound(view, &reader, capacity, |declarations| {
                model.run(view, &reader, &regen_core::NeverCancel, declarations)
            })
        }
        #[cfg(feature = "diagram-palette")]
        "regen.diagram-palette-studio" => {
            let model = crate::diagram_palette::DiagramPalette::new(view.model)?;
            evaluate_bound(view, &reader, capacity, |declarations| {
                model.run(view, &reader, &regen_core::NeverCancel, declarations)
            })
        }
        #[cfg(feature = "four-part")]
        "regen.four-part" => {
            let model = crate::four_part::FourPart::new(view.model)?;
            evaluate_bound(view, &reader, capacity, |declarations| {
                model.run(view, &reader, &regen_core::NeverCancel, declarations)
            })
        }
        _ => Err(wire::mismatch()),
    })??;
    output_bundle(evaluation, call.limits.memory_bytes, capacity)
}
fn evaluate_bound(
    call: &ModelCall<'_>,
    reader: &dyn regen_core::ArtifactReader,
    capacity: crate::capacity::CapacityProfile,
    run: impl FnOnce(&[crate::Declaration]) -> Result<(Disposition, Vec<Emitted>)>,
) -> Result<Evaluation> {
    crate::admit_with_profile(call, reader, &regen_core::NeverCancel, capacity)?;
    let declarations = crate::declarations(call, reader)?;
    let (disposition, outputs) = run(&declarations)?;
    let total = outputs
        .iter()
        .try_fold(0u64, |n, o| n.checked_add(o.bytes.len() as u64))
        .ok_or_else(|| Error::limit("output sum overflow"))?;
    if total > call.limits.output_bytes || total > call.limits.memory_bytes {
        return Err(Error::limit("aggregate output/memory bytes"));
    }
    if disposition == Disposition::InvalidInput {
        crate::rejection::reconcile(call, &declarations, &outputs)?;
    }
    Ok(Evaluation {
        disposition,
        outputs,
    })
}
fn output_bundle(
    evaluation: Evaluation,
    memory: u64,
    capacity: crate::capacity::CapacityProfile,
) -> Result<Vec<u8>> {
    let mut metadata = None;
    let mut emitted: Vec<&Emitted> = Vec::new();
    for output in &evaluation.outputs {
        if output.artifact.role() == "model-result" {
            if metadata.replace(output.bytes.as_slice()).is_some() {
                return Err(Error::invalid("model_result", "duplicate result"));
            }
        } else {
            emitted.push(output);
        }
    }
    let metadata =
        metadata.ok_or_else(|| Error::invalid("model_result", "model did not return a result"))?;
    let artifacts: Vec<_> = emitted
        .iter()
        .map(|o| (o.artifact.id(), o.bytes.as_slice()))
        .collect();
    let retained = evaluation
        .outputs
        .iter()
        .try_fold(0u64, |n, output| {
            n.checked_add(output.bytes.capacity() as u64)
        })
        .ok_or_else(|| Error::limit("retained output capacity"))?;
    let framed = artifacts
        .iter()
        .try_fold(8u64 + metadata.len() as u64, |n, (id, bytes)| {
            n.checked_add(8 + id.len() as u64 + bytes.len() as u64)
        })
        .ok_or_else(|| Error::limit("framed output size"))?;
    if retained.checked_add(framed).is_none_or(|n| n > memory) {
        return Err(Error::limit("output framing allocation peak"));
    }
    encode_with_profile(metadata, &artifacts, capacity)
}
