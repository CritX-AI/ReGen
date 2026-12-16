// SPDX-License-Identifier: Apache-2.0
//! Typed row admission for the three exact frozen compact carriers. Headers,
//! other schemas, and uncommon encodings still use the ordinary schema path.
use super::super::{Limits, Value, decoding_storage};
use serde::de::{Deserialize, Deserializer, Error, IgnoredAny, SeqAccess, Visitor};
use std::{fmt, marker::PhantomData, sync::LazyLock};

#[derive(Clone, Copy)]
pub(super) enum Shape {
    Units,
    Dispositions,
    Provenance,
}

const MAX_COUNT: u64 = 9_007_199_254_740_991;

impl Shape {
    pub(super) fn of(schema: &Value) -> Option<Self> {
        // A revision of a carrier or its common definitions must use the
        // general engine until this typed decoder is reviewed against it.
        static FROZEN: LazyLock<[Option<Value>; 3]> = LazyLock::new(|| {
            if regen_core::CommonContract::V1.digest()
                != "2eac8988b4a43f9cd0555b29edd9ea3db2bb014ff845954a3f9189405cb03f4c"
            {
                return [None, None, None];
            }
            [
                (
                    regen_core::COMPACT_SOURCE_UNITS_SCHEMA_BYTES,
                    "cadc45d96ee74a52df7a4a16726f6ae93ec909b40573813f1dd24d54fd3bf630",
                ),
                (
                    regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES,
                    "1c44c47c7774949189ce7ad2e6239f87289bd4e7a549a973c7e540734674aac7",
                ),
                (
                    regen_core::COMPACT_PROVENANCE_SCHEMA_BYTES,
                    "5c66422ecec49e2aece2bf6d184bbee752c92bd3a776fe911cbd25f4bd7ae8bc",
                ),
            ]
            .map(|(bytes, digest)| {
                if regen_core::sha256(bytes) == digest {
                    serde_json::from_slice(bytes).ok()
                } else {
                    None
                }
            })
        });
        [Self::Units, Self::Dispositions, Self::Provenance]
            .into_iter()
            .zip(FROZEN.iter())
            .find_map(|(shape, frozen)| (frozen.as_ref() == Some(schema)).then_some(shape))
    }

    pub(super) fn admits(self, bytes: &[u8], limits: &Limits) -> bool {
        type Ref = Text<5, 24>;
        let len = bytes.len() as u64;
        // Every admitted wire value occupies at least one byte, and the deepest
        // admitted leaf is inside a contributor location's tuple. Keep the
        // ordinary parser's storage charge, including its escape scratch.
        if len > limits.units
            || len > limits.control_bytes
            || limits.depth < 3
            || !decoding_storage(bytes).is_ok_and(|bytes| bytes <= limits.memory_bytes / 2)
        {
            return false;
        }
        match self {
            Self::Units => serde_json::from_slice::<(
                Number<5>,
                Number<MAX_COUNT>,
                Option<[Number<MAX_COUNT>; 2]>,
                Items<Text<0, 16384>, 64>,
            )>(bytes)
            .is_ok(),
            Self::Dispositions => serde_json::from_slice::<(
                Ref,
                &str,
                Items<Ref, 1024>,
                Option<&serde_json::value::RawValue>,
                Number<MAX_COUNT>,
            )>(bytes)
            .is_ok_and(|(_, outcome, _, policy, _)| {
                matches!(
                    outcome,
                    "mapped" | "consumed" | "passthrough" | "excluded" | "failed" | "unknown"
                ) && policy.is_none_or(|raw| {
                    // A struct also accepts a positional array. Bindings must be objects.
                    raw.get().starts_with('{')
                        && serde_json::from_str::<Policy<'_>>(raw.get()).is_ok_and(|p| {
                            regen_core::valid_id(p.id)
                                && regen_core::valid_version(p.version)
                                && regen_core::valid_digest(p.sha256)
                        })
                })
            }),
            Self::Provenance => serde_json::from_slice::<(
                Location,
                Items<Location, 1024>,
                &str,
                Number<15>,
                Number<4095>,
            )>(bytes)
            .is_ok_and(|(_, _, relation, _, _)| {
                matches!(
                    relation,
                    "copy" | "derived" | "merge" | "generated" | "normalization" | "discard"
                )
            }),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy<'a> {
    id: &'a str,
    version: &'a str,
    sha256: &'a str,
}
struct Number<const MAX: u64>(u64);
impl<'de, const MAX: u64> Deserialize<'de> for Number<MAX> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let value = u64::deserialize(de)?;
        if value > MAX {
            return Err(D::Error::custom("compact row number bound"));
        }
        Ok(Self(value))
    }
}

struct Text<const MIN: usize, const MAX: usize>;
fn text<const MIN: usize, const MAX: usize>(value: &str) -> bool {
    let n = if value.is_ascii() {
        value.len()
    } else {
        value.chars().count()
    };
    (MIN..=MAX).contains(&n) && !value.contains('\0')
}
impl<const MIN: usize, const MAX: usize> Visitor<'_> for Text<MIN, MAX> {
    type Value = Self;
    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("compact row text")
    }
    fn visit_str<E: Error>(self, value: &str) -> Result<Self, E> {
        if text::<MIN, MAX>(value) {
            Ok(self)
        } else {
            Err(E::custom("compact row text bound"))
        }
    }
}
impl<'de, const MIN: usize, const MAX: usize> Deserialize<'de> for Text<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_str(Self)
    }
}

struct Items<T, const MAX: usize>(PhantomData<T>);
impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for Items<T, MAX> {
    type Value = Self;
    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("bounded compact row sequence")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        for _ in 0..MAX {
            if seq.next_element::<T>()?.is_none() {
                return Ok(self);
            }
        }
        if seq.next_element::<IgnoredAny>()?.is_some() {
            return Err(A::Error::custom("compact row sequence bound"));
        }
        Ok(self)
    }
}
impl<'de, T: Deserialize<'de>, const MAX: usize> Deserialize<'de> for Items<T, MAX> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_seq(Self(PhantomData))
    }
}

struct Location;
impl<'de> Visitor<'de> for Location {
    type Value = Self;
    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("compact provenance location")
    }
    fn visit_str<E: Error>(self, value: &str) -> Result<Self, E> {
        if text::<5, 24>(value) {
            Ok(self)
        } else {
            Err(E::custom("compact provenance reference bound"))
        }
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        let missing = || A::Error::custom("incomplete compact provenance location");
        seq.next_element::<Number<1023>>()?.ok_or_else(missing)?;
        let Number(second) = seq
            .next_element::<Number<MAX_COUNT>>()?
            .ok_or_else(missing)?;
        if seq.next_element::<Number<MAX_COUNT>>()?.is_some() {
            seq.next_element::<Option<Text<0, 4096>>>()?
                .ok_or_else(missing)?;
            if seq.next_element::<IgnoredAny>()?.is_none() {
                return Ok(self);
            }
        } else if second <= 4095 {
            return Ok(self);
        }
        Err(A::Error::custom("compact provenance location bound"))
    }
}
impl<'de> Deserialize<'de> for Location {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_any(Self)
    }
}
