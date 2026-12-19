// SPDX-License-Identifier: Apache-2.0
//! Writing: a view into the profile's canonical spelling. A pure function of the view and the two
//! attribute names of [`Options`]: no clock, no random value, no environment.
//!
//! The view is first held to everything the reader would refuse, so nothing is written for a view the
//! profile cannot spell: its residue has the members of `read.rs` and no other, every identifier is an
//! NCName given once, every name and reference has its element, and every value is of the kind of its
//! definition. Bounds are not held: the reader carries a value outside them, and so does the writer. A view read from JSON holds strings where the profile keeps dates,
//! enumeration values and identifiers apart; the definitions say which is which, and the value is
//! restored from them.
//!
//! Canonical spelling. `<?xml version="1.0" encoding="UTF-8"?>`, LF, no BOM. The root declares the
//! ReqIF namespace as default and `xmlns:xhtml`, and `xmlns:xsi` where it carries `xsi:schemaLocation`.
//! Two spaces a level; every element on a line of its own, an element that holds one value with it;
//! XHTML inline inside `THE-VALUE` with no white space added; a tool extension inline as carried.
//! Attributes `IDENTIFIER`, `LONG-NAME`, `DESC`, `LAST-CHANGE`, then the rest by name. Children in the
//! order of the schema, read from its table. An element without content is `<X/>`, and a wrapper
//! without content is not written. Spec types by class in the order of the view; relations by type,
//! then source, in the order each first occurs, as the view's link tree has them. The values of an
//! element in the order of the view, the title and the text placed where the type's definitions
//! order them among the attributes.
use super::schema::{self, Class, Kind, lexical};
use super::{Options, xhtml};
use crate::requirements::view::{
    Content, Member, Node as Outline, Residue, Spanned, Text, TextNode, Title, Value, View,
};
use crate::source::{check_cancel, unsupported};
use crate::xml::{self, is_ncname};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// The refusals of one conversion into ReqIF.
pub(crate) struct Codes {
    /// The view is not a ReqIF view: a member it does not have, or a required one missing.
    pub shape: &'static str,
    /// A value that is not of its datatype.
    pub value: &'static str,
    /// An identifier given twice or no NCName.
    pub identifier: &'static str,
    /// A name or reference without its element.
    pub reference: &'static str,
    pub null: &'static str,
}
pub(crate) const VIEW: Codes = Codes {
    shape: "view_reqif_shape",
    value: "view_reqif_value",
    identifier: "view_reqif_identifier",
    reference: "view_reqif_reference",
    null: "view_reqif_null",
};
pub(crate) const JSON: Codes = Codes {
    shape: "json_reqif_shape",
    value: "json_reqif_value",
    identifier: "json_reqif_identifier",
    reference: "json_reqif_reference",
    null: "json_reqif_null",
};
type Span = Option<Range<usize>>;
fn start(span: &Span) -> usize {
    span.as_ref().map_or(0, |span| span.start)
}
impl Codes {
    /// Every refusal of a conversion is `unsupported`: the source is valid in its own format, and this target cannot spell it.
    fn shape(&self, message: impl Into<String>, span: &Span) -> Error {
        unsupported(self.shape, message, start(span))
    }
    fn value(&self, message: impl Into<String>, span: &Span) -> Error {
        unsupported(self.value, message, start(span))
    }
    fn identifier(&self, message: impl Into<String>, span: &Span) -> Error {
        unsupported(self.identifier, message, start(span))
    }
    fn reference(&self, message: impl Into<String>, span: &Span) -> Error {
        unsupported(self.reference, message, start(span))
    }
    fn null(&self, span: &Span) -> Error {
        unsupported(
            self.null,
            "ReqIF has no null: a value that is absent has no member",
            start(span),
        )
    }
    /// A string XML can hold.
    fn text<'v>(&self, text: &'v Spanned<String>) -> Result<&'v str> {
        match xml::first_illegal(&text.value) {
            Some(at) => Err(self.value(
                format!("a character XML cannot hold, {at} bytes into a string"),
                &text.span,
            )),
            None => Ok(&text.value),
        }
    }
    fn stamp<'v>(&self, text: &'v Spanned<String>) -> Result<&'v str> {
        if lexical::date_time(&text.value) && lexical::trim(&text.value) == text.value {
            Ok(&text.value)
        } else {
            Err(self.value(format!("{:?} is no xsd:dateTime", text.value), &text.span))
        }
    }
}
/// The members of one map of the residue, each taken once; what is left over is not of the profile.
struct Fields<'v, 'c> {
    codes: &'c Codes,
    what: &'static str,
    members: &'v [Member],
    taken: Vec<bool>,
}
impl<'v, 'c> Fields<'v, 'c> {
    fn new(codes: &'c Codes, what: &'static str, members: &'v [Member]) -> Result<Self> {
        let mut seen = BTreeSet::new();
        if let Some(twice) = members
            .iter()
            .find(|member| !seen.insert(member.name.value.as_str()))
        {
            return Err(codes.shape(
                format!("{what} holds {} twice", twice.name.value),
                &twice.name.span,
            ));
        }
        Ok(Self {
            codes,
            what,
            members,
            taken: vec![false; members.len()],
        })
    }
    fn of(codes: &'c Codes, what: &'static str, residue: &'v Residue, span: &Span) -> Result<Self> {
        match residue {
            Residue::Map(members) => Self::new(codes, what, members),
            Residue::Null(at) => Err(codes.null(at)),
            _ => Err(codes.shape(format!("{what} is a map"), span)),
        }
    }
    fn get(&mut self, name: &str) -> Option<&'v Member> {
        let at = self
            .members
            .iter()
            .position(|member| member.name.value == name)?;
        self.taken[at] = true;
        Some(&self.members[at])
    }
    fn text(&mut self, name: &str) -> Result<Option<&'v Spanned<String>>> {
        match self.get(name) {
            None => Ok(None),
            Some(Member {
                value:
                    Residue::String(text)
                    | Residue::Identifier(text)
                    | Residue::Time(text)
                    | Residue::Opaque(text),
                ..
            }) => self.codes.text(text).map(|_| Some(text)),
            Some(Member {
                value: Residue::Null(at),
                ..
            }) => Err(self.codes.null(at)),
            Some(member) => Err(self.codes.shape(
                format!("{} of {} is a string", name, self.what),
                &member.name.span,
            )),
        }
    }
    fn need(&mut self, name: &str) -> Result<&'v Spanned<String>> {
        self.text(name)?.ok_or_else(|| {
            self.codes.shape(
                format!("{} has no {name}", self.what),
                &self
                    .members
                    .first()
                    .and_then(|member| member.name.span.clone()),
            )
        })
    }
    fn stamp(&mut self) -> Result<&'v str> {
        let stamp = self.need("last-change")?;
        self.codes.stamp(stamp)
    }
    fn boolean(&mut self, name: &str) -> Result<Option<bool>> {
        match self.get(name) {
            None => Ok(None),
            Some(Member {
                value: Residue::Boolean(value),
                ..
            }) => Ok(Some(value.value)),
            Some(Member {
                value: Residue::Null(at),
                ..
            }) => Err(self.codes.null(at)),
            Some(member) => Err(self.codes.value(
                format!("{} of {} is a boolean", name, self.what),
                &member.name.span,
            )),
        }
    }
    /// A number of the residue in the profile's spelling: an integer, or a double where `double`.
    fn number(&mut self, name: &str, double: bool) -> Result<String> {
        match self.get(name) {
            None => Err(self
                .codes
                .shape(format!("{} has no {name}", self.what), &None)),
            Some(Member {
                value: Residue::Number(lexeme),
                ..
            }) => {
                let spelled = if double {
                    lexical::double(&lexeme.value)
                } else {
                    lexical::integer(&lexeme.value)
                };
                spelled
                    .filter(|spelled| *spelled == lexeme.value)
                    .ok_or_else(|| {
                        self.codes.value(
                            format!(
                                "{} of {} is {} in the profile's spelling, not {}",
                                name,
                                self.what,
                                if double {
                                    "an xsd:double"
                                } else {
                                    "an xsd:integer"
                                },
                                lexeme.value
                            ),
                            &lexeme.span,
                        )
                    })
            }
            Some(Member {
                value: Residue::Null(at),
                ..
            }) => Err(self.codes.null(at)),
            Some(member) => Err(self.codes.value(
                format!("{} of {} is a number", name, self.what),
                &member.name.span,
            )),
        }
    }
    fn map(&mut self, name: &str) -> Result<&'v [Member]> {
        match self.get(name) {
            None => Ok(&[]),
            Some(Member {
                value: Residue::Map(members),
                name: key,
            }) => {
                if members.is_empty() {
                    Err(self.codes.shape(
                        format!(
                            "{name} of {} is empty: a member without content is absent",
                            self.what
                        ),
                        &key.span,
                    ))
                } else {
                    Ok(members)
                }
            }
            Some(Member {
                value: Residue::Null(at),
                ..
            }) => Err(self.codes.null(at)),
            Some(member) => Err(self.codes.shape(
                format!("{} of {} is a map", name, self.what),
                &member.name.span,
            )),
        }
    }
    fn list(&mut self, name: &str) -> Result<&'v [Residue]> {
        match self.get(name) {
            None => Ok(&[]),
            Some(Member {
                value: Residue::List(values),
                name: key,
            }) => {
                if values.is_empty() {
                    Err(self.codes.shape(
                        format!(
                            "{name} of {} is empty: a member without content is absent",
                            self.what
                        ),
                        &key.span,
                    ))
                } else {
                    Ok(values)
                }
            }
            Some(Member {
                value: Residue::Null(at),
                ..
            }) => Err(self.codes.null(at)),
            Some(member) => Err(self.codes.shape(
                format!("{} of {} is a list", name, self.what),
                &member.name.span,
            )),
        }
    }
    fn done(self) -> Result<()> {
        match self.taken.iter().position(|taken| !taken) {
            Some(at) => Err(self.codes.shape(
                format!(
                    "{} holds no member {}",
                    self.what, self.members[at].name.value
                ),
                &self.members[at].name.span,
            )),
            None => Ok(()),
        }
    }
}
/// What every identifiable element states beside its identifier.
struct Common<'v> {
    last_change: &'v str,
    long_name: Option<&'v str>,
    description: Option<&'v str>,
    alternative: Option<&'v str>,
}
impl<'v> Common<'v> {
    fn of(fields: &mut Fields<'v, '_>, long_name: bool) -> Result<Self> {
        let codes = fields.codes;
        let optional =
            |text: Option<&'v Spanned<String>>| text.map(|text| codes.text(text)).transpose();
        Ok(Self {
            last_change: fields.stamp()?,
            long_name: if long_name {
                optional(fields.text("long-name")?)?
            } else {
                None
            },
            description: optional(fields.text("desc")?)?,
            alternative: optional(fields.text("alternative-id")?)?,
        })
    }
}
struct Enumerated<'v> {
    /// The key of the view: the name, or the identifier where the entry is keyed by it.
    name: &'v str,
    /// The `LONG-NAME` to write, where the document states one.
    long_name: Option<&'v str>,
    identifier: &'v str,
    common: Common<'v>,
    key: String,
    other: &'v str,
}
struct Datatype<'v> {
    identifier: &'v str,
    kind: Kind,
    common: Common<'v>,
    /// The attributes of the kind, by name: `MAX-LENGTH`, or `MAX` and `MIN`, with `ACCURACY` for a real.
    bounds: Vec<(&'static str, String)>,
    values: Vec<Enumerated<'v>>,
}
/// One attribute value, ready to be spelled.
enum Body {
    /// `THE-VALUE` of a boolean, date, integer, real or string.
    Simple(String),
    /// The identifiers of the enumeration values.
    Enumeration(Vec<String>),
    Xhtml {
        value: Text,
        simplified: Option<bool>,
        original: Option<Text>,
    },
    /// A value that cannot be typed: its element as the unit spells it.
    Unit(String),
}
struct Written {
    kind: Kind,
    /// The identifier of the definition.
    definition: String,
    body: Body,
}
struct Definition<'v> {
    name: &'v str,
    long_name: Option<&'v str>,
    /// Keyed by its identifier: it has no name the text or the title of an item could be recognised by.
    flagged: bool,
    identifier: &'v str,
    kind: Kind,
    common: Common<'v>,
    /// The datatype, where the document holds it, and the identifier the definition's reference names.
    datatype: Option<usize>,
    datatype_id: &'v str,
    editable: Option<bool>,
    multi: Option<bool>,
    default: Option<Written>,
}
struct SpecType<'v> {
    class: Class,
    name: &'v str,
    long_name: Option<&'v str>,
    identifier: &'v str,
    common: Common<'v>,
    definitions: Vec<Definition<'v>>,
}
struct Object<'v> {
    identifier: &'v str,
    common: Common<'v>,
    spec_type: &'v str,
    values: Vec<Written>,
}
struct Relation<'v> {
    identifier: &'v str,
    common: Common<'v>,
    spec_type: &'v str,
    source: &'v Spanned<String>,
    target: &'v Spanned<String>,
    values: Vec<Written>,
}
struct Hierarchy<'v> {
    identifier: &'v str,
    common: Common<'v>,
    editable: Option<bool>,
    internal: Option<bool>,
    /// The definitions a user may edit: kind and identifier.
    attributes: Vec<(Kind, &'v str)>,
    object: &'v str,
    children: Vec<Hierarchy<'v>>,
}
struct Specified<'v> {
    identifier: &'v str,
    common: Common<'v>,
    spec_type: &'v str,
    values: Vec<Written>,
    children: Vec<Hierarchy<'v>>,
}
struct Group<'v> {
    identifier: &'v str,
    common: Common<'v>,
    spec_type: &'v str,
    source: &'v Spanned<String>,
    target: &'v Spanned<String>,
    relations: Vec<&'v str>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Object,
    Relation,
    Specification,
    Other,
}
struct Builder<'v, 'c> {
    codes: &'c Codes,
    options: &'c Options,
    cancel: &'c dyn Cancellation,
    identifiers: BTreeMap<&'v str, Target>,
    datatypes: Vec<Datatype<'v>>,
    types: Vec<SpecType<'v>>,
    /// `unresolved` of the view: each identifier a reference names that the document does not hold, with that reference element.
    unresolved: BTreeMap<&'v str, (&'v str, Span)>,
    /// How often each of them is named.
    used: RefCell<BTreeMap<&'v str, usize>>,
    /// The types the document does not hold: what an item, a link, a document or a group whose type is unresolved has.
    absent_types: Vec<SpecType<'v>>,
    /// The references inside units: reference element and identifier, resolved once every identifier is known.
    inside: RefCell<Vec<(String, String, Span)>>,
}
/// A text of the residue back as text nodes.
fn text_of(codes: &Codes, values: &[Residue], depth: u64) -> Result<Text> {
    if depth > xml::MAX_DEPTH {
        return Err(crate::source::exceeded(
            "depth",
            "XHTML depth",
            depth,
            xml::MAX_DEPTH,
            regen_core::Quantity::Levels,
        ));
    }
    values
        .iter()
        .map(|value| {
            Ok(match value {
                Residue::String(run) => TextNode::Run(run.clone()),
                Residue::Map(members) => {
                    let (mut tag, mut attributes, mut children) = (None, Vec::new(), Vec::new());
                    for member in members {
                        match (member.name.value.as_str(), &member.value) {
                            ("e", Residue::String(name)) => tag = Some(name.clone()),
                            ("c", Residue::List(nodes)) if !nodes.is_empty() => {
                                children = text_of(codes, nodes, depth + 1)?
                            }
                            ("e" | "c", _) => {
                                return Err(codes.shape(
                                    "a text construct names itself in e and holds its content in c",
                                    &member.name.span,
                                ));
                            }
                            (_, Residue::String(value)) => {
                                attributes.push((member.name.clone(), value.clone()))
                            }
                            (_, Residue::Null(at)) => return Err(codes.null(at)),
                            _ => {
                                return Err(
                                    codes.shape("a text attribute is a string", &member.name.span)
                                );
                            }
                        }
                    }
                    TextNode::Element {
                        tag: tag.ok_or_else(|| {
                            codes.shape(
                                "a text construct names itself in e",
                                &members.first().and_then(|member| member.name.span.clone()),
                            )
                        })?,
                        attributes,
                        children,
                        span: None,
                    }
                }
                Residue::Null(at) => return Err(codes.null(at)),
                _ => return Err(codes.shape("a text node is a string or a map", &None)),
            })
        })
        .collect()
}
impl<'v, 'c> Builder<'v, 'c> {
    fn register(&mut self, identifier: &'v Spanned<String>, target: Target) -> Result<&'v str> {
        if !is_ncname(&identifier.value) {
            return Err(self.codes.identifier(
                format!("the identifier {:?} is no NCName", identifier.value),
                &identifier.span,
            ));
        }
        if self.identifiers.insert(&identifier.value, target).is_some() {
            return Err(self.codes.identifier(
                format!("the identifier {} is given twice", identifier.value),
                &identifier.span,
            ));
        }
        Ok(&identifier.value)
    }
    /// Whether `identifier` is unresolved and named by a `reference` element; counts the use.
    fn missing(&self, identifier: &str, reference: &str) -> bool {
        let Some((key, (stated, _))) = self.unresolved.get_key_value(identifier) else {
            return false;
        };
        if *stated != reference {
            return false;
        }
        *self.used.borrow_mut().entry(*key).or_insert(0) += 1;
        true
    }
    /// The kind of an unresolved attribute definition, where `identifier` is one.
    fn missing_definition(&self, identifier: &str) -> Option<Kind> {
        let reference = self.unresolved.get(identifier)?.0;
        let kind = reference
            .strip_prefix("ATTRIBUTE-DEFINITION-")
            .and_then(|rest| rest.strip_suffix("-REF"))
            .and_then(Kind::of_tag)?;
        self.missing(identifier, reference).then_some(kind)
    }
    /// A value carried as one unit: one `ATTRIBUTE-VALUE-…` of `kind`, in canonical spelling, whose definition reference
    /// names `definition`. The references inside it are resolved when every identifier is known.
    fn unit(&self, kind: Kind, definition: &str, unit: &Spanned<String>) -> Result<Written> {
        let bad = |why: &str| {
            self.codes.value(
                format!("a value carried as a unit is not written: {why}"),
                &unit.span,
            )
        };
        let wrapped = format!(
            "<REQ-IF-TOOL-EXTENSION xmlns=\"{}\" xmlns:xhtml=\"{}\">{}</REQ-IF-TOOL-EXTENSION>",
            schema::REQIF_NAMESPACE,
            schema::XHTML_NAMESPACE,
            unit.value
        );
        let limits = Limits::bounded();
        let parsed =
            xml::Document::parse(wrapped.as_bytes(), &limits, self.cancel).map_err(|error| {
                if error.disposition == regen_core::contracts::Disposition::InvalidInput {
                    bad(error.code)
                } else {
                    error
                }
            })?;
        let reqif = parsed.namespace(schema::REQIF_NAMESPACE).unwrap_or(0);
        let [xml::Child::Element(element)] = parsed.element(parsed.root()).children.as_slice()
        else {
            return Err(bad("it is not one element"));
        };
        let name = format!("ATTRIBUTE-VALUE-{}", kind.tag());
        if parsed.element(*element).namespace != reqif || parsed.element(*element).local != name {
            return Err(bad(&format!("it is no {name}")));
        }
        let mut again = xml::Writer::new(unit.value.len() as u64 * 4);
        parsed.canonical(*element, &super::ASSUMED, &mut again)?;
        if again.finish() != unit.value.as_bytes() {
            return Err(bad("it is not in canonical spelling"));
        }
        // Every reference it holds, the definition's first among them.
        let (mut pending, mut named) = (vec![*element], None);
        while let Some(index) = pending.pop() {
            for child in &parsed.element(index).children {
                let xml::Child::Element(child) = child else {
                    continue;
                };
                let found = parsed.element(*child);
                if found.namespace != reqif {
                    continue;
                }
                if !found.local.ends_with("-REF") {
                    pending.push(*child);
                    continue;
                }
                let text = found
                    .children
                    .iter()
                    .find_map(|child| match child {
                        xml::Child::Text(text) => {
                            Some(lexical::trim(&parsed.text(*text).value).to_owned())
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                if parsed.element(index).local == "DEFINITION" {
                    named = Some(text.clone());
                }
                self.inside
                    .borrow_mut()
                    .push((found.local.to_owned(), text, unit.span.clone()));
            }
        }
        if named.as_deref() != Some(definition) {
            return Err(bad(&format!(
                "its definition reference does not name {definition}"
            )));
        }
        Ok(Written {
            kind,
            definition: definition.to_owned(),
            body: Body::Unit(unit.value.clone()),
        })
    }
    fn name(
        &self,
        name: &'v Spanned<String>,
        taken: &mut BTreeSet<&'v str>,
        among: &str,
    ) -> Result<&'v str> {
        let text = self.codes.text(name)?;
        if text.is_empty() {
            return Err(self.codes.shape(
                format!("an element of {among} has an empty name"),
                &name.span,
            ));
        }
        if !taken.insert(text) {
            return Err(self.codes.shape(
                format!("the name {text:?} names two elements of {among}"),
                &name.span,
            ));
        }
        Ok(text)
    }
    /// The keys of one scope are the reader's: an entry, given as its identifier, the name it states and whether it is
    /// keyed by its identifier, is keyed by its name exactly where the name can serve.
    fn scope(
        &self,
        entries: &[(&'v str, Option<&'v str>, bool)],
        among: &str,
        span: &Span,
    ) -> Result<()> {
        let usable = super::read::by_name(
            &entries
                .iter()
                .map(|(identifier, name, _)| (*identifier, *name))
                .collect::<Vec<_>>(),
            &|name| self.unresolved.contains_key(name),
        );
        match entries.iter().zip(usable).find(|((_, _, flagged), usable)| flagged == usable) {
            Some(((identifier, _, true), _)) => Err(self.codes.shape(format!("{identifier} of {among} is keyed by its identifier although its name can serve"), span)),
            Some(((identifier, _, false), _)) => Err(self.codes.shape(format!("{identifier} of {among} is keyed by a name another element states or has as its identifier"), span)),
            None => Ok(()),
        }
    }
    /// The identifier and the stated name of an entry of the view, and whether it is keyed by its identifier and not by its name.
    fn keyed(
        &mut self,
        key: &'v Spanned<String>,
        fields: &mut Fields<'v, '_>,
    ) -> Result<(&'v str, Option<&'v str>, bool)> {
        let identifier = fields.need("identifier")?;
        let (flag, stated) = (fields.text("keyed-by")?, fields.text("long-name")?);
        let name = match flag {
            None if stated.is_some() => {
                return Err(self
                    .codes
                    .shape("an entry keyed by its name states no other name", &key.span));
            }
            None => Some(self.codes.text(key)?),
            Some(flag) if flag.value == "identifier" && identifier.value == key.value => {
                stated.map(|stated| self.codes.text(stated)).transpose()?
            }
            Some(flag) => {
                return Err(self.codes.shape(
                    "keyed-by is identifier, on an entry whose key is its identifier",
                    &flag.span,
                ));
            }
        };
        Ok((
            self.register(identifier, Target::Other)?,
            name,
            flag.is_some(),
        ))
    }
    fn xhtml(&self, value: &Text, span: &Span) -> Result<()> {
        xhtml::check(value, &|message, at| {
            self.codes
                .value(message, &at.cloned().or_else(|| span.clone()))
        })
    }
    /// One run in one `div`: the XHTML the profile reads as a plain value.
    fn plain(&self, run: &Spanned<String>) -> Result<Text> {
        // An empty run is not written: the reader would return a `div` without content, another value.
        if run.value.is_empty() {
            return Err(self.codes.value(
                "a plain XHTML value holds text: an empty div is written as a text",
                &run.span,
            ));
        }
        let value = vec![TextNode::Element {
            tag: Spanned::derived("div".to_owned()),
            attributes: Vec::new(),
            children: vec![TextNode::Run(run.clone())],
            span: run.span.clone(),
        }];
        self.xhtml(&value, &run.span)?;
        Ok(value)
    }
    fn string(&self, value: &Spanned<String>) -> Result<Body> {
        Ok(Body::Simple(self.codes.text(value)?.to_owned()))
    }
    fn number(&self, kind: Kind, value: &Spanned<String>) -> Result<Body> {
        let (lexeme, name) = if kind == Kind::Integer {
            (lexical::integer(&value.value), "xsd:integer")
        } else {
            (lexical::double(&value.value), "xsd:double")
        };
        lexeme
            .filter(|lexeme| *lexeme == value.value)
            .map(Body::Simple)
            .ok_or_else(|| {
                self.codes.value(
                    format!("{} is no {name} in the profile's spelling", value.value),
                    &value.span,
                )
            })
    }
    fn date(&self, value: &Spanned<String>) -> Result<Body> {
        self.codes
            .stamp(value)
            .map(|stamp| Body::Simple(stamp.to_owned()))
    }
    fn enumeration(
        &self,
        datatype: Option<&Datatype<'v>>,
        names: &[&Spanned<String>],
    ) -> Result<Body> {
        let Some(datatype) = datatype else {
            return Err(self.codes.reference("the datatype of the definition is not in the document: a value of it is carried as a unit", &names.first().and_then(|name| name.span.clone())));
        };
        let mut identifiers: Vec<String> = Vec::new();
        for name in names {
            let Some(value) = datatype
                .values
                .iter()
                .find(|value| value.name == name.value)
            else {
                return Err(self.codes.reference(
                    format!(
                        "{:?} is no value of the enumeration {}",
                        name.value, datatype.identifier
                    ),
                    &name.span,
                ));
            };
            identifiers.push(value.identifier.to_owned());
        }
        Ok(Body::Enumeration(identifiers))
    }
    /// A value of the view under its definition.
    fn value(&self, definition: &Definition<'v>, value: &'v Value) -> Result<Written> {
        let datatype = definition.datatype.map(|index| &self.datatypes[index]);
        let unfit = |span: &Span| {
            self.codes.value(
                format!(
                    "the value of {} is not of kind {}",
                    definition.name,
                    definition.kind.word()
                ),
                span,
            )
        };
        let body = match (definition.kind, value) {
            (_, Value::Null(at)) => return Err(self.codes.null(at)),
            (Kind::String, Value::String(text)) => self.string(text)?,
            (Kind::Integer, Value::Integer(lexeme))
            | (Kind::Real, Value::Real(lexeme) | Value::Integer(lexeme)) => {
                self.number(definition.kind, lexeme)?
            }
            (Kind::Boolean, Value::Boolean(flag)) => {
                Body::Simple(if flag.value { "true" } else { "false" }.to_owned())
            }
            (Kind::Date, Value::Date(stamp) | Value::String(stamp)) => self.date(stamp)?,
            // A single-valued enumeration holds its one value as a name; a multi-valued one a list of names, and so does a
            // single-valued one that states none or, against 10.8.15, more than one.
            (Kind::Enumeration, Value::Enum(name) | Value::String(name))
                if definition.multi != Some(true) =>
            {
                self.enumeration(datatype, &[name])?
            }
            (Kind::Enumeration, Value::EnumSet(names) | Value::List(names))
                if definition.multi == Some(true) || names.len() != 1 =>
            {
                self.enumeration(datatype, &names.iter().collect::<Vec<_>>())?
            }
            (Kind::Xhtml, Value::Plain(run) | Value::String(run)) => Body::Xhtml {
                value: self.plain(run)?,
                simplified: None,
                original: None,
            },
            (Kind::Xhtml, Value::Text(text)) => {
                self.xhtml(text, &None)?;
                Body::Xhtml {
                    value: text.clone(),
                    simplified: None,
                    original: None,
                }
            }
            (
                _,
                Value::String(text)
                | Value::Plain(text)
                | Value::Integer(text)
                | Value::Real(text)
                | Value::Date(text)
                | Value::Enum(text),
            ) => return Err(unfit(&text.span)),
            (_, Value::Boolean(flag)) => return Err(unfit(&flag.span)),
            (_, Value::EnumSet(names) | Value::List(names)) => {
                return Err(unfit(&names.first().and_then(|name| name.span.clone())));
            }
            (_, Value::Text(_)) => return Err(unfit(&None)),
        };
        Ok(Written {
            kind: definition.kind,
            definition: definition.identifier.to_owned(),
            body,
        })
    }
    /// A value of the residue under its definition: a default, or a value of a relation or a specification.
    fn kept(&self, definition: &Definition<'v>, member: &'v Member) -> Result<Written> {
        let datatype = definition.datatype.map(|index| &self.datatypes[index]);
        let unfit = || {
            self.codes.value(
                format!(
                    "the value of {} is not of kind {}",
                    definition.name,
                    definition.kind.word()
                ),
                &member.name.span,
            )
        };
        let body = match (definition.kind, &member.value) {
            (_, Residue::Null(at)) => return Err(self.codes.null(at)),
            // A unit: opaque as read, a string as JSON returns it. Only an enumeration value of a definition the document holds is one.
            (_, Residue::Opaque(unit)) | (Kind::Enumeration, Residue::String(unit)) => {
                return self.unit(definition.kind, definition.identifier, unit);
            }
            (Kind::String, Residue::String(text)) => self.string(text)?,
            (Kind::Integer | Kind::Real, Residue::Number(lexeme)) => {
                self.number(definition.kind, lexeme)?
            }
            (Kind::Boolean, Residue::Boolean(flag)) => {
                Body::Simple(if flag.value { "true" } else { "false" }.to_owned())
            }
            (Kind::Date, Residue::Time(stamp) | Residue::String(stamp)) => self.date(stamp)?,
            (Kind::Enumeration, Residue::List(values)) => {
                let names = values
                    .iter()
                    .map(|value| match value {
                        Residue::String(name) => Ok(name),
                        Residue::Null(at) => Err(self.codes.null(at)),
                        _ => Err(unfit()),
                    })
                    .collect::<Result<Vec<_>>>()?;
                self.enumeration(datatype, &names)?
            }
            (Kind::Xhtml, Residue::Map(members)) => {
                let mut fields = Fields::new(self.codes, "an XHTML value", members)?;
                let value = match fields.get("value") {
                    Some(Member {
                        value: Residue::List(nodes),
                        ..
                    }) => text_of(self.codes, nodes, 0)?,
                    _ => {
                        return Err(self.codes.shape(
                            "an XHTML value of the residue holds its text in value",
                            &member.name.span,
                        ));
                    }
                };
                self.xhtml(&value, &member.name.span)?;
                let (simplified, original) = self.beside(&mut fields)?;
                fields.done()?;
                Body::Xhtml {
                    value,
                    simplified,
                    original,
                }
            }
            _ => return Err(unfit()),
        };
        Ok(Written {
            kind: definition.kind,
            definition: definition.identifier.to_owned(),
            body,
        })
    }
    /// `is-simplified` and `original` of an XHTML value.
    fn beside(&self, fields: &mut Fields<'v, '_>) -> Result<(Option<bool>, Option<Text>)> {
        let simplified = fields.boolean("is-simplified")?;
        let original = match fields.get("original") {
            None => None,
            Some(Member {
                value: Residue::List(nodes),
                name,
            }) => {
                let original = text_of(self.codes, nodes, 0)?;
                self.xhtml(&original, &name.span)?;
                Some(original)
            }
            Some(member) => {
                return Err(self.codes.shape(
                    "the original of an XHTML value is a text",
                    &member.name.span,
                ));
            }
        };
        Ok((simplified, original))
    }
    fn datatypes(&mut self, members: &'v [Member]) -> Result<()> {
        for member in members {
            check_cancel(self.cancel)?;
            let identifier = self.register(&member.name, Target::Other)?;
            let mut fields =
                Fields::of(self.codes, "a datatype", &member.value, &member.name.span)?;
            let kind = fields.need("kind")?;
            let kind = Kind::of_word(&kind.value).ok_or_else(|| {
                self.codes.shape(
                    format!("{:?} is no kind of datatype", kind.value),
                    &kind.span,
                )
            })?;
            let common = Common::of(&mut fields, true)?;
            let bounds = match kind {
                Kind::String => vec![("MAX-LENGTH", fields.number("max-length", false)?)],
                Kind::Integer => {
                    let minimum = fields.number("min", false)?;
                    vec![("MAX", fields.number("max", false)?), ("MIN", minimum)]
                }
                Kind::Real => {
                    let (accuracy, minimum) = (
                        fields.number("accuracy", false)?,
                        fields.number("min", true)?,
                    );
                    vec![
                        ("ACCURACY", accuracy),
                        ("MAX", fields.number("max", true)?),
                        ("MIN", minimum),
                    ]
                }
                _ => Vec::new(),
            };
            let (mut values, mut taken, mut scope) = (Vec::new(), BTreeSet::new(), Vec::new());
            if kind == Kind::Enumeration {
                for value in fields.map("values")? {
                    let name = self.name(&value.name, &mut taken, "one enumeration")?;
                    let mut one = Fields::of(
                        self.codes,
                        "an enumeration value",
                        &value.value,
                        &value.name.span,
                    )?;
                    let (identifier, long_name, flagged) = self.keyed(&value.name, &mut one)?;
                    scope.push((identifier, long_name, flagged));
                    let common = Common::of(&mut one, false)?;
                    let (key, other) = (
                        one.number("key", false)?,
                        self.codes.text(one.need("other-content")?)?,
                    );
                    one.done()?;
                    values.push(Enumerated {
                        name,
                        long_name,
                        identifier,
                        common,
                        key,
                        other,
                    });
                }
                self.scope(&scope, "one enumeration", &member.name.span)?;
            }
            fields.done()?;
            self.datatypes.push(Datatype {
                identifier,
                kind,
                common,
                bounds,
                values,
            });
        }
        Ok(())
    }
    fn types(&mut self, classes: &'v [Member]) -> Result<()> {
        let mut seen = BTreeSet::new();
        // The classes in the profile's order, whatever order the view lists them in.
        for class in Class::ALL {
            let Some(member) = classes
                .iter()
                .find(|member| member.name.value == class.word())
            else {
                continue;
            };
            seen.insert(class.word());
            let Residue::Map(members) = &member.value else {
                return Err(self.codes.shape(
                    "the spec types of a class are a map by name",
                    &member.name.span,
                ));
            };
            if members.is_empty() {
                return Err(self
                    .codes
                    .shape("a class without spec types is absent", &member.name.span));
            }
            let (mut taken, mut scope) = (BTreeSet::new(), Vec::new());
            for member in members {
                check_cancel(self.cancel)?;
                let name = self.name(&member.name, &mut taken, "one class of spec type")?;
                let mut fields =
                    Fields::of(self.codes, "a spec type", &member.value, &member.name.span)?;
                let (identifier, long_name, flagged) = self.keyed(&member.name, &mut fields)?;
                scope.push((identifier, long_name, flagged));
                let common = Common::of(&mut fields, false)?;
                let (mut definitions, mut names, mut defined) =
                    (Vec::new(), BTreeSet::new(), Vec::new());
                for attribute in fields.map("attributes")? {
                    let name = self.name(&attribute.name, &mut names, "one spec type")?;
                    let mut one = Fields::of(
                        self.codes,
                        "an attribute definition",
                        &attribute.value,
                        &attribute.name.span,
                    )?;
                    let kind = one.need("kind")?;
                    let kind = Kind::of_word(&kind.value).ok_or_else(|| {
                        self.codes.shape(
                            format!("{:?} is no kind of attribute", kind.value),
                            &kind.span,
                        )
                    })?;
                    let (identifier, stated, flagged) = self.keyed(&attribute.name, &mut one)?;
                    defined.push((identifier, stated, flagged));
                    let common = Common::of(&mut one, false)?;
                    let reference = one.need("datatype")?;
                    let datatype = match self.datatypes.iter().position(|datatype| {
                        datatype.identifier == reference.value && datatype.kind == kind
                    }) {
                        Some(index) => Some(index),
                        None if self.missing(
                            &reference.value,
                            &format!("DATATYPE-DEFINITION-{}-REF", kind.tag()),
                        ) =>
                        {
                            None
                        }
                        None => {
                            return Err(self.codes.reference(
                                format!(
                                    "{} names no datatype of kind {}",
                                    reference.value,
                                    kind.word()
                                ),
                                &reference.span,
                            ));
                        }
                    };
                    let (editable, multi) =
                        (one.boolean("is-editable")?, one.boolean("multi-valued")?);
                    if (kind == Kind::Enumeration) != multi.is_some() {
                        return Err(self.codes.shape(
                            "an enumeration definition, and no other, states multi-valued",
                            &attribute.name.span,
                        ));
                    }
                    let mut definition = Definition {
                        name,
                        long_name: stated,
                        flagged,
                        identifier,
                        kind,
                        common,
                        datatype,
                        datatype_id: &reference.value,
                        editable,
                        multi,
                        default: None,
                    };
                    if let Some(default) = one.get("default") {
                        definition.default = Some(self.kept(&definition, default)?);
                    }
                    one.done()?;
                    definitions.push(definition);
                }
                self.scope(&defined, "one spec type", &member.name.span)?;
                fields.done()?;
                self.types.push(SpecType {
                    class,
                    name,
                    long_name,
                    identifier,
                    common,
                    definitions,
                });
            }
            self.scope(&scope, "one class of spec type", &member.name.span)?;
        }
        match classes
            .iter()
            .find(|member| !seen.contains(member.name.value.as_str()))
        {
            Some(unknown) => Err(self.codes.shape(
                format!("{:?} is no class of spec type", unknown.name.value),
                &unknown.name.span,
            )),
            None => Ok(()),
        }
    }
    fn spec_type(&self, class: Class, name: &Spanned<String>) -> Result<&SpecType<'v>> {
        if let Some(found) = self
            .types
            .iter()
            .find(|spec_type| spec_type.class == class && spec_type.name == name.value)
        {
            return Ok(found);
        }
        let missing = self
            .absent_types
            .iter()
            .find(|spec_type| spec_type.class == class && spec_type.name == name.value)
            .filter(|spec_type| {
                self.missing(spec_type.identifier, &format!("{}-REF", class.element()))
            });
        missing.ok_or_else(|| {
            self.codes.reference(
                format!("{:?} names no {} type", name.value, class.word()),
                &name.span,
            )
        })
    }
    fn definition<'t>(
        &self,
        spec_type: &'t SpecType<'v>,
        name: &Spanned<String>,
    ) -> Result<(usize, &'t Definition<'v>)> {
        spec_type
            .definitions
            .iter()
            .enumerate()
            .find(|(_, definition)| definition.name == name.value)
            .ok_or_else(|| {
                self.codes.reference(
                    format!(
                        "the type {} defines no attribute {:?}",
                        spec_type.name, name.value
                    ),
                    &name.span,
                )
            })
    }
    /// The values a relation or a specification keeps in its residue.
    /// A value whose definition the document does not hold is a unit under that identifier.
    fn kept_values(&self, spec_type: &SpecType<'v>, members: &'v [Member]) -> Result<Vec<Written>> {
        let mut seen = BTreeSet::new();
        members
            .iter()
            .map(|member| {
                if !seen.insert(member.name.value.as_str()) {
                    return Err(self.codes.shape(
                        format!("{} has two values", member.name.value),
                        &member.name.span,
                    ));
                }
                match (self.definition(spec_type, &member.name), &member.value) {
                    (Ok((_, definition)), _) => self.kept(definition, member),
                    (Err(error), Residue::Opaque(unit) | Residue::String(unit)) => {
                        match self.missing_definition(&member.name.value) {
                            Some(kind) => self.unit(kind, &member.name.value, unit),
                            None => Err(error),
                        }
                    }
                    (Err(error), _) => Err(error),
                }
            })
            .collect()
    }
    fn objects(&mut self, view: &'v View) -> Result<Vec<Object<'v>>> {
        let mut objects = Vec::new();
        for item in &view.items {
            check_cancel(self.cancel)?;
            let identifier = self.register(&item.id, Target::Object)?;
            let kind = item.kind.as_ref().ok_or_else(|| {
                self.codes
                    .shape(format!("the item {identifier} has no type"), &item.id.span)
            })?;
            let spec_type = self.spec_type(Class::Object, kind)?;
            let mut fields = Fields::new(self.codes, "an item's residue", &item.residue)?;
            let common = Common::of(&mut fields, true)?;
            // Each value with the place of its definition in the type; the title and the text are placed by it.
            let (mut values, mut placed): (Vec<Written>, Vec<(usize, Written)>) =
                (Vec::new(), Vec::new());
            let special = |name: &str, what: &str| {
                let name = Spanned {
                    value: name.to_owned(),
                    span: item.id.span.clone(),
                };
                self.definition(spec_type, &name)
                    .ok()
                    .filter(|(_, definition)| !definition.flagged)
                    .ok_or_else(|| {
                        self.codes.reference(
                            format!(
                                "the item {identifier} has a {what} and its type {} defines no {}",
                                spec_type.name, name.value
                            ),
                            &item.id.span,
                        )
                    })
            };
            if let Some(title) = &item.title {
                let (place, definition) = special(&self.options.title, "title")?;
                let body = match (definition.kind, title) {
                    (Kind::Xhtml, Title::Plain(run)) => Body::Xhtml {
                        value: self.plain(run)?,
                        simplified: None,
                        original: None,
                    },
                    (Kind::Xhtml, Title::Marked(text)) => {
                        self.xhtml(text, &item.id.span)?;
                        Body::Xhtml {
                            value: text.clone(),
                            simplified: None,
                            original: None,
                        }
                    }
                    (Kind::String, Title::Plain(text)) => self.string(text)?,
                    _ => {
                        return Err(self.codes.value(
                            format!(
                                "the title of {identifier} does not fit {} of kind {}",
                                definition.name,
                                definition.kind.word()
                            ),
                            &item.id.span,
                        ));
                    }
                };
                placed.push((
                    place,
                    Written {
                        kind: definition.kind,
                        definition: definition.identifier.to_owned(),
                        body,
                    },
                ));
            }
            if let Some(text) = &item.text {
                let (place, definition) = special(&self.options.text, "text")?;
                if definition.kind != Kind::Xhtml {
                    return Err(self.codes.value(
                        format!(
                            "the text of {identifier} does not fit {} of kind {}",
                            definition.name,
                            definition.kind.word()
                        ),
                        &item.id.span,
                    ));
                }
                self.xhtml(text, &item.id.span)?;
                placed.push((
                    place,
                    Written {
                        kind: Kind::Xhtml,
                        definition: definition.identifier.to_owned(),
                        body: Body::Xhtml {
                            value: text.clone(),
                            simplified: None,
                            original: None,
                        },
                    },
                ));
            }
            placed.sort_by_key(|(place, _)| *place);
            if let [(first, _), (second, _)] = placed.as_slice()
                && first == second
            {
                return Err(self.codes.shape(
                    format!("the title and the text of {identifier} are one attribute"),
                    &item.id.span,
                ));
            }
            let (mut placed, mut seen) = (placed.into_iter().peekable(), BTreeSet::new());
            for attribute in &item.attributes {
                let (place, definition) = self.definition(spec_type, &attribute.name)?;
                if !seen.insert(place) {
                    return Err(self.codes.shape(
                        format!("{identifier} has two values of {}", definition.name),
                        &attribute.name.span,
                    ));
                }
                // The reader takes these two for the text and the title: under attributes they would not return.
                let taken = !definition.flagged
                    && ((definition.name == self.options.text && definition.kind == Kind::Xhtml)
                        || (definition.name == self.options.title
                            && matches!(definition.kind, Kind::Xhtml | Kind::String)));
                if taken {
                    return Err(self.codes.shape(
                        format!(
                            "{} is the item's {} and no attribute",
                            definition.name,
                            if definition.name == self.options.text {
                                "text"
                            } else {
                                "title"
                            }
                        ),
                        &attribute.name.span,
                    ));
                }
                while placed.peek().is_some_and(|(before, _)| *before < place) {
                    values.extend(placed.next().map(|(_, written)| written));
                }
                values.push(self.value(definition, &attribute.value)?);
            }
            values.extend(placed.map(|(_, written)| written));
            // The values that cannot be typed, after the others: units only.
            let units = fields.map("values")?;
            if let Some(member) = units
                .iter()
                .find(|member| !matches!(member.value, Residue::Opaque(_) | Residue::String(_)))
            {
                return Err(self.codes.shape(
                    "the values an item keeps in its residue are units",
                    &member.name.span,
                ));
            }
            for written in self.kept_values(spec_type, units)? {
                if values
                    .iter()
                    .any(|other| other.definition == written.definition)
                {
                    return Err(self.codes.shape(
                        format!("{identifier} has two values of {}", written.definition),
                        &item.id.span,
                    ));
                }
                values.push(written);
            }
            for kept in fields.map("xhtml")? {
                let definition = self.definition(spec_type, &kept.name)?.1;
                let Some(Written {
                    body:
                        Body::Xhtml {
                            simplified,
                            original,
                            ..
                        },
                    ..
                }) = values
                    .iter_mut()
                    .find(|written| written.definition == definition.identifier)
                else {
                    return Err(self.codes.shape(
                        format!("{identifier} has no XHTML value of {}", definition.name),
                        &kept.name.span,
                    ));
                };
                let mut one = Fields::of(
                    self.codes,
                    "what an XHTML value keeps",
                    &kept.value,
                    &kept.name.span,
                )?;
                (*simplified, *original) = self.beside(&mut one)?;
                if simplified.is_none() && original.is_none() {
                    return Err(self.codes.shape(
                        "an XHTML value keeps is-simplified or original, or nothing",
                        &kept.name.span,
                    ));
                }
                one.done()?;
            }
            fields.done()?;
            objects.push(Object {
                identifier,
                common,
                spec_type: spec_type.identifier,
                values,
            });
        }
        Ok(objects)
    }
    fn relations(&mut self, view: &'v View) -> Result<Vec<Relation<'v>>> {
        // By type, then source, in the order each first occurs: the order of the view's link tree.
        let (mut order, mut types, mut sources, mut seen) = (
            Vec::new(),
            BTreeMap::new(),
            BTreeMap::new(),
            BTreeSet::new(),
        );
        for link in &view.links {
            check_cancel(self.cancel)?;
            let spec_type = self.spec_type(Class::Relation, &link.kind)?;
            if let Some(condition) = &link.condition {
                return Err(self
                    .codes
                    .shape("ReqIF has no link condition", &condition.span));
            }
            let (kind, source, target) = (
                link.kind.value.as_str(),
                link.source.value.as_str(),
                link.target.value.as_str(),
            );
            if !seen.insert((kind, source, target)) {
                return Err(self.codes.shape(
                    format!("two links read {source} {kind} {target}"),
                    &link.target.span,
                ));
            }
            self.codes.text(&link.source)?;
            self.codes.text(&link.target)?;
            let mut fields = Fields::new(self.codes, "a link's residue", &link.residue)?;
            let identifier = fields.need("identifier")?;
            let common = Common::of(&mut fields, true)?;
            let values = self.kept_values(spec_type, fields.map("values")?)?;
            fields.done()?;
            let (types_seen, sources_seen) = (types.len(), sources.len());
            let key = (
                *types.entry(kind).or_insert(types_seen),
                *sources.entry((kind, source)).or_insert(sources_seen),
                order.len(),
            );
            order.push((
                key,
                Relation {
                    identifier: &identifier.value,
                    common,
                    spec_type: spec_type.identifier,
                    source: &link.source,
                    target: &link.target,
                    values,
                },
                identifier,
            ));
        }
        order.sort_by_key(|(key, ..)| *key);
        let mut relations = Vec::new();
        for (_, relation, identifier) in order {
            self.register(identifier, Target::Relation)?;
            relations.push(relation);
        }
        Ok(relations)
    }
    fn hierarchy(
        &mut self,
        nodes: &'v [Outline],
        definitions: &BTreeMap<&'v str, Kind>,
        depth: u64,
    ) -> Result<Vec<Hierarchy<'v>>> {
        if depth > xml::MAX_DEPTH {
            return Err(crate::source::exceeded(
                "depth",
                "ReqIF hierarchy depth",
                depth,
                xml::MAX_DEPTH,
                regen_core::Quantity::Levels,
            ));
        }
        let mut hierarchy = Vec::new();
        for node in nodes {
            check_cancel(self.cancel)?;
            let Content::Item(object) = &node.content else {
                return Err(self.codes.shape("a ReqIF outline holds items only", &None));
            };
            if self.identifiers.get(object.value.as_str()) != Some(&Target::Object)
                && !self.missing(&object.value, "SPEC-OBJECT-REF")
            {
                return Err(self.codes.reference(
                    format!(
                        "the outline places {}, which is no item of the document",
                        object.value
                    ),
                    &object.span,
                ));
            }
            let mut fields = Fields::new(self.codes, "an outline node's residue", &node.residue)?;
            let identifier = self.register(
                fields.need("identifier").map_err(|_| {
                    self.codes.shape(
                        format!("the outline node of {} has no identifier", object.value),
                        &object.span,
                    )
                })?,
                Target::Other,
            )?;
            let common = Common::of(&mut fields, true)?;
            let (editable, internal) = (
                fields.boolean("is-editable")?,
                fields.boolean("is-table-internal")?,
            );
            let mut attributes = Vec::new();
            for reference in fields.list("editable-atts")? {
                let Residue::String(reference) = reference else {
                    return Err(self.codes.shape(
                        "editable-atts lists identifiers of attribute definitions",
                        &None,
                    ));
                };
                match (
                    definitions.get_key_value(reference.value.as_str()),
                    self.missing_definition(&reference.value),
                ) {
                    (Some((identifier, kind)), _) => attributes.push((*kind, *identifier)),
                    (None, Some(kind)) => attributes.push((kind, reference.value.as_str())),
                    (None, None) => {
                        return Err(self.codes.reference(
                            format!("{} names no attribute definition", reference.value),
                            &reference.span,
                        ));
                    }
                }
            }
            fields.done()?;
            hierarchy.push(Hierarchy {
                identifier,
                common,
                editable,
                internal,
                attributes,
                object: &object.value,
                children: self.hierarchy(&node.outline, definitions, depth + 1)?,
            });
        }
        Ok(hierarchy)
    }
    fn specifications(
        &mut self,
        view: &'v View,
        definitions: &BTreeMap<&'v str, Kind>,
    ) -> Result<Vec<Specified<'v>>> {
        let mut specifications = Vec::new();
        for document in &view.documents {
            let identifier = self.register(
                document
                    .id
                    .as_ref()
                    .ok_or_else(|| self.codes.shape("a specification has an id", &None))?,
                Target::Specification,
            )?;
            let kind = document.kind.as_ref().ok_or_else(|| {
                self.codes
                    .shape(format!("the specification {identifier} has no type"), &None)
            })?;
            let spec_type = self.spec_type(Class::Specification, kind)?;
            let mut fields =
                Fields::new(self.codes, "a specification's residue", &document.residue)?;
            let mut common = Common::of(&mut fields, false)?;
            common.long_name = document
                .title
                .as_ref()
                .map(|title| self.codes.text(title))
                .transpose()?;
            let (spec_type, values) = (
                spec_type.identifier,
                self.kept_values(spec_type, fields.map("values")?)?,
            );
            fields.done()?;
            specifications.push(Specified {
                identifier,
                common,
                spec_type,
                values,
                children: self.hierarchy(&document.outline, definitions, 0)?,
            });
        }
        Ok(specifications)
    }
    fn groups(&mut self, members: &'v [Member]) -> Result<Vec<Group<'v>>> {
        let mut groups = Vec::new();
        for member in members {
            check_cancel(self.cancel)?;
            let identifier = self.register(&member.name, Target::Other)?;
            let mut fields = Fields::of(
                self.codes,
                "a relation group",
                &member.value,
                &member.name.span,
            )?;
            let common = Common::of(&mut fields, true)?;
            let spec_type = self
                .spec_type(Class::Group, fields.need("type")?)?
                .identifier;
            let (source, target) = (fields.need("source")?, fields.need("target")?);
            let mut relations = Vec::new();
            for reference in fields.list("relations")? {
                let Residue::String(reference) = reference else {
                    return Err(self.codes.shape(
                        "relations lists identifiers of relations",
                        &member.name.span,
                    ));
                };
                if self.identifiers.get(reference.value.as_str()) != Some(&Target::Relation)
                    && !self.missing(&reference.value, "SPEC-RELATION-REF")
                {
                    return Err(self.codes.reference(
                        format!("{} names no relation of the document", reference.value),
                        &reference.span,
                    ));
                }
                relations.push(reference.value.as_str());
            }
            fields.done()?;
            groups.push(Group {
                identifier,
                common,
                spec_type,
                source,
                target,
                relations,
            });
        }
        Ok(groups)
    }
    fn endpoint(&self, reference: &Spanned<String>, expected: Target) -> Result<()> {
        let kind = if expected == Target::Object {
            "SPEC-OBJECT-REF"
        } else {
            "SPECIFICATION-REF"
        };
        if self.identifiers.get(reference.value.as_str()) == Some(&expected)
            || self.missing(&reference.value, kind)
        {
            return Ok(());
        }
        Err(self.codes.reference(
            format!("{} is not a declared or unresolved {kind}", reference.value),
            &reference.span,
        ))
    }
}

/// The `id` attributes of the XHTML elements of a text.
fn markup<'t>(nodes: &'t [TextNode], found: &mut Vec<&'t Spanned<String>>) {
    for node in nodes {
        if let TextNode::Element {
            attributes,
            children,
            ..
        } = node
        {
            found.extend(
                attributes
                    .iter()
                    .filter(|(name, _)| name.value == "id")
                    .map(|(_, value)| value),
            );
            markup(children, found);
        }
    }
}
/// The bounded output with its indentation.
struct Out {
    writer: xml::Writer,
    depth: usize,
}
type Attributes<'t> = &'t [(&'t str, &'t str)];
impl Out {
    fn indent(&mut self) -> Result<()> {
        (0..self.depth).try_for_each(|_| self.writer.raw("  "))
    }
    fn tag(&mut self, name: &str, attributes: Attributes<'_>, close: &str) -> Result<()> {
        self.indent()?;
        self.writer.raw("<")?;
        self.writer.raw(name)?;
        attributes
            .iter()
            .try_for_each(|(name, value)| self.writer.attribute(name, value))?;
        self.writer.raw(close)
    }
    fn open(&mut self, name: &str, attributes: Attributes<'_>) -> Result<()> {
        self.tag(name, attributes, ">\n")?;
        self.depth += 1;
        Ok(())
    }
    fn close(&mut self, name: &str) -> Result<()> {
        self.depth -= 1;
        self.indent()?;
        self.writer.raw("</")?;
        self.writer.raw(name)?;
        self.writer.raw(">\n")
    }
    fn empty(&mut self, name: &str, attributes: Attributes<'_>) -> Result<()> {
        self.tag(name, attributes, "/>\n")
    }
    /// An element that holds one value, on one line.
    fn line(&mut self, name: &str, text: &str) -> Result<()> {
        if text.is_empty() {
            return self.empty(name, &[]);
        }
        self.tag(name, &[], ">")?;
        self.writer.text(text)?;
        self.writer.raw("</")?;
        self.writer.raw(name)?;
        self.writer.raw(">\n")
    }
    /// A wrapper around one reference.
    fn reference(&mut self, wrapper: &str, element: &str, identifier: &str) -> Result<()> {
        self.open(wrapper, &[])?;
        self.line(element, identifier)?;
        self.close(wrapper)
    }
    fn alternative(&mut self, common: &Common<'_>) -> Result<()> {
        let Some(alternative) = common.alternative else {
            return Ok(());
        };
        self.open("ALTERNATIVE-ID", &[])?;
        self.empty("ALTERNATIVE-ID", &[("IDENTIFIER", alternative)])?;
        self.close("ALTERNATIVE-ID")
    }
    /// XHTML inline, as it stands in the view: prefix `xhtml`, attributes by name.
    fn inline(&mut self, nodes: &[TextNode]) -> Result<()> {
        for node in nodes {
            match node {
                TextNode::Run(run) => self.writer.text(&run.value)?,
                TextNode::Element {
                    tag,
                    attributes,
                    children,
                    ..
                } => {
                    self.writer.raw("<xhtml:")?;
                    self.writer.raw(&tag.value)?;
                    let mut attributes: Vec<&(Spanned<String>, Spanned<String>)> =
                        attributes.iter().collect();
                    attributes.sort_by(|(left, _), (right, _)| left.value.cmp(&right.value));
                    attributes.into_iter().try_for_each(|(name, value)| {
                        self.writer.attribute(&name.value, &value.value)
                    })?;
                    if children.is_empty() {
                        self.writer.raw("/>")?;
                        continue;
                    }
                    self.writer.raw(">")?;
                    self.inline(children)?;
                    self.writer.raw("</xhtml:")?;
                    self.writer.raw(&tag.value)?;
                    self.writer.raw(">")?;
                }
            }
        }
        Ok(())
    }
    fn holder(&mut self, name: &str, value: &[TextNode]) -> Result<()> {
        self.tag(name, &[], ">")?;
        self.inline(value)?;
        self.writer.raw("</")?;
        self.writer.raw(name)?;
        self.writer.raw(">\n")
    }
    fn value(&mut self, written: &Written) -> Result<()> {
        if let Body::Unit(unit) = &written.body {
            self.indent()?;
            self.writer.raw(unit)?;
            return self.writer.raw("\n");
        }
        let name = format!("ATTRIBUTE-VALUE-{}", written.kind.tag());
        let attributes: Vec<(&str, &str)> = match &written.body {
            Body::Simple(value) => vec![("THE-VALUE", value.as_str())],
            Body::Xhtml {
                simplified: Some(simplified),
                ..
            } => vec![("IS-SIMPLIFIED", flag(*simplified))],
            _ => Vec::new(),
        };
        self.open(&name, &attributes)?;
        for child in children(&name) {
            match (child, &written.body) {
                ("DEFINITION", _) => self.reference(
                    "DEFINITION",
                    &format!("ATTRIBUTE-DEFINITION-{}-REF", written.kind.tag()),
                    &written.definition,
                )?,
                ("VALUES", Body::Enumeration(values)) if !values.is_empty() => {
                    self.open("VALUES", &[])?;
                    values
                        .iter()
                        .try_for_each(|value| self.line("ENUM-VALUE-REF", value))?;
                    self.close("VALUES")?;
                }
                ("THE-VALUE", Body::Xhtml { value, .. }) => self.holder("THE-VALUE", value)?,
                (
                    "THE-ORIGINAL-VALUE",
                    Body::Xhtml {
                        original: Some(original),
                        ..
                    },
                ) => self.holder("THE-ORIGINAL-VALUE", original)?,
                _ => {}
            }
        }
        self.close(&name)
    }
    fn values(&mut self, values: &[Written]) -> Result<()> {
        if values.is_empty() {
            return Ok(());
        }
        self.open("VALUES", &[])?;
        values.iter().try_for_each(|written| self.value(written))?;
        self.close("VALUES")
    }
    fn hierarchy(&mut self, nodes: &[Hierarchy<'_>]) -> Result<()> {
        if nodes.is_empty() {
            return Ok(());
        }
        self.open("CHILDREN", &[])?;
        for node in nodes {
            let mut attributes = identifiable(node.identifier, &node.common);
            if let Some(editable) = node.editable {
                attributes.push(("IS-EDITABLE", flag(editable)));
            }
            if let Some(internal) = node.internal {
                attributes.push(("IS-TABLE-INTERNAL", flag(internal)));
            }
            self.open("SPEC-HIERARCHY", &attributes)?;
            for child in children("SPEC-HIERARCHY") {
                match child {
                    "ALTERNATIVE-ID" => self.alternative(&node.common)?,
                    "CHILDREN" => self.hierarchy(&node.children)?,
                    "EDITABLE-ATTS" if !node.attributes.is_empty() => {
                        self.open("EDITABLE-ATTS", &[])?;
                        node.attributes.iter().try_for_each(|(kind, identifier)| {
                            self.line(
                                &format!("ATTRIBUTE-DEFINITION-{}-REF", kind.tag()),
                                identifier,
                            )
                        })?;
                        self.close("EDITABLE-ATTS")?;
                    }
                    "OBJECT" => self.reference("OBJECT", "SPEC-OBJECT-REF", node.object)?,
                    _ => {}
                }
            }
            self.close("SPEC-HIERARCHY")?;
        }
        self.close("CHILDREN")
    }
    /// An element whose content may be nothing: `<X/>` then.
    fn element(
        &mut self,
        name: &str,
        attributes: Attributes<'_>,
        content: bool,
        body: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        if !content {
            return self.empty(name, attributes);
        }
        self.open(name, attributes)?;
        body(self)?;
        self.close(name)
    }
}
fn flag(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}
/// `IDENTIFIER`, `LONG-NAME`, `DESC`, `LAST-CHANGE`: the attributes every identifiable element starts with.
fn identifiable<'t>(identifier: &'t str, common: &Common<'t>) -> Vec<(&'t str, &'t str)> {
    let mut attributes = vec![("IDENTIFIER", identifier)];
    if let Some(name) = common.long_name {
        attributes.push(("LONG-NAME", name));
    }
    if let Some(description) = common.description {
        attributes.push(("DESC", description));
    }
    attributes.push(("LAST-CHANGE", common.last_change));
    attributes
}
/// The children of a type in the order of the schema.
fn children(name: &str) -> impl Iterator<Item = &'static str> + use<> {
    schema::complex(name)
        .map(|complex| complex.children)
        .unwrap_or_default()
        .iter()
        .map(|child| child.name)
}

