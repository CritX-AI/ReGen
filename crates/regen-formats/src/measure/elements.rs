// SPDX-License-Identifier: Apache-2.0
//! Elements a caller supplies for an artifact this build cannot read
//! (`regen.element-list/1`), and a candidate's own account of which rule it
//! applied (`regen.rule-trace/2`). Both are declarations: the host checks what
//! bytes and tables let it check, says what it could not, and never words a
//! number that rests on them as its own finding.
//!
//! What a list can establish: which elements the caller says the artifact
//! holds, at which address, of which kind and class, with which canonical
//! value. What the host checks: the list names the artifact by digest; every
//! address is unique and sits under a listed container; spans lie inside the
//! artifact; the bytes at a number or a datetime are its stated value; and it
//! counts the other leaves whose stated value stands verbatim at their span and
//! the artifact bytes no listed leaf covers. What it cannot check: that a string which is not
//! verbatim decodes to its stated value, that kinds and classes are right, and
//! that no element is left out. A record built on a list says
//! `denominators: supplied`, names the list and who supplied it under
//! `evidence`, states every metric that rests on it as `checked_by: declared`,
//! and keeps `accounting.reconciled` at `unknown`.
use super::layer::{Side, shown, word};
use super::trace::{Element, Group, Layer, LayerArtifact, Span, Totals};
use super::{PairSide, clip};
use crate::model::CLASSES;
use crate::model::Model;
use regen_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: &str = "regen.element-list/1";
pub const SCHEMA_BYTES: &[u8] = include_bytes!("../../contracts/element-list.schema.json");
pub const RULE_TRACE_FORMAT: &str = "regen.rule-trace/2";
pub const RULE_TRACE_SCHEMA_BYTES: &[u8] = include_bytes!("../../contracts/rule-trace.schema.json");
/// At most this many supplied elements a list; a larger artifact is measured in parts.
pub const MAX_ELEMENTS: usize = 65_536;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listed {
    /// JSON pointer of the element in its artifact; unique together with `role`.
    pub address: String,
    /// `document`, `value` or `name`.
    pub role: String,
    /// Type path joined by `/`; `document` for the document.
    pub kind: String,
    pub class: String,
    /// A leaf's value in canonical text: a string's or name's decoded text; the lexeme of a number,
    /// boolean, null or datetime. Absent for the document and for containers.
    #[serde(
        default,
        deserialize_with = "crate::rules::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub value: Option<String>,
    #[serde(
        default,
        deserialize_with = "crate::rules::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub span: Option<Span>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElementList {
    pub format: String,
    /// The caller's name for the artifact's format.
    pub profile: String,
    /// The artifact the list describes, by the digest of its bytes.
    pub artifact_sha256: String,
    /// Who or what produced the list, as stated.
    pub supplied_by: String,
    /// In document order: the document first, each container before what it holds.
    pub elements: Vec<Listed>,
}
fn bad(message: impl Into<String>) -> Error {
    Error::invalid("element_list", message)
}
/// The name a caller may give a format this build cannot read.
#[must_use]
pub fn valid_profile(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
fn pointer(address: &str) -> bool {
    address.chars().count() <= 256
        && (address.is_empty() || address.starts_with('/'))
        && address
            .split('~')
            .skip(1)
            .all(|part| part.starts_with(['0', '1']))
}
fn bytes_at(artifact: &[u8], span: Span) -> Option<&[u8]> {
    artifact.get(usize::try_from(span.start).ok()?..usize::try_from(span.end).ok()?)
}
// A UTF-8 value can only occur inside one valid run, even in a binary artifact.
// Use substring search rather than comparing every overlapping window to the entire value.
fn verbatim(bytes: &[u8], value: &str) -> bool {
    value.is_empty()
        || bytes == value.as_bytes()
        || (bytes.len() > value.len()
            && bytes.utf8_chunks().any(|chunk| {
                let text = chunk.valid();
                text.len() >= value.len() && text.contains(value)
            }))
}
fn parent(address: &str) -> &str {
    address.rfind('/').map_or("", |at| &address[..at])
}
impl ElementList {
    /// Read a supplied list for `artifact` and check everything the bytes allow.
    pub fn parse(bytes: &[u8], artifact: &[u8]) -> Result<Self> {
        let list: Self = serde_json::from_slice(bytes)
            .map_err(|error| bad(format!("not a closed {FORMAT} document: {error}")))?;
        let short =
            |text: &str, maximum: usize| !text.is_empty() && text.chars().count() <= maximum;
        if list.format != FORMAT || !short(&list.supplied_by, 96) {
            return Err(bad(format!(
                "a list has format {FORMAT} and a supplied_by of 1 to 96 characters"
            )));
        }
        if !valid_profile(&list.profile) {
            return Err(bad("profile must match [a-z0-9][a-z0-9-]{0,31}"));
        }
        if list.artifact_sha256 != regen_core::sha256(artifact) {
            return Err(bad(
                "the list names another artifact: artifact_sha256 is not the digest of the supplied bytes",
            ));
        }
        if list.elements.is_empty() || list.elements.len() > MAX_ELEMENTS {
            return Err(bad(format!("a list holds 1 to {MAX_ELEMENTS} elements")));
        }
        // Containers seen so far, by address: an element sits under a listed container.
        let (mut seen, mut holders, mut owned) = (BTreeSet::new(), BTreeSet::new(), Vec::new());
        for (index, element) in list.elements.iter().enumerate() {
            let problem = |why: &str| bad(format!("element {index}: {why}"));
            let leaf = !matches!(element.class.as_str(), "document" | "map" | "sequence");
            if !pointer(&element.address) {
                return Err(problem(
                    "use a JSON pointer of at most 256 characters; escape ~ as ~0 and / as ~1",
                ));
            }
            if !CLASSES.contains(&element.class.as_str())
                || !short(&element.kind, 64)
                || element.kind.split('/').count() > 8
                || !element.kind.split('/').all(|part| short(part, 32))
                || (index != 0 && element.kind == "document")
            {
                return Err(problem(
                    "use a known class and a kind of at most 64 characters in 1 to 8 parts of at most 32 characters; document is reserved for the first element",
                ));
            }
            let placed = match (index, element.role.as_str()) {
                (0, "document") => {
                    element.address.is_empty()
                        && element.class == "document"
                        && element.kind == "document"
                }
                (0, _) | (_, "document") => false,
                (_, "value") if element.address.is_empty() => {
                    !matches!(element.class.as_str(), "document" | "name")
                }
                (_, "value" | "name") => {
                    holders.contains(parent(&element.address))
                        && (element.role == "name") == (element.class == "name")
                        && element.class != "document"
                }
                _ => false,
            };
            if !placed {
                return Err(problem(
                    "list the document first, then the root value, then each value or name after its container",
                ));
            }
            if !seen.insert((element.address.as_str(), element.role.as_str())) {
                return Err(problem("this address and role are listed twice"));
            }
            if leaf != element.value.is_some() {
                return Err(problem(
                    "a leaf states its canonical value, a container and the document state none",
                ));
            }
            if element
                .value
                .as_ref()
                .is_some_and(|value| value.chars().count() > 65_536)
            {
                return Err(problem("a value holds at most 65536 characters"));
            }
            // A boolean and a null are stated in their canonical word, however the format spells them.
            match (element.class.as_str(), element.value.as_deref()) {
                ("boolean", Some(value)) if value != "true" && value != "false" => {
                    return Err(problem("a boolean is stated as true or false"));
                }
                ("null", Some(value)) if value != "null" => {
                    return Err(problem("a null is stated as null"));
                }
                _ => {}
            }
            if !leaf && element.role == "value" {
                holders.insert(element.address.as_str());
            }
            if let Some(span) = element.span {
                let text = bytes_at(artifact, span)
                    .ok_or_else(|| problem("its span lies outside the artifact"))?;
                // The host can read a lexeme: the bytes of a number or a datetime are its canonical value.
                if matches!(element.class.as_str(), "number" | "datetime")
                    && element.value.as_deref().map(str::as_bytes) != Some(text)
                {
                    return Err(problem("the bytes at its span are not its stated value"));
                }
                if leaf && span.end > span.start {
                    owned.push((span.start, span.end, index));
                }
            }
        }
        // A byte belongs to one leaf: two leaves that share bytes would count them twice.
        owned.sort_unstable();
        if let Some(pair) = owned.windows(2).find(|pair| pair[1].0 < pair[0].1) {
            return Err(bad(format!(
                "elements {} and {} state spans that share bytes",
                pair[0].2, pair[1].2
            )));
        }
        Ok(list)
    }
    /// What the host could check of the list against the artifact's bytes.
    pub fn checked(&self, artifact: &[u8]) -> Checked {
        let mut checked = Checked::default();
        let mut spans: Vec<(u64, u64)> = Vec::new();
        for element in &self.elements {
            let Some(value) = &element.value else {
                continue;
            };
            checked.leaves += 1;
            let lexeme = matches!(element.class.as_str(), "number" | "datetime");
            *if lexeme {
                &mut checked.lexemes.1
            } else {
                &mut checked.texts.1
            } += 1;
            let Some(span) = element.span else { continue };
            checked.spans += 1;
            let Some(bytes) = bytes_at(artifact, span) else {
                continue;
            };
            spans.push((span.start, span.end));
            if lexeme {
                checked.lexemes.0 += u64::from(bytes == value.as_bytes());
            } else if verbatim(bytes, value) {
                checked.texts.0 += 1;
            }
        }
        spans.sort_unstable();
        // What lies between the listed leaves, without the white space around it: a reader sees there what a list leaves out.
        let mut last = 0;
        let gap = |from: u64, to: u64, unlisted: &mut Vec<(u64, u64)>| {
            let span = Span {
                start: from,
                end: to,
            };
            let bytes = bytes_at(artifact, span).unwrap_or_default();
            let (Some(first), Some(end)) = (
                bytes.iter().position(|byte| !byte.is_ascii_whitespace()),
                bytes.iter().rposition(|byte| !byte.is_ascii_whitespace()),
            ) else {
                return;
            };
            unlisted.push((from + first as u64, from + end as u64 + 1));
        };
        for (start, end) in spans {
            if start > last {
                gap(last, start, &mut checked.unlisted);
            }
            if end > start.max(last) {
                checked.bytes += end - start.max(last);
            }
            // An empty leaf covers no byte and still ends the run before it.
            last = last.max(end);
        }
        gap(last, artifact.len() as u64, &mut checked.unlisted);
        checked
    }
    /// Hold the list to a model the caller supplied for its format: every listed kind is a kind of the model, with its class.
    pub fn conforms(&self, model: &Model) -> Result<()> {
        if model.profile != self.profile {
            return Err(bad(format!(
                "the list describes {} and the supplied model {}",
                self.profile, model.profile
            )));
        }
        for (index, element) in self.elements.iter().enumerate() {
            match model.class(&element.kind) {
                Some(class) if class == element.class => {}
                Some(class) => {
                    return Err(bad(format!(
                        "element {index} ({} {:?}): the model declares {} as {class}, the list states {}",
                        element.role, element.address, element.kind, element.class
                    )));
                }
                None => {
                    return Err(bad(format!(
                        "element {index} ({} {:?}): {} is not a kind of the supplied model",
                        element.role, element.address, element.kind
                    )));
                }
            }
        }
        Ok(())
    }
}
/// Counts of one list against its artifact. They bound what a list can hide; none of them shows that it is complete.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    pub leaves: u64,
    /// Leaves that state a span.
    pub spans: u64,
    /// Numbers and datetimes whose bytes at their span are their stated value, of all such leaves.
    pub lexemes: (u64, u64),
    /// Other leaves whose stated value stands verbatim inside their span, of all such leaves. A string the
    /// format escapes, or a boolean it spells its own way, is not found: that it is right is not checked.
    pub texts: (u64, u64),
    /// Artifact bytes inside a listed leaf span.
    pub bytes: u64,
    /// The runs of artifact bytes outside every listed leaf, each without the white space around it, in document order.
    pub unlisted: Vec<(u64, u64)>,
}
/// The side of a pair as the caller's list describes it. No parser of this build read the artifact.
pub(crate) fn side<T>(
    spec: &PairSide<'_>,
    list: &ElementList,
    visit: impl FnOnce(&Side<'_>) -> Result<T>,
) -> Result<T> {
    let (mut elements, mut groups, mut paths, mut canon) = (
        Vec::<Element>::new(),
        Vec::<Group>::new(),
        Vec::<Vec<String>>::new(),
        Vec::<Option<String>>::new(),
    );
    let mut opened: BTreeMap<&str, u64> = BTreeMap::new();
    for (index, listed) in list.elements.iter().enumerate() {
        let path: Vec<String> = if listed.kind == "document" {
            Vec::new()
        } else {
            listed.kind.split('/').map(str::to_owned).collect()
        };
        let document = listed.role == "document";
        let group = if document {
            None
        } else if listed.address.is_empty() {
            Some(0)
        } else {
            opened.get(parent(&listed.address)).copied()
        };
        let label = if document {
            "document".to_owned()
        } else {
            clip(&shown(&listed.address), 48)
        };
        let leaf = listed.value.is_some();
        if !leaf && listed.role != "name" {
            groups.push(Group {
                label: label.clone(),
                parent: group,
                address: Some(listed.address.clone()),
                kind: Some(word(&path)),
                element: Some(index as u64),
                elements: 0,
                listed: 0,
                bytes: None,
            });
            if !document {
                opened.insert(listed.address.as_str(), groups.len() as u64 - 1);
            }
        }
        let text = match (listed.span, &listed.value) {
            (Some(span), Some(_)) => {
                bytes_at(spec.bytes, span).map(|bytes| clip(&String::from_utf8_lossy(bytes), 48))
            }
            (None, Some(value)) => Some(clip(value, 48)),
            _ => None,
        };
        if let Some(parent) = group {
            groups[parent as usize].elements += 1;
        }
        elements.push(Element {
            address: listed.address.clone(),
            role: listed.role.clone(),
            kind: word(&path),
            class: Some(listed.class.clone()),
            label,
            text,
            group,
            span: listed.span,
        });
        paths.push(path);
        canon.push(listed.value.clone());
    }
    // Each parent precedes its children. Roll up direct counts once, deepest children first.
    let mut pending = groups.as_mut_slice();
    while let Some((group, earlier)) = pending.split_last_mut() {
        group.listed = group.elements;
        if let Some(parent) = group.parent {
            earlier[parent as usize].elements += group.elements;
        }
        pending = earlier;
    }
    let count = elements.len() as u64;
    // The layer says in its own label that no parser of this build produced it.
    let layer = Layer {
        id: spec.layer.to_owned(),
        label: clip(
            &format!("{}: elements supplied by {}", spec.label, list.supplied_by),
            80,
        ),
        role: spec.role.to_owned(),
        rank: spec.rank,
        lane: spec.lane,
        artifact: LayerArtifact {
            id: spec.artifact.to_owned(),
            media_type: spec.media_type.to_owned(),
            profile: Some(list.profile.clone()),
            bytes: spec.bytes.len() as u64,
            sha256: regen_core::sha256(spec.bytes),
        },
        universe: "typed_values".to_owned(),
        unit: "typed values".to_owned(),
        totals: Totals {
            elements: count,
            listed: count,
        },
        groups,
        elements,
    };
    visit(&Side {
        bytes: spec.bytes,
        index: None,
        units: BTreeMap::new(),
        elements: BTreeMap::new(),
        paths,
        layer,
        canon,
        supplied: Some(list.supplied_by.clone()),
    })
}

/// A candidate's own account of the rule it applied to source elements: for an element it carried,
/// the carrying rule; for one it wrote nothing for, the excluding or refusing rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleTrace {
    pub format: String,
    /// The rule table the positions refer to, by the digest of its canonical serialization.
    pub table_sha256: String,
    pub supplied_by: String,
    pub claims: Vec<Claim>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub address: String,
    pub role: String,
    /// Position of the rule in the table.
    pub rule: u64,
}
impl RuleTrace {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let invalid = |message: String| Error::invalid("rule_trace", message);
        let trace: Self = serde_json::from_slice(bytes).map_err(|error| {
            invalid(format!(
                "not a closed {RULE_TRACE_FORMAT} document: {error}"
            ))
        })?;
        if !matches!(
            trace.format.as_str(),
            RULE_TRACE_FORMAT | "regen.rule-trace/1"
        ) || trace.supplied_by.is_empty()
            || trace.supplied_by.chars().count() > 96
            || trace.claims.len() > MAX_ELEMENTS
        {
            return Err(invalid(format!(
                "a rule trace has format {RULE_TRACE_FORMAT}, a supplied_by of 1 to 96 characters and at most {MAX_ELEMENTS} claims"
            )));
        }
        if !regen_core::valid_digest(&trace.table_sha256) {
            return Err(invalid(
                "table_sha256 must be the table digest in 64 lowercase hexadecimal digits"
                    .to_owned(),
            ));
        }
        for (index, claim) in trace.claims.iter().enumerate() {
            if claim.rule >= 64
                || claim.address.chars().count() > 256
                || !matches!(claim.role.as_str(), "document" | "value" | "name")
            {
                return Err(invalid(format!(
                    "claim {index} needs a rule index from 0 to 63, an address of at most 256 characters and a document, value or name role"
                )));
            }
        }
        Ok(trace)
    }
}
