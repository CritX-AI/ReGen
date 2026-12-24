// SPDX-License-Identifier: Apache-2.0
//! Into a format: the shared view under the target's names, text and kinds, and for ReqIF with
//! everything the format demands and no other holds (design 5.4).
//!
//! The ReqIF derivation is one deterministic function of the view, the mapping and the field schemas of
//! the Sphinx-Needs configuration. It writes no clock value and no random identifier:
//!
//! | Written | From |
//! | --- | --- |
//! | Header `header`; `REQ-IF-TOOL-ID` `regen`; times, tool and title | The mapping's `reqif.timestamp`, `source_tool`, `title`; one absent: `req_reqif_timestamp` |
//! | Object `IDENTIFIER`, and the same value as `ReqIF.ForeignID` | The item's key, an NCName |
//! | Relation, hierarchy node | `rel.TYPE.SOURCE.TARGET`; `DOCUMENT.n.PATH` |
//! | Types, definitions | `ot.TYPE`, `rt.LINK`, `st.specification`, `gt.group`, `ad.TYPE.NAME`, in order of first use |
//! | Datatypes | `dt.KIND` for the first bounds of a kind, `dt.KIND.FIELD` for a field with other bounds; `dt.enum.FIELD` with values `ev.FIELD.POSITION`, `KEY` the position |
//! | Bounds | The field's schema, else the mapping; absent: `req_reqif_datatype_bounds`. A value outside the bounds declared here: `req_reqif_value` |
//! | Relation groups | `rg.SOURCE.TARGET`, one for each ordered pair of specifications a relation crosses (guide 2.11) |
//! | A heading | A spec object keyed by the section's label, of type `heading`, with the chapter name |
//!
//! A character an NCName cannot hold is written `_xHHHH_` inside a derived identifier; a derived identifier
//! that equals another identifier of the document is refused (`req_reqif_identifier_collision`).
use super::super::loss::{MAPPING, NORMALIZATION, RESIDUE, token};
use super::super::mapping::{Named, Names};
use super::super::view::{
    Attribute, Content, Document, Item, Member, Node, Residue, Spanned, Value, View,
};
use super::Codes;
use super::text::Texts;
use crate::source::unsupported;
use crate::{Context, Profile};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

pub(super) const REQIF_VALUE: &str = "req_reqif_value";
const TIMESTAMP: &str = "req_reqif_timestamp";
const COLLISION: &str = "req_reqif_identifier_collision";
const BOUNDS: &str = "req_reqif_datatype_bounds";

/// The name maps of the two formats of one conversion: (source, target) for types, links and attributes.
pub(super) struct Renames<'m> {
    pub types: (&'m Names, &'m Names),
    pub links: (&'m Names, &'m Names),
    pub attributes: (&'m Names, &'m Names),
}
/// A name of the source in the target, through the shared name; `None` where the mapping maps it to nothing.
fn renamed(pair: (&Names, &Names), own: &str) -> Option<String> {
    match pair.1.into_format(pair.0.out_of_format(own)) {
        Named::Name(name) => Some(name.to_owned()),
        Named::Excluded => None,
    }
}
fn at(span: &Option<Range<usize>>) -> usize {
    span.as_ref().map_or(0, |span| span.start)
}
fn member(name: &str, value: Residue) -> Member {
    Member {
        name: Spanned::derived(name.to_owned()),
        value,
    }
}

/// Into RST with need directives: names of the configuration, the body as RST blocks.
#[cfg(feature = "rst")]
pub(super) fn rst(
    mut view: View,
    from: Profile,
    renames: &Renames<'_>,
    texts: &mut Texts<'_>,
    _: &Codes,
) -> Result<View> {
    for item in &mut view.items {
        let base = format!("/items/{}", token(&item.id.value));
        if let Some(kind) = &mut item.kind
            && let Some(name) = renamed(renames.types, &kind.value)
        {
            kind.value = name;
        }
        for attribute in &mut item.attributes {
            if let Some(name) = renamed(renames.attributes, &attribute.name.value) {
                attribute.name.value = name;
            }
        }
        if from == Profile::Reqif
            && let Some(text) = item.text.take()
        {
            let body = texts.reqif_to_rst(&text, &format!("{base}/text"))?;
            item.text = (!body.is_empty()).then_some(body);
        }
    }
    for link in &mut view.links {
        if let Some(name) = renamed(renames.links, &link.kind.value) {
            link.kind.value = name;
        }
    }
    Ok(view)
}

