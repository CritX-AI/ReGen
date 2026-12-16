// SPDX-License-Identifier: Apache-2.0
//! Walk the raw ZIP directory: a name-indexed ZIP reader can deduplicate before it exposes
//! its entries, and can allocate from directory claims before the caller can check them.

use super::{Member, bad_path, check_path, invalid, is_reqif};
use crate::source::{Budget, Ceiling, Quantity, check_cancel};
use regen_core::{Error, Result};
use std::{
    cmp::Ordering,
    io::{Read, Seek, SeekFrom},
    ops::Range,
};

// Fixed footer, decoder/window and copy buffers, plus per-entry storage for both reader and writer.
pub(super) const WORKING_BYTES: u64 = 256 * 1024;
const ENTRY_BYTES: usize = 512;
const ZIP32_MAX: u64 = u32::MAX as u64;
const MAX_NAME: usize = 4096;

#[derive(Debug)]
pub(super) struct Entry {
    pub member: Member,
    pub directory: bool,
    pub data: Range<u64>,
    pub crc: u32,
    pub deflated: bool,
    extent: Range<u64>,
}

impl Entry {
    pub fn packed(&self) -> u64 {
        self.data.end - self.data.start
    }
}

fn at<const N: usize>(r: &mut (impl Read + Seek), pos: u64) -> Result<[u8; N]> {
    r.seek(SeekFrom::Start(pos)).map_err(invalid)?;
    block(r)
}

fn block<const N: usize>(r: &mut impl Read) -> Result<[u8; N]> {
    let mut b = [0; N];
    r.read_exact(&mut b).map_err(invalid)?;
    Ok(b)
}

fn field<const N: usize>(b: &[u8], offset: usize) -> [u8; N] {
    let mut out = [0; N];
    for (d, s) in out.iter_mut().zip(b.iter().skip(offset)) {
        *d = *s;
    }
    out
}

fn word(b: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(field(b, offset))
}

fn long(b: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(field(b, offset))
}

fn wide(b: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(field(b, offset))
}

