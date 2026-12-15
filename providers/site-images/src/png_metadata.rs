// SPDX-License-Identifier: Apache-2.0
//! Locate metadata without giving compressed chunks to an allocating decoder.
use crate::refusal::Refusal;

fn invalid() -> Refusal {
    Refusal::input(
        "malformed",
        "invalid PNG chunk or colour profile",
        "export the original again from its source",
    )
}
fn truncated() -> Refusal {
    Refusal::input(
        "truncated",
        "the PNG ends before its complete IEND chunk",
        "copy or export the original again completely",
    )
}

pub(crate) struct Metadata {
    pub trns: bool,
    pub profile: Option<(usize, usize)>,
}

pub(crate) fn scan(bytes: &[u8]) -> Result<Metadata, Refusal> {
    let mut chunks = bytes.get(8..).ok_or_else(truncated)?;
    let mut metadata = Metadata {
        trns: false,
        profile: None,
    };
    let mut seen_idat = false;
    loop {
        let (length, rest) = chunks.split_first_chunk::<4>().ok_or_else(truncated)?;
        let length = u32::from_be_bytes(*length) as usize;
        let (kind, rest) = rest.split_first_chunk::<4>().ok_or_else(truncated)?;
        let (payload, tail) = rest.split_at_checked(length).ok_or_else(truncated)?;
        let (crc, next) = tail.split_first_chunk::<4>().ok_or_else(truncated)?;
        match kind {
            b"IEND" if length == 0 && *crc == [0xae, 0x42, 0x60, 0x82] => return Ok(metadata),
            b"IEND" => return Err(invalid()),
            b"IDAT" => seen_idat = true,
            b"iCCP" | b"tRNS" if seen_idat => return Err(invalid()),
            b"tRNS" => metadata.trns = true,
            b"iCCP" => {
                let name = payload.iter().position(|b| *b == 0).ok_or_else(invalid)?;
                if metadata.profile.is_some()
                    || !(1..=79).contains(&name)
                    || payload.get(name + 1) != Some(&0)
                {
                    return Err(invalid());
                }
                let mut checksum = flate2::Crc::new();
                checksum.update(kind);
                checksum.update(payload);
                if *crc != checksum.sum().to_be_bytes() {
                    return Err(invalid());
                }
                let end = bytes.len() - tail.len();
                metadata.profile = Some((end - length + name + 2, end));
            }
            _ => {}
        }
        chunks = next;
    }
}

pub(crate) fn inflate(
    bytes: &[u8],
    (start, end): (usize, usize),
    limit: u64,
) -> Result<Vec<u8>, Refusal> {
    use flate2::{Decompress, FlushDecompress, Status};
    let bytes = bytes.get(start..end).ok_or_else(truncated)?;
    let mut inflate = Decompress::new(true);
    let mut profile = Vec::new();
    let mut scratch = [0; 8192];
    loop {
        let (input, output) = (inflate.total_in(), inflate.total_out());
        let room = usize::try_from(limit.saturating_sub(output).saturating_add(1))
            .unwrap_or(usize::MAX)
            .min(scratch.len());
        let offset = usize::try_from(input).map_err(|_error| invalid())?;
        let remaining = bytes.get(offset..).ok_or_else(invalid)?;
        let buffer = scratch.split_at_mut(room).0;
        let status = inflate
            .decompress(remaining, buffer, FlushDecompress::None)
            .map_err(|_error| invalid())?;
        let observed = inflate.total_out();
        if observed > limit {
            return Err(crate::engine::icc_limit(observed, limit));
        }
        let count = usize::try_from(observed - output).map_err(|_error| invalid())?;
        if count > 0 {
            let produced = buffer.get(..count).ok_or_else(invalid)?;
            crate::engine::reserve_bounded(&mut profile, count, limit)
                .map_err(|_error| invalid())?;
            profile.extend_from_slice(produced);
        }
        if status == Status::StreamEnd {
            return if inflate.total_in() == bytes.len() as u64 && !profile.is_empty() {
                Ok(profile)
            } else {
                Err(invalid())
            };
        }
        if input == inflate.total_in() && count == 0 {
            return Err(invalid());
        }
    }
}