/// Into SysML: the element kinds and relations the mapping names, texts as paragraphs, no kind SysML has no literal for.
/// An item, a link or an attribute the mapping maps to nothing is excluded, and with an item everything placed below it.
#[cfg(feature = "sysml")]
pub(super) fn sysml(
    mut view: View,
    from: Profile,
    renames: &Renames<'_>,
    texts: &mut Texts<'_>,
) -> Result<View> {
    let mut excluded: BTreeSet<String> = BTreeSet::new();
    for item in &mut view.items {
        let Some(kind) = &mut item.kind else { continue };
        match renamed(renames.types, &kind.value) {
            Some(name) => kind.value = name,
            None => {
                excluded.insert(item.id.value.clone());
            }
        }
    }
    // The place of an excluded item goes with it, and so does every item placed below it. A node after a dropped one
    // stands one place earlier: it is moved there, with everything below it.
    fn prune(
        nodes: &mut Vec<Node>,
        address: &str,
        out: &str,
        excluded: &mut BTreeSet<String>,
        inside: bool,
        node_rule: super::super::loss::By,
        losses: &mut super::super::loss::Losses,
    ) {
        let mut kept = Vec::with_capacity(nodes.len());
        for (ordinal, mut node) in std::mem::take(nodes).into_iter().enumerate() {
            let here = format!("{address}/{ordinal}");
            let gone = inside
                || matches!(&node.content, Content::Item(id) if excluded.contains(&id.value));
            if let (true, Content::Item(id)) = (gone, &node.content) {
                excluded.insert(id.value.clone());
            }
            if gone && !inside {
                losses.drop_by(
                    here.clone(),
                    MAPPING,
                    ("*", "excluded item/link or joined run"),
                );
            }
            let there = format!("{out}/{}", kept.len());
            if !gone && kept.len() != ordinal {
                losses.moved(here.clone(), there.clone(), node_rule);
            }
            prune(
                &mut node.outline,
                &format!("{here}/outline"),
                &format!("{there}/outline"),
                excluded,
                gone,
                node_rule,
                losses,
            );
            if !gone {
                kept.push(node);
            }
        }
        *nodes = kept;
    }
    let node_rule = if from == Profile::Reqif {
        ("reqif/node", "")
    } else {
        ("rst/node", "")
    };
    for (ordinal, document) in view.documents.iter_mut().enumerate() {
        let base = format!("/documents/{ordinal}/outline");
        prune(
            &mut document.outline,
            &base,
            &base,
            &mut excluded,
            false,
            node_rule,
            texts.losses,
        );
    }
    let (type_rule, link_rule, label_rule): (
        super::super::loss::By,
        super::super::loss::By,
        super::super::loss::By,
    ) = if from == Profile::Reqif {
        (
            ("reqif/type-ref", "type mapped to nothing"),
            ("reqif/link-type", "link type mapped to nothing"),
            ("reqif/node-item", "heading written as a package"),
        )
    } else {
        (
            ("rst/type-ref", "type mapped to nothing"),
            ("rst/link-type", "link type mapped to nothing"),
            ("rst/node-label", ""),
        )
    };
    let attribute_rule: super::super::loss::By = (
        if from == Profile::Reqif {
            "reqif/attribute-name"
        } else {
            "rst/attribute-name"
        },
        "attribute mapped to nothing",
    );
    for id in &excluded {
        texts
            .losses
            .drop_by(format!("/items/{}", token(id)), MAPPING, type_rule);
    }
    view.items.retain(|item| !excluded.contains(&item.id.value));
    let mut links = Vec::with_capacity(view.links.len());
    let mut dropped: BTreeSet<String> = BTreeSet::new();
    let mut renamed_types: BTreeSet<String> = BTreeSet::new();
    let carry_rule: super::super::loss::By = (
        if from == Profile::Reqif {
            "reqif/link-type"
        } else {
            "rst/link-type"
        },
        "link type mapped to a relation",
    );
    for mut link in std::mem::take(&mut view.links) {
        match renamed(renames.links, &link.kind.value) {
            Some(name) => {
                // A link type the mapping names otherwise stands under its new name, with every link of the type.
                if name != link.kind.value && renamed_types.insert(link.kind.value.clone()) {
                    texts.losses.moved(
                        format!("/links/{}", token(&link.kind.value)),
                        format!("/links/{}", token(&name)),
                        carry_rule,
                    );
                }
                link.kind.value = name;
                links.push(link);
            }
            // Every link of the type goes: the type is stated once, with all below it.
            None => {
                if dropped.insert(link.kind.value.clone()) {
                    texts.losses.drop_by(
                        format!("/links/{}", token(&link.kind.value)),
                        MAPPING,
                        link_rule,
                    );
                }
            }
        }
    }
    view.links = links;
    for item in &mut view.items {
        let base = format!("/items/{}", token(&item.id.value));
        let (mut attributes, had) = (
            Vec::with_capacity(item.attributes.len()),
            !item.attributes.is_empty(),
        );
        for mut attribute in std::mem::take(&mut item.attributes) {
            let Some(name) = renamed(renames.attributes, &attribute.name.value) else {
                texts.losses.drop_by(
                    format!("{base}/attributes/{}", token(&attribute.name.value)),
                    MAPPING,
                    attribute_rule,
                );
                continue;
            };
            attribute.name.value = name;
            // The notation has no date literal: the lexeme is a string.
            attribute.value = match attribute.value {
                Value::Date(text) => Value::String(text),
                other => other,
            };
            attributes.push(attribute);
        }
        if had && attributes.is_empty() {
            texts
                .losses
                .drop_by(format!("{base}/attributes"), MAPPING, attribute_rule);
        }
        item.attributes = attributes;
        if let Some(text) = item.text.take() {
            let paragraphs = texts.to_paragraphs(&text, &format!("{base}/text"))?;
            item.text = (!paragraphs.is_empty()).then_some(paragraphs);
        }
    }
    fn labels(
        nodes: &mut [Node],
        address: &str,
        member: &str,
        rule: super::super::loss::By,
        texts: &mut Texts<'_>,
    ) -> Result<()> {
        for (ordinal, node) in nodes.iter_mut().enumerate() {
            let here = format!("{address}/{ordinal}");
            // A package has a name; the label of a section, or the identifier of a heading object, has no place beside it.
            if let Content::Heading { label, .. } = &mut node.content
                && let Some(found) = label.take()
            {
                texts
                    .loss
                    .require(RESIDUE, "the label of a section", at(&found.span))?;
                texts
                    .losses
                    .drop_by(format!("{here}/{member}"), RESIDUE, rule);
            }
            labels(
                &mut node.outline,
                &format!("{here}/outline"),
                member,
                rule,
                texts,
            )?;
        }
        Ok(())
    }
    for (ordinal, document) in view.documents.iter_mut().enumerate() {
        document.kind = None;
        if document.id.is_none() && document.title.is_none() {
            document.residue = vec![member("root", Residue::Boolean(Spanned::derived(true)))];
        }
        labels(
            &mut document.outline,
            &format!("/documents/{ordinal}/outline"),
            if from == Profile::Reqif {
                "item"
            } else {
                "label"
            },
            label_rule,
            texts,
        )?;
    }
    Ok(view)
}

