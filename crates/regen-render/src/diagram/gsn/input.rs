// SPDX-License-Identifier: Apache-2.0
//! Closed external records. Paths name data in the supplied set, never host files.
use super::{CaseStatus, bad};
use regen_core::{Cancellation, Error, Result, contracts::Limits, valid_digest};
use regen_formats::json::{Document, Kind, Node};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const MIB: usize = 1 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Set {
    format: String,
    pub root: String,
    pub cases: Vec<Member>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Member {
    pub id: String,
    pub key: String,
    pub byte_len: usize,
    pub sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Case {
    format: String,
    #[serde(rename = "case")]
    pub header: Header,
    pub nodes: Vec<Element>,
    pub links: Vec<Link>,
    pub authority_boundary: Boundary,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Boundary {
    domain_acceptance: bool,
    external_authority: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Header {
    pub id: String,
    pub title: String,
    pub subject: String,
    pub root_goal: String,
    revision: Revision,
    modules: Vec<Module>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    number: u64,
    predecessor_sha256: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Module {
    id: String,
    title: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Element {
    pub id: String,
    pub kind: String,
    pub statement: String,
    pub status: CaseStatus,
    pub undeveloped: bool,
    pub uninstantiated: bool,
    #[serde(default)]
    pub defeated: bool,
    pub module: Option<String>,
    pub claim_kind: Option<String>,
    pub pcx_claim: Option<String>,
    pub evidence: Option<Evidence>,
    pub cites: Option<Vec<Citation>>,
    pub away: Option<Away>,
    pub claim_point: Option<Point>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    pub id: String,
    pub kind: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub defeated: bool,
    pub claim_point: Option<Point>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Away {
    pub module: String,
    pub goal: Option<String>,
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Point {
    pub id: String,
    pub confidence: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Evidence {
    pub path: String,
    pub sha256: String,
    pub kind: String,
    pub class: String,
    pub dimension: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub property: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Citation {
    pub path: String,
    pub sha256: String,
}

// Serde structs also accept positional tuples and Option accepts explicit null.
// Check the actual wire shapes and collection budgets before decoding records.
fn shape(node: &Node<'_>, name: &str, depth: usize) -> Result<()> {
    if depth > 6 {
        return Err(Error::limit("GSN record nesting"));
    }
    match &node.kind {
        Kind::Array(rows) => {
            let maximum = match name {
                "cases" => 32,
                "nodes" | "links" | "modules" => 1024,
                "cites" => 64,
                _ => return Err(bad(format!("{name}: expected an object or scalar"))),
            };
            if rows.len() > maximum {
                return Err(Error::limit(format!("{name}: at most {maximum} entries")));
            }
            for row in rows {
                shape(row, "entry", depth + 1)?;
            }
        }
        Kind::Object(fields) => {
            if name == "revision" && !fields.iter().any(|f| f.key == "predecessor_sha256") {
                return Err(bad("revision: include predecessor_sha256"));
            }
            for field in fields {
                shape(&field.value, &field.key, depth + 1)?;
            }
        }
        Kind::Null if name != "predecessor_sha256" => {
            return Err(bad(format!("{name}: unexpected null")));
        }
        _ => {}
    }
    Ok(())
}

fn decode<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<T> {
    if bytes.len() > MIB || bytes.len() as u64 > limits.control_bytes.min(limits.memory_bytes / 32)
    {
        return Err(Error::limit("GSN input: at most 1 MiB per document"));
    }
    shape(
        Document::parse_with_cancel(bytes, limits, cancel)?.root(),
        "document",
        0,
    )?;
    serde_json::from_slice(bytes).map_err(|e| bad(e.to_string()))
}

fn key(path: &str) -> bool {
    regen_core::portable_path(path)
        && path.split('/').all(|part| {
            let stem = part
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            !part.ends_with('.')
                && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !matches!(
                    stem.as_bytes(),
                    [b'C', b'O', b'M', b'1'..=b'9'] | [b'L', b'P', b'T', b'1'..=b'9']
                )
        })
}

fn digest(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(valid_digest)
}

pub(super) fn resolve(case_key: &str, path: &str) -> Result<String> {
    let mut parts: Vec<_> = case_key.split('/').collect();
    parts.pop();
    for part in path.split('/') {
        if part == ".." {
            if parts.pop().is_none() {
                return Err(bad(format!(
                    "{case_key}: citation leaves the set directory"
                )));
            }
        } else if key(part) {
            parts.push(part);
        } else {
            return Err(bad(format!("{case_key}: invalid citation path")));
        }
    }
    let resolved = parts.join("/");
    if path.len() > 512 || !key(&resolved) {
        return Err(bad(format!(
            "{case_key}: use a relative citation of at most 512 bytes"
        )));
    }
    Ok(resolved)
}

fn name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
fn text(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 4096
}

impl Set {
    pub fn read(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        let set: Self = decode(bytes, limits, cancel)?;
        let mut ids = BTreeSet::new();
        let mut keys = BTreeSet::new();
        let mut total = 0;
        for member in &set.cases {
            if !member
                .id
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
                || super::super::id(&member.id).is_err()
                || !ids.insert(&member.id)
                || !key(&member.key)
                || !keys.insert(member.key.to_ascii_lowercase())
                || !valid_digest(&member.sha256)
            {
                return Err(bad(format!(
                    "cases: use unique case IDs, portable keys and lowercase SHA-256 digests ({})",
                    member.id
                )));
            }
            total = usize::saturating_add(total, member.byte_len);
            if member.byte_len > MIB || total > 16 * MIB || total as u64 > limits.memory_bytes / 16
            {
                return Err(Error::limit(
                    "GSN originals: 1 MiB per case and 16 MiB total",
                ));
            }
        }
        if set.format != "critx.assurance-set/1" || !ids.contains(&set.root) {
            return Err(bad("expected critx.assurance-set/1 with a declared root"));
        }
        for k in &keys {
            if k.match_indices('/')
                .any(|(i, _)| k.get(..i).is_some_and(|p| keys.contains(p)))
            {
                return Err(bad("a case key is also a parent directory"));
            }
        }
        Ok(set)
    }
}

impl Case {
    pub fn read(
        member: &Member,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        if member.byte_len != bytes.len() || member.sha256 != regen_core::sha256(bytes) {
            return Err(Error::invalid(
                "gsn_binding",
                format!(
                    "{}: supply the exact length and SHA-256 named by the set",
                    member.key
                ),
            ));
        }
        let document: Self = decode(bytes, limits, cancel)?;
        let header = &document.header;
        let revision = &header.revision;
        let mut modules = BTreeSet::new();
        if document.format != "critx.assurance-case/2"
            || header.id != member.id
            || !text(&header.title)
            || !text(&header.subject)
            || !match (revision.number, revision.predecessor_sha256.as_deref()) {
                (1, None) => true,
                (2.., Some(previous)) => digest(previous),
                _ => false,
            }
            || header
                .modules
                .iter()
                .any(|m| !name(&m.id) || !text(&m.title) || !modules.insert(&m.id))
            || document.authority_boundary.external_authority
            || document.authority_boundary.domain_acceptance
        {
            return Err(bad(
                "expected a matching critx.assurance-case/2 header, revision, modules and false authority boundary",
            ));
        }
        for node in &document.nodes {
            node.validate(&modules)?;
        }
        Ok(document)
    }
}

impl Element {
    fn validate(&self, modules: &BTreeSet<&String>) -> Result<()> {
        let kind = self.kind.as_str();
        let claim = self.claim_kind.as_deref();
        if !text(&self.statement)
            || self.module.as_ref().is_some_and(|m| !modules.contains(m))
            || (kind == "goal") != claim.is_some()
            || claim
                .is_some_and(|c| !matches!(c, "design_goal" | "hypothesis" | "formal" | "observed"))
            || self
                .pcx_claim
                .as_ref()
                .is_some_and(|c| kind != "goal" || !name(c))
            || (kind == "solution") != self.evidence.is_some()
            || self.evidence.as_ref().is_some_and(|e| !e.valid())
            || self.cites.as_ref().is_some_and(|rows| {
                kind != "context" || rows.is_empty() || rows.iter().any(|c| !digest(&c.sha256))
            })
            || self.undeveloped
                && (!matches!(kind, "goal" | "strategy") || self.status == CaseStatus::Supported)
            || self.claim_point.is_some() && !matches!(kind, "solution" | "context")
            || matches!(kind, "away_goal" | "module") != self.away.is_some()
            || self.away.as_ref().is_some_and(|a| {
                !modules.contains(&a.module)
                    || self.module.as_ref().is_some_and(|m| m != &a.module)
                    || (kind == "away_goal") != a.goal.is_some()
            })
        {
            return Err(bad(format!(
                "{}: correct the {kind} fields, module or evidence declaration",
                self.id
            )));
        }
        Ok(())
    }
}
impl Evidence {
    pub fn resolved_path(&self, case_key: &str) -> Result<String> {
        let path = resolve(case_key, &self.path)?;
        if path.len() > 1024 {
            return Err(bad(format!(
                "{case_key}: shorten the resolved solution evidence path to 1024 bytes"
            )));
        }
        Ok(path)
    }

    fn valid(&self) -> bool {
        digest(&self.sha256)
            && matches!(
                self.dimension.as_str(),
                "schema_validated"
                    | "evidence_linked"
                    | "formally_proved"
                    | "observed_execution"
                    | "independently_reviewed"
            )
            && match (self.class.as_str(), self.kind.as_str()) {
                ("technical_check", "observed" | "formal" | "design") => {
                    self.property.as_deref().is_some_and(text)
                }
                ("human_review", "review")
                | ("design_record", "design" | "research" | "synthetic") => self.property.is_none(),
                _ => false,
            }
    }
}

pub(super) type Cases = BTreeMap<String, Case>;
