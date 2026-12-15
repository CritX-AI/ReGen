// SPDX-License-Identifier: Apache-2.0
//! YAML 1.2.2 encoding detection and original-byte projection. UTF-8 stays borrowed.
use super::*;

#[derive(Default)]
pub(super) enum Offsets {
    #[default]
    Utf8,
    Utf16 {
        pairs: Vec<usize>,
    },
    Utf32,
}
impl Offsets {
    pub(super) fn at(&self, characters: usize, utf8: usize) -> usize {
        match self {
            Self::Utf8 => utf8,
            Self::Utf16 { pairs } => {
                2 * (characters + pairs.partition_point(|&at| at < characters))
            }
            Self::Utf32 => 4 * characters,
        }
    }
    pub(super) fn marker(&self, marker: granit_parser::Marker) -> Result<usize> {
        Ok(self.at(marker.index(), super::marker(marker)?))
    }
    pub(super) fn span(&self, span: granit_parser::Span) -> Result<Range<usize>> {
        Ok(self.marker(span.start)?..self.marker(span.end)?)
    }
    fn storage(&self) -> usize {
        match self {
            Self::Utf16 { pairs } => pairs.capacity() * std::mem::size_of::<usize>(),
            _ => 0,
        }
    }
}

pub(super) struct Source<'a> {
    pub(super) text: Cow<'a, str>,
    pub(super) offsets: Offsets,
    pub(super) original_len: usize,
}
impl Source<'_> {
    pub(super) fn storage(&self) -> usize {
        self.offsets.storage()
            + match &self.text {
                Cow::Borrowed(_) => 0,
                Cow::Owned(text) => text.capacity(),
            }
    }
    pub(super) fn lexical<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &self,
        base: usize,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        lexical(&self.text, &self.offsets, base, inventory)
    }
}

pub(super) fn lexical<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    text: &str,
    offsets: &Offsets,
    base: usize,
    inventory: &mut Inventory<'_, F>,
) -> Result<()> {
    if matches!(offsets, Offsets::Utf8) {
        return crate::source::lexical(text, base, inventory);
    }
    let mut characters = 0;
    let mut original_start = 0;
    crate::source::lexical_ranges(text, |range, role| {
        characters += text[range.clone()].chars().count();
        let original_end = offsets.at(characters, range.end);
        inventory.emit(
            Universe::LexicalTrivia,
            Some(base + original_start..base + original_end),
            role,
        )?;
        original_start = original_end;
        Ok(())
    })
}

#[derive(Clone, Copy)]
enum Encoding {
    Utf8,
    Utf16Be,
    Utf16Le,
    Utf32Be,
    Utf32Le,
}
fn detect(bytes: &[u8]) -> Encoding {
    // Ordered exactly as YAML 1.2.2 §5.2: UTF-32 precedes the UTF-16 prefixes.
    match bytes {
        [0, 0, 0xfe, 0xff, ..] | [0, 0, 0, _, ..] => Encoding::Utf32Be,
        [0xff, 0xfe, 0, 0, ..] | [_, 0, 0, 0, ..] => Encoding::Utf32Le,
        [0xfe, 0xff, ..] | [0, _, ..] => Encoding::Utf16Be,
        [0xff, 0xfe, ..] | [_, 0, ..] => Encoding::Utf16Le,
        _ => Encoding::Utf8,
    }
}

pub(crate) fn diagnostic_width(prefix: &[u8], scalar: &[u8]) -> Option<usize> {
    let encoding = detect(prefix);
    match encoding {
        Encoding::Utf8 => {
            let width = match *scalar.first()? {
                0..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return None,
            };
            std::str::from_utf8(scalar.get(..width)?)
                .ok()
                .map(|_| width)
        }
        Encoding::Utf32Be | Encoding::Utf32Le => {
            let bytes: [u8; 4] = scalar.get(..4)?.try_into().ok()?;
            let value = if matches!(encoding, Encoding::Utf32Le) {
                u32::from_le_bytes(bytes)
            } else {
                u32::from_be_bytes(bytes)
            };
            char::from_u32(value).map(|_| 4)
        }
        Encoding::Utf16Be | Encoding::Utf16Le => {
            let unit = |at| {
                let bytes: [u8; 2] = scalar.get(at..at + 2)?.try_into().ok()?;
                Some(if matches!(encoding, Encoding::Utf16Le) {
                    u16::from_le_bytes(bytes)
                } else {
                    u16::from_be_bytes(bytes)
                })
            };
            match unit(0)? {
                0xd800..=0xdbff => (0xdc00..=0xdfff).contains(&unit(2)?).then_some(4),
                0xdc00..=0xdfff => None,
                _ => Some(2),
            }
        }
    }
}