/// Write a view. `codes` names the refusals of the conversion that asks.
pub(crate) fn document(
    view: &View,
    options: &Options,
    codes: &Codes,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    check_cancel(cancel)?;
    let mut root = Fields::new(codes, "the residue of a ReqIF view", &view.residue)?;
    // A view of another format has no header, definitions or identifiers of relations: the derivation that supplies
    // them (design 5.4) is the conversions package's, and this writer invents none.
    let Some(header) = root.get("header") else {
        return Err(codes.shape(
            "the view holds no ReqIF residue: without header and definitions nothing is written",
            &None,
        ));
    };
    let mut fields = Fields::of(codes, "the header", &header.value, &header.name.span)?;
    let mut builder = Builder {
        codes,
        options,
        cancel,
        identifiers: BTreeMap::new(),
        datatypes: Vec::new(),
        types: Vec::new(),
        unresolved: BTreeMap::new(),
        used: RefCell::new(BTreeMap::new()),
        absent_types: Vec::new(),
        inside: RefCell::new(Vec::new()),
    };
    // Each identifier a reference names that the document does not hold, with the reference element that names it.
    for member in root.map("unresolved")? {
        if !is_ncname(&member.name.value) {
            return Err(codes.identifier(
                format!(
                    "the unresolved identifier {:?} is no NCName",
                    member.name.value
                ),
                &member.name.span,
            ));
        }
        let Residue::String(reference) = &member.value else {
            return Err(codes.shape(
                "an unresolved identifier names the reference element that names it",
                &member.name.span,
            ));
        };
        if !LOCAL_REFS.contains(&reference.value.as_str())
            && !Kind::ALL.iter().any(|kind| {
                [
                    format!("DATATYPE-DEFINITION-{}-REF", kind.tag()),
                    format!("ATTRIBUTE-DEFINITION-{}-REF", kind.tag()),
                ]
                .contains(&reference.value)
            })
        {
            return Err(codes.shape(
                format!("{:?} is no local reference element", reference.value),
                &reference.span,
            ));
        }
        builder.unresolved.insert(
            &member.name.value,
            (&reference.value, member.name.span.clone()),
        );
    }
    let header_identifier = builder.register(fields.need("identifier")?, Target::Other)?;
    let mut lines = Vec::new();
    for (name, element, required) in [
        ("comment", "COMMENT", false),
        ("creation-time", "CREATION-TIME", true),
        ("repository-id", "REPOSITORY-ID", false),
        ("req-if-tool-id", "REQ-IF-TOOL-ID", true),
        ("req-if-version", "REQ-IF-VERSION", true),
        ("source-tool-id", "SOURCE-TOOL-ID", true),
        ("title", "TITLE", true),
    ] {
        let Some(text) = (if required {
            Some(fields.need(name)?)
        } else {
            fields.text(name)?
        }) else {
            continue;
        };
        match name {
            "creation-time" => {
                codes.stamp(text)?;
            }
            "req-if-version" if text.value != "1.0" => {
                return Err(codes.value(
                    format!("req-if-version is {:?}, not 1.0", text.value),
                    &text.span,
                ));
            }
            _ => {}
        }
        lines.push((element, text.value.as_str()));
    }
    fields.done()?;
    let (language, location) = (root.text("lang")?, root.text("schema-location")?);
    builder.datatypes(root.map("datatypes")?)?;
    builder.types(root.map("types")?)?;
    for (&identifier, &(reference, _)) in &builder.unresolved {
        let Some(class) = Class::ALL
            .into_iter()
            .find(|class| format!("{}-REF", class.element()) == reference)
        else {
            continue;
        };
        builder.absent_types.push(SpecType {
            class,
            name: identifier,
            long_name: None,
            identifier,
            common: Common {
                last_change: "",
                long_name: None,
                description: None,
                alternative: None,
            },
            definitions: Vec::new(),
        });
    }
    let definitions: BTreeMap<&str, Kind> = builder
        .types
        .iter()
        .flat_map(|spec_type| {
            spec_type
                .definitions
                .iter()
                .map(|definition| (definition.identifier, definition.kind))
        })
        .collect();
    let objects = builder.objects(view)?;
    let relations = builder.relations(view)?;
    let specifications = builder.specifications(view, &definitions)?;
    let groups = builder.groups(root.map("relation-groups")?)?;
    // An id of an XHTML element is an identifier of the document: an NCName, given once among all of them.
    let mut marked = Vec::new();
    let texts = builder
        .types
        .iter()
        .flat_map(|spec_type| {
            spec_type
                .definitions
                .iter()
                .filter_map(|definition| definition.default.as_ref())
        })
        .chain(objects.iter().flat_map(|object| &object.values))
        .chain(relations.iter().flat_map(|relation| &relation.values))
        .chain(
            specifications
                .iter()
                .flat_map(|specification| &specification.values),
        );
    for written in texts {
        if let Body::Xhtml {
            value, original, ..
        } = &written.body
        {
            markup(value, &mut marked);
            markup(original.as_deref().unwrap_or_default(), &mut marked);
        }
    }
    let mut stated = BTreeSet::new();
    for identifier in marked {
        // An xs:ID collapses white space: the lexeme is the identifier, as for IDENTIFIER.
        let lexeme = lexical::trim(&identifier.value);
        if !is_ncname(lexeme) {
            return Err(codes.identifier(
                format!("the id {:?} is no NCName", identifier.value),
                &identifier.span,
            ));
        }
        if builder.identifiers.contains_key(lexeme) || !stated.insert(lexeme) {
            return Err(codes.identifier(
                format!("the identifier {lexeme} is given twice"),
                &identifier.span,
            ));
        }
    }
    for relation in &relations {
        builder.endpoint(relation.source, Target::Object)?;
        builder.endpoint(relation.target, Target::Object)?;
    }
    for group in &groups {
        builder.endpoint(group.source, Target::Specification)?;
        builder.endpoint(group.target, Target::Specification)?;
    }
    // The references inside units name an element of the document or an unresolved identifier; each unresolved one is
    // named, and names no element of the document.
    for (reference, identifier, span) in builder.inside.take() {
        if !builder.identifiers.contains_key(identifier.as_str())
            && !stated.contains(identifier.as_str())
            && !builder.missing(&identifier, &reference)
        {
            return Err(codes.reference(format!("a unit's {reference} names {identifier}, which is neither in the document nor unresolved"), &span));
        }
    }
    let used = builder.used.take();
    for (identifier, (_, span)) in &builder.unresolved {
        if builder.identifiers.contains_key(identifier) || stated.contains(identifier) {
            return Err(codes.reference(
                format!("{identifier} is unresolved and an element of the document"),
                span,
            ));
        }
        if !used.contains_key(identifier) {
            return Err(codes.shape(
                format!("{identifier} is unresolved and no reference names it"),
                span,
            ));
        }
    }
    let units = builder
        .types
        .iter()
        .flat_map(|spec_type| {
            spec_type
                .definitions
                .iter()
                .filter_map(|definition| definition.default.as_ref())
        })
        .chain(objects.iter().flat_map(|object| &object.values))
        .chain(relations.iter().flat_map(|relation| &relation.values))
        .chain(
            specifications
                .iter()
                .flat_map(|specification| &specification.values),
        )
        .any(|written| matches!(written.body, Body::Unit(_)));
    let mut extensions = Vec::new();
    for unit in root.list("tool-extensions")? {
        check_cancel(cancel)?;
        let (Residue::Opaque(unit) | Residue::String(unit)) = unit else {
            return Err(codes.shape("a tool extension is one opaque unit", &None));
        };
        // A unit is carried as written only if it is what the reader would carry: well-formed, of other namespaces, canonical.
        let wrapped = format!(
            "<REQ-IF-TOOL-EXTENSION xmlns=\"{}\" xmlns:xhtml=\"{}\">{}</REQ-IF-TOOL-EXTENSION>",
            schema::REQIF_NAMESPACE,
            schema::XHTML_NAMESPACE,
            unit.value
        );
        let bad = |why: &str| {
            codes.value(
                format!("a tool extension is not carried: {why}"),
                &unit.span,
            )
        };
        let parsed = xml::Document::parse(wrapped.as_bytes(), limits, cancel).map_err(|error| {
            if error.disposition == regen_core::contracts::Disposition::InvalidInput {
                bad(error.code)
            } else {
                error
            }
        })?;
        let reqif = parsed.namespace(schema::REQIF_NAMESPACE).unwrap_or(0);
        let mut again = xml::Writer::new(limits.output_bytes);
        for child in &parsed.element(parsed.root()).children {
            let xml::Child::Element(child) = child else {
                return Err(bad("it holds text beside its elements"));
            };
            if matches!(parsed.element(*child).namespace, 0)
                || parsed.element(*child).namespace == reqif
            {
                return Err(bad("an element is not of another namespace"));
            }
            parsed.canonical(*child, &super::ASSUMED, &mut again)?;
        }
        if again.finish() != unit.value.as_bytes() {
            return Err(bad("it is not in canonical spelling"));
        }
        extensions.push(unit.value.as_str());
    }
    root.done()?;

    let mut out = Out {
        writer: xml::Writer::new(limits.output_bytes.min(limits.memory_bytes / 2)),
        depth: 0,
    };
    out.writer
        .raw("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n")?;
    let mut attributes = vec![
        ("xmlns", schema::REQIF_NAMESPACE),
        ("xmlns:xhtml", schema::XHTML_NAMESPACE),
    ];
    if location.is_some() {
        attributes.push(("xmlns:xsi", schema::XSI_NAMESPACE));
    }
    if let Some(language) = language {
        attributes.push(("xml:lang", language.value.as_str()));
    }
    if let Some(location) = location {
        attributes.push(("xsi:schemaLocation", location.value.as_str()));
    }
    out.open("REQ-IF", &attributes)?;
    out.open("THE-HEADER", &[])?;
    out.open("REQ-IF-HEADER", &[("IDENTIFIER", header_identifier)])?;
    lines
        .iter()
        .try_for_each(|(element, text)| out.line(element, text))?;
    out.close("REQ-IF-HEADER")?;
    out.close("THE-HEADER")?;
    out.open("CORE-CONTENT", &[])?;
    let content = !(builder.datatypes.is_empty()
        && builder.types.is_empty()
        && objects.is_empty()
        && relations.is_empty()
        && specifications.is_empty()
        && groups.is_empty());
    out.element("REQ-IF-CONTENT", &[], content, |out| {
        if !builder.datatypes.is_empty() {
            out.open("DATATYPES", &[])?;
            for datatype in &builder.datatypes {
                check_cancel(cancel)?;
                let name = format!("DATATYPE-DEFINITION-{}", datatype.kind.tag());
                let mut attributes = identifiable(datatype.identifier, &datatype.common);
                attributes.extend(
                    datatype
                        .bounds
                        .iter()
                        .map(|(name, lexeme)| (*name, lexeme.as_str())),
                );
                out.element(
                    &name,
                    &attributes,
                    datatype.common.alternative.is_some() || !datatype.values.is_empty(),
                    |out| {
                        for child in children(&name) {
                            match child {
                                "ALTERNATIVE-ID" => out.alternative(&datatype.common)?,
                                "SPECIFIED-VALUES" if !datatype.values.is_empty() => {
                                    out.open("SPECIFIED-VALUES", &[])?;
                                    for value in &datatype.values {
                                        let common = Common {
                                            long_name: value.long_name,
                                            last_change: value.common.last_change,
                                            description: value.common.description,
                                            alternative: value.common.alternative,
                                        };
                                        out.open(
                                            "ENUM-VALUE",
                                            &identifiable(value.identifier, &common),
                                        )?;
                                        for child in children("ENUM-VALUE") {
                                            match child {
                                                "ALTERNATIVE-ID" => out.alternative(&common)?,
                                                "PROPERTIES" => {
                                                    out.open("PROPERTIES", &[])?;
                                                    out.empty(
                                                        "EMBEDDED-VALUE",
                                                        &[
                                                            ("KEY", value.key.as_str()),
                                                            ("OTHER-CONTENT", value.other),
                                                        ],
                                                    )?;
                                                    out.close("PROPERTIES")?;
                                                }
                                                _ => {}
                                            }
                                        }
                                        out.close("ENUM-VALUE")?;
                                    }
                                    out.close("SPECIFIED-VALUES")?;
                                }
                                _ => {}
                            }
                        }
                        Ok(())
                    },
                )?;
            }
            out.close("DATATYPES")?;
        }
        if !builder.types.is_empty() {
            out.open("SPEC-TYPES", &[])?;
            for spec_type in &builder.types {
                check_cancel(cancel)?;
                let common = Common {
                    long_name: spec_type.long_name,
                    last_change: spec_type.common.last_change,
                    description: spec_type.common.description,
                    alternative: spec_type.common.alternative,
                };
                out.element(
                    spec_type.class.element(),
                    &identifiable(spec_type.identifier, &common),
                    common.alternative.is_some() || !spec_type.definitions.is_empty(),
                    |out| {
                        for child in children(spec_type.class.element()) {
                            match child {
                                "ALTERNATIVE-ID" => out.alternative(&common)?,
                                "SPEC-ATTRIBUTES" if !spec_type.definitions.is_empty() => {
                                    out.open("SPEC-ATTRIBUTES", &[])?;
                                    for definition in &spec_type.definitions {
                                        let name = format!(
                                            "ATTRIBUTE-DEFINITION-{}",
                                            definition.kind.tag()
                                        );
                                        let common = Common {
                                            long_name: definition.long_name,
                                            last_change: definition.common.last_change,
                                            description: definition.common.description,
                                            alternative: definition.common.alternative,
                                        };
                                        let mut attributes =
                                            identifiable(definition.identifier, &common);
                                        if let Some(editable) = definition.editable {
                                            attributes.push(("IS-EDITABLE", flag(editable)));
                                        }
                                        if let Some(multi) = definition.multi {
                                            attributes.push(("MULTI-VALUED", flag(multi)));
                                        }
                                        out.open(&name, &attributes)?;
                                        for child in children(&name) {
                                            match child {
                                                "ALTERNATIVE-ID" => out.alternative(&common)?,
                                                "DEFAULT-VALUE" => {
                                                    if let Some(default) = &definition.default {
                                                        out.open("DEFAULT-VALUE", &[])?;
                                                        out.value(default)?;
                                                        out.close("DEFAULT-VALUE")?;
                                                    }
                                                }
                                                "TYPE" => out.reference(
                                                    "TYPE",
                                                    &format!(
                                                        "DATATYPE-DEFINITION-{}-REF",
                                                        definition.kind.tag()
                                                    ),
                                                    definition.datatype_id,
                                                )?,
                                                _ => {}
                                            }
                                        }
                                        out.close(&name)?;
                                    }
                                    out.close("SPEC-ATTRIBUTES")?;
                                }
                                _ => {}
                            }
                        }
                        Ok(())
                    },
                )?;
            }
            out.close("SPEC-TYPES")?;
        }
        if !objects.is_empty() {
            out.open("SPEC-OBJECTS", &[])?;
            for object in &objects {
                check_cancel(cancel)?;
                out.open(
                    "SPEC-OBJECT",
                    &identifiable(object.identifier, &object.common),
                )?;
                for child in children("SPEC-OBJECT") {
                    match child {
                        "ALTERNATIVE-ID" => out.alternative(&object.common)?,
                        "VALUES" => out.values(&object.values)?,
                        "TYPE" => {
                            out.reference("TYPE", "SPEC-OBJECT-TYPE-REF", object.spec_type)?
                        }
                        _ => {}
                    }
                }
                out.close("SPEC-OBJECT")?;
            }
            out.close("SPEC-OBJECTS")?;
        }
        if !relations.is_empty() {
            out.open("SPEC-RELATIONS", &[])?;
            for relation in &relations {
                check_cancel(cancel)?;
                out.open(
                    "SPEC-RELATION",
                    &identifiable(relation.identifier, &relation.common),
                )?;
                for child in children("SPEC-RELATION") {
                    match child {
                        "ALTERNATIVE-ID" => out.alternative(&relation.common)?,
                        "VALUES" => out.values(&relation.values)?,
                        "SOURCE" => {
                            out.reference("SOURCE", "SPEC-OBJECT-REF", &relation.source.value)?
                        }
                        "TARGET" => {
                            out.reference("TARGET", "SPEC-OBJECT-REF", &relation.target.value)?
                        }
                        "TYPE" => {
                            out.reference("TYPE", "SPEC-RELATION-TYPE-REF", relation.spec_type)?
                        }
                        _ => {}
                    }
                }
                out.close("SPEC-RELATION")?;
            }
            out.close("SPEC-RELATIONS")?;
        }
        if !specifications.is_empty() {
            out.open("SPECIFICATIONS", &[])?;
            for specification in &specifications {
                check_cancel(cancel)?;
                out.open(
                    "SPECIFICATION",
                    &identifiable(specification.identifier, &specification.common),
                )?;
                for child in children("SPECIFICATION") {
                    match child {
                        "ALTERNATIVE-ID" => out.alternative(&specification.common)?,
                        "VALUES" => out.values(&specification.values)?,
                        "CHILDREN" => out.hierarchy(&specification.children)?,
                        "TYPE" => out.reference(
                            "TYPE",
                            "SPECIFICATION-TYPE-REF",
                            specification.spec_type,
                        )?,
                        _ => {}
                    }
                }
                out.close("SPECIFICATION")?;
            }
            out.close("SPECIFICATIONS")?;
        }
        if !groups.is_empty() {
            out.open("SPEC-RELATION-GROUPS", &[])?;
            for group in &groups {
                out.open(
                    "RELATION-GROUP",
                    &identifiable(group.identifier, &group.common),
                )?;
                for child in children("RELATION-GROUP") {
                    match child {
                        "ALTERNATIVE-ID" => out.alternative(&group.common)?,
                        "SOURCE-SPECIFICATION" => out.reference(
                            "SOURCE-SPECIFICATION",
                            "SPECIFICATION-REF",
                            &group.source.value,
                        )?,
                        "SPEC-RELATIONS" if !group.relations.is_empty() => {
                            out.open("SPEC-RELATIONS", &[])?;
                            group
                                .relations
                                .iter()
                                .try_for_each(|relation| out.line("SPEC-RELATION-REF", relation))?;
                            out.close("SPEC-RELATIONS")?;
                        }
                        "TARGET-SPECIFICATION" => out.reference(
                            "TARGET-SPECIFICATION",
                            "SPECIFICATION-REF",
                            &group.target.value,
                        )?,
                        "TYPE" => {
                            out.reference("TYPE", "RELATION-GROUP-TYPE-REF", group.spec_type)?
                        }
                        _ => {}
                    }
                }
                out.close("RELATION-GROUP")?;
            }
            out.close("SPEC-RELATION-GROUPS")?;
        }
        Ok(())
    })?;
    out.close("CORE-CONTENT")?;
    if !extensions.is_empty() {
        out.open("TOOL-EXTENSIONS", &[])?;
        for unit in extensions {
            if unit.is_empty() {
                out.empty("REQ-IF-TOOL-EXTENSION", &[])?;
                continue;
            }
            out.tag("REQ-IF-TOOL-EXTENSION", &[], ">")?;
            out.writer.raw(unit)?;
            out.writer.raw("</REQ-IF-TOOL-EXTENSION>\n")?;
        }
        out.close("TOOL-EXTENSIONS")?;
    }
    out.close("REQ-IF")?;
    let written = out.writer.finish();
    // A unit is held to the schema where it is written: the document is, once more.
    if units {
        let document = xml::Document::parse(&written, limits, cancel)?;
        schema::validate(&document, cancel).map_err(|error| {
            if error.disposition == regen_core::contracts::Disposition::InvalidInput {
                codes.value(
                    format!(
                        "a value carried as a unit does not hold to the schema: {}",
                        error.message
                    ),
                    &None,
                )
            } else {
                error
            }
        })?;
    }
    Ok(written)
}
/// The local reference elements that name no datatype and no definition (those are of each kind).
const LOCAL_REFS: [&str; 8] = [
    "SPECIFICATION-REF",
    "SPEC-OBJECT-TYPE-REF",
    "SPEC-RELATION-TYPE-REF",
    "SPECIFICATION-TYPE-REF",
    "RELATION-GROUP-TYPE-REF",
    "ENUM-VALUE-REF",
    "SPEC-OBJECT-REF",
    "SPEC-RELATION-REF",
];
