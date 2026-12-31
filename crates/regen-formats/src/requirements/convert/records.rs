// SPDX-License-Identifier: Apache-2.0
//! The two record conversions (design 5.5): a project's own JSON records into the requirements view and
//! back, under a `regen.records-mapping/2` resource. Nothing is guessed from a member's name: the mapping
//! says which array holds records and what each member of a record is.
//!
//! Into the view. A record is an item keyed by its identifier member; a text member is one paragraph of
//! one run; an attribute member is a value of its declared kind; a link member names the other end of one
//! link an identifier, as one string or as an array (both read as a list); an excluded member is dropped
//! under `mapping-exclusion`, as is everything outside the arrays the mapping names. A link end that is
//! no record becomes an item of the type `endpoints.mint` names, once, or stays a bare reference. Links
//! stand by type and then by source item: a view names a link by type, source and target, so the order
//! in which one record lists the sources of its incoming links is no value of the view.
//!
//! Back to records. An item of a set's type is a record whose members stand in the order the mapping
//! names them; a link returns to the member of its type and direction as an array; an item of a minted
//! type returns only as a link end. A member named after a format (`reqif`, `rst`, `needs`, `sysml`),
//! the key a ReqIF document writes a second time (`ReqIF.ForeignID`) and the documents are no content
//! of a record and are dropped under `mapping-exclusion`.
use super::super::json as view_json;
use super::super::loss::{Losses, MAPPING, token};
use super::super::mapping::{
    AttributeKind, Endpoints, LinkMember, Placement, RECORDS_INVALID, Records, Role, Set,
};
use super::super::view::{
    Attribute, Content, Document, Item, Link, Node as Outline, Spanned, Text, TextNode, Title,
    Value, View,
};
use crate::Context;
use crate::json::{Document as Json, Kind, Node, write_string};
use crate::source::{append, check_cancel, unsupported};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::collections::{BTreeMap, BTreeSet};
mod table;
pub(super) use table::to_table_view;

/// What the two record conversions state about a round trip, beside their tables: the normalisations a view imposes on records.
pub const VALIDITY: &str = "json-records-to-requirements, requirements-to-json-records: a view names a link by type, source and target. A link member of a record is therefore read as a list whether it is written as one string or as an array, and is written back as an array whose ends stand in the order of the items they name; records return with equal values under these two normalisations, and to the byte where they already follow them.";
/// The excluding rules of the two tables, by kind and condition.
const EXCLUDED_MEMBER: super::super::loss::By = ("*", "member the mapping excludes");
const EXCLUDED_CONTENT: super::super::loss::By = ("*", "content the mapping excludes");
/// The rows of `json-records-to-requirements` by what they carry or drop: a record, a key, a value, a member name, a list.
const RECORD: super::super::loss::By = ("json/object", "record, as an item");
const KEYED: super::super::loss::By = ("json/string", "identifier, link endpoint");
const STRING: super::super::loss::By = ("json/string", "attribute or text");
const NAME: super::super::loss::By = ("json/string-key", "attribute member");
const LIST: super::super::loss::By = ("json/array", "list attribute");
const CONSUMED: super::super::loss::By = ("json/string-key", "member the mapping consumes");
const ENDPOINTS: super::super::loss::By = ("json/array", "array of link endpoints");
pub const MEMBER_UNMAPPED: &str = "records_member_unmapped";
pub const VALUE_KIND: &str = "records_value_kind";
pub const IDENTIFIER: &str = "records_identifier";
pub const NULL: &str = "records_null";
pub const UNMAPPED: &str = "requirements_records_unmapped";
pub const TEXT: &str = "requirements_records_text";
pub const VIEW_NULL: &str = "requirements_records_null";
pub const SHAPE: &str = "requirements_records_shape";

