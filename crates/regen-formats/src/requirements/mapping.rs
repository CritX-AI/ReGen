// SPDX-License-Identifier: Apache-2.0
//! `regen.requirements-mapping/1` and `regen.records-mapping/1`: names that differ between the formats and the values a
//! target demands and the source does not hold.
//! Declared by the contract package; implemented by work package E, which owns this module.
//!
//! Both are closed data, read once and never consulted for anything they do not state. A name map has the
//! shared name as its key and the name in the format as its value: converting into the format looks the key
//! up, converting out of it looks the value up, and a name the map does not hold is carried unchanged.
use crate::Context;
use crate::json::{Document, Kind, Member, Node};
use regen_core::{Error, Result, contracts::Limits};

pub const FORMAT: &str = "regen.requirements-mapping/1";
pub const RECORDS_FORMAT: &str = "regen.records-mapping/1";
/// The refusal of a document that is not the mapping its conversion reads.
pub const INVALID: &str = "requirements_mapping";
pub const RECORDS_INVALID: &str = "records_mapping";

/// The reader of one closed document: every failure carries the mapping's code and the place in it.
struct Reader {
    code: &'static str,
}
impl Reader {
    fn bad<T>(&self, node: &Node<'_>, message: impl Into<String>) -> Result<T> {
        Err(Error::invalid(self.code, message).at(node.span.start))
    }
    /// The members of an object that holds no member outside `allowed`.
    fn object<'n, 'a>(
        &self,
        node: &'n Node<'a>,
        what: &str,
        allowed: Option<&[&str]>,
    ) -> Result<&'n [Member<'a>]> {
        let Kind::Object(members) = &node.kind else {
            return self.bad(node, format!("{what} is an object"));
        };
        if let Some(unknown) = allowed.and_then(|allowed| {
            members
                .iter()
                .find(|member| !allowed.contains(&member.key.as_ref()))
        }) {
            return Err(Error::invalid(
                self.code,
                format!("{what} holds no member {:?}", unknown.key),
            )
            .at(unknown.key_span.start));
        }
        Ok(members)
    }
    fn string(&self, node: &Node<'_>, what: &str) -> Result<String> {
        match &node.kind {
            Kind::String(text) => Ok(text.to_string()),
            _ => self.bad(node, format!("{what} is a string")),
        }
    }
    /// A name of 1 to `maximum` characters.
    fn name(&self, node: &Node<'_>, what: &str, maximum: usize) -> Result<String> {
        let text = self.string(node, what)?;
        if text.is_empty() || text.chars().count() > maximum {
            return self.bad(node, format!("{what} has 1 to {maximum} characters"));
        }
        Ok(text)
    }
    /// The lexeme of a JSON number; of an integer where `integer`.
    fn number(&self, node: &Node<'_>, what: &str, integer: bool) -> Result<String> {
        match node.kind {
            Kind::Number(lexeme) if !integer || !lexeme.contains(['.', 'e', 'E']) => {
                Ok(lexeme.to_owned())
            }
            _ => self.bad(
                node,
                format!(
                    "{what} is {}",
                    if integer { "an integer" } else { "a number" }
                ),
            ),
        }
    }
    /// A map of names; `kinds` closes the values where the format has a fixed vocabulary, and `null` is an entry only where `excluding`.
    fn names(
        &self,
        node: &Node<'_>,
        what: &str,
        kinds: Option<&[&str]>,
        excluding: bool,
        injective: bool,
    ) -> Result<Names> {
        let mut names = Vec::new();
        for member in self.object(node, what, None)? {
            let value = match &member.value.kind {
                Kind::Null if excluding => None,
                Kind::String(_) => {
                    let name = self.name(&member.value, &format!("an entry of {what}"), 64)?;
                    if kinds.is_some_and(|kinds| !kinds.contains(&name.as_str())) {
                        return self.bad(&member.value, format!("{name:?} is no value of {what}"));
                    }
                    Some(name)
                }
                _ => {
                    return self.bad(
                        &member.value,
                        format!(
                            "an entry of {what} is a name{}",
                            if excluding { " or null" } else { "" }
                        ),
                    );
                }
            };
            if injective
                && value.is_some()
                && names
                    .iter()
                    .any(|(_, other): &(String, Option<String>)| *other == value)
            {
                return self.bad(&member.value, format!("{what} gives two names the same name in the format: the way back would not be a function"));
            }
            names.push((member.key.to_string(), value));
        }
        Ok(Names(names))
    }
}

