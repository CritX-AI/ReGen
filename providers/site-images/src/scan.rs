// SPDX-License-Identifier: Apache-2.0
//! Structure checks that need no pixel memory: the format by its signature,
//! and for JPEG a walk over the markers that finds the frame header and the
//! end of the image, so that a truncated file is refused instead of being
//! decoded with its missing part filled in.
use crate::refusal::Refusal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
}
impl Format {
    #[must_use]
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
        }
    }
}

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// The format by its leading bytes.
///
/// # Errors
/// `unsupported_format` when the bytes are neither JPEG nor PNG.
pub fn format(bytes: &[u8]) -> Result<Format, Refusal> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok(Format::Jpeg)
    } else if bytes.starts_with(&PNG_SIGNATURE) {
        Ok(Format::Png)
    } else {
        Err(Refusal::input(
            "unsupported_format",
            "the file is neither JPEG nor PNG (no JPEG or PNG signature at its start)",
            "supply the original as a JPEG or PNG file",
        ))
    }
}

/// What the JPEG markers say about the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JpegFrame {
    pub width: u32,
    pub height: u32,
    pub components: u32,
    pub progressive: bool,
    pub icc_bytes: u64,
    pub separate_scans: bool,
    pub coefficient_bytes: u64,
}

fn malformed(message: impl Into<String>) -> Refusal {
    Refusal::input(
        "malformed",
        message,
        "export the original again from its source; the file is not a well-formed JPEG",
    )
}

fn truncated() -> Refusal {
    Refusal::input(
        "truncated",
        "the JPEG data ends before its end-of-image marker: the file is truncated",
        "copy or export the original again completely",
    )
}

fn byte(bytes: &[u8], at: usize) -> Result<u8, Refusal> {
    bytes.get(at).copied().ok_or_else(truncated)
}

fn be16(bytes: &[u8], at: usize) -> Result<u32, Refusal> {
    Ok(u32::from(byte(bytes, at)?) << 8 | u32::from(byte(bytes, at + 1)?))
}

struct Scans<'a> {
    frame: JpegFrame,
    components: &'a [[u8; 3]],
    initialized: u8,
    precision: [[u8; 64]; 4],
    count: u64,
}

impl<'a> Scans<'a> {
    fn new(marker: u8, payload: &'a [u8]) -> Result<Self, Refusal> {
        let Some((&[depth, h0, h1, w0, w1, count], table)) = payload.split_first_chunk::<6>()
        else {
            return Err(malformed("short JPEG frame header"));
        };
        let (components, remainder) = table.as_chunks::<3>();
        if !matches!(marker, 0xc0..=0xc2)
            || depth != 8
            || !matches!(count, 1 | 3 | 4)
            || components.len() != usize::from(count)
            || !remainder.is_empty()
        {
            return Err(malformed("unsupported JPEG frame or component table"));
        }
        let mut blocks = 0u16;
        let (mut hmax, mut vmax) = (1u32, 1u32);
        for (index, &[id, sampling, _]) in components.iter().enumerate() {
            let (h, v) = (sampling >> 4, sampling & 15);
            if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
                return Err(malformed("invalid JPEG sampling factor"));
            }
            blocks += u16::from(h) * u16::from(v);
            hmax = hmax.max(u32::from(h));
            vmax = vmax.max(u32::from(v));
            if components
                .iter()
                .take(index)
                .any(|&[other, ..]| other == id)
            {
                return Err(malformed("duplicate JPEG frame component"));
            }
        }
        if blocks > 10 {
            return Err(malformed("too many JPEG data units per MCU"));
        }
        let width = u32::from(u16::from_be_bytes([w0, w1]));
        let height = u32::from(u16::from_be_bytes([h0, h1]));
        let block_count = if count == 1 {
            u64::from(width.div_ceil(8)) * u64::from(height.div_ceil(8))
        } else {
            u64::from(width.div_ceil(8 * hmax))
                * u64::from(height.div_ceil(8 * vmax))
                * u64::from(blocks)
        };
        Ok(Self {
            frame: JpegFrame {
                height,
                width,
                components: u32::from(count),
                progressive: marker == 0xc2,
                icc_bytes: 0,
                separate_scans: false,
                coefficient_bytes: block_count * 64 * 2,
            },
            components,
            initialized: 0,
            precision: [[u8::MAX; 64]; 4],
            count: 0,
        })
    }

    fn scan(&mut self, payload: &[u8]) -> Result<(), Refusal> {
        self.count += 1;
        if self.count > 100 {
            return Err(Refusal::limit(
                "jpeg_scans",
                self.count,
                100,
                "too many JPEG scans",
                "export the original as a baseline JPEG",
            ));
        }
        let (&count, fields) = payload
            .split_first()
            .ok_or_else(|| malformed("empty JPEG scan header"))?;
        let Some((table, &[first, last, successive])) = fields.split_last_chunk::<3>() else {
            return Err(malformed("invalid JPEG scan component table"));
        };
        let (components, remainder) = table.as_chunks::<2>();
        if count == 0
            || components.len() > self.components.len()
            || components.len() != usize::from(count)
            || !remainder.is_empty()
        {
            return Err(malformed("invalid JPEG scan component table"));
        }
        self.frame.separate_scans |= components.len() != self.components.len();
        let (high, low) = (successive >> 4, successive & 15);
        if self.frame.progressive
            && (first > last
                || last > 63
                || (first == 0 && last != 0)
                || (first != 0 && count != 1)
                || low > 13
                || (high != 0 && high != low + 1))
        {
            return Err(malformed("invalid progressive JPEG spectral selection"));
        }
        let mut selected = 0u8;
        for &[id, _] in components {
            let index = self
                .components
                .iter()
                .position(|&[other, ..]| other == id)
                .ok_or_else(|| malformed("unknown JPEG scan component"))?;
            let bit = 1 << index;
            if selected & bit != 0 {
                return Err(malformed("duplicate JPEG scan component"));
            }
            selected |= bit;
            if self.frame.progressive {
                let expected = if high == 0 { u8::MAX } else { high };
                let coefficients = self
                    .precision
                    .get_mut(index)
                    .and_then(|row| row.get_mut(usize::from(first)..=usize::from(last)))
                    .ok_or_else(|| malformed("invalid progressive JPEG spectral selection"))?;
                for previous in coefficients {
                    if *previous != expected {
                        return Err(malformed("out-of-order JPEG coefficient refinement"));
                    }
                    *previous = low;
                }
            }
        }
        if !self.frame.progressive && [first, last, successive] != [0, 63, 0] {
            return Err(malformed("invalid sequential JPEG scan parameters"));
        }
        if first == 0 && high == 0 {
            if selected & self.initialized != 0 {
                return Err(malformed("repeated initial JPEG DC scan"));
            }
            self.initialized |= selected;
        } else if selected & self.initialized != selected {
            return Err(malformed("JPEG scan precedes its component's DC scan"));
        }
        Ok(())
    }
}