fn refuse<T>(code: &'static str, message: impl Into<String>, at: usize) -> Result<T> {
    Err(unsupported(code, message, at))
}
fn spanned(text: &str, node: &Node<'_>) -> Spanned<String> {
    Spanned::new(text.to_owned(), node.span.clone())
}
/// One paragraph of one run: the text of a record.
fn paragraph(text: &str, node: &Node<'_>) -> Text {
    vec![TextNode::Element {
        tag: Spanned::derived("p".to_owned()),
        attributes: Vec::new(),
        children: vec![TextNode::Run(spanned(text, node))],
        span: Some(node.span.clone()),
    }]
}
/// A string member; `null` and every other value are refused apart.
fn string<'n>(node: &'n Node<'_>, what: &str) -> Result<&'n str> {
    match &node.kind {
        Kind::String(text) => Ok(text),
        Kind::Null => refuse(
            NULL,
            format!("{what} is null: a value that is absent has no member"),
            node.span.start,
        ),
        _ => refuse(VALUE_KIND, format!("{what} is a string"), node.span.start),
    }
}
/// Resolve by exact header, never by ordinal. Keep the declaration order in
/// `Set` for writing records and the input order for diagnostics and traces.
struct Columns<'m> {
    set: &'m Set,
    id: &'m str,
    roles: BTreeMap<&'m str, &'m Role>,
}
impl<'m> Columns<'m> {
    fn new(set: &'m Set) -> Self {
        Self {
            set,
            id: set.id(),
            roles: set
                .members
                .iter()
                .map(|(name, role)| (name.as_str(), role))
                .collect(),
        }
    }
    fn role(&self, name: &str) -> Option<&'m Role> {
        self.roles.get(name).copied()
    }
}
/// A link the records state, before its other end is known to be a record.
struct Pending<'m> {
    member: &'m LinkMember,
    record: usize,
    end: Spanned<String>,
    location: Option<std::rc::Rc<str>>,
}
struct Builder<'m> {
    view: View,
    /// Every item key, with the type it was minted as where it is no record.
    known: BTreeMap<String, Option<&'m str>>,
    pending: Vec<Pending<'m>>,
    /// Documents in the order they first hold an item: the placement's identifier where it has one, else its own slot.
    places: Vec<(Option<String>, usize)>,
}
impl<'m> Builder<'m> {
    fn place(&mut self, placement: &Placement, slot: usize, id: &Spanned<String>) -> Result<()> {
        let key = (
            placement.id.clone(),
            if placement.id.is_some() { 0 } else { slot },
        );
        let at = match self.places.iter().position(|place| *place == key) {
            Some(at) => at,
            None => {
                self.places.push(key);
                self.view.documents.push(Document {
                    id: placement.id.clone().map(Spanned::derived),
                    title: placement.title.clone().map(Spanned::derived),
                    ..Document::default()
                });
                self.view.documents.len() - 1
            }
        };
        let document = &mut self.view.documents[at];
        if document.title.as_ref().map(|title| &title.value) != placement.title.as_ref() {
            return Err(Error::invalid(
                RECORDS_INVALID,
                format!(
                    "the mapping gives document {} two titles; use one title for that document",
                    crate::source::sample(placement.id.as_deref().unwrap_or_default())
                ),
            ));
        }
        document.outline.push(Outline {
            content: Content::Item(Spanned::derived(id.value.clone())),
            outline: Vec::new(),
            residue: Vec::new(),
        });
        Ok(())
    }
    fn value(&self, kind: AttributeKind, node: &Node<'_>, name: &str) -> Result<Value> {
        let unfit = || {
            refuse(
                VALUE_KIND,
                format!(
                    "the member {name:?} is declared {} and holds another kind of value",
                    kind.word()
                ),
                node.span.start,
            )
        };
        if matches!(node.kind, Kind::Null) {
            return refuse(
                NULL,
                format!("the member {name:?} is null: a value that is absent has no member"),
                node.span.start,
            );
        }
        Ok(match (kind, &node.kind) {
            (AttributeKind::String, Kind::String(text)) => Value::String(spanned(text, node)),
            (AttributeKind::Date, Kind::String(text)) => Value::Date(spanned(text, node)),
            (AttributeKind::Text, Kind::String(text)) => Value::Text(paragraph(text, node)),
            (AttributeKind::Integer, Kind::Number(lexeme)) if !lexeme.contains(['.', 'e', 'E']) => {
                Value::Integer(spanned(lexeme, node))
            }
            (AttributeKind::Real, Kind::Number(lexeme)) => Value::Real(spanned(lexeme, node)),
            (AttributeKind::Boolean, Kind::Bool(flag)) => {
                Value::Boolean(Spanned::new(*flag, node.span.clone()))
            }
            (AttributeKind::List, Kind::Array(values)) => Value::List(
                values
                    .iter()
                    .map(|value| {
                        string(value, &format!("a member of the list {name:?}"))
                            .map(|text| spanned(text, value))
                    })
                    .collect::<Result<_>>()?,
            ),
            _ => return unfit(),
        })
    }
    fn record_links(
        &mut self,
        link: &'m LinkMember,
        name: &str,
        node: &Node<'_>,
        id: &str,
        here: impl Fn() -> String,
        mut losses: Option<&mut Losses>,
    ) -> Result<()> {
        let ends = match &node.kind {
            Kind::Array(ends) => ends.as_slice(),
            _ => std::slice::from_ref(node),
        };
        if ends.is_empty() {
            return refuse(
                VALUE_KIND,
                format!(
                    "the link member {name:?} names no identifier: a record without such a link has no such member"
                ),
                node.span.start,
            );
        }
        let array = matches!(node.kind, Kind::Array(_));
        for (ordinal, end) in ends.iter().enumerate() {
            let text = string(end, &format!("an end of the link member {name:?}"))?;
            if let Some(entries) = &mut losses {
                let base = format!("/links/{}", token(&link.kind));
                let to = if link.incoming {
                    format!("{base}/{}", token(text))
                } else {
                    format!("{base}/{}/{}", token(id), token(text))
                };
                entries.moved(
                    if array {
                        format!("{}/{ordinal}", here())
                    } else {
                        here()
                    },
                    to,
                    KEYED,
                );
            }
            self.pending.push(Pending {
                member: link,
                record: self.view.items.len(),
                location: None,
                end: spanned(text, end),
            });
        }
        if let Some(entries) = losses {
            entries.drop_by(here(), MAPPING, if array { ENDPOINTS } else { CONSUMED });
        }
        Ok(())
    }

    fn record_id(&mut self, key: &str, record: &Node<'_>) -> Result<Spanned<String>> {
        let Some(node) = record.get(key) else {
            return refuse(
                IDENTIFIER,
                format!("a record has no member {key:?}, its identifier"),
                record.span.start,
            );
        };
        let key = string(node, "the identifier of a record")?;
        if key.is_empty() {
            return refuse(
                IDENTIFIER,
                "the identifier of a record is empty",
                node.span.start,
            );
        }
        if self.known.insert(key.to_owned(), None).is_some() {
            return refuse(
                IDENTIFIER,
                format!("two records have the identifier {key}"),
                node.span.start,
            );
        }
        Ok(spanned(key, node))
    }

    fn mint(&mut self, mapping: &Records, kind: &'m str, end: &Spanned<String>) -> Result<()> {
        self.known.insert(end.value.clone(), Some(kind));
        self.view.items.push(Item {
            id: end.clone(),
            kind: Some(Spanned::derived(kind.to_owned())),
            title: None,
            text: None,
            attributes: Vec::new(),
            residue: Vec::new(),
        });
        if let Some((i, (_, Some(place)))) = mapping
            .minted
            .iter()
            .enumerate()
            .find(|(_, (minted, _))| minted == kind)
        {
            self.place(place, mapping.sets.len() + i, end)?;
        }
        Ok(())
    }