pub(super) fn decode<'a>(
    bytes: &'a [u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Source<'a>> {
    // The input is held while it is read; everything else is charged as it is allocated.
    admit_input(bytes, limits, 1, cancel)?;
    let encoding = detect(bytes);
    if matches!(encoding, Encoding::Utf8) {
        return Ok(Source {
            text: Cow::Borrowed(
                std::str::from_utf8(bytes)
                    .map_err(|e| Error::invalid("utf8", "malformed UTF-8").at(e.valid_up_to()))?,
            ),
            offsets: Offsets::Utf8,
            original_len: bytes.len(),
        });
    }
    let utf16 = matches!(encoding, Encoding::Utf16Be | Encoding::Utf16Le);
    let little = matches!(encoding, Encoding::Utf16Le | Encoding::Utf32Le);
    let width = if utf16 { 2 } else { 4 };
    let maximum = if utf16 {
        bytes.len() / 2 * 3
    } else {
        bytes.len()
    };
    let mut budget = Budget::new(limits, cancel, bytes.len() as u64 + 4096)?;
    budget.charge(maximum)?;
    let mut text = String::new();
    text.try_reserve_exact(maximum)
        .map_err(|_| Error::limit("YAML decoded source allocation"))?;
    if text.capacity() > maximum {
        budget.charge(text.capacity() - maximum)?;
    }
    let mut pairs = Vec::new();
    let mut at = 0;
    let mut characters = 0;
    while at < bytes.len() {
        check_cancel(cancel)?;
        let start = at;
        let unit = bytes
            .get(at..at + width)
            .ok_or_else(|| Error::invalid("yaml_encoding", "truncated YAML code unit").at(start))?;
        at += width;
        let mut value = if utf16 {
            let unit = [unit[0], unit[1]];
            u32::from(if little {
                u16::from_le_bytes(unit)
            } else {
                u16::from_be_bytes(unit)
            })
        } else {
            let unit = [unit[0], unit[1], unit[2], unit[3]];
            if little {
                u32::from_le_bytes(unit)
            } else {
                u32::from_be_bytes(unit)
            }
        };
        if utf16 && (0xd800..=0xdbff).contains(&value) {
            let low = bytes.get(at..at + 2).ok_or_else(|| {
                Error::invalid("yaml_encoding", "unpaired UTF-16 high surrogate").at(start)
            })?;
            let low = [low[0], low[1]];
            let low = u32::from(if little {
                u16::from_le_bytes(low)
            } else {
                u16::from_be_bytes(low)
            });
            if !(0xdc00..=0xdfff).contains(&low) {
                return Err(
                    Error::invalid("yaml_encoding", "unpaired UTF-16 high surrogate").at(start),
                );
            }
            value = 0x10000 + ((value - 0xd800) << 10) + low - 0xdc00;
            at += 2;
            budget.push(&mut pairs, characters)?;
        }
        let character = char::from_u32(value).ok_or_else(|| {
            Error::invalid("yaml_encoding", "invalid Unicode scalar in YAML encoding").at(start)
        })?;
        text.push(character);
        characters += 1;
    }
    Ok(Source {
        text: Cow::Owned(text),
        offsets: if utf16 {
            Offsets::Utf16 { pairs }
        } else {
            Offsets::Utf32
        },
        original_len: bytes.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::diagnostic_width;

    #[test]
    fn diagnostics_cover_complete_encoded_scalars_or_the_unknown_suffix() {
        for (prefix, scalar, width) in [
            (&b"\xff\xfe"[..], &b"A\0"[..], Some(2)),
            (&b"\xfe\xff"[..], &b"\0A"[..], Some(2)),
            (&b"A\0B\0"[..], &b"\x3d\xd8\0\xde"[..], Some(4)),
            (&b"\0A\0B"[..], &b"\xd8\x3d\xde\0"[..], Some(4)),
            (&b"\xff\xfe\0\0"[..], &b"\0\xf6\x01\0"[..], Some(4)),
            (&b"\0\0\xfe\xff"[..], &b"\0\x01\xf6\0"[..], Some(4)),
            (&b"\xff\xfe"[..], &b"\0\xd8"[..], None),
            (&b"\xfe\xff"[..], &b"\xdc\0"[..], None),
            (&b"\0\0\xfe\xff"[..], &b"\0\x11\0\0"[..], None),
            (&b"\0\0\xfe\xff"[..], &b"\0\0"[..], None),
            (&b"abc"[..], "😀".as_bytes(), Some(4)),
        ] {
            assert_eq!(diagnostic_width(prefix, scalar), width);
        }
    }
}