/// What the schema of a field in the Sphinx-Needs configuration states for its ReqIF datatype.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Schema {
    /// `enum`, or `items.enum` of an array.
    pub values: Option<Vec<String>>,
    pub minimum: Option<String>,
    pub maximum: Option<String>,
    pub max_length: Option<String>,
}
/// The field schemas of `[needs.fields]`, by field name.
#[cfg(feature = "rst")]
pub(super) fn schemas(
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<(String, Schema)>> {
    let Some(bytes) = context.needs_configuration else {
        return Ok(Vec::new());
    };
    let document = crate::toml::Document::parse_with_cancel(bytes, limits, cancel)?;
    let Some(fields) = document
        .root_item()
        .get("needs")
        .and_then(|needs| needs.get("fields"))
        .and_then(|fields| fields.as_table_like())
    else {
        return Ok(Vec::new());
    };
    let number = |item: &crate::toml::Node<'_>| {
        item.as_integer()
            .map(|value| value.to_string())
            .or_else(|| {
                item.as_float()
                    .filter(|value| value.is_finite())
                    .map(|value| value.to_string())
            })
    };
    let strings = |item: &crate::toml::Node<'_>| {
        item.as_array().and_then(|values| {
            values
                .iter()
                .map(|value| value.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        })
    };
    let mut found = Vec::new();
    for (name, field) in fields.iter() {
        let Some(schema) = field
            .get("schema")
            .and_then(|schema| schema.as_table_like())
        else {
            continue;
        };
        let values = schema.get("enum").and_then(strings).or_else(|| {
            schema
                .get("items")
                .and_then(|items| items.get("enum"))
                .and_then(strings)
        });
        found.push((
            name.to_owned(),
            Schema {
                values,
                minimum: schema.get("minimum").and_then(number),
                maximum: schema.get("maximum").and_then(number),
                max_length: schema
                    .get("maxLength")
                    .and_then(|item| item.as_integer())
                    .map(|value| value.to_string()),
            },
        ));
    }
    Ok(found)
}

#[cfg(feature = "reqif")]
pub(super) use derive::reqif;
#[cfg(feature = "reqif")]
mod derive {
    use super::*;
    use crate::reqif::schema::lexical;
    use crate::xml::{is_name_char, is_ncname};

