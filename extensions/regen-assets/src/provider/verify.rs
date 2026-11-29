// SPDX-License-Identifier: Apache-2.0
use crate::*;
use regen_core::InvocationContext;

pub(super) fn verify(context: &InvocationContext<'_>, artifact: &ArtifactRef<'_>) -> Result<()> {
    regen_core::validate_artifact(artifact)?;
    if artifact.bytes > context.invocation.limits.stream_bytes {
        return Err(Error::limit("asset source stream"));
    }
    let mut hash = regen_core::StreamHasher::new();
    let mut offset = 0;
    let mut buffer = [0u8; 65536];
    while offset < artifact.bytes {
        cancelled(context.cancellation)?;
        let maximum = (artifact.bytes - offset).min(buffer.len() as u64) as usize;
        let count = context
            .reader
            .read_at(artifact, offset, &mut buffer[..maximum])
            .map_err(|_| Error::missing("asset source/notice unavailable"))?;
        if count == 0 || count > maximum {
            return Err(Error::invalid(
                "asset_reader",
                "source/notice length differs",
            ));
        }
        hash.update(&buffer[..count]);
        offset += count as u64;
    }
    if hash.finish() != artifact.sha256.0 {
        return Err(Error::invalid(
            "asset_digest",
            "source/notice digest differs",
        ));
    }
    Ok(())
}
pub(super) fn equal(
    context: &InvocationContext<'_>,
    left: &ArtifactRef<'_>,
    right: &ArtifactRef<'_>,
) -> Result<bool> {
    regen_core::validate_artifact(left)?;
    regen_core::validate_artifact(right)?;
    if left.bytes.max(right.bytes) > context.invocation.limits.stream_bytes {
        return Err(Error::limit("opaque comparison input"));
    }
    let mut equal = left.bytes == right.bytes;
    let mut offset = 0;
    let mut a = [0u8; 65536];
    let mut b = [0u8; 65536];
    let mut left_hash = regen_core::StreamHasher::new();
    let mut right_hash = regen_core::StreamHasher::new();
    while offset < left.bytes.max(right.bytes) {
        cancelled(context.cancellation)?;
        let left_count = left.bytes.saturating_sub(offset).min(a.len() as u64) as usize;
        let right_count = right.bytes.saturating_sub(offset).min(b.len() as u64) as usize;
        for (artifact, buffer) in [(left, &mut a[..left_count]), (right, &mut b[..right_count])] {
            let count = buffer.len();
            let mut filled = 0;
            while filled < count {
                let n = context
                    .reader
                    .read_at(artifact, offset + filled as u64, &mut buffer[filled..])
                    .map_err(|_| Error::missing("comparison source changed"))?;
                if n == 0 || n > count - filled {
                    return Err(Error::invalid(
                        "asset_reader",
                        "comparison source length differs",
                    ));
                }
                filled += n;
            }
        }
        left_hash.update(&a[..left_count]);
        right_hash.update(&b[..right_count]);
        equal &= a[..left_count] == b[..right_count];
        offset += 65536;
    }
    if left_hash.finish() != left.sha256.0 || right_hash.finish() != right.sha256.0 {
        return Err(Error::invalid("asset_digest", "comparison source changed"));
    }
    Ok(equal)
}
