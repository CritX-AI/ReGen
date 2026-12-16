// SPDX-License-Identifier: Apache-2.0
//! Raw `ZIP32` directory and local extents. No name-indexed ZIP API precedes this walk.
use super::{
    RUN_BYTES, RUN_ENTRIES, Result, SiteCapacity, StreamHasher, charge, invalid, io_error,
};
use flate2::{Crc, Decompress, FlushDecompress, Status};
use std::io::{self, Read, Seek, SeekFrom, Write};

pub(super) struct Entry {
    pub name: String,
    pub packed: u32,
    pub size: u32,
    pub data: u64,
    crc: u32,
}
fn at<const N: usize>(r: &mut (impl Read + Seek), pos: u64) -> Result<[u8; N]> {
    r.seek(SeekFrom::Start(pos)).map_err(io_error)?;
    block(r)
}
fn block<const N: usize>(r: &mut impl Read) -> Result<[u8; N]> {
    let mut b = [0; N];
    r.read_exact(&mut b).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            invalid("truncated ZIP header")
        } else {
            io_error(e)
        }
    })?;
    Ok(b)
}
fn word(r: &[u8]) -> u16 {
    let mut b = [0; 2];
    b.iter_mut().zip(r).for_each(|(d, s)| *d = *s);
    u16::from_le_bytes(b)
}
fn long(r: &[u8]) -> u32 {
    let mut b = [0; 4];
    b.iter_mut().zip(r).for_each(|(d, s)| *d = *s);
    u32::from_le_bytes(b)
}
fn require(ok: bool, why: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}
/// The end record: the entry count, the directory's offset and the end record's offset.
fn end_record(r: &mut (impl Read + Seek)) -> Result<(usize, u64, u64)> {
    let len = r.seek(SeekFrom::End(0)).map_err(io_error)?;
    charge("archive", len, RUN_BYTES, None)?;
    let end = len
        .checked_sub(22)
        .ok_or_else(|| invalid("end record not at EOF"))?;
    let eocd = at::<22>(r, end)?;
    require(eocd[..4] == *b"PK\x05\x06", "end record not at EOF")?;
    require(eocd[4..8] == [0; 4], "multiple disks")?;
    let count = usize::from(word(&eocd[10..]));
    require(
        count > 0 && count <= RUN_ENTRIES && eocd[8..10] == eocd[10..12],
        "raw entry count",
    )?;
    require(eocd[20..] == [0; 2], "archive comment")?;
    let cd = u64::from(long(&eocd[16..]));
    require(
        cd != u64::from(u32::MAX) && long(&eocd[12..]) != u32::MAX,
        "ZIP64",
    )?;
    if cd + u64::from(long(&eocd[12..])) != end {
        if end >= 20 && at::<4>(r, end - 20)? == *b"PK\x06\x07" {
            return Err(invalid("ZIP64"));
        }
        return Err(invalid("central directory extent"));
    }
    require(
        count as u64 * 47 <= end - cd,
        "raw entry count exceeds directory extent",
    )?;
    Ok((count, cd, end))
}
/// The running logical total and working memory of the directory walk.
struct Charges {
    total: u64,
    memory: u64,
}
/// One central header at `pos` with its local header at `local`: the entry and the name length.
/// Each length is charged before anything it sizes is read.
fn entry(
    r: &mut (impl Read + Seek),
    pos: u64,
    local: u64,
    end: u64,
    charges: &mut Charges,
) -> Result<(Entry, usize)> {
    let central = at::<46>(r, pos)?;
    require(central[..4] == *b"PK\x01\x02", "central header")?;
    require(central[4..8] == [20, 3, 20, 0], "central version")?;
    require(word(&central[8..]) == 0, "central flags")?;
    require(word(&central[10..]) == 8, "method is not DEFLATE")?;
    require(central[12..16] == [0, 0, 33, 0], "central timestamp")?;
    require(central[30..34] == [0; 4], "central extra or comment")?;
    require(central[34..36] == [0; 2], "multiple disks")?;
    require(
        word(&central[36..]) == 0 && long(&central[38..]) == 0o100_644 << 16,
        "entry attributes",
    )?;
    let packed = long(&central[20..]);
    let size = long(&central[24..]);
    let offset = long(&central[42..]);
    require(![packed, size, offset].contains(&u32::MAX), "ZIP64")?;
    charges.total += u64::from(size);
    charge("expanded", charges.total, RUN_BYTES, None)?;
    require(
        u64::from(offset) == local,
        "central offset differs from the end of the previous local entry",
    )?;
    let name_len = usize::from(word(&central[28..]));
    require((1..=4096).contains(&name_len), "nonportable path")?;
    charges.memory += name_len as u64;
    charge(
        "directory working memory",
        charges.memory,
        SiteCapacity::BoundedV1.memory_bytes(),
        None,
    )?;
    require(
        pos + 46 + name_len as u64 <= end,
        "central directory extent",
    )?;
    let mut name = vec![0; name_len];
    r.read_exact(&mut name).map_err(io_error)?;
    let header = at::<30>(r, local)?;
    require(header[..4] == *b"PK\x03\x04", "local header signature")?;
    require(
        header[4..28] == central[6..30] && header[28..] == [0; 2],
        "local header mismatch",
    )?;
    let mut local_name = [0; 4096];
    let (local_name, _) = local_name.split_at_mut(name_len);
    r.read_exact(local_name).map_err(io_error)?;
    require(local_name == name, "local name mismatch")?;
    let name = String::from_utf8(name).map_err(|e| invalid(&format!("nonportable path: {e}")))?;
    require(
        crate::portable_path(&name)
            && !name
                .split('/')
                .any(|part| part.ends_with('.') || super::super::write::device(part)),
        "nonportable path",
    )?;
    let data = local + 30 + name_len as u64;
    Ok((
        Entry {
            name,
            data,
            packed,
            size,
            crc: long(&central[16..]),
        },
        name_len,
    ))
}
/// Walk the raw end record, central directory and local headers; the entries, their logical
/// total and the working memory charged for them.
pub(super) fn directory(r: &mut (impl Read + Seek)) -> Result<(Vec<Entry>, u64, u64)> {
    let (count, cd, end) = end_record(r)?;
    let mut pos = cd;
    let mut local = 0;
    let mut charges = Charges {
        total: 0,
        memory: 4 * 1024 * 1024 + count as u64 * 256,
    };
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let (e, name_len) = entry(r, pos, local, end, &mut charges)?;
        pos += 46 + name_len as u64;
        local = e.data + u64::from(e.packed);
        require(local <= cd, "entry extents")?;
        entries.push(e);
    }
    require(local == cd && pos == end, "entry extents")?;
    require(
        entries.first().is_some_and(|e| e.name == "manifest.json"),
        "manifest not first",
    )?;
    Ok((entries, charges.total, charges.memory))
}

