// SPDX-License-Identifier: Apache-2.0
//! Imported requirements, their byte bindings and declared trace links.
use crate::{Error, Result, sha256};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;

pub const FORMAT: &str = "regen.requirement-set/1";
pub const SCHEMA: &[u8] = include_bytes!("../contracts/requirement-set.schema.json");

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Bytes {
    pub key: String,
    pub byte_len: u64,
    pub sha256: String,
}
impl Bytes {
    pub fn bind(key: &str, bytes: &[u8]) -> Self {
        Self {
            key: key.into(),
            byte_len: bytes.len() as u64,
            sha256: sha256(bytes),
        }
    }
    fn valid(&self) -> bool {
        valid_key(&self.key) && valid_hash(&self.sha256)
    }
}
fn valid_key(key: &str) -> bool {
    !key.contains('\\')
        && !key.chars().any(char::is_control)
        && !matches!(key.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', ..])
        && key.split('/').all(|s| !matches!(s, "" | "." | ".."))
}
fn valid_format(id: &str) -> bool {
    if id.is_empty() || id.chars().any(char::is_whitespace) || id.chars().any(char::is_control) {
        return false;
    }
    let Some(name_rev) = id.strip_prefix("critx.") else {
        return true;
    };
    if id == "critx.native-test.lab-enrollment/1" {
        return true;
    }
    let Some((name, rev)) = name_rev.split_once('/') else {
        return false;
    };
    name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
        && rev
            .as_bytes()
            .first()
            .is_some_and(|c| matches!(c, b'1'..=b'9'))
        && rev.bytes().all(|b| b.is_ascii_digit())
}
fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RecordRef {
    pub key: String,
    pub format: String,
    pub byte_len: u64,
    pub sha256: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Property {
    pub record: RecordRef,
    pub element_id: String,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Strength {
    V1,
    V2,
    V3,
    V4,
    V5,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum MappedClaim {
    Acceptance,
    Strength,
}
// Optional means absent, never JSON null.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(de).map(Some)
}
fn mapped_claims<'de, D: Deserializer<'de>>(
    de: D,
) -> std::result::Result<Vec<MappedClaim>, D::Error> {
    let claims = Vec::<MappedClaim>::deserialize(de)?;
    if claims.is_empty() {
        return Err(serde::de::Error::custom(
            "omit mapped_claims when no claims are mapped",
        ));
    }
    Ok(claims)
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Requirement {
    /// Claims authored in the bound mapping rather than the specification.
    #[serde(
        default,
        deserialize_with = "mapped_claims",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub mapped_claims: Vec<MappedClaim>,
    pub id: String,
    pub shall: String,
    pub acceptance: String,
    pub strength: Strength,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub domain: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub targets: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub property: Option<Property>,
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RequirementSet {
    pub format: String,
    pub sources: Vec<Bytes>,
    pub requirements: Vec<Requirement>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub mapping: Option<Bytes>,
}
pub fn valid_id(id: &str) -> bool {
    let Some((area, n)) = id.strip_prefix("REQ-").and_then(|s| s.split_once('-')) else {
        return false;
    };
    area.starts_with(|c: char| c.is_ascii_uppercase())
        && area
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && !n.is_empty()
        && !n.starts_with('0')
        && n.bytes().all(|c| c.is_ascii_digit())
}
fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("requirement_set", message)
}
/// Build the ID lookup for all requirement sets selected by one change.
pub fn selected<'a>(
    sets: impl IntoIterator<Item = &'a RequirementSet>,
) -> Result<std::collections::BTreeMap<&'a str, &'a Requirement>> {
    let mut by_id = std::collections::BTreeMap::new();
    for set in sets {
        set.validate()?;
        for r in &set.requirements {
            if by_id.insert(r.id.as_str(), r).is_some() {
                return Err(invalid(format!(
                    "duplicate selected requirement ID {}",
                    r.id
                )));
            }
        }
    }
    Ok(by_id)
}
impl RequirementSet {
    pub fn validate(&self) -> Result<()> {
        let mut keys = BTreeSet::new();
        if self.format != FORMAT || self.sources.is_empty() {
            return Err(invalid(
                "expected regen.requirement-set/1 and at least one source",
            ));
        }
        for b in self.sources.iter().chain(&self.mapping) {
            if !b.valid() || !keys.insert(&b.key) {
                return Err(invalid(format!(
                    "invalid or duplicate byte binding: {}",
                    b.key
                )));
            }
        }
        let mut ids = BTreeSet::new();
        for r in &self.requirements {
            if !valid_id(&r.id) || !ids.insert(&r.id) {
                return Err(invalid(format!(
                    "invalid or duplicate requirement ID {}",
                    r.id
                )));
            }
            if (!r.mapped_claims.is_empty() && self.mapping.is_none())
                || r.mapped_claims.windows(2).any(|pair| pair[0] >= pair[1])
            {
                return Err(invalid(format!("invalid mapped claims for {}", r.id)));
            }
            if r.shall.trim().is_empty()
                || r.acceptance.trim().is_empty()
                || r.domain.as_ref().is_some_and(|d| d.trim().is_empty())
                || r.targets.as_ref().is_some_and(|ts| {
                    ts.is_empty()
                        || ts.iter().any(|t| !crate::valid_id(t))
                        || ts.iter().collect::<BTreeSet<_>>().len() != ts.len()
                })
            {
                return Err(invalid(format!(
                    "invalid text or declared scope for {}",
                    r.id
                )));
            }
            if let Some(p) = &r.property
                && (!valid_key(&p.record.key)
                    || !valid_hash(&p.record.sha256)
                    || !valid_format(&p.record.format)
                    || p.element_id.trim().is_empty())
            {
                return Err(invalid(format!("invalid property reference for {}", r.id)));
            }
        }
        Ok(())
    }
    pub fn decode(bytes: &[u8], max_bytes: usize) -> Result<Self> {
        if bytes.len() > max_bytes {
            return Err(Error::limit("requirement-set max_bytes"));
        }
        let record: Self = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
        record.validate()?;
        Ok(record)
    }
    pub fn canonical_bytes(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut value = serde_json::to_value(self).map_err(|e| invalid(e.to_string()))?;
        value.sort_all_objects();
        serde_json::to_vec(&value).map_err(|e| invalid(e.to_string()))
    }
    /// Follow tags on caller-located items. An unknown requirement is the only refusal.
    pub fn path<'a>(
        &self,
        id: &str,
        items: impl IntoIterator<Item = Item<'a>>,
    ) -> Result<TracePath<'a>> {
        if !self.requirements.iter().any(|r| r.id == id) {
            return Err(invalid(format!("unknown requirement {id}")));
        }
        let mut trace = TracePath::default();
        for item in items {
            let (path, docs, source, prefixes, tag, links) = match item {
                Item::Module {
                    path,
                    inner_docs,
                    source,
                } => (
                    path,
                    inner_docs,
                    source,
                    &["//!"][..],
                    "Implements:",
                    &mut trace.implements,
                ),
                Item::Check { path, docs, source } => (
                    path,
                    docs,
                    source,
                    &["///", "//!"][..],
                    "Verifies:",
                    &mut trace.verifies,
                ),
            };
            if docs.lines().any(|line| {
                prefixes
                    .iter()
                    .find_map(|prefix| line.trim().strip_prefix(prefix))
                    .and_then(|doc| doc.trim().strip_prefix(tag))
                    .is_some_and(|value| value.trim() == id)
            }) {
                links.push(TraceLink { path, source });
            }
        }
        if trace.implements.is_empty() {
            trace.missing.push(Link::Implements);
        }
        if trace.verifies.is_empty() {
            trace.missing.push(Link::Verifies);
        }
        Ok(trace)
    }
}
#[derive(Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum Link {
    Implements,
    Verifies,
}
pub enum Item<'a> {
    Module {
        path: &'a str,
        inner_docs: &'a str,
        source: &'a Bytes,
    },
    Check {
        path: &'a str,
        docs: &'a str,
        source: &'a Bytes,
    },
}
impl std::fmt::Debug for Item<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, source) = match self {
            Self::Module { source, .. } => ("Module", source),
            Self::Check { source, .. } => ("Check", source),
        };
        f.debug_struct(kind)
            .field("source", source)
            .finish_non_exhaustive()
    }
}
#[derive(Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct TraceLink<'a> {
    pub path: &'a str,
    pub source: &'a Bytes,
}
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct TracePath<'a> {
    pub implements: Vec<TraceLink<'a>>,
    pub verifies: Vec<TraceLink<'a>>,
    pub missing: Vec<Link>,
}
