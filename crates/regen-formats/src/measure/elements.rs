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
use std::collections::BTreeMap;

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
        if list.format != FORMAT || !short(&list.profile, 64) || !short(&list.supplied_by, 96) {
            return Err(bad(format!(
                "a list has format {FORMAT}, a profile name and who supplied it"
            )));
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
        let (mut seen, mut holders, mut owned) = (BTreeMap::new(), BTreeMap::new(), Vec::new());
        for (index, element) in list.elements.iter().enumerate() {
            let at = format!("element {index} ({} {:?})", element.role, element.address);
            let leaf = !matches!(element.class.as_str(), "document" | "map" | "sequence");
            let parts = element.kind.split('/').count() <= 8
                && element.kind.split('/').all(|part| short(part, 32));
            if !CLASSES.contains(&element.class.as_str())
                || !short(&element.kind, 64)
                || !parts
                || element.address.chars().count() > 256
                || !(element.address.is_empty() || element.address.starts_with('/'))
            {
                return Err(bad(format!(
                    "{at}: needs a JSON pointer address of at most 256 characters, a kind of at most 8 short parts and a known class"
                )));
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
                    holders.contains_key(parent(&element.address))
                        && (element.role == "name") == (element.class == "name")
                        && element.class != "document"
                }
                _ => false,
            };
            if !placed {
                return Err(bad(format!(
                    "{at}: the first element is the document, and every other element is a value or a name under a container listed before it"
                )));
            }
            if seen
                .insert((element.address.as_str(), element.role.as_str()), index)
                .is_some()
            {
                return Err(bad(format!("{at}: listed twice")));
            }
            if leaf != element.value.is_some()
                || element
                    .value
                    .as_ref()
                    .is_some_and(|value| value.len() > 65_536)
            {
                return Err(bad(format!(
                    "{at}: a leaf states its canonical value, a container and the document state none"
                )));
            }
            // A boolean and a null are stated in their canonical word, however the format spells them.
            match (element.class.as_str(), element.value.as_deref()) {
                ("boolean", Some(value)) if value != "true" && value != "false" => {
                    return Err(bad(format!("{at}: a boolean is stated as true or false")));
                }
                ("null", Some(value)) if value != "null" => {
                    return Err(bad(format!("{at}: a null is stated as null")));
                }
                _ => {}
            }
            if !leaf && element.role == "value" {
                holders.insert(element.address.as_str(), index);
            }
            if let Some(span) = element.span {
                let text = artifact
                    .get(span.start as usize..span.end as usize)
                    .filter(|_| span.start <= span.end)
                    .ok_or_else(|| bad(format!("{at}: its span lies outside the artifact")))?;
                // The host can read a lexeme: the bytes of a number or a datetime are its canonical value.
                if matches!(element.class.as_str(), "number" | "datetime")
                    && element.value.as_deref().map(str::as_bytes) != Some(text)
                {
                    return Err(bad(format!(
                        "{at}: the bytes at its span are not its stated value"
                    )));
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
            spans.push((span.start, span.end));
            let bytes = artifact
                .get(span.start as usize..span.end as usize)
                .unwrap_or_default();
            // `parse` held a lexeme to its bytes; a text is found where its stated value occurs in its span as it is.
            if lexeme {
                checked.lexemes.0 += 1;
            } else if value.is_empty()
                || bytes
                    .windows(value.len())
                    .any(|window| window == value.as_bytes())
            {
                checked.texts.0 += 1;
            }
        }
        spans.sort_unstable();
        // What lies between the listed leaves, without the white space around it: a reader sees there what a list leaves out.
        let mut last = 0;
        let gap = |from: u64, to: u64, unlisted: &mut Vec<(u64, u64)>| {
            let bytes = artifact.get(from as usize..to as usize).unwrap_or_default();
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
            (Some(span), Some(_)) => spec
                .bytes
                .get(span.start as usize..span.end as usize)
                .map(|bytes| clip(&String::from_utf8_lossy(bytes), 48)),
            (None, Some(value)) => Some(clip(value, 48)),
            _ => None,
        };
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
    for element in &elements {
        let mut group = element.group;
        while let Some(at) = group {
            groups[at as usize].elements += 1;
            groups[at as usize].listed += 1;
            group = groups[at as usize].parent;
        }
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
        ) || trace.table_sha256.len() != 64
            || trace.supplied_by.is_empty()
            || trace.supplied_by.chars().count() > 96
            || trace.claims.len() > MAX_ELEMENTS
            || trace.claims.iter().any(|claim| {
                claim.address.chars().count() > 256
                    || !matches!(claim.role.as_str(), "document" | "value" | "name")
            })
        {
            return Err(invalid(format!(
                "a rule trace has format {RULE_TRACE_FORMAT}, the digest of its table, who supplied it and at most {MAX_ELEMENTS} claims"
            )));
        }
        Ok(trace)
    }
}
