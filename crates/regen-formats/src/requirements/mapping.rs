// SPDX-License-Identifier: Apache-2.0
//! `regen.requirements-mapping/1` and `regen.records-mapping/2`: names that differ between the formats and the values a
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
pub const RECORDS_FORMAT: &str = "regen.records-mapping/2";
pub const TABLE_FORMAT: &str = "regen.records-mapping/2";
mod table;
pub(crate) use table::{EmptyId, Table};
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
                format!(
                    "{what} holds no member {}",
                    crate::source::sample(&unknown.key)
                ),
            )
            .at(unknown.key_span.start));
        }
        Ok(members)
    }
    fn text<'n>(&self, node: &'n Node<'_>, what: &str) -> Result<&'n str> {
        match &node.kind {
            Kind::String(text) => Ok(text),
            _ => self.bad(node, format!("{what} is a string")),
        }
    }
    fn string(&self, node: &Node<'_>, what: &str) -> Result<String> {
        self.text(node, what).map(str::to_owned)
    }
    /// A name of 1 to `maximum` characters.
    fn name(&self, node: &Node<'_>, what: &str, maximum: usize) -> Result<String> {
        let Ok(text) = node.string() else {
            return self.bad(node, format!("{what} is a string"));
        };
        if text.is_empty() || text.chars().nth(maximum).is_some() {
            return self.bad(
                node,
                format!(
                    "{what} must have 1 to {maximum} characters, got {}",
                    crate::source::sample(text)
                ),
            );
        }
        Ok(text.to_owned())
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
    /// Explicit identifier for a single unlabelled source document.
    pub specification_id: Option<String>,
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
            specification_id: None,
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
                            "specification_id",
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
                            "specification_id" => {
                                reqif.specification_id = Some(reader.name(value, &place, 200)?)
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
    pub(crate) table: Option<Table>,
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
/// `regen.records-mapping/2`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Records {
    pub sets: Vec<Set>,
    /// The minted types the mapping places, in its order.
    pub minted: Vec<(String, Option<Placement>)>,
    /// Exact pointers of unselected subtrees a table mapping explicitly discards.
    pub(crate) exclude: Vec<String>,
}
impl Reader {
    fn link(&self, node: &Node<'_>, table: bool) -> Result<LinkMember> {
        self.object(
            node,
            "a link member",
            Some(&["type", "direction", "endpoints"]),
        )?;
        let (Some(kind), Some(direction)) = (node.get("type"), node.get("direction")) else {
            return self.bad(node, "a link member states its type and its direction");
        };
        let incoming = match direction.string().ok() {
            Some("incoming") => true,
            Some("outgoing") => false,
            _ => return self.bad(direction, "direction is outgoing or incoming"),
        };
        let endpoints = match node.get("endpoints") {
            None => Endpoints::Bare,
            Some(e) if e.string().ok() == Some("existing") => Endpoints::Existing,
            Some(e) if table => return self.bad(e, "use endpoints: existing, or omit endpoints for a bare reference; a table never mints identifiers"),
            Some(e) => match self.object(e, "endpoints", Some(&["mint"]))? {
                [mint] => Endpoints::Mint(self.name(&mint.value, "endpoints.mint", 64)?),
                _ => return self.bad(e, "endpoints names the type to mint"),
            }
        };
        Ok(LinkMember {
            kind: self.name(kind, "the type of a link member", 64)?,
            incoming,
            endpoints,
        })
    }

    fn columns<'n>(
        &self,
        field: &'n Member<'_>,
        members: &mut Vec<(String, Role)>,
        seen: &mut std::collections::BTreeSet<&'n str>,
        table: Option<&mut Table>,
    ) -> Result<()> {
        let value = &field.value;
        let is_table = table.is_some();
        let mut add = |name: &'n str, role, node: &Node<'_>| {
            if name.is_empty() || !is_table && name.chars().count() > 64 || !seen.insert(name) {
                return self.bad(
                    node,
                    format!(
                        "invalid or repeated column {}; use a distinct nonempty header{}",
                        crate::source::sample(name),
                        if is_table {
                            ""
                        } else {
                            " of at most 64 characters"
                        }
                    ),
                );
            }
            members.push((name.to_owned(), role));
            Ok(())
        };
        match field.key.as_ref() {
            "id" | "title" | "text" => {
                let role = match field.key.as_ref() {
                    "id" => Role::Id,
                    "title" => Role::Title,
                    _ => Role::Text,
                };
                if role == Role::Id || !matches!(value.kind, Kind::Null) {
                    add(self.text(value, &field.key)?, role, value)?;
                }
            }
            "exclude" => {
                let Kind::Array(names) = &value.kind else {
                    return self.bad(value, "exclude is a list of member names");
                };
                for node in names {
                    add(self.text(node, "exclude")?, Role::Excluded, node)?;
                }
            }
            "links" => {
                for link in self.object(value, "links", None)? {
                    add(
                        &link.key,
                        Role::Link(self.link(&link.value, table.is_some())?),
                        &link.value,
                    )?;
                }
            }
            "attributes" if table.is_some() => {
                return self.bad(
                    value,
                    "declare each named field as \"field_name\": {\"column\": \"Header\"}",
                );
            }
            "attributes" => {
                for attr in self.object(value, "attributes", None)? {
                    let kind = match attr.value.string().ok() {
                        Some("string") => AttributeKind::String,
                        Some("text") => AttributeKind::Text,
                        Some("integer") => AttributeKind::Integer,
                        Some("real") => AttributeKind::Real,
                        Some("boolean") => AttributeKind::Boolean,
                        Some("date") => AttributeKind::Date,
                        Some("list") => AttributeKind::List,
                        _ => return self.bad(
                            &attr.value,
                            "an attribute is a string, text, integer, real, boolean, date or list",
                        ),
                    };
                    add(&attr.key, Role::Attribute(kind), &attr.value)?;
                }
            }
            key => {
                let Some(table) = table else {
                    return self.bad(value, format!("a set holds no member {key:?}"));
                };
                if key == "empty_id" {
                    table.read_policy(self, value)?;
                } else if key == "description_style" {
                    table.literal = match value.string().ok() {
                        Some("literal") => true,
                        Some("auto") => false,
                        _ => return self.bad(value, "description_style is auto or literal"),
                    };
                } else {
                    let name = table.field(self, key, value)?;
                    add(name, Role::Attribute(AttributeKind::String), value)?;
                }
            }
        }
        Ok(())
    }

    fn placement(&self, node: &Node<'_>) -> Result<Placement> {
        self.object(node, "document", Some(&["id", "title"]))?;
        Ok(Placement {
            id: node
                .get("id")
                .map(|v| self.name(v, "document.id", 200))
                .transpose()?,
            title: node
                .get("title")
                .map(|v| self.string(v, "document.title"))
                .transpose()?,
        })
    }

    fn set(&self, entry: &Node<'_>, is_table: bool) -> Result<Set> {
        let mut table = is_table.then(Table::default);
        let mut seen = std::collections::BTreeSet::new();
        let (mut records, mut kind, mut members, mut document) = (None, None, Vec::new(), None);
        for field in self.object(entry, "a set", None)? {
            let value = &field.value;
            match field.key.as_ref() {
                "records" => {
                    let pointer = self.string(value, "records")?;
                    if !(pointer.is_empty() || pointer.starts_with('/')) {
                        return self.bad(value, "records is a JSON pointer: empty, or reference tokens that each start with /");
                    }
                    records = Some(
                        pointer
                            .split('/')
                            .skip(1)
                            .map(|p| p.replace("~1", "/").replace("~0", "~"))
                            .collect(),
                    );
                }
                "type" => kind = Some(self.name(value, "type", 64)?),
                "document" => document = Some(self.placement(value)?),
                _ => self.columns(field, &mut members, &mut seen, table.as_mut())?,
            }
        }
        let (Some(records), Some(kind)) = (records, kind) else {
            return self.bad(entry, "a set states records, type and id");
        };
        if !members.iter().any(|(_, role)| *role == Role::Id) {
            return self.bad(entry, "a set states records, type and id");
        }
        if let Some(table) = &table {
            table.validate(self, entry, &members)?;
        }
        Ok(Set {
            records,
            kind,
            members,
            document,
            table,
        })
    }
}
impl Records {
    pub fn parse(bytes: &[u8], limits: &Limits) -> Result<Self> {
        Self::read(bytes, limits, false)
    }
    pub(crate) fn read(bytes: &[u8], limits: &Limits, is_table: bool) -> Result<Self> {
        let format = if is_table {
            TABLE_FORMAT
        } else {
            RECORDS_FORMAT
        };
        let reader = Reader {
            code: RECORDS_INVALID,
        };
        let document = Document::parse(bytes, limits)?;
        let root = document.root();
        reader.object(
            root,
            "the records mapping",
            Some(if is_table {
                &["format", "sets", "exclude"]
            } else {
                &["format", "sets", "minted"]
            }),
        )?;
        let supplied = root.get("format").and_then(|node| node.string().ok());
        // The table contract already uses /2. Its closed shape excludes minted.
        // Reversible /2 mappings always declare minted, even if the object is empty.
        let legacy = !is_table && supplied == Some("regen.records-mapping/1");
        if !legacy && (supplied != Some(format) || !is_table && root.get("minted").is_none()) {
            return reader.bad(
                root,
                if supplied == Some(TABLE_FORMAT) {
                    format!("{TABLE_FORMAT} without minted belongs to json-table-to-requirements, a forward-only conversion with no inverse")
                } else {
                    format!("the mapping of a record conversion is a {format} document")
                },
            );
        }
        let Some(Kind::Array(entries)) = root.get("sets").map(|sets| &sets.kind) else {
            return reader.bad(root, "the records mapping lists its sets");
        };
        if entries.is_empty() || entries.len() > 16 {
            return reader.bad(root, "the records mapping lists 1 to 16 sets");
        }
        let mut sets = Vec::new();
        for entry in entries {
            let set = reader.set(entry, is_table)?;
            if is_table
                && sets.iter().any(|other: &Set| {
                    other.records.starts_with(&set.records)
                        || set.records.starts_with(&other.records)
                })
            {
                return reader.bad(
                    entry,
                    "each table set selects a separate array; the records pointers overlap",
                );
            }
            sets.push(set);
        }
        let mut minted = Vec::new();
        if let Some(node) = root.get("minted") {
            for member in reader.object(node, "minted", None)? {
                let mut document = None;
                for field in reader.object(&member.value, "a minted type", Some(&["document"]))? {
                    document = Some(reader.placement(&field.value)?);
                }
                minted.push((member.key.to_string(), document));
            }
        }
        let mut exclude = Vec::new();
        if let Some(node) = root.get("exclude") {
            let Kind::Array(paths) = &node.kind else {
                return reader.bad(
                    node,
                    "exclude lists JSON pointers outside the selected arrays",
                );
            };
            for path in paths {
                let pointer = reader.string(path, "an excluded pointer")?;
                if !pointer.starts_with('/') {
                    return reader.bad(path, "an excluded pointer starts with /");
                }
                exclude.push(pointer);
            }
        }
        Ok(Self {
            sets,
            minted,
            exclude,
        })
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