    struct Definition {
        name: String,
        kind: &'static str,
        datatype: String,
        multi: Option<bool>,
    }
    struct ObjectType {
        name: String,
        definitions: Vec<Definition>,
    }
    struct Datatype {
        identifier: String,
        kind: &'static str,
        bounds: Vec<(&'static str, String)>,
        values: Vec<String>,
    }
    /// A name inside a derived identifier: a character an NCName cannot hold is `_xHHHH_`.
    fn part(name: &str) -> String {
        let mut out = String::with_capacity(name.len());
        for c in name.chars() {
            if c != ':' && is_name_char(c) {
                out.push(c);
            } else {
                out.push_str(&format!("_x{:04X}_", c as u32));
            }
        }
        out
    }
    struct Deriver<'a> {
        mapping: &'a crate::requirements::mapping::Reqif,
        schemas: &'a [(String, Schema)],
        stamp: &'a str,
        /// Every identifier of the document so far.
        taken: BTreeSet<String>,
        types: Vec<ObjectType>,
        simple: Vec<Datatype>,
        enumerations: Vec<Datatype>,
        /// The distinct members of each list field without an `enum`, in order of first use.
        members: BTreeMap<String, Vec<String>>,
    }
    impl Deriver<'_> {
        fn time(&self) -> Residue {
            Residue::Time(Spanned::derived(self.stamp.to_owned()))
        }
        fn stamped(&self) -> Member {
            member("last-change", self.time())
        }
        /// A derived identifier, once.
        fn derived(&mut self, identifier: String) -> Result<String> {
            if !is_ncname(&identifier) || !self.taken.insert(identifier.clone()) {
                return Err(unsupported(
                    COLLISION,
                    format!(
                        "the derived identifier {identifier} is no NCName or equals another identifier of the document"
                    ),
                    0,
                ));
            }
            Ok(identifier)
        }
        fn identified(&mut self, identifier: String) -> Result<Vec<Member>> {
            Ok(vec![
                member(
                    "identifier",
                    Residue::Identifier(Spanned::derived(self.derived(identifier)?)),
                ),
                self.stamped(),
            ])
        }
        /// The datatype of one attribute: its identifier.
        fn datatype(&mut self, kind: &'static str, source: &str, field: &str) -> Result<String> {
            let (schemas, mapping) = (self.schemas, self.mapping);
            let schema = schemas
                .iter()
                .find(|(name, _)| name == source)
                .map(|(_, schema)| schema);
            if kind == "enumeration" {
                let identifier = format!("dt.enum.{}", part(field));
                if !self
                    .enumerations
                    .iter()
                    .any(|datatype| datatype.identifier == identifier)
                {
                    let values = schema
                        .and_then(|schema| schema.values.clone())
                        .or_else(|| self.members.get(source).cloned())
                        .unwrap_or_default();
                    self.enumerations.push(Datatype {
                        identifier: identifier.clone(),
                        kind,
                        bounds: Vec::new(),
                        values,
                    });
                }
                return Ok(identifier);
            }
            let missing = |bound: &str| {
                unsupported(
                    BOUNDS,
                    format!(
                        "ReqIF demands {bound} for the {kind} attribute {field}: neither the schema of the field nor the mapping states it"
                    ),
                    0,
                )
            };
            let stated = |own: Option<&String>, mapped: &Option<String>, bound: &str| {
                own.or(mapped.as_ref())
                    .cloned()
                    .ok_or_else(|| missing(bound))
            };
            let bounds = match kind {
                "string" => vec![(
                    "max-length",
                    stated(
                        schema.and_then(|schema| schema.max_length.as_ref()),
                        &mapping.string_max_length,
                        "MAX-LENGTH",
                    )?,
                )],
                "integer" => vec![
                    (
                        "min",
                        stated(
                            schema.and_then(|schema| schema.minimum.as_ref()),
                            &mapping.integer_min,
                            "MIN",
                        )?,
                    ),
                    (
                        "max",
                        stated(
                            schema.and_then(|schema| schema.maximum.as_ref()),
                            &mapping.integer_max,
                            "MAX",
                        )?,
                    ),
                ],
                "real" => vec![
                    (
                        "accuracy",
                        stated(None, &mapping.real_accuracy, "ACCURACY")?,
                    ),
                    (
                        "min",
                        stated(
                            schema.and_then(|schema| schema.minimum.as_ref()),
                            &mapping.real_min,
                            "MIN",
                        )?,
                    ),
                    (
                        "max",
                        stated(
                            schema.and_then(|schema| schema.maximum.as_ref()),
                            &mapping.real_max,
                            "MAX",
                        )?,
                    ),
                ],
                _ => Vec::new(),
            };
            if let Some(found) = self
                .simple
                .iter()
                .find(|datatype| datatype.kind == kind && datatype.bounds == bounds)
            {
                return Ok(found.identifier.clone());
            }
            // The first bounds of a kind are the kind's datatype; a field with other bounds has its own.
            let identifier = if self.simple.iter().any(|datatype| datatype.kind == kind) {
                format!("dt.{kind}.{}", part(field))
            } else {
                format!("dt.{kind}")
            };
            if self
                .simple
                .iter()
                .any(|datatype| datatype.identifier == identifier)
            {
                return Err(unsupported(
                    REQIF_VALUE,
                    format!(
                        "the attribute {field} has two sets of bounds: one datatype cannot hold both"
                    ),
                    0,
                ));
            }
            self.simple.push(Datatype {
                identifier: identifier.clone(),
                kind,
                bounds,
                values: Vec::new(),
            });
            Ok(identifier)
        }
        /// Hold a value to the bounds of the datatype this derivation declares for it: the conversion writes the datatype, so a value
        /// outside its bounds would contradict what it states itself (`req_reqif_value`). The reader and the same-profile writer
        /// carry such a value, since the schema cannot state the relation and a schema-valid file of another tool may hold one.
        fn within(&self, object: &str, name: &str, value: &Value) -> Result<()> {
            let Some(definition) = self
                .types
                .iter()
                .find(|entry| entry.name == object)
                .and_then(|entry| {
                    entry
                        .definitions
                        .iter()
                        .find(|definition| definition.name == name)
                })
            else {
                return Ok(());
            };
            let Some(datatype) = self
                .simple
                .iter()
                .find(|datatype| datatype.identifier == definition.datatype)
            else {
                return Ok(());
            };
            let bound = |name: &str| {
                datatype
                    .bounds
                    .iter()
                    .find(|(bound, _)| *bound == name)
                    .map(|(_, lexeme)| lexeme.as_str())
            };
            let outside = |span: &Option<Range<usize>>, what: String| {
                Err(unsupported(
                    REQIF_VALUE,
                    format!(
                        "the value of {name} {what} of the datatype {} this conversion declares for it",
                        datatype.identifier
                    ),
                    at(span),
                ))
            };
            match value {
                Value::String(text) => {
                    if bound("max-length").is_some_and(|length| {
                        lexical::integer_order(&text.value.chars().count().to_string(), length)
                            .is_gt()
                    }) {
                        return outside(
                            &text.span,
                            format!(
                                "is longer than the MAX-LENGTH {}",
                                bound("max-length").unwrap_or_default()
                            ),
                        );
                    }
                }
                Value::Integer(lexeme) if definition.kind == "integer" => {
                    if bound("min").is_some_and(|minimum| {
                        lexical::integer_order(&lexeme.value, minimum).is_lt()
                    }) || bound("max").is_some_and(|maximum| {
                        lexical::integer_order(&lexeme.value, maximum).is_gt()
                    }) {
                        return outside(
                            &lexeme.span,
                            format!("{} lies outside MIN and MAX", lexeme.value),
                        );
                    }
                }
                Value::Integer(lexeme) | Value::Real(lexeme) => {
                    let number = lexical::double_value(&lexeme.value);
                    if bound("min").is_some_and(|minimum| number < lexical::double_value(minimum))
                        || bound("max")
                            .is_some_and(|maximum| number > lexical::double_value(maximum))
                    {
                        return outside(
                            &lexeme.span,
                            format!("{} lies outside MIN and MAX", lexeme.value),
                        );
                    }
                }
                _ => {}
            }
            Ok(())
        }
        /// The definition of one attribute of one type, added at its first use.
        fn define(
            &mut self,
            object: &str,
            name: &str,
            kind: &'static str,
            multi: Option<bool>,
            source: &str,
        ) -> Result<()> {
            let at = match self.types.iter().position(|entry| entry.name == object) {
                Some(at) => at,
                None => {
                    self.types.push(ObjectType {
                        name: object.to_owned(),
                        definitions: Vec::new(),
                    });
                    self.types.len() - 1
                }
            };
            if let Some(found) = self.types[at]
                .definitions
                .iter()
                .find(|definition| definition.name == name)
            {
                if found.kind != kind || found.multi != multi {
                    return Err(unsupported(
                        REQIF_VALUE,
                        format!(
                            "the attribute {name} of the type {object} holds a {} here and a {kind} there: one definition cannot hold both",
                            found.kind
                        ),
                        0,
                    ));
                }
                return Ok(());
            }
            let datatype = self.datatype(kind, source, name)?;
            self.types[at].definitions.push(Definition {
                name: name.to_owned(),
                kind,
                datatype,
                multi,
            });
            Ok(())
        }
    }
    /// The identifier ReqIF takes for an item, a specification or a link end: an NCName, never rewritten.
    fn key<'v>(id: &'v Spanned<String>, what: &str, codes: &Codes) -> Result<&'v str> {
        if is_ncname(&id.value) {
            Ok(&id.value)
        } else {
            Err(unsupported(
                codes.identifier,
                format!(
                    "{what} {:?} is no NCName, and ReqIF identifies an element by one: it is refused, not rewritten",
                    id.value
                ),
                at(&id.span),
            ))
        }
    }
    /// Into ReqIF: the view with names of the mapping, XHTML text, enumerations where the configuration or a list states them,
    /// and the derived residue.
    pub(in super::super) fn reqif(
        view: View,
        from: Profile,
        renames: &Renames<'_>,
        mapping: &crate::requirements::mapping::Reqif,
        schemas: &[(String, Schema)],
        texts: &mut Texts<'_>,
        codes: &Codes,
    ) -> Result<View> {
        let (Some(stamp), Some(tool), Some(title)) =
            (&mapping.timestamp, &mapping.source_tool, &mapping.title)
        else {
            return Err(unsupported(
                TIMESTAMP,
                "ReqIF demands a LAST-CHANGE on every element, a creation time, a source tool and a title: the mapping states reqif.timestamp, reqif.source_tool and reqif.title, and nothing here reads a clock",
                0,
            ));
        };
        if !lexical::date_time(stamp) || lexical::trim(stamp) != stamp {
            return Err(Error::invalid(
                crate::requirements::mapping::INVALID,
                format!("reqif.timestamp {stamp:?} is no xsd:dateTime"),
            ));
        }
        let mut deriver = Deriver {
            mapping,
            schemas,
            stamp,
            taken: BTreeSet::from(["header".to_owned()]),
            types: Vec::new(),
            simple: Vec::new(),
            enumerations: Vec::new(),
            members: BTreeMap::new(),
        };
        let mut out = View::default();
        let foreign = mapping.foreign_id.then_some("ReqIF.ForeignID");
        // Identifiers the source states: items, specifications, and the labels of sections, which key their heading objects.
        for item in &view.items {
            if !deriver
                .taken
                .insert(key(&item.id, "the item key", codes)?.to_owned())
            {
                return Err(unsupported(
                    COLLISION,
                    format!("two items have the key {}", item.id.value),
                    at(&item.id.span),
                ));
            }
        }
        for item in &view.items {
            for attribute in &item.attributes {
                if let Value::List(values) = &attribute.value {
                    let seen = deriver
                        .members
                        .entry(attribute.name.value.clone())
                        .or_default();
                    for value in values {
                        if !seen.contains(&value.value) {
                            seen.push(value.value.clone());
                        }
                    }
                }
            }
        }
        // Items, with the definitions of their types in order of first use.
        for mut item in view.items {
            let base = format!("/items/{}", token(&item.id.value));
            let object = item
                .kind
                .as_ref()
                .and_then(|kind| renamed(renames.types, &kind.value))
                .ok_or_else(|| {
                    unsupported(
                        REQIF_VALUE,
                        format!(
                            "the item {} has no type, and a spec object has one",
                            item.id.value
                        ),
                        at(&item.id.span),
                    )
                })?;
            if let Some(kind) = &mut item.kind {
                kind.value = object.clone();
            }
            let mut attributes = Vec::with_capacity(item.attributes.len() + 1);
            if let Some(name) = foreign {
                deriver.define(&object, name, "string", None, name)?;
                deriver.within(&object, name, &Value::String(item.id.clone()))?;
                attributes.push(Attribute {
                    name: Spanned::derived(name.to_owned()),
                    value: Value::String(Spanned::derived(item.id.value.clone())),
                });
            }
            if item.title.is_some() {
                deriver.define(
                    &object,
                    &mapping.title_attribute,
                    "xhtml",
                    None,
                    &mapping.title_attribute,
                )?;
            }
            let mut residue = vec![deriver.stamped()];
            if let Some(text) = item.text.take() {
                let before = std::mem::replace(&mut texts.reduced, false);
                let body = if from == Profile::Sysml {
                    super::super::text::sysml_to_reqif(
                        &text,
                        &format!("{base}/text"),
                        texts.losses,
                        texts.block_rule,
                    )
                } else {
                    texts.rst_to_reqif(&text, &format!("{base}/text"))?
                };
                if !body.is_empty() {
                    deriver.define(
                        &object,
                        &mapping.text_attribute,
                        "xhtml",
                        None,
                        &mapping.text_attribute,
                    )?;
                    item.text = Some(body);
                    // Guide 2.20: a value written under a reduction says so.
                    if texts.reduced {
                        residue.push(member(
                            "xhtml",
                            Residue::Map(vec![member(
                                &mapping.text_attribute,
                                Residue::Map(vec![member(
                                    "is-simplified",
                                    Residue::Boolean(Spanned::derived(true)),
                                )]),
                            )]),
                        ));
                    }
                } else if from == Profile::Sysml && text.is_empty() {
                    texts.losses.drop_by(
                        format!("{base}/text"),
                        NORMALIZATION,
                        ("sysml/text", "empty documentation to absent"),
                    );
                }
                texts.reduced |= before;
            }
            for attribute in std::mem::take(&mut item.attributes) {
                let source = attribute.name.value.clone();
                let name = renamed(renames.attributes, &source).unwrap_or_else(|| source.clone());
                let enumerated = schemas
                    .iter()
                    .any(|(field, schema)| *field == source && schema.values.is_some());
                let (kind, multi, value) = match attribute.value {
                    Value::String(text) | Value::Plain(text) | Value::Enum(text) if enumerated => {
                        ("enumeration", Some(false), Value::Enum(text))
                    }
                    Value::String(text) | Value::Plain(text) | Value::Enum(text) => {
                        ("string", None, Value::String(text))
                    }
                    Value::List(values) | Value::EnumSet(values) => {
                        ("enumeration", Some(true), Value::EnumSet(values))
                    }
                    Value::Integer(lexeme) => ("integer", None, Value::Integer(lexeme)),
                    Value::Real(lexeme) => ("real", None, Value::Real(lexeme)),
                    Value::Boolean(flag) => ("boolean", None, Value::Boolean(flag)),
                    Value::Date(stamp) => ("date", None, Value::Date(stamp)),
                    Value::Text(text) => ("xhtml", None, Value::Text(text)),
                    Value::Null(span) => {
                        return Err(unsupported(
                            REQIF_VALUE,
                            format!(
                                "the attribute {name} of {} is null, and ReqIF has no null",
                                item.id.value
                            ),
                            at(&span),
                        ));
                    }
                };
                deriver.define(&object, &name, kind, multi, &source)?;
                deriver.within(&object, &name, &value)?;
                attributes.push(Attribute {
                    name: Spanned {
                        value: name,
                        span: attribute.name.span,
                    },
                    value,
                });
            }
            item.attributes = attributes;
            item.residue = residue;
            out.items.push(item);
        }
        // Documents: specifications of one type; a heading is a spec object of its own type with the chapter name.
        let mut home: BTreeMap<String, usize> = BTreeMap::new();
        struct Walk<'d, 'a> {
            deriver: &'d mut Deriver<'a>,
            items: &'d mut Vec<Item>,
            home: &'d mut BTreeMap<String, usize>,
            heading: String,
            codes: &'d Codes,
            foreign: Option<&'static str>,
            losses: &'d mut crate::requirements::loss::Losses,
            from: Profile,
        }
        fn outline(
            walk: &mut Walk<'_, '_>,
            nodes: Vec<Node>,
            document: (usize, &str),
            path: &str,
            address: &str,
        ) -> Result<Vec<Node>> {
            let mut out = Vec::with_capacity(nodes.len());
            for (ordinal, node) in nodes.into_iter().enumerate() {
                let here = format!("{address}/{ordinal}");
                let path = if path.is_empty() {
                    ordinal.to_string()
                } else {
                    format!("{path}.{ordinal}")
                };
                let object = match node.content {
                    Content::Item(id) => id,
                    Content::Heading { text, label } => {
                        let Some(label) = label else {
                            return Err(unsupported(
                                walk.codes.identifier,
                                format!(
                                    "the section {:?} has no label, and its heading object needs an identifier: none is invented",
                                    text.value
                                ),
                                at(&text.span),
                            ));
                        };
                        if !walk
                            .deriver
                            .taken
                            .insert(key(&label, "the label", walk.codes)?.to_owned())
                        {
                            return Err(unsupported(
                                COLLISION,
                                format!(
                                    "the label {} of a section equals another identifier of the document",
                                    label.value
                                ),
                                at(&label.span),
                            ));
                        }
                        let chapter = walk.deriver.mapping.heading_attribute.clone();
                        let mut attributes = Vec::new();
                        if let Some(name) = walk.foreign {
                            walk.deriver
                                .define(&walk.heading, name, "string", None, name)?;
                            attributes.push(Attribute {
                                name: Spanned::derived(name.to_owned()),
                                value: Value::String(Spanned::derived(label.value.clone())),
                            });
                        }
                        walk.deriver
                            .define(&walk.heading, &chapter, "xhtml", None, &chapter)?;
                        // The heading is the object's chapter name and the label its place in the hierarchy; the keys of the section do not return.
                        let (heading_rule, label_rule) = if walk.from == Profile::Sysml {
                            (
                                ("sysml/node-heading", ""),
                                ("sysml/meta-string", "short name of a package"),
                            )
                        } else {
                            (("rst/node-heading", ""), ("rst/node-label", ""))
                        };
                        walk.losses.moved(
                            format!("{here}/heading"),
                            format!(
                                "/items/{}/attributes/{}",
                                token(&label.value),
                                token(&chapter)
                            ),
                            heading_rule,
                        );
                        walk.losses.moved(
                            format!("{here}/label"),
                            format!("{here}/item"),
                            label_rule,
                        );
                        if let Some(rule) = walk.codes.heading {
                            walk.losses
                                .drop_by(format!("{here}/heading"), NORMALIZATION, rule);
                            // A label read from a SysML short name is stated where the source holds it.
                            if walk.from != Profile::Sysml {
                                walk.losses
                                    .drop_by(format!("{here}/label"), NORMALIZATION, rule);
                            }
                        }
                        attributes.push(Attribute {
                            name: Spanned::derived(chapter),
                            value: Value::Plain(text),
                        });
                        walk.items.push(Item {
                            id: label.clone(),
                            kind: Some(Spanned::derived(walk.heading.clone())),
                            title: None,
                            text: None,
                            attributes,
                            residue: vec![walk.deriver.stamped()],
                        });
                        label
                    }
                    // The source's step dropped what stands outside items.
                    Content::Body(_) | Content::Opaque(_) => continue,
                };
                walk.home.entry(object.value.clone()).or_insert(document.0);
                let residue = walk
                    .deriver
                    .identified(format!("{}.n.{path}", document.1))?;
                let below = outline(
                    walk,
                    node.outline,
                    document,
                    &path,
                    &format!("{here}/outline"),
                )?;
                out.push(Node {
                    content: Content::Item(object),
                    outline: below,
                    residue,
                });
            }
            Ok(out)
        }
        let heading = match mapping.types.into_format("heading") {
            Named::Name(name) => name.to_owned(),
            Named::Excluded => "heading".to_owned(),
        };
        let mut specifications = false;
        if mapping.specification_id.is_some()
            && !matches!(view.documents.as_slice(), [doc] if doc.id.is_none())
        {
            return Err(Error::invalid(
                crate::requirements::mapping::INVALID,
                "reqif.specification_id requires exactly one unlabelled document",
            ));
        }
        for (ordinal, document) in view.documents.into_iter().enumerate() {
            let Some(id) = document
                .id
                .or_else(|| mapping.specification_id.clone().map(Spanned::derived))
            else {
                return Err(unsupported(
                    codes.identifier,
                    format!(
                        "the document {:?} has no identifier, and a specification needs one: none is invented",
                        document
                            .title
                            .as_ref()
                            .map_or("", |title| title.value.as_str())
                    ),
                    at(&document.title.as_ref().and_then(|title| title.span.clone())),
                ));
            };
            if !deriver
                .taken
                .insert(key(&id, "the document identifier", codes)?.to_owned())
            {
                return Err(unsupported(
                    COLLISION,
                    format!(
                        "the document identifier {} equals another identifier of the document",
                        id.value
                    ),
                    at(&id.span),
                ));
            }
            let mut walk = Walk {
                deriver: &mut deriver,
                items: &mut out.items,
                home: &mut home,
                heading: heading.clone(),
                codes,
                foreign,
                losses: &mut *texts.losses,
                from,
            };
            let below = outline(
                &mut walk,
                document.outline,
                (ordinal, &id.value),
                "",
                &format!("/documents/{ordinal}/outline"),
            )?;
            out.documents.push(Document {
                id: Some(id),
                title: document.title,
                kind: Some(Spanned::derived("specification".to_owned())),
                outline: below,
                residue: vec![deriver.stamped()],
            });
            specifications = true;
        }
        // Relations, their types in order of first use, and a group for each ordered pair of specifications one crosses.
        let (mut relation_types, mut groups) = (
            Vec::<String>::new(),
            Vec::<((usize, usize), Vec<String>)>::new(),
        );
        for mut link in view.links {
            let name =
                renamed(renames.links, &link.kind.value).unwrap_or_else(|| link.kind.value.clone());
            let (source, target) = (
                key(&link.source, "the link end", codes)?,
                key(&link.target, "the link end", codes)?,
            );
            let identifier = deriver.derived(format!("rel.{}.{source}.{target}", part(&name)))?;
            if !relation_types.contains(&name) {
                relation_types.push(name.clone());
            }
            if let (Some(from), Some(to)) = (home.get(source), home.get(target))
                && from != to
            {
                match groups.iter_mut().find(|(pair, _)| *pair == (*from, *to)) {
                    Some((_, relations)) => relations.push(identifier.clone()),
                    None => groups.push(((*from, *to), vec![identifier.clone()])),
                }
            }
            link.kind.value = name;
            link.residue = vec![
                member(
                    "identifier",
                    Residue::Identifier(Spanned::derived(identifier)),
                ),
                deriver.stamped(),
            ];
            out.links.push(link);
        }
        // The residue: header, datatypes (the simple ones, then the enumerations), types by class, relation groups.
        let string = |text: &str| Residue::String(Spanned::derived(text.to_owned()));
        let number = |lexeme: &str| Residue::Number(Spanned::derived(lexeme.to_owned()));
        let mut residue = vec![member(
            "header",
            Residue::Map(vec![
                member(
                    "identifier",
                    Residue::Identifier(Spanned::derived("header".to_owned())),
                ),
                member("creation-time", deriver.time()),
                member("req-if-tool-id", string("regen")),
                member("req-if-version", string("1.0")),
                member("source-tool-id", string(tool)),
                member("title", string(title)),
            ]),
        )];
        let mut datatypes = Vec::new();
        for datatype in std::mem::take(&mut deriver.simple)
            .into_iter()
            .chain(std::mem::take(&mut deriver.enumerations))
        {
            deriver.derived(datatype.identifier.clone())?;
            let mut fields = vec![member("kind", string(datatype.kind)), deriver.stamped()];
            fields.extend(
                datatype
                    .bounds
                    .iter()
                    .map(|(bound, lexeme)| member(bound, number(lexeme))),
            );
            if !datatype.values.is_empty() {
                let field = datatype
                    .identifier
                    .strip_prefix("dt.enum.")
                    .unwrap_or(&datatype.identifier)
                    .to_owned();
                let mut values = Vec::with_capacity(datatype.values.len());
                for (position, value) in datatype.values.iter().enumerate() {
                    let mut entry = deriver.identified(format!("ev.{field}.{position}"))?;
                    entry.extend([
                        member("key", number(&position.to_string())),
                        member("other-content", string("")),
                    ]);
                    values.push(member(value, Residue::Map(entry)));
                }
                fields.push(member("values", Residue::Map(values)));
            }
            datatypes.push(member(&datatype.identifier, Residue::Map(fields)));
        }
        if !datatypes.is_empty() {
            residue.push(member("datatypes", Residue::Map(datatypes)));
        }
        let mut classes = Vec::new();
        let mut objects = Vec::new();
        for object in std::mem::take(&mut deriver.types) {
            let mut fields = deriver.identified(format!("ot.{}", part(&object.name)))?;
            let mut definitions = Vec::with_capacity(object.definitions.len());
            for definition in &object.definitions {
                let mut entry = vec![member("kind", string(definition.kind))];
                entry.extend(deriver.identified(format!(
                    "ad.{}.{}",
                    part(&object.name),
                    part(&definition.name)
                ))?);
                entry.push(member("datatype", string(&definition.datatype)));
                if let Some(multi) = definition.multi {
                    entry.push(member(
                        "multi-valued",
                        Residue::Boolean(Spanned::derived(multi)),
                    ));
                }
                definitions.push(member(&definition.name, Residue::Map(entry)));
            }
            if !definitions.is_empty() {
                fields.push(member("attributes", Residue::Map(definitions)));
            }
            objects.push(member(&object.name, Residue::Map(fields)));
        }
        if !objects.is_empty() {
            classes.push(member("spec-object", Residue::Map(objects)));
        }
        let mut relations = Vec::new();
        for name in &relation_types {
            relations.push(member(
                name,
                Residue::Map(deriver.identified(format!("rt.{}", part(name)))?),
            ));
        }
        if !relations.is_empty() {
            classes.push(member("spec-relation", Residue::Map(relations)));
        }
        if specifications {
            classes.push(member(
                "specification",
                Residue::Map(vec![member(
                    "specification",
                    Residue::Map(deriver.identified("st.specification".to_owned())?),
                )]),
            ));
        }
        if !groups.is_empty() {
            classes.push(member(
                "relation-group",
                Residue::Map(vec![member(
                    "group",
                    Residue::Map(deriver.identified("gt.group".to_owned())?),
                )]),
            ));
        }
        if !classes.is_empty() {
            residue.push(member("types", Residue::Map(classes)));
        }
        let mut grouped = Vec::with_capacity(groups.len());
        for ((from, to), relations) in groups {
            let (source, target) = (
                out.documents[from]
                    .id
                    .as_ref()
                    .map_or("", |id| id.value.as_str())
                    .to_owned(),
                out.documents[to]
                    .id
                    .as_ref()
                    .map_or("", |id| id.value.as_str())
                    .to_owned(),
            );
            let identifier = deriver.derived(format!("rg.{source}.{target}"))?;
            grouped.push(member(
                &identifier,
                Residue::Map(vec![
                    deriver.stamped(),
                    member("type", string("group")),
                    member("source", string(&source)),
                    member("target", string(&target)),
                    member(
                        "relations",
                        Residue::List(relations.iter().map(|relation| string(relation)).collect()),
                    ),
                ]),
            ));
        }
        if !grouped.is_empty() {
            residue.push(member("relation-groups", Residue::Map(grouped)));
        }
        out.residue = residue;
        Ok(out)
    }
}