/// What a shared name is in a format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named<'a> {
    Name(&'a str),
    /// The mapping maps the name to nothing: its items, links or attributes are excluded (`mapping-exclusion`).
    Excluded,
}
/// One name map: shared name to the name in the format, in the order of the document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names(pub Vec<(String, Option<String>)>);
impl Names {
    /// Into the format: the entry of the shared name, or the name unchanged.
    pub fn into_format<'a>(&'a self, shared: &'a str) -> Named<'a> {
        match self.0.iter().find(|(key, _)| key == shared) {
            Some((_, Some(name))) => Named::Name(name),
            Some((_, None)) => Named::Excluded,
            None => Named::Name(shared),
        }
    }
    /// Whether the map states an entry for the shared name.
    pub fn states(&self, shared: &str) -> bool {
        self.0.iter().any(|(key, _)| key == shared)
    }
    /// Out of the format: the first shared name the map gives this name, or the name unchanged.
    pub fn out_of_format<'a>(&'a self, own: &'a str) -> &'a str {
        self.0
            .iter()
            .find(|(_, name)| name.as_deref() == Some(own))
            .map_or(own, |(key, _)| key.as_str())
    }
}
/// What ReqIF demands and no other format holds, and its names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reqif {
    /// `LAST-CHANGE` of every element and `CREATION-TIME`.
    pub timestamp: Option<String>,
    pub source_tool: Option<String>,
    pub title: Option<String>,
    /// Write the item's key as `ReqIF.ForeignID` (guide 2.4).
    pub foreign_id: bool,
    pub string_max_length: Option<String>,
    pub integer_min: Option<String>,
    pub integer_max: Option<String>,
    pub real_min: Option<String>,
    pub real_max: Option<String>,
    pub real_accuracy: Option<String>,
    pub text_attribute: String,
    pub title_attribute: String,
    pub heading_attribute: String,
    pub types: Names,
    pub links: Names,
    pub attributes: Names,
}
impl Default for Reqif {
    fn default() -> Self {
        Self {
            timestamp: None,
            source_tool: None,
            title: None,
            foreign_id: true,
            string_max_length: None,
            integer_min: None,
            integer_max: None,
            real_min: None,
            real_max: None,
            real_accuracy: None,
            text_attribute: "ReqIF.Text".to_owned(),
            title_attribute: "ReqIF.Name".to_owned(),
            heading_attribute: "ReqIF.ChapterName".to_owned(),
            types: Names::default(),
            links: Names::default(),
            attributes: Names::default(),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    pub types: Names,
    pub links: Names,
    pub fields: Names,
}
/// The SysML elements of the shared names: a type is one of the six item kinds, a link one of the five relations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sysml {
    pub types: Names,
    /// The values are the view's link names: `satisfies`, `verifies`, `derives`, `refines`, `dependency`.
    pub links: Names,
    pub attributes: Names,
}
/// `regen.requirements-mapping/1`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mapping {
    pub reqif: Reqif,
    pub needs: Needs,
    pub sysml: Sysml,
}
const SYSML_TYPES: [&str; 6] = [
    "requirement",
    "requirement def",
    "verification",
    "verification def",
    "part",
    "part def",
];
/// The statement keywords of the mapping, each with the link name the view holds for it.
const SYSML_LINKS: [(&str, &str); 5] = [
    ("satisfy", "satisfies"),
    ("verify", "verifies"),
    ("derive", "derives"),
    ("refine", "refines"),
    ("dependency", "dependency"),
];
impl Mapping {
    pub fn parse(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let reader = Reader { code: INVALID };
        let document = Document::parse(bytes, limits)?;
        let root = document.root();
        let members = reader.object(
            root,
            "the mapping",
            Some(&["format", "identity", "reqif", "needs", "sysml"]),
        )?;
        if root.get("format").and_then(|format| format.string().ok()) != Some(FORMAT) {
            return reader.bad(root, format!("the mapping of a conversion between two requirements formats is a {FORMAT} document"));
        }
        let mut mapping = Self::default();
        for member in members {
            let node = &member.value;
            match member.key.as_ref() {
                "identity" => match reader.string(node, "identity")?.as_str() {
                    "identifier" => {}
                    "foreign-id" => {
                        return Err(crate::source::unsupported(
                            INVALID,
                            "identity foreign-id is not implemented: an item is keyed by its IDENTIFIER",
                            node.span.start,
                        ));
                    }
                    _ => return reader.bad(node, "identity is identifier or foreign-id"),
                },
                "reqif" => {
                    let reqif = &mut mapping.reqif;
                    for field in reader.object(
                        node,
                        "reqif",
                        Some(&[
                            "timestamp",
                            "source_tool",
                            "title",
                            "foreign_id",
                            "string_max_length",
                            "integer_min",
                            "integer_max",
                            "real_min",
                            "real_max",
                            "real_accuracy",
                            "text_attribute",
                            "title_attribute",
                            "heading_attribute",
                            "types",
                            "links",
                            "attributes",
                        ]),
                    )? {
                        let (value, place) = (&field.value, format!("reqif.{}", field.key));
                        match field.key.as_ref() {
                            "timestamp" => reqif.timestamp = Some(reader.string(value, &place)?),
                            "source_tool" => {
                                reqif.source_tool = Some(reader.string(value, &place)?)
                            }
                            "title" => reqif.title = Some(reader.string(value, &place)?),
                            "foreign_id" => {
                                reqif.foreign_id = match reader.string(value, &place)?.as_str() {
                                    "write" => true,
                                    "omit" => false,
                                    _ => {
                                        return reader
                                            .bad(value, "reqif.foreign_id is write or omit");
                                    }
                                }
                            }
                            "string_max_length" => {
                                let lexeme = reader.number(value, &place, true)?;
                                if lexeme.starts_with('-') || lexeme == "0" {
                                    return reader
                                        .bad(value, "reqif.string_max_length is at least 1");
                                }
                                reqif.string_max_length = Some(lexeme);
                            }
                            "integer_min" => {
                                reqif.integer_min = Some(reader.number(value, &place, true)?)
                            }
                            "integer_max" => {
                                reqif.integer_max = Some(reader.number(value, &place, true)?)
                            }
                            "real_min" => {
                                reqif.real_min = Some(reader.number(value, &place, false)?)
                            }
                            "real_max" => {
                                reqif.real_max = Some(reader.number(value, &place, false)?)
                            }
                            "real_accuracy" => {
                                let lexeme = reader.number(value, &place, true)?;
                                if lexeme.starts_with('-') {
                                    return reader
                                        .bad(value, "reqif.real_accuracy is not negative");
                                }
                                reqif.real_accuracy = Some(lexeme);
                            }
                            "text_attribute" => {
                                reqif.text_attribute = reader.name(value, &place, 64)?
                            }
                            "title_attribute" => {
                                reqif.title_attribute = reader.name(value, &place, 64)?
                            }
                            "heading_attribute" => {
                                reqif.heading_attribute = reader.name(value, &place, 64)?
                            }
                            "types" => {
                                reqif.types = reader.names(value, &place, None, false, true)?
                            }
                            "links" => {
                                reqif.links = reader.names(value, &place, None, false, true)?
                            }
                            _ => {
                                reqif.attributes = reader.names(value, &place, None, false, true)?
                            }
                        }
                    }
                }
                "needs" => {
                    for field in
                        reader.object(node, "needs", Some(&["types", "links", "fields"]))?
                    {
                        let names = reader.names(
                            &field.value,
                            &format!("needs.{}", field.key),
                            None,
                            false,
                            true,
                        )?;
                        match field.key.as_ref() {
                            "types" => mapping.needs.types = names,
                            "links" => mapping.needs.links = names,
                            _ => mapping.needs.fields = names,
                        }
                    }
                }
                "sysml" => {
                    for field in
                        reader.object(node, "sysml", Some(&["types", "links", "attributes"]))?
                    {
                        let place = format!("sysml.{}", field.key);
                        match field.key.as_ref() {
                            "types" => {
                                mapping.sysml.types = reader.names(
                                    &field.value,
                                    &place,
                                    Some(&SYSML_TYPES),
                                    true,
                                    false,
                                )?
                            }
                            "links" => {
                                let keywords: Vec<&str> =
                                    SYSML_LINKS.iter().map(|(keyword, _)| *keyword).collect();
                                let mut names = reader.names(
                                    &field.value,
                                    &place,
                                    Some(&keywords),
                                    true,
                                    false,
                                )?;
                                for (_, name) in &mut names.0 {
                                    if let Some(name) = name {
                                        *name = SYSML_LINKS
                                            .iter()
                                            .find(|(keyword, _)| keyword == name)
                                            .map_or_else(
                                                || name.clone(),
                                                |(_, link)| (*link).to_owned(),
                                            );
                                    }
                                }
                                mapping.sysml.links = names;
                            }
                            _ => {
                                mapping.sysml.attributes =
                                    reader.names(&field.value, &place, None, true, false)?
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(mapping)
    }
    /// The mapping a run binds; names unchanged and nothing supplied where it binds none.
    pub fn of(context: &Context<'_>, limits: &Limits) -> Result<Self> {
        match context.mapping {
            Some(bytes) => Self::parse(bytes, limits),
            None => Ok(Self::default()),
        }
    }
}

/// The kind of an attribute member of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttributeKind {
    String,
    Text,
    Integer,
    Real,
    Boolean,
    Date,
    List,
}
impl AttributeKind {
    pub fn word(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Text => "text",
            Self::Integer => "integer",
            Self::Real => "real",
            Self::Boolean => "boolean",
            Self::Date => "date",
            Self::List => "list",
        }
    }
}
/// What a link end that is no record becomes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Endpoints {
    /// It stays a bare reference.
    Bare,
    /// It must be a record: any other end is refused.
    Existing,
    /// An item of this type, minted once.
    Mint(String),
}
/// A member of a record that holds the identifiers of link ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkMember {
    pub kind: String,
    /// The named identifier is the source and the record the target.
    pub incoming: bool,
    pub endpoints: Endpoints,
}
/// What a member of a record is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    Id,
    Title,
    Text,
    Attribute(AttributeKind),
    Link(LinkMember),
    Excluded,
}
/// Where the items of a set or of a minted type are placed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    pub id: Option<String>,
    pub title: Option<String>,
}
/// One array of records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Set {
    /// The reference tokens of the JSON pointer of the array; none for a root array.
    pub records: Vec<String>,
    pub kind: String,
    /// The members of a record with their roles, in the order the mapping names them: the order a record is written in.
    pub members: Vec<(String, Role)>,
    pub document: Option<Placement>,
}
impl Set {
    pub fn role(&self, member: &str) -> Option<&Role> {
        self.members
            .iter()
            .find(|(name, _)| name == member)
            .map(|(_, role)| role)
    }
    pub fn id(&self) -> &str {
        self.members
            .iter()
            .find(|(_, role)| *role == Role::Id)
            .map_or("", |(name, _)| name.as_str())
    }
}
/// `regen.records-mapping/1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Records {
    pub sets: Vec<Set>,
    /// The minted types the mapping places, in its order.
    pub minted: Vec<(String, Option<Placement>)>,
}
impl Records {
    pub fn parse(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let reader = Reader {
            code: RECORDS_INVALID,
        };
        let document = Document::parse(bytes, limits)?;
        let root = document.root();
        reader.object(
            root,
            "the records mapping",
            Some(&["format", "sets", "minted"]),
        )?;
        if root.get("format").and_then(|format| format.string().ok()) != Some(RECORDS_FORMAT) {
            return reader.bad(
                root,
                format!("the mapping of a record conversion is a {RECORDS_FORMAT} document"),
            );
        }
        let placement = |node: &Node<'_>, what: &str| -> Result<Placement> {
            let mut placement = Placement::default();
            for field in reader.object(node, what, Some(&["id", "title"]))? {
                match field.key.as_ref() {
                    "id" => {
                        placement.id =
                            Some(reader.name(&field.value, &format!("{what}.id"), 200)?)
                    }
                    _ => {
                        placement.title =
                            Some(reader.string(&field.value, &format!("{what}.title"))?)
                    }
                }
            }
            Ok(placement)
        };
        let Some(Kind::Array(entries)) = root.get("sets").map(|sets| &sets.kind) else {
            return reader.bad(root, "the records mapping lists its sets");
        };
        if entries.is_empty() || entries.len() > 16 {
            return reader.bad(root, "the records mapping lists 1 to 16 sets");
        }
        let mut sets = Vec::new();
        for entry in entries {
            let (mut records, mut kind, mut members, mut document) =
                (None, None, Vec::<(String, Role)>::new(), None);
            for field in reader.object(
                entry,
                "a set",
                Some(&[
                    "records",
                    "type",
                    "id",
                    "title",
                    "text",
                    "attributes",
                    "links",
                    "exclude",
                    "document",
                ]),
            )? {
                let value = &field.value;
                let name = |members: &mut Vec<(String, Role)>,
                            node: &Node<'_>,
                            role: Role|
                 -> Result<()> {
                    let member = reader.name(
                        node,
                        &format!("the member a set names as {}", field.key),
                        64,
                    )?;
                    if members.iter().any(|(other, _)| *other == member) {
                        return reader
                            .bad(node, format!("the set names the member {member:?} twice"));
                    }
                    members.push((member, role));
                    Ok(())
                };
                match field.key.as_ref() {
                    "records" => {
                        let pointer = reader.string(value, "records")?;
                        if !(pointer.is_empty() || pointer.starts_with('/')) {
                            return reader.bad(value, "records is a JSON pointer: empty, or reference tokens that each start with /");
                        }
                        let tokens: Vec<String> = pointer
                            .split('/')
                            .skip(1)
                            .map(|token| token.replace("~1", "/").replace("~0", "~"))
                            .collect();
                        records = Some(tokens);
                    }
                    "type" => kind = Some(reader.name(value, "type", 64)?),
                    "id" => name(&mut members, value, Role::Id)?,
                    "title" => {
                        if !matches!(value.kind, Kind::Null) {
                            name(&mut members, value, Role::Title)?
                        }
                    }
                    "text" => {
                        if !matches!(value.kind, Kind::Null) {
                            name(&mut members, value, Role::Text)?
                        }
                    }
                    "attributes" => {
                        for attribute in reader.object(value, "attributes", None)? {
                            let kind = match reader.string(&attribute.value, "the kind of an attribute")?.as_str() {
                            "string" => AttributeKind::String, "text" => AttributeKind::Text, "integer" => AttributeKind::Integer, "real" => AttributeKind::Real, "boolean" => AttributeKind::Boolean, "date" => AttributeKind::Date, "list" => AttributeKind::List,
                            _ => return reader.bad(&attribute.value, "an attribute is a string, text, integer, real, boolean, date or list"),
                        };
                            if attribute.key.is_empty()
                                || attribute.key.chars().count() > 64
                                || members.iter().any(|(other, _)| *other == attribute.key)
                            {
                                return reader.bad(&attribute.value, format!("the set names the member {:?} twice, or the name has not 1 to 64 characters", attribute.key));
                            }
                            members.push((attribute.key.to_string(), Role::Attribute(kind)));
                        }
                    }
                    "links" => {
                        for link in reader.object(value, "links", None)? {
                            let (mut kind, mut incoming, mut endpoints) =
                                (None, None, Endpoints::Bare);
                            for part in reader.object(
                                &link.value,
                                "a link member",
                                Some(&["type", "direction", "endpoints"]),
                            )? {
                                match part.key.as_ref() {
                                    "type" => {
                                        kind = Some(reader.name(
                                            &part.value,
                                            "the type of a link member",
                                            64,
                                        )?)
                                    }
                                    "direction" => {
                                        incoming = Some(
                                            match reader.string(&part.value, "direction")?.as_str()
                                            {
                                                "incoming" => true,
                                                "outgoing" => false,
                                                _ => {
                                                    return reader.bad(
                                                        &part.value,
                                                        "direction is outgoing or incoming",
                                                    );
                                                }
                                            },
                                        )
                                    }
                                    _ => {
                                        endpoints = match &part.value.kind {
                                            Kind::String(word) if word == "existing" => {
                                                Endpoints::Existing
                                            }
                                            Kind::Object(_) => match reader.object(
                                                &part.value,
                                                "endpoints",
                                                Some(&["mint"]),
                                            )? {
                                                [mint] => Endpoints::Mint(reader.name(
                                                    &mint.value,
                                                    "endpoints.mint",
                                                    64,
                                                )?),
                                                _ => {
                                                    return reader.bad(
                                                        &part.value,
                                                        "endpoints names the type to mint",
                                                    );
                                                }
                                            },
                                            _ => return reader.bad(
                                                &part.value,
                                                "endpoints is existing or names the type to mint",
                                            ),
                                        }
                                    }
                                }
                            }
                            let (Some(kind), Some(incoming)) = (kind, incoming) else {
                                return reader.bad(
                                    &link.value,
                                    "a link member states its type and its direction",
                                );
                            };
                            if link.key.is_empty()
                                || link.key.chars().count() > 64
                                || members.iter().any(|(other, _)| *other == link.key)
                            {
                                return reader.bad(&link.value, format!("the set names the member {:?} twice, or the name has not 1 to 64 characters", link.key));
                            }
                            members.push((
                                link.key.to_string(),
                                Role::Link(LinkMember {
                                    kind,
                                    incoming,
                                    endpoints,
                                }),
                            ));
                        }
                    }
                    "exclude" => {
                        let Kind::Array(names) = &value.kind else {
                            return reader.bad(value, "exclude is a list of member names");
                        };
                        for node in names {
                            name(&mut members, node, Role::Excluded)?;
                        }
                    }
                    _ => document = Some(placement(value, "document")?),
                }
            }
            let (Some(records), Some(kind)) = (records, kind) else {
                return reader.bad(entry, "a set states records, type and id");
            };
            if !members.iter().any(|(_, role)| *role == Role::Id) {
                return reader.bad(entry, "a set states records, type and id");
            }
            sets.push(Set {
                records,
                kind,
                members,
                document,
            });
        }
        let mut minted = Vec::new();
        if let Some(node) = root.get("minted") {
            for member in reader.object(node, "minted", None)? {
                let mut document = None;
                for field in reader.object(&member.value, "a minted type", Some(&["document"]))? {
                    document = Some(placement(&field.value, "document")?);
                }
                minted.push((member.key.to_string(), document));
            }
        }
        Ok(Self { sets, minted })
    }
    /// The records mapping a run binds: a record conversion reads nothing without one.
    pub fn of(context: &Context<'_>, limits: &Limits) -> Result<Self> {
        match context.mapping {
            Some(bytes) => Self::parse(bytes, limits),
            None => Err(Error::invalid(
                RECORDS_INVALID,
                format!(
                    "a record conversion reads its records under a {RECORDS_FORMAT} resource, and the run binds none"
                ),
            )),
        }
    }
    /// The types whose items are link ends minted by a set, each once.
    pub fn minted_types(&self) -> Vec<&str> {
        let mut types: Vec<&str> = Vec::new();
        for (_, role) in self.sets.iter().flat_map(|set| set.members.iter()) {
            if let Role::Link(LinkMember {
                endpoints: Endpoints::Mint(kind),
                ..
            }) = role
                && !types.contains(&kind.as_str())
            {
                types.push(kind);
            }
        }
        types
    }
}
