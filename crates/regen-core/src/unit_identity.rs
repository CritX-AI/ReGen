// SPDX-License-Identifier: Apache-2.0
//! Canonical `regen.unit/1` occurrence identities. A compact carrier may omit
//! these deterministic bytes, but must retain every input to this exact framing.
use crate::{StreamHasher, contracts::Universe};

/// Exact artifact occurrence namespace, including the independently selected
/// universe version. Equal payload digests never merge different artifact IDs.
pub fn artifact_identity(artifact: &str, digest: &str, version: &str) -> String {
    let mut hash = StreamHasher::new();
    hash.update(artifact.as_bytes());
    hash.update(b"\0");
    hash.update(digest.as_bytes());
    hash.update(b"\0");
    hash.update(version.as_bytes());
    hash.finish()
}

pub fn universe_name(universe: Universe) -> &'static str {
    match universe {
        Universe::SourceBytes => "source_bytes",
        Universe::LexicalTrivia => "lexical_trivia",
        Universe::Syntax => "syntax",
        Universe::TypedValues => "typed_values",
        Universe::DomainObligations => "domain_obligations",
        Universe::ProgramBranches => "program_branches",
    }
}

/// Closed universe dictionary used by compact report version 2. This is not
/// the Rust enum discriminant; generated enum ordering may change independently.
pub fn universe_code(universe: Universe) -> u8 {
    match universe {
        Universe::SourceBytes => 0,
        Universe::LexicalTrivia => 1,
        Universe::Syntax => 2,
        Universe::TypedValues => 3,
        Universe::DomainObligations => 4,
        Universe::ProgramBranches => 5,
    }
}

pub fn universe_from_code(code: u8) -> Option<Universe> {
    match code {
        0 => Some(Universe::SourceBytes),
        1 => Some(Universe::LexicalTrivia),
        2 => Some(Universe::Syntax),
        3 => Some(Universe::TypedValues),
        4 => Some(Universe::DomainObligations),
        5 => Some(Universe::ProgramBranches),
        _ => None,
    }
}

/// Report-local artifact dictionary position, universe and occurrence. Its
/// canonical `owner/universe/occurrence` string is not a path or fetch authority.
/// The receiving host must join it to independently admitted artifact/unit data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OccurrenceRef {
    pub owner: usize,
    pub universe: Universe,
    pub occurrence: u64,
}
impl std::fmt::Display for OccurrenceRef {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{}/{}/{}",
            self.owner,
            universe_code(self.universe),
            self.occurrence
        )
    }
}
impl serde::Serialize for OccurrenceRef {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.owner > 1023 || self.occurrence > 9_007_199_254_740_991 {
            return Err(serde::ser::Error::custom(
                "compact occurrence outside frozen bounds",
            ));
        }
        serializer.collect_str(self)
    }
}
impl<'de> serde::Deserialize<'de> for OccurrenceRef {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Reference;
        impl serde::de::Visitor<'_> for Reference {
            type Value = OccurrenceRef;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("canonical compact occurrence reference")
            }
            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                fn decimal<E: serde::de::Error>(value: Option<&str>) -> Result<u64, E> {
                    let value = value.ok_or_else(|| E::custom("missing occurrence component"))?;
                    if value.is_empty()
                        || (value.len() > 1 && value.starts_with('0'))
                        || !value.bytes().all(|byte| byte.is_ascii_digit())
                    {
                        return Err(E::custom("noncanonical occurrence component"));
                    }
                    value
                        .parse::<u64>()
                        .map_err(|_| E::custom("occurrence integer overflow"))
                }
                if !(5..=24).contains(&value.len()) {
                    return Err(E::custom("occurrence reference length"));
                }
                let mut fields = value.split('/');
                let owner = decimal::<E>(fields.next())?;
                let code = decimal::<E>(fields.next())?;
                let occurrence = decimal::<E>(fields.next())?;
                if fields.next().is_some()
                    || owner > 1023
                    || code > 5
                    || occurrence > 9_007_199_254_740_991
                {
                    return Err(E::custom("compact occurrence outside frozen bounds"));
                }
                Ok(OccurrenceRef {
                    owner: owner as usize,
                    universe: universe_from_code(code as u8).expect("checked closed universe code"),
                    occurrence,
                })
            }
        }
        deserializer.deserialize_str(Reference)
    }
}