fn require(ok: bool, why: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

fn directory(r: &mut (impl Read + Seek)) -> Result<(u64, Range<u64>)> {
    const END: usize = 22;
    let len = r.seek(SeekFrom::End(0)).map_err(invalid)?;
    let n = usize::try_from(len.min((END + usize::from(u16::MAX)) as u64)).map_err(invalid)?;
    let start = len - n as u64;
    let mut tail = vec![0; n];
    r.seek(SeekFrom::Start(start)).map_err(invalid)?;
    r.read_exact(&mut tail).map_err(invalid)?;
    let end = tail
        .windows(END)
        .enumerate()
        .rfind(|(i, b)| b.starts_with(b"PK\x05\x06") && i + END + usize::from(word(b, 20)) == n);
    let (offset, eocd) = end.ok_or_else(|| invalid("missing central directory end record"))?;
    let end = start + offset as u64;
    let mut count = u64::from(word(eocd, 10));
    require(
        word(eocd, 4) == 0 && word(eocd, 6) == 0 && word(eocd, 8) == word(eocd, 10),
        "multi-disk ZIP",
    )?;
    let mut size = u64::from(long(eocd, 12));
    let mut start = u64::from(long(eocd, 16));
    let mut directory_end = end;
    if start == ZIP32_MAX
        || size == ZIP32_MAX
        || count == u64::from(u16::MAX)
        || (start.checked_add(size) != Some(end)
            && end >= 20
            && at::<4>(r, end - 20)? == *b"PK\x06\x07")
    {
        let locator_pos = end
            .checked_sub(20)
            .ok_or_else(|| invalid("missing ZIP64 locator"))?;
        let locator = at::<20>(r, locator_pos)?;
        require(
            locator.starts_with(b"PK\x06\x07") && long(&locator, 4) == 0 && long(&locator, 16) == 1,
            "bad ZIP64 locator or multi-disk ZIP",
        )?;
        directory_end = wide(&locator, 8);
        require(
            directory_end <= locator_pos.saturating_sub(56),
            "ZIP64 end record extent",
        )?;
        let eocd64 = at::<56>(r, directory_end)?;
        let record_size = wide(&eocd64, 4);
        require(
            eocd64.starts_with(b"PK\x06\x06")
                && record_size >= 44
                && directory_end
                    .checked_add(12)
                    .and_then(|pos| pos.checked_add(record_size))
                    == Some(locator_pos),
            "bad ZIP64 end record",
        )?;
        require(
            long(&eocd64, 16) == 0
                && long(&eocd64, 20) == 0
                && wide(&eocd64, 24) == wide(&eocd64, 32),
            "multi-disk ZIP64",
        )?;
        let agree = |short, long, sentinel| short == sentinel || short == long;
        require(
            agree(count, wide(&eocd64, 32), u64::from(u16::MAX))
                && agree(size, wide(&eocd64, 40), ZIP32_MAX)
                && agree(start, wide(&eocd64, 48), ZIP32_MAX),
            "ZIP64 and ZIP32 end records disagree",
        )?;
        count = wide(&eocd64, 32);
        size = wide(&eocd64, 40);
        start = wide(&eocd64, 48);
    }
    require(
        start.checked_add(size) == Some(directory_end) && count <= size / 46,
        "central directory extent",
    )?;
    Ok((count, start..directory_end))
}

/// Resolve ZIP64 fields without allocating or using alternate member names.
fn extra(
    r: &mut (impl Read + Seek),
    mut rest: u16,
    fields: &mut [u64],
    local: bool,
) -> Result<bool> {
    let required = if local {
        if fields.contains(&ZIP32_MAX) { 16 } else { 0 }
    } else {
        u16::try_from(fields.iter().filter(|&&value| value == ZIP32_MAX).count() * 8)
            .map_err(invalid)?
    };
    let mut found = false;
    while rest != 0 {
        require(rest >= 4, "truncated ZIP extra field")?;
        let tag = block::<4>(r)?;
        let kind = word(&tag, 0);
        let size = word(&tag, 2);
        rest -= 4;
        require(size <= rest, "truncated ZIP extra field")?;
        // A Unicode-path extra may make another reader extract a different path from the same entry.
        require(kind != 0x7075, "alternate ZIP member path")?;
        let mut skip = size;
        if kind == 1 {
            // A local ZIP64 size field stores both sizes, even if only one overflowed.
            let used = if local && size != 0 { 16 } else { required };
            require(!found && size >= used, "bad ZIP64 extra field")?;
            found = true;
            if used != 0 {
                for field in fields
                    .iter_mut()
                    .filter(|field| local || **field == ZIP32_MAX)
                {
                    *field = u64::from_le_bytes(block(r)?);
                }
            }
            skip -= used;
        }
        if skip != 0 {
            r.seek(SeekFrom::Current(i64::from(skip)))
                .map_err(invalid)?;
        }
        rest -= size;
    }
    require(required == 0 || found, "missing ZIP64 extra field")?;
    Ok(found)
}

fn descriptor(
    r: &mut (impl Read + Seek),
    at: u64,
    limit: u64,
    entry: &Entry,
    large: bool,
) -> Result<u64> {
    let mut buf = [0; 24];
    let n = usize::try_from((limit - at).min(buf.len() as u64)).map_err(invalid)?;
    let (buf, _) = buf.split_at_mut(n);
    r.seek(SeekFrom::Start(at)).map_err(invalid)?;
    r.read_exact(buf).map_err(invalid)?;
    // The signature is optional, and the CRC itself can equal that signature.
    for start in [4, 0] {
        if start == 4 && !buf.starts_with(b"PK\x07\x08") {
            continue;
        }
        if long(buf, start) != entry.crc {
            continue;
        }
        let end = if large { start + 20 } else { start + 12 };
        if end > n {
            continue;
        }
        let (packed, size) = if large {
            (wide(buf, start + 4), wide(buf, start + 12))
        } else {
            (
                u64::from(long(buf, start + 4)),
                u64::from(long(buf, start + 8)),
            )
        };
        if packed == entry.packed() && size == entry.member.size {
            return Ok(at + end as u64);
        }
    }
    Err(invalid(
        "ZIP data descriptor disagrees with central directory",
    ))
}

fn local(
    r: &mut (impl Read + Seek),
    central: &[u8; 46],
    name: &[u8],
    start: u64,
    limit: u64,
    mut entry: Entry,
) -> Result<Entry> {
    require(
        start.checked_add(30).is_some_and(|end| end <= limit),
        "local header extent",
    )?;
    let header = at::<30>(r, start)?;
    require(
        header.starts_with(b"PK\x03\x04")
            && word(&header, 6) == word(central, 8)
            && word(&header, 8) == word(central, 10)
            && usize::from(word(&header, 26)) == name.len(),
        "local header disagrees with central directory",
    )?;
    let extra_len = word(&header, 28);
    let data = start
        .checked_add(30 + name.len() as u64 + u64::from(extra_len))
        .filter(|&data| data <= limit)
        .ok_or_else(|| invalid("local header extent"))?;
    let mut local_name = [0; MAX_NAME + 1];
    let (local_name, _) = local_name.split_at_mut(name.len());
    r.read_exact(local_name).map_err(invalid)?;
    if local_name != name {
        return Err(bad_path("local and central member names disagree"));
    }
    let short_sizes = [u64::from(long(&header, 22)), u64::from(long(&header, 18))];
    let mut sizes = short_sizes;
    let mut large = short_sizes.contains(&ZIP32_MAX)
        || long(central, 20) == u32::MAX
        || long(central, 24) == u32::MAX;
    large |= extra(r, extra_len, &mut sizes, true)?;
    let crc = long(&header, 14);
    let has_descriptor = word(central, 8) & 8 != 0;
    let agree =
        |local, central| local == central || (has_descriptor && (local == 0 || local == u64::MAX));
    require(
        short_sizes
            .into_iter()
            .zip(sizes)
            .zip([entry.member.size, entry.packed()])
            .all(|((short, size), central)| {
                (short == ZIP32_MAX || agree(short, central)) && agree(size, central)
            })
            && (crc == entry.crc || (has_descriptor && crc == 0)),
        "local size or CRC disagrees with central directory",
    )?;
    let end = data
        .checked_add(entry.packed())
        .filter(|&end| end <= limit)
        .ok_or_else(|| invalid("member data extent"))?;
    entry.data = data..end;
    entry.extent = start..if has_descriptor {
        descriptor(r, end, limit, &entry, large)?
    } else {
        end
    };
    Ok(entry)
}

fn entry(
    r: &mut (impl Read + Seek),
    cd: &Range<u64>,
    pos: &mut u64,
    index: usize,
    budget: &mut Budget<'_>,
) -> Result<Entry> {
    require(cd.end - *pos >= 46, "truncated central directory")?;
    let central = at::<46>(r, *pos)?;
    require(
        central.starts_with(b"PK\x01\x02"),
        "bad central directory header",
    )?;
    require(word(&central, 34) == 0, "multi-disk ZIP member")?;
    // Only the DEFLATE option bits, data descriptor and UTF-8 name flag are supported.
    require(
        word(&central, 8) & !0x080e == 0,
        "encrypted or unsupported member flags",
    )?;
    let method = word(&central, 10);
    require(matches!(method, 0 | 8), "unsupported compression method")?;
    let name_len = usize::from(word(&central, 28));
    if !(1..=MAX_NAME + 1).contains(&name_len) {
        return Err(bad_path(format_args!("{name_len}-byte name")));
    }
    let extra_len = word(&central, 30);
    let total = 46 + name_len as u64 + u64::from(extra_len) + u64::from(word(&central, 32));
    require(total <= cd.end - *pos, "truncated central directory member")?;
    *pos += total;
    let mut name = [0; MAX_NAME + 1];
    let (name, _) = name.split_at_mut(name_len);
    r.read_exact(name).map_err(invalid)?;
    let text = std::str::from_utf8(name).map_err(bad_path)?;
    let directory = text.ends_with('/');
    let path = text.strip_suffix('/').unwrap_or(text);
    check_path(path)?;
    let attrs = long(&central, 38);
    let mode = (attrs >> 16) & 0o170_000;
    let compatible_mode = if directory {
        matches!(mode, 0 | 0o040_000)
    } else {
        matches!(mode, 0 | 0o100_000) && attrs & 0x10 == 0
    };
    if !compatible_mode || attrs & 8 != 0 {
        return Err(Error::invalid(
            "reqifz_path",
            format!(
                "non-regular .reqifz member {path:?}: symlink, special file or mismatched directory mode"
            ),
        ));
    }
    let mut fields = [
        u64::from(long(&central, 24)),
        u64::from(long(&central, 20)),
        u64::from(long(&central, 42)),
    ];
    extra(r, extra_len, &mut fields, false)?;
    let [size, packed, offset] = fields;
    let crc = long(&central, 16);
    require(
        !directory || (size == 0 && crc == 0),
        "directory member contains data",
    )?;
    require(method != 0 || packed == size, "stored member sizes differ")?;
    budget.charge_named(path.len() * 4, ".reqifz member paths")?;
    local(
        r,
        &central,
        name,
        offset,
        cd.start,
        Entry {
            member: Member {
                index,
                name: path.to_owned(),
                size,
            },
            directory,
            data: 0..packed,
            crc,
            deflated: method == 8,
            extent: 0..0,
        },
    )
}

fn folded(a: &str, b: &str) -> Ordering {
    a.bytes()
        .map(|b| b.to_ascii_lowercase())
        .cmp(b.bytes().map(|b| b.to_ascii_lowercase()))
}

fn path_order(a: &str, b: &str) -> Ordering {
    let mut left = a.split('/');
    let mut right = b.split('/');
    loop {
        match (left.next(), right.next()) {
            (Some(l), Some(r)) => {
                let order = folded(l, r);
                if order != Ordering::Equal {
                    return order;
                }
            }
            (l, r) => return l.cmp(&r),
        }
    }
}

fn paths(a: &Entry, b: &Entry) -> Result<()> {
    let mut left = a.member.name.split('/');
    let mut right = b.member.name.split('/');
    loop {
        match (left.next(), right.next()) {
            (Some(l), Some(r)) if l == r => (),
            (Some(l), Some(r)) if !l.eq_ignore_ascii_case(r) => return Ok(()),
            (None, Some(_)) if a.directory => return Ok(()),
            _ => {
                return Err(Error::invalid(
                    "reqifz_path",
                    format!(
                        "colliding .reqifz member paths {:?} and {:?}",
                        a.member.name, b.member.name
                    ),
                ));
            }
        }
    }
}

pub(super) fn read(
    r: &mut (impl Read + Seek),
    budget: &mut Budget<'_>,
) -> Result<(Vec<Entry>, usize)> {
    let (count, cd) = directory(r)?;
    Ceiling {
        limit: "artifacts",
        allowed: budget.limits.artifacts,
        quantity: Quantity::Records,
    }
    .admit(count, ".reqifz archive entries")?;
    let count = usize::try_from(count).map_err(invalid)?;
    budget.charge_named(count * ENTRY_BYTES, ".reqifz member table")?;
    let mut entries = Vec::with_capacity(count);
    let mut pos = cd.start;
    for index in 0..count {
        check_cancel(budget.cancel)?;
        entries.push(entry(r, &cd, &mut pos, index, budget)?);
    }
    require(
        pos == cd.end,
        "central directory entry count disagrees with its extent",
    )?;

    let mut order: Vec<_> = entries.iter().collect();
    order.sort_unstable_by(|a, b| path_order(&a.member.name, &b.member.name));
    for (a, b) in order.iter().zip(order.iter().skip(1)) {
        paths(a, b)?;
    }
    order.sort_unstable_by_key(|entry| entry.extent.start);
    for (a, b) in order.iter().zip(order.iter().skip(1)) {
        require(a.extent.end <= b.extent.start, "overlapping ZIP members")?;
    }

    let documents: Vec<_> = entries
        .iter()
        .filter(|e| !e.directory && is_reqif(&e.member.name))
        .collect();
    let document = match documents.as_slice() {
        [entry] => entry.member.index,
        [] => {
            return Err(Error::invalid(
                "reqifz_no_document",
                ".reqifz archive contains no .reqif document",
            ));
        }
        _ => {
            let names: Vec<_> = documents.iter().map(|e| e.member.name.as_str()).collect();
            return Err(Error::invalid(
                "reqifz_multiple_documents",
                format!(
                    ".reqifz archive contains multiple .reqif documents: {names:?}; extract and convert the intended member"
                ),
            ));
        }
    };
    let attachments = entries.iter().filter(|e| !e.directory).count() - 1;
    Ceiling {
        limit: "resources",
        allowed: budget.limits.resources,
        quantity: Quantity::Records,
    }
    .admit(attachments as u64, ".reqifz attachments")?;
    Ok((entries, document))
}