    fn record(
        &mut self,
        columns: &Columns<'m>,
        slot: usize,
        record: &Node<'_>,
        address: &str,
        mut losses: Option<&mut Losses>,
    ) -> Result<()> {
        let members = match &record.kind {
            Kind::Object(members) => members,
            Kind::Null => return refuse(NULL, "a record is null", record.span.start),
            _ => return refuse(VALUE_KIND, "a record is an object", record.span.start),
        };
        let set = columns.set;
        let id = self.record_id(columns.id, record)?;
        // The record is the item; each member stands where the view holds what it says, and the key of a member the item spells otherwise does not return.
        let at = losses
            .as_ref()
            .map(|_| format!("/items/{}", token(&id.value)));
        if let (Some(entries), Some(at)) = (&mut losses, &at) {
            entries.moved(address, at.clone(), RECORD);
        }
        let mut item = Item {
            id: id.clone(),
            kind: Some(Spanned::derived(set.kind.clone())),
            title: None,
            text: None,
            attributes: Vec::new(),
            residue: Vec::new(),
        };
        for member in members {
            let (name, node) = (member.key.as_ref(), &member.value);
            let here = || format!("{address}/{}", token(name));
            match columns.role(name) {
                Some(Role::Id) => {
                    if let (Some(entries), Some(at)) = (&mut losses, &at) {
                        entries.moved(here(), at.clone(), KEYED);
                        entries.drop_by(here(), MAPPING, CONSUMED);
                    }
                }
                Some(Role::Title) => {
                    item.title = Some(Title::Plain(spanned(
                        string(node, "the title of a record")?,
                        node,
                    )));
                    if let (Some(entries), Some(at)) = (&mut losses, &at) {
                        entries.moved(here(), format!("{at}/title"), STRING);
                        entries.drop_by(here(), MAPPING, CONSUMED);
                    }
                }
                Some(Role::Text) => {
                    item.text = Some(paragraph(string(node, "the text of a record")?, node));
                    if let (Some(entries), Some(at)) = (&mut losses, &at) {
                        entries.moved(here(), format!("{at}/text/0/c/0"), STRING);
                        entries.drop_by(here(), MAPPING, CONSUMED);
                    }
                }
                Some(Role::Attribute(kind)) => {
                    item.attributes.push(Attribute {
                        name: Spanned::new(name.to_owned(), member.key_span.clone()),
                        value: self.value(*kind, node, name)?,
                    });
                    let (Some(entries), Some(at)) = (&mut losses, &at) else {
                        continue;
                    };
                    let there = format!("{at}/attributes/{}", token(name));
                    let (to, rule) = match kind {
                        AttributeKind::Text => (format!("{there}/0/c/0"), STRING),
                        AttributeKind::List => (there.clone(), LIST),
                        AttributeKind::Integer | AttributeKind::Real => {
                            (there.clone(), ("json/number", ""))
                        }
                        AttributeKind::Boolean => (there.clone(), ("json/boolean", "")),
                        AttributeKind::String | AttributeKind::Date => (there.clone(), STRING),
                    };
                    entries.moved(here(), to, rule);
                    entries.moved(here(), there, NAME);
                }
                Some(Role::Link(link)) => {
                    self.record_links(link, name, node, &id.value, here, losses.as_deref_mut())?;
                }
                Some(Role::Excluded) => {
                    if let Some(losses) = &mut losses {
                        losses.drop_by(here(), MAPPING, EXCLUDED_MEMBER);
                    }
                }
                None => {
                    return refuse(
                        MEMBER_UNMAPPED,
                        format!(
                            "the mapping names no member {name:?} of a {} record: state it as an attribute, a link or under exclude",
                            set.kind
                        ),
                        member.key_span.start,
                    );
                }
            }
        }
        self.view.items.push(item);
        if let Some(placement) = &set.document {
            self.place(placement, slot, &id)?;
        }
        Ok(())
    }
}
/// The members of the document that lead to no array of records: dropped under `mapping-exclusion`.
fn outside(
    node: &Node<'_>,
    profile: crate::Profile,
    address: &str,
    paths: &[&[String]],
    declared: Option<&[String]>,
    mut losses: Option<&mut Losses>,
) -> Result<()> {
    if paths.iter().any(|path| path.is_empty()) {
        return Ok(());
    }
    if paths.is_empty() {
        if declared.is_some_and(|pointers| !pointers.iter().any(|p| p == address)) {
            return refuse(
                MEMBER_UNMAPPED,
                format!(
                    "unselected content at {}; select its array or name this pointer under the mapping's top-level exclude",
                    crate::source::sample(address)
                ),
                node.span.start,
            );
        }
        if let Some(entries) = losses {
            entries.drop_by(address, MAPPING, EXCLUDED_MEMBER);
        }
        return Ok(());
    }
    if declared.is_some()
        && let Some(entries) = &mut losses
    {
        let kind = if matches!(node.kind, Kind::Array(_)) {
            "json/array"
        } else {
            "json/object"
        };
        entries.drop_by(
            address,
            "table-control",
            table::container(profile, address, (kind, "container above the records")),
        );
    }
    match &node.kind {
        Kind::Object(members) => {
            for member in members {
                let below: Vec<&[String]> = paths
                    .iter()
                    .filter(|path| path[0] == member.key)
                    .map(|path| &path[1..])
                    .collect();
                let address = format!("{address}/{}", token(&member.key));
                outside(
                    &member.value,
                    profile,
                    &address,
                    &below,
                    declared,
                    losses.as_deref_mut(),
                )?;
            }
        }
        Kind::Array(values) => {
            for (ordinal, value) in values.iter().enumerate() {
                let below: Vec<&[String]> = paths
                    .iter()
                    .filter(|path| path[0] == ordinal.to_string())
                    .map(|path| &path[1..])
                    .collect();
                let address = format!("{address}/{ordinal}");
                outside(
                    value,
                    profile,
                    &address,
                    &below,
                    declared,
                    losses.as_deref_mut(),
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}
fn read_sets<'m>(
    root: &Node<'_>,
    profile: crate::Profile,
    ceiling: u64,
    mapping: &'m Records,
    cancel: &dyn Cancellation,
    mut losses: Option<&mut Losses>,
) -> Result<Builder<'m>> {
    let mut used = 0;
    let mut builder = Builder {
        view: View::default(),
        known: BTreeMap::new(),
        pending: Vec::new(),
        places: Vec::new(),
    };
    for (slot, set) in mapping.sets.iter().enumerate() {
        let (mut node, mut address) = (root, String::new());
        for part in &set.records {
            let found = match &node.kind {
                Kind::Object(members) => members
                    .iter()
                    .find(|member| member.key == *part)
                    .map(|member| &member.value),
                Kind::Array(values) => part
                    .parse::<usize>()
                    .ok()
                    .filter(|ordinal| ordinal.to_string() == *part)
                    .and_then(|ordinal| values.get(ordinal)),
                _ => None,
            };
            let Some(found) = found else {
                return refuse(
                    VALUE_KIND,
                    format!(
                        "the document holds nothing below {} at member {}, where the mapping names an array of records",
                        crate::source::sample(&address),
                        crate::source::sample(part)
                    ),
                    node.span.start,
                );
            };
            address = format!("{address}/{}", token(part));
            node = found;
        }
        let records = match &node.kind {
            Kind::Array(records) => records,
            Kind::Null => {
                return refuse(
                    NULL,
                    "the mapping names an array of records and the document holds null there",
                    node.span.start,
                );
            }
            _ => {
                return refuse(
                    VALUE_KIND,
                    "the mapping names an array of records and the document holds another value there",
                    node.span.start,
                );
            }
        };
        let columns = Columns::new(set);
        if let Some(table) = &set.table {
            if losses.is_some() {
                table::reserve_source_addresses(
                    &address, records, &columns, &mut used, ceiling, cancel,
                )?;
            }
            table::rows(
                &mut builder,
                &columns,
                table,
                slot,
                (&address, records, profile),
                cancel,
                losses.as_deref_mut(),
            )?;
        } else {
            for (ordinal, record) in records.iter().enumerate() {
                check_cancel(cancel)?;
                builder.record(
                    &columns,
                    slot,
                    record,
                    &losses
                        .as_ref()
                        .map_or_else(String::new, |_| format!("{address}/{ordinal}")),
                    losses.as_deref_mut(),
                )?;
            }
        }
    }
    let declared = mapping
        .sets
        .first()
        .and_then(|set| set.table.as_ref())
        .map(|_| mapping.exclude.as_slice());
    if losses.is_some() || declared.is_some() {
        let paths: Vec<&[String]> = mapping
            .sets
            .iter()
            .map(|set| set.records.as_slice())
            .collect();
        outside(root, profile, "", &paths, declared, losses)?;
    }
    Ok(builder)
}

fn view(
    document: &Json<'_>,
    mapping: &Records,
    cancel: &dyn Cancellation,
    losses: Option<&mut Losses>,
) -> Result<View> {
    let mut builder = read_sets(
        document.root(),
        crate::Profile::Json,
        0,
        mapping,
        cancel,
        losses,
    )?;
    // The other end of every link: a record, a minted item or a bare reference.
    let mut seen = BTreeSet::new();
    for Pending {
        member,
        record,
        end,
        ..
    } in std::mem::take(&mut builder.pending)
    {
        check_cancel(cancel)?;
        let Some(item) = builder.view.items.get(record) else {
            return Err(Error::invalid(RECORDS_INVALID, "link row has no item"));
        };
        let record = item.id.clone();
        match (
            builder.known.get(end.value.as_str()).copied(),
            &member.endpoints,
        ) {
            (None, Endpoints::Existing) => {
                return refuse(
                    IDENTIFIER,
                    format!(
                        "{} names {}, which is the identifier of no record",
                        record.value, end.value
                    ),
                    end.span.as_ref().map_or(0, |span| span.start),
                );
            }
            (None, Endpoints::Mint(kind)) => {
                if end.value.is_empty() {
                    return refuse(
                        IDENTIFIER,
                        format!("{} names an empty identifier", record.value),
                        end.span.as_ref().map_or(0, |span| span.start),
                    );
                }
                builder.mint(mapping, kind, &end)?;
            }
            (Some(Some(minted)), Endpoints::Mint(kind)) if minted != kind.as_str() => {
                return refuse(
                    IDENTIFIER,
                    format!("{} is minted as {minted} and as {kind}", end.value),
                    end.span.as_ref().map_or(0, |span| span.start),
                );
            }
            _ => {}
        }
        let (source, target) = if member.incoming {
            (end, record)
        } else {
            (record, end)
        };
        if !seen.insert((
            member.kind.clone(),
            source.value.clone(),
            target.value.clone(),
        )) {
            return refuse(
                IDENTIFIER,
                format!(
                    "the records state the link {} {} {} twice",
                    source.value, member.kind, target.value
                ),
                source
                    .span
                    .as_ref()
                    .or(target.span.as_ref())
                    .map_or(0, |span| span.start),
            );
        }
        builder.view.links.push(Link {
            kind: Spanned::derived(member.kind.clone()),
            source,
            target,
            condition: None,
            residue: Vec::new(),
        });
    }
    order_links(&mut builder.view);
    Ok(builder.view)
}

fn order_links(view: &mut View) {
    if view.links.len() < 2 {
        return;
    }
    // Links stand by type in the order each is first named, and within a type by their source in the order of the items: the order
    // every format states them in, so the view reads back as itself from each. A source that is no item keeps its place of mention.
    let position: BTreeMap<&str, usize> = view
        .items
        .iter()
        .enumerate()
        .map(|(at, item)| (item.id.value.as_str(), at))
        .collect();
    let mut types = BTreeMap::new();
    for link in &view.links {
        let next = types.len();
        if !types.contains_key(link.kind.value.as_str()) {
            types.insert(link.kind.value.clone(), next);
        }
    }
    view.links.sort_by_cached_key(|link| {
        (
            types.get(link.kind.value.as_str()).copied(),
            position
                .get(link.source.value.as_str())
                .copied()
                .unwrap_or(usize::MAX),
        )
    });
}
/// The rows of `requirements-to-json-records` by what they carry or drop.
const BACK_RECORD: super::super::loss::By = ("json/object", "item, as a record");
const BACK_KEY: super::super::loss::By = ("json/string-key", "identifier, link endpoint");
const BACK_NAME: super::super::loss::By = ("json/string-key", "attribute name");
const BACK_STRING: super::super::loss::By = ("json/string", "attribute or plain text");
const VIEW_NAME: super::super::loss::By = ("json/string-key", "member name of the view");
const VIEW_OBJECT: super::super::loss::By = ("json/object", "container of the view");
const VIEW_ARRAY: super::super::loss::By = ("json/array", "text and outline containers");
/// State where the values of one item stand in its record (at `ordinal` of its set's array): the item is the record, its key the
/// identifier member, its text, title and attributes their members, and the key of each link it ends the link member's end.
fn back(
    item: &Item,
    set: &Set,
    links: &BTreeMap<usize, Vec<&str>>,
    ordinal: usize,
    minted: &BTreeMap<&str, (&str, bool)>,
    losses: &mut Losses,
) {
    let base = set
        .records
        .iter()
        .map(|part| format!("/{}", token(part)))
        .collect::<String>();
    let (it, record) = (
        format!("/items/{}", token(&item.id.value)),
        format!("{base}/{ordinal}"),
    );
    losses.moved(it.clone(), record.clone(), BACK_RECORD);
    losses.drop_by(format!("{it}/type"), MAPPING, VIEW_NAME);
    for (position, (name, role)) in set.members.iter().enumerate() {
        let here = format!("{record}/{}", token(name));
        match role {
            Role::Id => losses.moved(it.clone(), here, BACK_KEY),
            Role::Title if item.title.is_some() => {
                losses.moved(format!("{it}/title"), here, BACK_STRING);
                losses.drop_by(format!("{it}/title"), MAPPING, VIEW_NAME);
            }
            Role::Text if item.text.is_some() => {
                losses.moved(format!("{it}/text/0/c/0"), here, BACK_STRING);
                losses.drop_by(format!("{it}/text"), MAPPING, VIEW_ARRAY);
            }
            Role::Attribute(kind) => {
                if let Some(attribute) = item
                    .attributes
                    .iter()
                    .find(|attribute| attribute.name.value == *name)
                {
                    let at = format!("{it}/attributes/{}", token(name));
                    let rule = match (&attribute.value, kind) {
                        (Value::Text(_), _) => {
                            losses.moved(format!("{at}/0/c/0"), here.clone(), BACK_STRING);
                            None
                        }
                        (Value::Integer(_) | Value::Real(_), _) => Some(("json/number", "")),
                        (Value::Boolean(_), _) => Some(("json/boolean", "")),
                        (Value::List(_) | Value::EnumSet(_), _) => {
                            Some(("json/array", "list attribute"))
                        }
                        _ => Some(BACK_STRING),
                    };
                    if let Some(rule) = rule {
                        losses.moved(at.clone(), here.clone(), rule);
                    }
                    losses.moved(at, here, BACK_NAME);
                }
            }
            Role::Link(declared) => {
                for (end, name) in links.get(&position).into_iter().flatten().enumerate() {
                    let from = if declared.incoming {
                        format!("/links/{}/{}", token(&declared.kind), token(name))
                    } else {
                        format!(
                            "/links/{}/{}/{}",
                            token(&declared.kind),
                            token(&item.id.value),
                            token(name)
                        )
                    };
                    losses.moved(from, format!("{here}/{end}"), BACK_KEY);
                    // A minted item returns as the end that names it.
                    if minted.contains_key(*name) {
                        losses.moved(
                            format!("/items/{}", token(name)),
                            format!("{here}/{end}"),
                            BACK_KEY,
                        );
                        losses.drop_by(format!("/items/{}", token(name)), MAPPING, VIEW_OBJECT);
                    }
                }
            }
            _ => {}
        }
    }
    if !item.attributes.is_empty() {
        losses.drop_by(format!("{it}/attributes"), MAPPING, VIEW_OBJECT);
    }
}
/// `json-records-to-requirements`.
pub(super) fn to_requirements(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    losses: Option<&mut Losses>,
) -> Result<Vec<u8>> {
    let mapping = Records::of(context, limits)?;
    let document = Json::parse_with_cancel(bytes, limits, cancel)?;
    view_json::write(
        &view(&document, &mapping, cancel, losses)?,
        "records",
        limits,
        cancel,
    )
}

/// The run of a text that is one paragraph of one run, in any format's spelling of a plain sentence.
fn plain(text: &Text) -> Option<&str> {
    match text.as_slice() {
        [] => Some(""),
        [TextNode::Run(run)] => Some(&run.value),
        [
            TextNode::Element {
                tag,
                attributes,
                children,
                ..
            },
        ] if matches!(tag.value.as_str(), "p" | "div") && attributes.is_empty() => {
            match children.as_slice() {
                [] => Some(""),
                [TextNode::Run(run)] => Some(&run.value),
                _ => None,
            }
        }
        _ => None,
    }
}
/// The key of an item written a second time, as ReqIF does (guide 2.4, `ReqIF.ForeignID`): the identifier member of the record holds it.
fn second_key(item: &Item, attribute: &Attribute) -> bool {
    attribute.name.value == "ReqIF.ForeignID"
        && matches!(&attribute.value, Value::String(text) | Value::Plain(text) if text.value == item.id.value)
}
struct Out {
    bytes: Vec<u8>,
    maximum: u64,
}
impl Out {
    fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        append(&mut self.bytes, bytes, self.maximum)
    }
    fn string(&mut self, text: &str) -> Result<()> {
        write_string(&mut self.bytes, text, self.maximum)
    }
    fn strings(&mut self, values: &[&str]) -> Result<()> {
        self.raw(b"[")?;
        for (ordinal, value) in values.iter().enumerate() {
            if ordinal > 0 {
                self.raw(b",")?;
            }
            self.string(value)?;
        }
        self.raw(b"]")
    }
}
/// One record about to be written: its item and, by member of the set, the ends of its links in the order of the view.
struct Record<'v> {
    item: &'v Item,
    links: BTreeMap<usize, Vec<&'v str>>,
}
/// Where the arrays of the sets stand in the document that is written.
enum Tree {
    Records(usize),
    Members(Vec<(String, Tree)>),
}
fn insert(tree: &mut Tree, path: &[String], set: usize) -> Result<()> {
    let conflict = || {
        Error::invalid(
            RECORDS_INVALID,
            "two sets of the mapping name one place, or one names a place inside the other's array",
        )
    };
    let Tree::Members(members) = tree else {
        return Err(conflict());
    };
    let [first, rest @ ..] = path else {
        return Err(conflict());
    };
    if rest.is_empty() {
        if members.iter().any(|(name, _)| name == first) {
            return Err(conflict());
        }
        members.push((first.clone(), Tree::Records(set)));
        return Ok(());
    }
    let at = match members.iter().position(|(name, _)| name == first) {
        Some(at) => at,
        None => {
            members.push((first.clone(), Tree::Members(Vec::new())));
            members.len() - 1
        }
    };
    insert(&mut members[at].1, rest, set)
}
fn at(span: &Option<std::ops::Range<usize>>) -> usize {
    span.as_ref().map_or(0, |span| span.start)
}
/// The members named after a format at the places the view has them: no content of a record.
fn own_members(document: &Json<'_>, losses: &mut Losses) {
    fn own(node: &Node<'_>, address: &str, losses: &mut Losses) {
        if let Kind::Object(members) = &node.kind {
            for member in members {
                if view_json::OWN_MEMBERS.contains(&member.key.as_ref()) {
                    losses.drop_by(
                        format!("{address}/{}", token(&member.key)),
                        MAPPING,
                        EXCLUDED_CONTENT,
                    );
                }
            }
        }
    }
    fn outline(node: &Node<'_>, address: &str, losses: &mut Losses, depth: u64) {
        let Kind::Array(nodes) = &node.kind else {
            return;
        };
        if depth > 64 {
            return;
        }
        for (ordinal, node) in nodes.iter().enumerate() {
            let address = format!("{address}/{ordinal}");
            own(node, &address, losses);
            if let Some(below) = node.get("outline") {
                outline(below, &format!("{address}/outline"), losses, depth + 1);
            }
        }
    }
    let root = document.root();
    own(root, "", losses);
    if let Some(Kind::Object(items)) = root.get("items").map(|items| &items.kind) {
        for item in items {
            own(&item.value, &format!("/items/{}", token(&item.key)), losses);
        }
    }
    if let Some(Kind::Object(types)) = root.get("links").map(|links| &links.kind) {
        for kind in types {
            let Kind::Object(sources) = &kind.value.kind else {
                continue;
            };
            for source in sources {
                let Kind::Object(targets) = &source.value.kind else {
                    continue;
                };
                for target in targets {
                    own(
                        &target.value,
                        &format!(
                            "/links/{}/{}/{}",
                            token(&kind.key),
                            token(&source.key),
                            token(&target.key)
                        ),
                        losses,
                    );
                }
            }
        }
    }
    if let Some(Kind::Array(documents)) = root.get("documents").map(|documents| &documents.kind) {
        for (ordinal, node) in documents.iter().enumerate() {
            own(node, &format!("/documents/{ordinal}"), losses);
            if let Some(below) = node.get("outline") {
                outline(below, &format!("/documents/{ordinal}/outline"), losses, 0);
            }
        }
    }
}
/// `requirements-to-json-records`.
pub(super) fn from_requirements(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    losses: &mut Losses,
) -> Result<Vec<u8>> {
    let mapping = Records::of(context, limits)?;
    // A member named after a format is read past: the reader drops the four of them, and none is this conversion's own.
    let view = view_json::read(bytes, "\u{0}", SHAPE, true, limits, cancel).map_err(|error| {
        if error.code == SHAPE {
            unsupported(SHAPE, error.message, error.offset.unwrap_or(0) as usize)
        } else {
            error
        }
    })?;
    own_members(&Json::parse_with_cancel(bytes, limits, cancel)?, losses);
    if !view.residue.is_empty() {
        return refuse(
            SHAPE,
            "not the requirements view: the view holds items, links and documents",
            0,
        );
    }
    let minted = mapping.minted_types();
    // Each item is a record of the set of its type, or an item of a minted type that returns as a link end only.
    let mut records: Vec<Vec<Record<'_>>> = mapping.sets.iter().map(|_| Vec::new()).collect();
    let (mut index, mut ends) = (
        BTreeMap::<&str, (usize, usize)>::new(),
        BTreeMap::<&str, (&str, bool)>::new(),
    );
    for item in &view.items {
        check_cancel(cancel)?;
        let Some(kind) = &item.kind else {
            return refuse(
                UNMAPPED,
                format!(
                    "the item {} has no type: no set of the mapping takes it",
                    item.id.value
                ),
                at(&item.id.span),
            );
        };
        if let Some(set) = mapping.sets.iter().position(|set| set.kind == kind.value) {
            index.insert(&item.id.value, (set, records[set].len()));
            records[set].push(Record {
                item,
                links: BTreeMap::new(),
            });
        } else if minted.contains(&kind.value.as_str()) {
            if item.title.is_some()
                || item.text.is_some()
                || item
                    .attributes
                    .iter()
                    .any(|attribute| !second_key(item, attribute))
            {
                return refuse(
                    UNMAPPED,
                    format!(
                        "the item {} of the minted type {} holds content, and a minted item returns as a link end only",
                        item.id.value, kind.value
                    ),
                    at(&item.id.span),
                );
            }
            ends.insert(&item.id.value, (&kind.value, false));
        } else {
            return refuse(
                UNMAPPED,
                format!(
                    "no set of the mapping takes items of the type {}",
                    kind.value
                ),
                at(&kind.span),
            );
        }
    }
    for link in &view.links {
        check_cancel(cancel)?;
        if let Some(condition) = &link.condition {
            return refuse(
                UNMAPPED,
                "a link condition has no member of a record",
                at(&condition.span),
            );
        }
        let found = mapping.sets.iter().enumerate().find_map(|(set, entry)| {
            entry
                .members
                .iter()
                .enumerate()
                .find_map(|(member, (_, role))| match role {
                    Role::Link(declared) if declared.kind == link.kind.value => {
                        let (record, end) = if declared.incoming {
                            (&link.target, &link.source)
                        } else {
                            (&link.source, &link.target)
                        };
                        index
                            .get(record.value.as_str())
                            .filter(|(owner, _)| *owner == set)
                            .map(|(_, record)| (set, *record, member, end, declared))
                    }
                    _ => None,
                })
        });
        let Some((set, record, member, end, declared)) = found else {
            return refuse(
                UNMAPPED,
                format!(
                    "no link member of the mapping holds the link {} {} {}",
                    link.source.value, link.kind.value, link.target.value
                ),
                at(&link.kind.span),
            );
        };
        let fits = match (
            &declared.endpoints,
            index.contains_key(end.value.as_str()),
            ends.get_mut(end.value.as_str()),
        ) {
            (_, true, _) | (Endpoints::Bare, false, None) => true,
            (Endpoints::Mint(kind), false, Some((minted, used))) if kind.as_str() == *minted => {
                *used = true;
                true
            }
            // The view states no item for the end: the forward conversion would mint one, which the view does not hold.
            _ => false,
        };
        if !fits {
            return refuse(
                UNMAPPED,
                format!(
                    "the end {} of a {} link is not what the mapping's endpoints state for it",
                    end.value, link.kind.value
                ),
                at(&end.span),
            );
        }
        records[set][record]
            .links
            .entry(member)
            .or_default()
            .push(&end.value);
    }
    if let Some((id, _)) = ends.iter().find(|(_, (_, used))| !used) {
        return refuse(
            UNMAPPED,
            format!(
                "the item {id} of a minted type is the end of no link: no record would name it"
            ),
            0,
        );
    }
    if !view.documents.is_empty() {
        losses.drop_by("/documents", MAPPING, EXCLUDED_CONTENT);
    }
    // The containers of the view: what they hold is stated with each record.
    for container in ["/items", "/links"] {
        losses.drop_by(container, MAPPING, VIEW_OBJECT);
    }

    let mut out = Out {
        bytes: Vec::new(),
        maximum: limits.output_bytes.min(limits.memory_bytes / 4),
    };
    let write_set = |out: &mut Out, set: usize, losses: &mut Losses| -> Result<()> {
        out.raw(b"[")?;
        for (ordinal, record) in records[set].iter().enumerate() {
            check_cancel(cancel)?;
            if ordinal > 0 {
                out.raw(b",")?;
            }
            let (item, entry) = (record.item, &mapping.sets[set]);
            back(item, entry, &record.links, ordinal, &ends, losses);
            // What the item holds must have a member to return to.
            if item.title.is_some() && !entry.members.iter().any(|(_, role)| *role == Role::Title) {
                return refuse(
                    UNMAPPED,
                    format!(
                        "the mapping names no title member for the {} record {}",
                        entry.kind, item.id.value
                    ),
                    at(&item.id.span),
                );
            }
            if item.text.is_some() && !entry.members.iter().any(|(_, role)| *role == Role::Text) {
                return refuse(
                    UNMAPPED,
                    format!(
                        "the mapping names no text member for the {} record {}",
                        entry.kind, item.id.value
                    ),
                    at(&item.id.span),
                );
            }
            for attribute in &item.attributes {
                match entry.role(&attribute.name.value) {
                    Some(Role::Attribute(_)) => {}
                    None if second_key(item, attribute) => losses.drop_by(
                        format!(
                            "/items/{}/attributes/{}",
                            token(&item.id.value),
                            token(&attribute.name.value)
                        ),
                        MAPPING,
                        EXCLUDED_CONTENT,
                    ),
                    Some(Role::Excluded) => losses.drop_by(
                        format!(
                            "/items/{}/attributes/{}",
                            token(&item.id.value),
                            token(&attribute.name.value)
                        ),
                        MAPPING,
                        EXCLUDED_CONTENT,
                    ),
                    _ => {
                        return refuse(
                            UNMAPPED,
                            format!(
                                "the mapping names no attribute member {:?} of a {} record",
                                attribute.name.value, entry.kind
                            ),
                            at(&attribute.name.span),
                        );
                    }
                }
            }
            out.raw(b"{")?;
            let mut first = true;
            for (position, (name, role)) in entry.members.iter().enumerate() {
                let mut key = |out: &mut Out| -> Result<()> {
                    if !std::mem::replace(&mut first, false) {
                        out.raw(b",")?;
                    }
                    out.string(name)?;
                    out.raw(b":")
                };
                match role {
                    Role::Id => {
                        key(out)?;
                        out.string(&item.id.value)?;
                    }
                    Role::Title => match &item.title {
                        None => {}
                        Some(Title::Plain(title)) => {
                            key(out)?;
                            out.string(&title.value)?;
                        }
                        Some(Title::Marked(title)) => match plain(title) {
                            Some(title) => {
                                key(out)?;
                                out.string(title)?;
                            }
                            None => {
                                return refuse(
                                    TEXT,
                                    format!("the title of {} is not one plain run", item.id.value),
                                    at(&item.id.span),
                                );
                            }
                        },
                    },
                    Role::Text => {
                        if let Some(text) = &item.text {
                            let Some(text) = plain(text) else {
                                return refuse(
                                    TEXT,
                                    format!(
                                        "the text of {} is not one plain run: a record holds a string",
                                        item.id.value
                                    ),
                                    at(&item.id.span),
                                );
                            };
                            key(out)?;
                            out.string(text)?;
                        }
                    }
                    Role::Attribute(kind) => {
                        if let Some(attribute) = item
                            .attributes
                            .iter()
                            .find(|attribute| attribute.name.value == *name)
                        {
                            let unfit = |span: &Option<std::ops::Range<usize>>| {
                                refuse(
                                    UNMAPPED,
                                    format!(
                                        "the mapping declares {name:?} as {} and the view holds another kind of value: no entry maps it",
                                        kind.word()
                                    ),
                                    at(span),
                                )
                            };
                            key(out)?;
                            match (kind, &attribute.value) {
                                (_, Value::Null(span)) => {
                                    return refuse(
                                        VIEW_NULL,
                                        format!(
                                            "the attribute {name:?} of {} is null: a record has no member for a value that is absent",
                                            item.id.value
                                        ),
                                        at(span),
                                    );
                                }
                                (
                                    AttributeKind::String | AttributeKind::Date,
                                    Value::String(text)
                                    | Value::Plain(text)
                                    | Value::Date(text)
                                    | Value::Enum(text),
                                ) => out.string(&text.value)?,
                                (AttributeKind::Text, Value::Text(text)) => match plain(text) {
                                    Some(text) => out.string(text)?,
                                    None => {
                                        return refuse(
                                            TEXT,
                                            format!(
                                                "the attribute {name:?} of {} is not one plain run",
                                                item.id.value
                                            ),
                                            at(&attribute.name.span),
                                        );
                                    }
                                },
                                (AttributeKind::Text, Value::String(text) | Value::Plain(text)) => {
                                    out.string(&text.value)?
                                }
                                (AttributeKind::Integer, Value::Integer(lexeme))
                                | (
                                    AttributeKind::Real,
                                    Value::Real(lexeme) | Value::Integer(lexeme),
                                ) => out.raw(lexeme.value.as_bytes())?,
                                (AttributeKind::Boolean, Value::Boolean(flag)) => {
                                    out.raw(if flag.value { b"true" } else { b"false" })?
                                }
                                (
                                    AttributeKind::List,
                                    Value::List(values) | Value::EnumSet(values),
                                ) => out.strings(
                                    &values
                                        .iter()
                                        .map(|value| value.value.as_str())
                                        .collect::<Vec<_>>(),
                                )?,
                                // An empty array is a text without nodes to the view's reader.
                                (AttributeKind::List, Value::Text(text)) if text.is_empty() => {
                                    out.raw(b"[]")?
                                }
                                (
                                    _,
                                    Value::String(text)
                                    | Value::Plain(text)
                                    | Value::Date(text)
                                    | Value::Enum(text)
                                    | Value::Integer(text)
                                    | Value::Real(text),
                                ) => return unfit(&text.span),
                                (_, Value::Boolean(flag)) => return unfit(&flag.span),
                                _ => return unfit(&attribute.name.span),
                            }
                        }
                    }
                    // A link member returns as an array, whatever the records wrote.
                    Role::Link(_) => {
                        if let Some(ends) = record.links.get(&position) {
                            key(out)?;
                            out.strings(ends)?;
                        }
                    }
                    Role::Excluded => {}
                }
            }
            out.raw(b"}")?;
        }
        out.raw(b"]")
    };
    if let [set] = mapping.sets.as_slice()
        && set.records.is_empty()
    {
        write_set(&mut out, 0, losses)?;
    } else {
        let mut tree = Tree::Members(Vec::new());
        for (set, entry) in mapping.sets.iter().enumerate() {
            insert(&mut tree, &entry.records, set)?;
        }
        fn write(
            tree: &Tree,
            out: &mut Out,
            set: &mut dyn FnMut(&mut Out, usize) -> Result<()>,
        ) -> Result<()> {
            match tree {
                Tree::Records(index) => set(out, *index),
                Tree::Members(members) => {
                    out.raw(b"{")?;
                    for (ordinal, (name, below)) in members.iter().enumerate() {
                        if ordinal > 0 {
                            out.raw(b",")?;
                        }
                        out.string(name)?;
                        out.raw(b":")?;
                        write(below, out, set)?;
                    }
                    out.raw(b"}")
                }
            }
        }
        write(&tree, &mut out, &mut |out, set| write_set(out, set, losses))?;
    }
    crate::json_support::serialize(&out.bytes, limits, cancel)
}