// Entropy-coded data runs to the next marker that is not a stuffed zero or a restart marker.
fn entropy_end(bytes: &[u8], start: usize) -> Result<usize, Refusal> {
    let mut at = start;
    loop {
        at += bytes
            .get(at..)
            .and_then(|rest| rest.iter().position(|b| *b == 0xff))
            .ok_or_else(truncated)?;
        match byte(bytes, at + 1)? {
            0x00 | 0xd0..=0xd7 | 0xff => at += 1,
            _ if at == start => return Err(malformed("JPEG scan contains no entropy data")),
            _ => return Ok(at),
        }
    }
}

/// Walk the markers of a JPEG file to its end-of-image marker.
///
/// # Errors
/// `malformed` for a broken marker structure, `truncated` when the data ends
/// before the end-of-image marker.
pub fn jpeg(bytes: &[u8]) -> Result<JpegFrame, Refusal> {
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Err(malformed(
            "the file does not start with a JPEG start-of-image marker",
        ));
    }
    let mut scans = None;
    let mut icc_bytes = 0;
    let mut at = 2;
    loop {
        if byte(bytes, at)? != 0xff {
            return Err(malformed(format!("no JPEG marker at byte {at}")));
        }
        // Fill bytes before a marker.
        while byte(bytes, at + 1)? == 0xff {
            at += 1;
        }
        let marker = byte(bytes, at + 1)?;
        match marker {
            0xd9 => break,
            0x01 | 0xd0..=0xd7 => at += 2,
            0x00 | 0xd8 => {
                return Err(malformed(format!(
                    "unexpected JPEG marker {marker:#04x} at byte {at}"
                )));
            }
            _ => {
                let length = usize::try_from(be16(bytes, at + 2)?).unwrap_or(usize::MAX);
                if length < 2 {
                    return Err(malformed(format!(
                        "a JPEG segment at byte {at} has length {length}"
                    )));
                }
                let end = at + 2 + length;
                let payload = bytes.get(at + 4..end).ok_or_else(truncated)?;
                if marker == 0xe2 && payload.starts_with(b"ICC_PROFILE\0") {
                    let part = payload
                        .get(14..)
                        .ok_or_else(|| malformed("short JPEG ICC segment"))?;
                    icc_bytes += part.len() as u64;
                }
                if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                    if scans.is_some() {
                        return Err(malformed("the JPEG file has more than one frame header"));
                    }
                    scans = Some(Scans::new(marker, payload)?);
                }
                at = end;
                if marker == 0xda {
                    scans
                        .as_mut()
                        .ok_or_else(|| malformed("JPEG scan precedes its frame"))?
                        .scan(payload)?;
                    at = entropy_end(bytes, at)?;
                }
            }
        }
    }
    let scans = scans.ok_or_else(|| malformed("the JPEG file has no frame header"))?;
    let mut frame = scans.frame;
    if scans.initialized != (1 << frame.components) - 1 {
        return Err(malformed(
            "JPEG ends before all components have an initial scan",
        ));
    }
    frame.icc_bytes = icc_bytes;
    if frame.width == 0 || frame.height == 0 {
        return Err(malformed(
            "the JPEG frame header gives no width or no height (a height defined later is not supported)",
        ));
    }
    Ok(frame)
}
