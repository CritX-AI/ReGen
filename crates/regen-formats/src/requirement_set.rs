// SPDX-License-Identifier: Apache-2.0
//! Import a specification without inventing claim strength or scope.
use crate::{
    Context, Profile,
    requirements::{
        self,
        view::{TextNode, Value},
    },
    source,
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use regen_core::{
    Cancellation, Error, Result,
    contracts::Limits,
    requirement_set::{
        self as record, Bytes, MappedClaim, Property, RecordRef, Requirement, RequirementSet,
        Strength,
    },
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A logical key and its original bytes, never a filesystem location.
pub type Input<'a> = (&'a str, &'a [u8]);
#[derive(Debug, Default)]
pub struct Resources<'a> {
    /// Native ID -> explicitly authored id, acceptance and strength where the original lacks them.
    pub mapping: Option<Input<'a>>,
    pub needs_configuration: Option<Input<'a>>,
    /// Supplied requirement records whose named elements declare reusable property scope.
    pub properties: &'a [Input<'a>],
}
#[derive(Debug, Serialize)]
pub struct Imported {
    pub set: RequirementSet,
    pub skipped: Vec<String>,
    pub undeclared: BTreeMap<String, Vec<&'static str>>,
}
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Metadata {
    id: String,
    acceptance: Option<String>,
    strength: Option<Strength>,
}
fn err(message: impl Into<String>) -> Error {
    Error::invalid("requirement_import", message)
}
type Row = BTreeMap<String, String>;