/// Allocation-free full SHA-256 identity, never a shortened ordinal/hash.
#[derive(Clone, Copy, Debug)]
pub struct UnitId([u8; 66]);
impl UnitId {
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("ASCII unit identity")
    }
}
impl serde::Serialize for UnitId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// `identity` comes from [`artifact_identity`]. Span presence, occurrence,
/// universe and every length-delimited path component participate unchanged.
pub fn unit_id<'a>(
    identity: &str,
    universe: Universe,
    occurrence: u64,
    span: Option<(u64, u64)>,
    path: impl ExactSizeIterator<Item = &'a str>,
) -> UnitId {
    let mut hasher = StreamHasher::new();
    hasher.update(b"regen.unit/1\0");
    hasher.update(identity.as_bytes());
    let name = universe_name(universe);
    hasher.update(&(name.len() as u64).to_le_bytes());
    hasher.update(name.as_bytes());
    hasher.update(&occurrence.to_le_bytes());
    if let Some((start, end)) = span {
        hasher.update(&[1]);
        hasher.update(&start.to_le_bytes());
        hasher.update(&end.to_le_bytes());
    } else {
        hasher.update(&[0]);
    }
    hasher.update(&(path.len() as u64).to_le_bytes());
    for component in path {
        hasher.update(&(component.len() as u64).to_le_bytes());
        hasher.update(component.as_bytes());
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut buffer = [b'0'; 66];
    buffer[..2].copy_from_slice(b"u-");
    for (index, byte) in hasher.finish_bytes().into_iter().enumerate() {
        buffer[2 + index * 2] = HEX[usize::from(byte >> 4)];
        buffer[3 + index * 2] = HEX[usize::from(byte & 15)];
    }
    UnitId(buffer)
}

#[cfg(debug_assertions)]
thread_local! {
    static UNIT_REFERENCES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
/// Count one unit reference built on this thread. Every place a crate of the workspace builds a `UnitRef`
/// calls it; it counts in builds with debug assertions only, for the tests that show a run building none.
#[doc(hidden)]
pub fn referenced() {
    #[cfg(debug_assertions)]
    UNIT_REFERENCES.set(UNIT_REFERENCES.get() + 1);
}
/// Test support, not an interface, and absent from release builds: the unit references this thread has built
/// so far, wherever they were built.
#[cfg(debug_assertions)]
#[doc(hidden)]
#[must_use]
pub fn unit_references() -> u64 {
    UNIT_REFERENCES.get()
}
#[cfg(test)]
mod tests {
    /// Each call counts one unit reference, on this thread.
    #[cfg(debug_assertions)]
    #[test]
    fn a_built_unit_reference_is_counted_once() {
        let before = unit_references();
        referenced();
        referenced();
        assert_eq!(unit_references() - before, 2);
    }
    use super::*;
    use serde::Deserialize;
    use serde::de::value::{Error, StrDeserializer};

    #[test]
    fn occurrence_references_keep_large_counts_and_reject_alias_spellings() {
        for (text, owner, universe, occurrence) in [
            ("0/0/0", 0, Universe::SourceBytes, 0),
            (
                "1023/5/9007199254740991",
                1023,
                Universe::ProgramBranches,
                9_007_199_254_740_991,
            ),
            ("0/1/4294967296", 0, Universe::LexicalTrivia, 4_294_967_296),
        ] {
            let actual = OccurrenceRef::deserialize(StrDeserializer::<Error>::new(text)).unwrap();
            assert_eq!(
                (actual.owner, actual.universe, actual.occurrence),
                (owner, universe, occurrence)
            );
        }
        for text in [
            "00/0/0",
            "0/00/0",
            "0/0/00",
            "-0/0/0",
            "0/6/0",
            "1024/0/0",
            "0/0/9007199254740992",
            "0/0/18446744073709551616",
            "0/0/1e3",
            "0/0/+1",
            "0/0/1/2",
            "0/0/",
            "/0/0",
            "\0/0/0",
            "٠/0/0",
        ] {
            assert!(
                OccurrenceRef::deserialize(StrDeserializer::<Error>::new(text)).is_err(),
                "{text:?}"
            );
        }
    }

    #[test]
    fn canonical_ids_preserve_occurrence_span_and_artifact_namespace() {
        let digest = crate::sha256(b"ab");
        let identity = artifact_identity("source", &digest, "1.0.0");
        let baseline = unit_id(
            &identity,
            Universe::LexicalTrivia,
            0,
            Some((0, 1)),
            ["leaf", "scalar"].into_iter(),
        );
        for changed in [
            unit_id(
                &artifact_identity("same-bytes-other-occurrence", &digest, "1.0.0"),
                Universe::LexicalTrivia,
                0,
                Some((0, 1)),
                ["leaf", "scalar"].into_iter(),
            ),
            unit_id(
                &artifact_identity("source", &digest, "2.0.0"),
                Universe::LexicalTrivia,
                0,
                Some((0, 1)),
                ["leaf", "scalar"].into_iter(),
            ),
            unit_id(
                &identity,
                Universe::Syntax,
                0,
                Some((0, 1)),
                ["leaf", "scalar"].into_iter(),
            ),
            unit_id(
                &identity,
                Universe::LexicalTrivia,
                1,
                Some((0, 1)),
                ["leaf", "scalar"].into_iter(),
            ),
            unit_id(
                &identity,
                Universe::LexicalTrivia,
                0,
                None,
                ["leaf", "scalar"].into_iter(),
            ),
            unit_id(
                &identity,
                Universe::LexicalTrivia,
                0,
                Some((1, 2)),
                ["leaf", "scalar"].into_iter(),
            ),
            unit_id(
                &identity,
                Universe::LexicalTrivia,
                0,
                Some((0, 1)),
                ["leaf", "punctuation"].into_iter(),
            ),
        ] {
            assert_ne!(baseline.as_str(), changed.as_str());
        }
    }
}