/// The decoder receives only the declared input and output windows. A successful
/// short read is not an end marker. Both counters must agree at `StreamEnd`.
pub(super) fn inflate(
    r: &mut (impl Read + Seek),
    e: &Entry,
    out: &mut impl Write,
) -> Result<String> {
    r.seek(SeekFrom::Start(e.data)).map_err(io_error)?;
    let mut dec = Decompress::new(false);
    let mut crc = Crc::new();
    let mut hash = StreamHasher::new();
    let mut input = [0; 16 * 1024];
    let mut output = [0; 16 * 1024];
    let mut remain = e.packed as usize;
    let mut src = &[][..];
    loop {
        if src.is_empty() && remain > 0 {
            let n = remain.min(input.len());
            let (chunk, _) = input.split_at_mut(n);
            r.read_exact(chunk).map_err(io_error)?;
            remain -= n;
            src = chunk;
        }
        let before = dec.total_in();
        let written = dec.total_out();
        let available = u64::from(e.size) - written;
        let length = usize::try_from(available.min(output.len() as u64)).map_err(io_error)?;
        let (window, _) = output.split_at_mut(length);
        let status = dec
            .decompress(src, window, FlushDecompress::None)
            .map_err(|e| invalid(&format!("malformed DEFLATE: {e}")))?;
        let used = usize::try_from(dec.total_in() - before).map_err(io_error)?;
        let got = usize::try_from(dec.total_out() - written).map_err(io_error)?;
        src = src.get(used..).ok_or_else(|| invalid("DEFLATE extent"))?;
        let (b, _) = window.split_at(got);
        out.write_all(b).map_err(io_error)?;
        hash.update(b);
        crc.update(b);
        if status == Status::StreamEnd {
            break;
        }
        if used == 0 && got == 0 {
            // No progress: either the declared input ended inside the stream, or the stream
            // would produce more than the declared length.
            return Err(invalid(if src.is_empty() && remain == 0 {
                "truncated DEFLATE stream"
            } else {
                "stream longer than its declared length"
            }));
        }
    }
    require(
        dec.total_in() == u64::from(e.packed),
        "surplus compressed data after the end of the stream",
    )?;
    require(
        dec.total_out() == u64::from(e.size),
        "stream shorter than its declared length",
    )?;
    require(crc.sum() == e.crc, "stream CRC")?;
    Ok(hash.finish())
}