/// Read property scopes from named elements of other supplied requirement sets.
pub fn import(
    profile: Profile,
    input: Input<'_>,
    resources: &Resources<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Imported> {
    import_with_property_reader(profile, input, resources, limits, cancel, |(_, body)| {
        let set = RequirementSet::decode(
            body,
            usize::try_from(limits.input_resource_bytes).unwrap_or(usize::MAX),
        )?;
        Ok((
            set.format,
            set.requirements
                .into_iter()
                .map(|r| {
                    (
                        r.id,
                        Scope {
                            domain: r.domain,
                            targets: r.targets,
                        },
                    )
                })
                .collect(),
        ))
    })
}
/// Scope declared by a property, never derived from its prose or the host.
#[derive(Debug, Default)]
pub struct Scope {
    pub domain: Option<String>,
    pub targets: Option<Vec<String>>,
}
/// A host that pins a different property record reader supplies it here. ReGen binds the
/// original bytes itself; only the named element can supply the missing scope.
pub fn import_with_property_reader(
    profile: Profile,
    input: Input<'_>,
    resources: &Resources<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mut read_property: impl FnMut(Input<'_>) -> Result<(String, BTreeMap<String, Scope>)>,
) -> Result<Imported> {
    let (key, bytes) = input;
    let text = source::admit(bytes, limits, 8, cancel)?;
    let mut sources = vec![Bytes::bind(key, bytes)];
    let mut metadata: BTreeMap<String, Metadata> = BTreeMap::new();
    if let Some((_, bytes)) = resources.mapping {
        crate::json::Document::parse_with_cancel(bytes, limits, cancel)?;
        metadata = serde_json::from_slice(bytes).map_err(|e| err(e.to_string()))?;
    }
    let mut skipped = Vec::new();
    let rows = if profile == Profile::CommonMark {
        markdown(text, limits, cancel)?
    } else {
        if let Some((k, b)) = resources.needs_configuration {
            sources.push(Bytes::bind(k, b));
        }
        let view = requirements::to_view(
            profile,
            bytes,
            &Context {
                needs_configuration: resources.needs_configuration.map(|(_, b)| b),
                ..Context::default()
            },
            limits,
            cancel,
        )?;
        let mut rows = Vec::new();
        for item in view.items {
            if !item
                .kind
                .as_ref()
                .is_some_and(|k| matches!(k.value.as_str(), "req" | "requirement"))
                && !metadata.contains_key(&item.id.value)
                && !record::valid_id(&item.id.value)
            {
                skipped.push(item.id.value);
                continue;
            }
            let mut row = Row::from([
                ("ID".into(), item.id.value),
                (
                    "Shall".into(),
                    flatten(item.text.as_deref().unwrap_or_default()),
                ),
            ]);
            for a in item.attributes {
                if let Some(name) = [
                    "Shall",
                    "Acceptance",
                    "Strength",
                    "Domain",
                    "Targets",
                    "Property",
                ]
                .into_iter()
                .find(|n| n.eq_ignore_ascii_case(&a.name.value))
                {
                    let value = match a.value {
                        Value::String(s) | Value::Plain(s) | Value::Enum(s) => s.value,
                        Value::List(list) | Value::EnumSet(list) if name == "Targets" => list
                            .into_iter()
                            .map(|v| v.value)
                            .collect::<Vec<_>>()
                            .join(","),
                        Value::Text(t) => flatten(&t),
                        _ => return Err(err(format!("unsupported value of {name}"))),
                    };
                    row.insert(name.into(), value);
                }
            }
            rows.push(row);
        }
        rows
    };
    let mut properties = BTreeMap::new();
    for &(key, body) in resources.properties {
        source::admit_input(body, limits, 1, cancel)?;
        let (format, items) = read_property((key, body))?;
        let reference = RecordRef {
            key: key.into(),
            format,
            byte_len: body.len() as u64,
            sha256: regen_core::sha256(body),
        };
        if properties.insert(key, (reference, items)).is_some() {
            return Err(err("duplicate property source key"));
        }
    }
    let mut requirements = Vec::new();
    let mut undeclared = BTreeMap::new();
    for mut cells in rows {
        source::check_cancel(cancel)?;
        let native = cells.remove("ID").unwrap_or_default();
        if native.is_empty() {
            return Err(err("missing requirement ID"));
        }
        let m = metadata.remove(&native).unwrap_or_else(|| Metadata {
            id: native.clone(),
            ..Default::default()
        });
        let id = m.id;
        let mut mapped_claims = Vec::new();
        for (supplied, name, claim) in [
            (
                m.acceptance.is_some(),
                "Acceptance",
                MappedClaim::Acceptance,
            ),
            (m.strength.is_some(), "Strength", MappedClaim::Strength),
        ] {
            if supplied {
                if profile == Profile::CommonMark || cells.contains_key(name) {
                    return Err(err(format!(
                        "{native}: declare {name} in the specification, not the mapping"
                    )));
                }
                mapped_claims.push(claim);
            }
        }
        if record::valid_id(&native) && id != native {
            return Err(err(format!("preserve conforming ID {native}")));
        }
        if !record::valid_id(&id) {
            return Err(err(format!(
                "{native}: supply a stable REQ-AREA-number alias in mapping"
            )));
        }
        let mut field = |name: &str| cells.remove(name).filter(|s| !s.trim().is_empty());
        let shall = field("Shall").ok_or_else(|| err(format!("{id}: missing Shall")))?;
        let acceptance = field("Acceptance")
            .or(m.acceptance)
            .ok_or_else(|| err(format!("{id}: missing Acceptance")))?;
        let strength = field("Strength")
            .map(|s| {
                serde_json::from_value::<Strength>(s.into())
                    .map_err(|_| err(format!("{id}: Strength must be V1 through V5")))
            })
            .transpose()?
            .or(m.strength)
            .ok_or_else(|| err(format!("{id}: missing Strength")))?;
        let mut domain = field("Domain");
        let mut targets =
            field("Targets").map(|s| s.split(',').map(|t| t.trim().to_owned()).collect());
        let property = field("Property")
            .map(|s| {
                let (key, element) = s
                    .rsplit_once('#')
                    .ok_or_else(|| err("Property needs key#element_id"))?;
                let (reference, items) = properties
                    .get(key)
                    .ok_or_else(|| err(format!("{id}: supply Property record {key}")))?;
                let declared = items
                    .get(element)
                    .ok_or_else(|| err(format!("{id}: missing Property {s}")))?;
                if domain.is_none() {
                    domain.clone_from(&declared.domain);
                }
                if targets.is_none() {
                    targets.clone_from(&declared.targets);
                }
                Ok(Property {
                    record: reference.clone(),
                    element_id: element.into(),
                })
            })
            .transpose()?;
        let missing: Vec<_> = [("domain", domain.is_none()), ("targets", targets.is_none())]
            .into_iter()
            .filter_map(|(name, absent)| absent.then_some(name))
            .collect();
        if !missing.is_empty() {
            undeclared.insert(id.clone(), missing);
        }
        requirements.push(Requirement {
            mapped_claims,
            id,
            shall,
            acceptance,
            strength,
            domain,
            targets,
            property,
        });
    }
    if let Some(native) = metadata.keys().next() {
        return Err(err(format!(
            "mapping names {native}, which the source does not contain"
        )));
    }
    if requirements.is_empty() {
        return Err(err(format!(
            "no requirement rows; skipped native IDs: {}",
            skipped.join(", ")
        )));
    }
    let set = RequirementSet {
        format: record::FORMAT.into(),
        sources,
        mapping: resources.mapping.map(|(k, b)| Bytes::bind(k, b)),
        requirements,
    };
    set.validate()?;
    Ok(Imported {
        set,
        undeclared,
        skipped,
    })
}
fn flatten(nodes: &[TextNode]) -> String {
    fn append(nodes: &[TextNode], s: &mut String) {
        for n in nodes {
            match n {
                TextNode::Run(v) => s.push_str(&v.value),
                TextNode::Element { tag, children, .. } => {
                    append(children, s);
                    if matches!(tag.value.as_str(), "p" | "div" | "li" | "br" | "pre") {
                        s.push('\n');
                    }
                }
            }
        }
    }
    let mut s = String::new();
    append(nodes, &mut s);
    s.trim().into()
}
fn markdown(text: &str, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<Row>> {
    let required = ["ID", "Shall", "Acceptance", "Strength"];
    let mut headers = Vec::new();
    let mut cells = Vec::new();
    let mut cell = None::<String>;
    let mut reading = false;
    let mut found = false;
    let mut rows = Vec::new();
    for event in Parser::new_ext(text, Options::ENABLE_TABLES) {
        source::check_cancel(cancel)?;
        match event {
            Event::Start(Tag::Table(_)) => {
                headers.clear();
                reading = false;
            }
            Event::Start(Tag::TableCell) => cell = Some(String::new()),
            Event::Text(s) | Event::Code(s) => {
                if let Some(c) = &mut cell {
                    c.push_str(&s);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(c) = &mut cell {
                    c.push(' ');
                }
            }
            Event::End(TagEnd::TableCell) => {
                if let Some(c) = cell.take() {
                    cells.push(c.trim().to_owned());
                }
            }
            Event::End(TagEnd::TableHead) => {
                headers = std::mem::take(&mut cells);
                reading = headers.iter().any(|h| required.contains(&h.as_str()));
                if reading {
                    found = true;
                    for h in required {
                        if !headers.iter().any(|k| k == h) {
                            return Err(err(format!("missing Markdown column {h}")));
                        }
                    }
                    if headers.iter().collect::<BTreeSet<_>>().len() != headers.len() {
                        return Err(err("duplicate Markdown column"));
                    }
                }
            }
            Event::End(TagEnd::TableRow) => {
                if reading {
                    if rows.len() as u64 >= limits.units {
                        return Err(source::exceeded(
                            "units",
                            "requirement rows exceed units",
                            rows.len() as u64 + 1,
                            limits.units,
                            regen_core::Quantity::Records,
                        ));
                    }
                    // Vendor columns are not part of this record. Do not clone their names per row.
                    rows.push(
                        headers
                            .iter()
                            .zip(cells.drain(..))
                            .filter(|(h, _)| {
                                required.contains(&h.as_str())
                                    || matches!(h.as_str(), "Property" | "Domain" | "Targets")
                            })
                            .map(|(h, v)| (h.clone(), v))
                            .collect(),
                    );
                }
                cells.clear();
            }
            _ => (),
        }
    }
    if !found {
        return Err(err(
            "missing Markdown table with ID, Shall, Acceptance, Strength",
        ));
    }
    Ok(rows)
}
