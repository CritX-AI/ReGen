// SPDX-License-Identifier: Apache-2.0
//! Reading: a schema-valid document into the view, in two passes over the elements. The first collects
//! every identifier and every definition, since a reference may precede its target, and every reference
//! that names no element; the second reads values and resolves references.
//!
//! What the view holds of a document, by member of the residue (`reqif`):
//!
//! | Where | Members, in this order |
//! | --- | --- |
//! | root | `header` (`identifier`, `comment`, `creation-time`, `repository-id`, `req-if-tool-id`, `req-if-version`, `source-tool-id`, `title`), `lang`, `schema-location`, `datatypes` by identifier, `types` by class (`spec-object`, `spec-relation`, `specification`, `relation-group`) and name, `relation-groups` by identifier, `tool-extensions`, `unresolved` by identifier |
//! | datatype | `kind`, `last-change`, `long-name`, `desc`, `alternative-id`, then `max-length`, or `min` and `max`, or `accuracy`, `min` and `max`, or `values` by name (`identifier`, `last-change`, `desc`, `alternative-id`, `key`, `other-content`) |
//! | spec type | `identifier`, `last-change`, `desc`, `alternative-id`, `attributes` by name (`kind`, `identifier`, `last-change`, `desc`, `alternative-id`, `datatype`, `is-editable`, `multi-valued`, `default`) |
//! | relation group | `last-change`, `long-name`, `desc`, `alternative-id`, `type`, `source`, `target`, `relations` |
//! | item | `last-change`, `long-name`, `desc`, `alternative-id`, `values` by attribute name (units only), `xhtml` by attribute name (`is-simplified`, `original`) |
//! | link | `identifier`, `last-change`, `long-name`, `desc`, `alternative-id`, `values` by attribute name |
//! | document | `last-change`, `desc`, `alternative-id`, `values` by attribute name |
//! | outline node | `identifier`, `last-change`, `long-name`, `desc`, `alternative-id`, `is-editable`, `is-table-internal`, `editable-atts` |
//!
//! Names. A spec type, an attribute definition and an enumeration value are keyed by their `LONG-NAME`
//! where it is stated, not empty and the only one of its scope (the types of a class, the definitions of
//! a type, the values of an enumeration), and no other element of the scope has it as its identifier;
//! otherwise by their `IDENTIFIER`. The schema requires the identifier and leaves the name optional, so
//! no document is refused for a name. An entry keyed by its identifier says so (`keyed-by` is
//! `identifier`, after `identifier`) and holds the name the document states as `long-name`.
//!
//! Unresolved references. A `LOCAL-REF` may name an element the document does not hold: the schema
//! refuses it, a schema validator may not check it, and tools export fragments of their models that way.
//! Such a reference is spelled as its identifier where it stands, and `unresolved` maps each such
//! identifier to the reference element that names it; nothing is inferred about the missing element.
//! A name equal to an unresolved identifier does not key, so a key is unresolved exactly when it is a
//! key of `unresolved`. An attribute value whose definition is missing, or an enumeration value whose
//! datatype or a value it names is missing, cannot be typed: its element is carried as one unit in
//! canonical spelling, under the identifier its definition reference names (or the definition's key),
//! in `values` of the item's, link's or document's residue, or as a definition's `default`.
//!
//! A member the document does not state is absent, and a wrapper element without content is the same
//! as none. A value in the residue is a string, a number, a boolean, a timestamp, a list of enumeration
//! value names, or for XHTML a map of `value`, `is-simplified` and `original`, where a text is a list
//! of runs and maps of `e`, the attributes and `c`.
use super::schema::{self, Class, Kind, lexical, refuse};
use super::{Options, xhtml};
use crate::requirements::view::{
    Attribute, Content, Document as Specification, Footprint, Item, Link, Member, Node as Outline,
    Residue, Spanned, Text, TextNode, Title, Value, View,
};
use crate::source::{Budget, check_cancel};
use crate::xml::{self, Child, Document, Element};
use regen_core::{Cancellation, Error, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

/// What an identifier names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Header,
    Datatype(usize),
    EnumValue(usize, usize),
    Type(usize),
    Definition(usize),
    Object,
    Relation,
    Specification,
    Hierarchy,
    Group,
    /// The `id` of an XHTML element: an `xsd:ID` like the others.
    Markup,
    /// What a `LOCAL-REF` names that the document does not hold.
    Missing,
}
/// Whose values a value may belong to: an element's type (`None` where the document does not hold it), or one definition, as its default.
#[derive(Clone, Copy)]
enum Within {
    Type(Option<usize>),
    Default(usize),
}
impl Target {
    fn word(self) -> &'static str {
        match self {
            Self::Header => "the header",
            Self::Datatype(_) => "a datatype",
            Self::EnumValue(..) => "an enumeration value",
            Self::Type(_) => "a spec type",
            Self::Definition(_) => "an attribute definition",
            Self::Object => "a spec object",
            Self::Relation => "a spec relation",
            Self::Specification => "a specification",
            Self::Hierarchy => "a hierarchy node",
            Self::Group => "a relation group",
            Self::Markup => "an XHTML element",
            Self::Missing => "an element the document does not hold",
        }
    }
}
/// How the view names an element: by its `LONG-NAME`, or by its `IDENTIFIER` where the name cannot serve.
#[derive(Clone)]
struct Named {
    key: Spanned<String>,
    by_identifier: bool,
    /// The name the document states, where it is not the key.
    stated: Option<Spanned<String>>,
}
/// Whether each element of one scope, given as its identifier and the name it states, is keyed by that name: the name
/// is not empty, no other element of the scope states it, and none has it as its identifier.
pub(super) fn by_name(
    entries: &[(&str, Option<&str>)],
    unresolved: &dyn Fn(&str) -> bool,
) -> Vec<bool> {
    let (mut names, mut identifiers): (BTreeMap<&str, usize>, BTreeSet<&str>) =
        (BTreeMap::new(), BTreeSet::new());
    for (identifier, name) in entries {
        identifiers.insert(*identifier);
        if let Some(name) = name {
            *names.entry(*name).or_insert(0) += 1;
        }
    }
    entries
        .iter()
        .map(|(identifier, name)| {
            name.is_some_and(|name| {
                !name.is_empty()
                    && names[name] == 1
                    && (name == *identifier || !identifiers.contains(name))
                    && !unresolved(name)
            })
        })
        .collect()
}
/// A name not yet settled: [`Reader::collect`] settles every one.
fn unsettled() -> Named {
    Named {
        key: Spanned::derived(String::new()),
        by_identifier: true,
        stated: None,
    }
}
/// A value of an element: its definition, the key of that definition and the value as read.
type Valued = (Option<usize>, Spanned<String>, Read);
/// The scope of a name: the values of a datatype, the definitions of a type from the first one on, the types of a class.
enum Scope {
    Values(usize),
    Definitions(usize),
    Types(Vec<usize>),
}
/// An element as an entry of its scope: its identifier and the name it states.
type Entry = (Spanned<String>, Option<Spanned<String>>);
/// The keys of the elements of one scope, each given as its identifier and the name it states.
fn named(entries: Vec<Entry>, unresolved: &dyn Fn(&str) -> bool) -> Vec<Named> {
    let usable = by_name(
        &entries
            .iter()
            .map(|(identifier, name)| {
                (
                    identifier.value.as_str(),
                    name.as_ref().map(|name| name.value.as_str()),
                )
            })
            .collect::<Vec<_>>(),
        unresolved,
    );
    entries
        .into_iter()
        .zip(usable)
        .map(|((identifier, name), usable)| match name {
            Some(name) if usable => Named {
                key: name,
                by_identifier: false,
                stated: None,
            },
            stated => Named {
                key: identifier,
                by_identifier: true,
                stated,
            },
        })
        .collect()
}
struct Datatype<'d> {
    element: usize,
    kind: Kind,
    /// Enumeration values: identifier and name.
    values: Vec<(&'d str, Named)>,
}
struct Definition {
    element: usize,
    kind: Kind,
    name: Named,
    /// The spec type that owns it.
    owner: usize,
    multi: bool,
}
struct SpecType {
    element: usize,
    class: Class,
    name: Named,
    definitions: Vec<usize>,
}
/// One attribute value as read.
enum Read {
    String(Spanned<String>),
    Integer(Spanned<String>),
    Real(Spanned<String>),
    Boolean(Spanned<bool>),
    Date(Spanned<String>),
    /// The names of the values, and whether the definition is multi-valued.
    Enumeration(Vec<Spanned<String>>, bool),
    Xhtml {
        value: Text,
        simplified: Option<Spanned<bool>>,
        original: Option<Text>,
    },
    /// A value that cannot be typed: its element in canonical spelling.
    Unit(Spanned<String>),
}
fn fixed(name: &str, value: Residue) -> Member {
    Member {
        name: Spanned::derived(name.to_owned()),
        value,
    }
}
fn string(value: Spanned<String>) -> Residue {
    Residue::String(value)
}
/// A text in the residue: runs as strings, constructs as maps of `e`, the attributes and `c`.
fn text_residue(nodes: &[TextNode]) -> Residue {
    Residue::List(
        nodes
            .iter()
            .map(|node| match node {
                TextNode::Run(run) => Residue::String(run.clone()),
                TextNode::Element {
                    tag,
                    attributes,
                    children,
                    ..
                } => {
                    let mut members = vec![fixed("e", Residue::String(tag.clone()))];
                    members.extend(attributes.iter().map(|(name, value)| Member {
                        name: name.clone(),
                        value: Residue::String(value.clone()),
                    }));
                    if !children.is_empty() {
                        members.push(fixed("c", text_residue(children)));
                    }
                    Residue::Map(members)
                }
            })
            .collect(),
    )
}
impl Read {
    /// XHTML that is one `div` with one run and nothing else.
    fn plain(value: &Text) -> Option<&Spanned<String>> {
        match value.as_slice() {
            [
                TextNode::Element {
                    tag,
                    attributes,
                    children,
                    ..
                },
            ] if tag.value == "div" && attributes.is_empty() => match children.as_slice() {
                [TextNode::Run(run)] => Some(run),
                _ => None,
            },
            _ => None,
        }
    }
    fn into_value(self) -> Value {
        match self {
            Self::String(value) => Value::String(value),
            Self::Integer(value) => Value::Integer(value),
            Self::Real(value) => Value::Real(value),
            Self::Boolean(value) => Value::Boolean(value),
            Self::Date(value) => Value::Date(value),
            Self::Enumeration(mut names, false) if names.len() == 1 => Value::Enum(names.remove(0)),
            Self::Enumeration(names, _) => Value::EnumSet(names),
            Self::Xhtml { value, .. } => match Self::plain(&value) {
                Some(run) => Value::Plain(run.clone()),
                None => Value::Text(value),
            },
            // An item carries a unit in its residue (`Reader::items`); no value of the view holds one.
            Self::Unit(unit) => Value::String(unit),
        }
    }
    /// What the residue keeps of an XHTML value beside the value itself.
    fn beside(&self) -> Vec<Member> {
        let mut members = Vec::new();
        if let Self::Xhtml {
            simplified,
            original,
            ..
        } = self
        {
            if let Some(simplified) = simplified {
                members.push(fixed("is-simplified", Residue::Boolean(simplified.clone())));
            }
            if let Some(original) = original {
                members.push(fixed("original", text_residue(original)));
            }
        }
        members
    }
    fn into_residue(self) -> Residue {
        let beside = self.beside();
        match self {
            Self::String(value) => Residue::String(value),
            Self::Integer(value) | Self::Real(value) => Residue::Number(value),
            Self::Boolean(value) => Residue::Boolean(value),
            Self::Date(value) => Residue::Time(value),
            Self::Enumeration(names, _) => {
                Residue::List(names.into_iter().map(Residue::String).collect())
            }
            Self::Unit(unit) => Residue::Opaque(unit),
            Self::Xhtml { value, .. } => {
                let mut members = vec![fixed("value", text_residue(&value))];
                members.extend(beside);
                Residue::Map(members)
            }
        }
    }
}

struct Reader<'d, 'a> {
    document: &'d Document<'a>,
    reqif: xml::Namespace,
    options: &'d Options,
    cancel: &'d dyn Cancellation,
    /// What the opaque units may hold together.
    carried: u64,
    targets: HashMap<&'d str, Target>,
    /// Each identifier a `LOCAL-REF` names and the document does not hold: the reference element, and where it first stands.
    unresolved: BTreeMap<&'d str, (&'a str, Range<usize>)>,
    /// How many references name such identifiers.
    occurrences: usize,
    datatypes: Vec<Datatype<'d>>,
    definitions: Vec<Definition>,
    types: Vec<SpecType>,
    /// What the view keeps, charged as each item, link and document is read.
    budget: Option<std::cell::RefCell<Budget<'d>>>,
}
impl<'d, 'a> Reader<'d, 'a> {
    /// Charge what one part of the view keeps.
    fn keep<T: Footprint>(&self, part: &T) -> Result<()> {
        match &self.budget {
            Some(budget) => budget
                .borrow_mut()
                .charge_named(size_of::<T>() + part.footprint(), "ReqIF view storage"),
            None => Ok(()),
        }
    }
    fn element(&self, index: usize) -> &'d Element<'a> {
        self.document.element(index)
    }
    fn children(&self, index: usize) -> impl Iterator<Item = usize> + 'd {
        self.element(index)
            .children
            .iter()
            .filter_map(|child| match child {
                Child::Element(child) => Some(*child),
                Child::Text(_) => None,
            })
    }
    fn child(&self, index: usize, name: &str) -> Option<usize> {
        self.children(index).find(|child| {
            let child = self.element(*child);
            child.namespace == self.reqif && child.local == name
        })
    }
    /// The elements a wrapper holds; none where the wrapper is absent.
    fn wrapped(&self, index: usize, wrapper: &str) -> Vec<usize> {
        self.child(index, wrapper)
            .map(|wrapper| self.children(wrapper).collect())
            .unwrap_or_default()
    }
    fn attribute(&self, index: usize, name: &str) -> Option<&'d xml::Attribute<'a>> {
        self.element(index)
            .attributes
            .iter()
            .find(|attribute| attribute.namespace == 0 && attribute.local == name)
    }
    fn required(&self, index: usize, name: &str) -> Result<&'d xml::Attribute<'a>> {
        self.attribute(index, name).ok_or_else(|| {
            refuse(
                "reqif_schema",
                format!("{} requires the attribute {name}", self.element(index).name),
                self.element(index).span.start,
            )
        })
    }
    /// An attribute of type `xsd:string`, as written.
    fn exact(&self, index: usize, name: &str) -> Option<Spanned<String>> {
        self.attribute(index, name)
            .map(|attribute| Spanned::new(attribute.value.to_string(), attribute.span.clone()))
    }
    /// The lexeme of an attribute whose type collapses white space.
    fn lexeme(&self, index: usize, name: &str) -> Result<Spanned<String>> {
        let attribute = self.required(index, name)?;
        Ok(Spanned::new(
            lexical::trim(&attribute.value).to_owned(),
            attribute.span.clone(),
        ))
    }
    fn number(&self, index: usize, name: &str, double: bool) -> Result<Spanned<String>> {
        let attribute = self.required(index, name)?;
        let lexeme = if double {
            lexical::double(&attribute.value)
        } else {
            lexical::integer(&attribute.value)
        };
        Ok(Spanned::new(
            lexeme.ok_or_else(|| {
                refuse(
                    "reqif_value",
                    format!("{name} is no number"),
                    attribute.span.start,
                )
            })?,
            attribute.span.clone(),
        ))
    }
    fn boolean(&self, index: usize, name: &str) -> Option<Spanned<bool>> {
        self.attribute(index, name).and_then(|attribute| {
            lexical::boolean(&attribute.value)
                .map(|value| Spanned::new(value, attribute.span.clone()))
        })
    }
    /// The content of an element that holds one value, and where it stands.
    fn content(&self, index: usize) -> (&'d str, Range<usize>) {
        let element = self.element(index);
        match element.children.as_slice() {
            [Child::Text(text)] => {
                let text = self.document.text(*text);
                (&text.value, text.span.clone())
            }
            _ => ("", element.span.clone()),
        }
    }
    /// The bytes of an element's name in its start tag.
    fn tag(&self, index: usize) -> Range<usize> {
        let element = self.element(index);
        element.tag.start + 1..element.tag.start + 1 + element.name.len()
    }
    fn register(&mut self, index: usize, target: Target) -> Result<&'d str> {
        let attribute = self.required(index, "IDENTIFIER")?;
        let identifier = lexical::trim(&attribute.value);
        if self.targets.insert(identifier, target).is_some() {
            return Err(refuse(
                "reqif_identifier",
                format!("the identifier {identifier} is given twice"),
                attribute.span.start,
            ));
        }
        Ok(identifier)
    }
    /// An element as an entry of its scope: its identifier and the name it states.
    fn entry(&self, index: usize) -> Result<Entry> {
        Ok((
            self.lexeme(index, "IDENTIFIER")?,
            self.exact(index, "LONG-NAME"),
        ))
    }
    /// Pass one: every identifier, every datatype, spec type and attribute definition.
    fn collect(&mut self, content: usize) -> Result<()> {
        let header = self
            .child(self.document.root(), "THE-HEADER")
            .and_then(|holder| self.child(holder, "REQ-IF-HEADER"));
        if let Some(header) = header {
            self.register(header, Target::Header)?;
        }
        // The names of a scope are settled once every identifier and every unresolved reference is known.
        let mut scopes: Vec<(Scope, Vec<Entry>)> = Vec::new();
        for element in self.wrapped(content, "DATATYPES") {
            check_cancel(self.cancel)?;
            let Some(kind) = self
                .element(element)
                .local
                .strip_prefix("DATATYPE-DEFINITION-")
                .and_then(Kind::of_tag)
            else {
                continue;
            };
            let index = self.datatypes.len();
            self.register(element, Target::Datatype(index))?;
            let (mut identifiers, mut entries) = (Vec::new(), Vec::new());
            for (position, value) in self
                .wrapped(element, "SPECIFIED-VALUES")
                .into_iter()
                .enumerate()
            {
                identifiers.push((
                    self.register(value, Target::EnumValue(index, position))?,
                    unsettled(),
                ));
                entries.push(self.entry(value)?);
            }
            scopes.push((Scope::Values(index), entries));
            self.datatypes.push(Datatype {
                element,
                kind,
                values: identifiers,
            });
        }
        let mut classes: BTreeMap<Class, Vec<(usize, Entry)>> = BTreeMap::new();
        for element in self.wrapped(content, "SPEC-TYPES") {
            check_cancel(self.cancel)?;
            let Some(class) = Class::of_element(self.element(element).local) else {
                continue;
            };
            let index = self.types.len();
            self.register(element, Target::Type(index))?;
            classes
                .entry(class)
                .or_default()
                .push((index, self.entry(element)?));
            let (mut definitions, mut entries, mut found) = (Vec::new(), Vec::new(), Vec::new());
            for definition in self.wrapped(element, "SPEC-ATTRIBUTES") {
                let Some(kind) = self
                    .element(definition)
                    .local
                    .strip_prefix("ATTRIBUTE-DEFINITION-")
                    .and_then(Kind::of_tag)
                else {
                    continue;
                };
                self.register(
                    definition,
                    Target::Definition(self.definitions.len() + found.len()),
                )?;
                entries.push(self.entry(definition)?);
                found.push((
                    definition,
                    kind,
                    self.boolean(definition, "MULTI-VALUED")
                        .is_some_and(|multi| multi.value),
                ));
            }
            scopes.push((Scope::Definitions(self.definitions.len()), entries));
            for (definition, kind, multi) in found {
                definitions.push(self.definitions.len());
                self.definitions.push(Definition {
                    element: definition,
                    kind,
                    name: unsettled(),
                    owner: index,
                    multi,
                });
            }
            self.types.push(SpecType {
                element,
                class,
                name: unsettled(),
                definitions,
            });
        }
        // An XHTML element may state an id; it is an identifier of the document like every other.
        if let Some(xhtml) = self.document.namespace(schema::XHTML_NAMESPACE) {
            for index in 0..self.document.elements() {
                check_cancel(self.cancel)?;
                let Some(attribute) = self
                    .document
                    .element(index)
                    .attributes
                    .iter()
                    .find(|attribute| attribute.namespace == 0 && attribute.local == "id")
                    .filter(|_| self.document.element(index).namespace == xhtml)
                else {
                    continue;
                };
                let identifier = lexical::trim(&attribute.value);
                if !xml::is_ncname(identifier) {
                    return Err(refuse(
                        "reqif_identifier",
                        format!("the id {identifier:?} is no NCName"),
                        attribute.span.start,
                    ));
                }
                if self.targets.insert(identifier, Target::Markup).is_some() {
                    return Err(refuse(
                        "reqif_identifier",
                        format!("the identifier {identifier} is given twice"),
                        attribute.span.start,
                    ));
                }
            }
        }
        for (wrapper, target) in [
            ("SPEC-OBJECTS", Target::Object),
            ("SPEC-RELATIONS", Target::Relation),
            ("SPEC-RELATION-GROUPS", Target::Group),
        ] {
            for element in self.wrapped(content, wrapper) {
                self.register(element, target)?;
            }
        }
        for specification in self.wrapped(content, "SPECIFICATIONS") {
            self.register(specification, Target::Specification)?;
            // Hierarchy nodes nest; the depth is the reader's, so a list of what is still to visit suffices.
            let mut pending = self.wrapped(specification, "CHILDREN");
            while let Some(node) = pending.pop() {
                check_cancel(self.cancel)?;
                self.register(node, Target::Hierarchy)?;
                pending.extend(self.wrapped(node, "CHILDREN"));
            }
        }
        self.unresolved(content)?;
        let unresolved = |name: &str| self.unresolved.contains_key(name);
        let mut settled = Vec::new();
        for (scope, entries) in scopes {
            settled.push((scope, named(entries, &unresolved)));
        }
        for (_, types) in classes {
            let (indexes, entries): (Vec<usize>, Vec<_>) = types.into_iter().unzip();
            settled.push((Scope::Types(indexes), named(entries, &unresolved)));
        }
        for (scope, names) in settled {
            match scope {
                Scope::Values(datatype) => {
                    for (slot, name) in self.datatypes[datatype].values.iter_mut().zip(names) {
                        slot.1 = name;
                    }
                }
                Scope::Definitions(first) => {
                    for (offset, name) in names.into_iter().enumerate() {
                        self.definitions[first + offset].name = name;
                    }
                }
                Scope::Types(indexes) => {
                    for (index, name) in indexes.into_iter().zip(names) {
                        self.types[index].name = name;
                    }
                }
            }
        }
        Ok(())
    }
    /// Every `LOCAL-REF` of the content that names no element of the document. The source and target of a relation
    /// and of a relation group are `GLOBAL-REF`s, which may name an element of another document, and are not counted.
    fn unresolved(&mut self, content: usize) -> Result<()> {
        let mut pending = vec![content];
        let document = self.document;
        while let Some(index) = pending.pop() {
            check_cancel(self.cancel)?;
            let holder = document.element(index).local;
            for child in document
                .element(index)
                .children
                .iter()
                .filter_map(|child| match child {
                    Child::Element(child) => Some(*child),
                    Child::Text(_) => None,
                })
            {
                let element = document.element(child);
                // XHTML is of its own namespace, and so is the content of a tool extension.
                if element.namespace != self.reqif {
                    continue;
                }
                if !element.local.ends_with("-REF") {
                    pending.push(child);
                    continue;
                }
                if matches!(
                    holder,
                    "SOURCE" | "TARGET" | "SOURCE-SPECIFICATION" | "TARGET-SPECIFICATION"
                ) {
                    continue;
                }
                let (text, span) = self.content(child);
                let identifier = lexical::trim(text);
                if self.targets.contains_key(identifier) {
                    continue;
                }
                self.occurrences += 1;
                match self.unresolved.get(identifier) {
                    None => {
                        self.unresolved.insert(identifier, (element.local, span));
                    }
                    Some((first, _)) if *first != element.local => {
                        return Err(refuse(
                            "reqif_reference",
                            format!(
                                "{identifier} is named by a {first} and by a {}, and the document holds no such element",
                                element.local
                            ),
                            span.start,
                        ));
                    }
                    Some(_) => {}
                }
            }
        }
        Ok(())
    }
    /// A `LOCAL-REF`: the element it names in this document.
    fn local(&self, reference: usize) -> Result<(Target, Spanned<String>)> {
        let (text, span) = self.content(reference);
        let identifier = lexical::trim(text);
        match self.targets.get(identifier) {
            Some(target) => Ok((*target, Spanned::new(identifier.to_owned(), span))),
            None if self.unresolved.contains_key(identifier) => {
                Ok((Target::Missing, Spanned::new(identifier.to_owned(), span)))
            }
            None => Err(refuse(
                "reqif_reference",
                format!(
                    "{} names {identifier}, which this document does not hold",
                    self.element(reference).name
                ),
                span.start,
            )),
        }
    }
    fn mismatch(&self, reference: usize, found: Target, at: usize) -> Error {
        refuse(
            "reqif_reference",
            format!("{} names {}", self.element(reference).name, found.word()),
            at,
        )
    }
    /// A `GLOBAL-REF`: carried as written; where it names an element of this document, that element is of the kind expected.
    fn global(&self, reference: usize, expected: Target) -> Result<Spanned<String>> {
        let (text, span) = self.content(reference);
        match self.targets.get(text) {
            Some(found) if *found != expected => Err(self.mismatch(reference, *found, span.start)),
            _ => Ok(Spanned::new(text.to_owned(), span)),
        }
    }
    /// The one reference a wrapper such as `TYPE` holds.
    fn held(&self, index: usize, wrapper: &str) -> Result<usize> {
        self.wrapped(index, wrapper)
            .first()
            .copied()
            .ok_or_else(|| {
                refuse(
                    "reqif_schema",
                    format!("{} requires {wrapper}", self.element(index).name),
                    self.element(index).span.start,
                )
            })
    }
    /// The type of an element and its key; the identifier, and no type, where the document does not hold it.
    fn spec_type(&self, index: usize, class: Class) -> Result<(Option<usize>, Spanned<String>)> {
        let reference = self.held(index, "TYPE")?;
        match self.local(reference)? {
            (Target::Type(found), at) if self.types[found].class == class => Ok((
                Some(found),
                Spanned {
                    value: self.types[found].name.key.value.clone(),
                    span: at.span,
                },
            )),
            (Target::Missing, at) => Ok((None, at)),
            (found, at) => {
                Err(self.mismatch(reference, found, at.span.map_or(0, |span| span.start)))
            }
        }
    }
    /// The members of an element the view keys by a name: as [`Reader::common`], with the flag and the stated name where the key is the identifier.
    fn keyed(&self, index: usize, name: &Named) -> Result<Vec<Member>> {
        let mut members = self.common(index, true, false)?;
        if name.by_identifier {
            members.insert(
                1,
                fixed(
                    "keyed-by",
                    string(Spanned::derived("identifier".to_owned())),
                ),
            );
        }
        if let Some(stated) = &name.stated {
            members.insert(3, fixed("long-name", string(stated.clone())));
        }
        Ok(members)
    }
    /// The members every identifiable element has, in the order the residue lists them.
    fn common(&self, index: usize, identifier: bool, long_name: bool) -> Result<Vec<Member>> {
        let mut members = Vec::new();
        if identifier {
            members.push(fixed(
                "identifier",
                Residue::Identifier(self.lexeme(index, "IDENTIFIER")?),
            ));
        }
        members.push(fixed(
            "last-change",
            Residue::Time(self.lexeme(index, "LAST-CHANGE")?),
        ));
        if long_name && let Some(name) = self.exact(index, "LONG-NAME") {
            members.push(fixed("long-name", string(name)));
        }
        if let Some(description) = self.exact(index, "DESC") {
            members.push(fixed("desc", string(description)));
        }
        if let Some(alternative) = self
            .wrapped(index, "ALTERNATIVE-ID")
            .first()
            .and_then(|alternative| self.exact(*alternative, "IDENTIFIER"))
        {
            members.push(fixed("alternative-id", string(alternative)));
        }
        Ok(members)
    }
    /// One `ATTRIBUTE-VALUE-…`, with its definition and the definition's key. A value that cannot be typed is a unit:
    /// one whose definition the document does not hold (keyed by that identifier), or an enumeration value whose datatype
    /// or a value it names the document does not hold.
    fn value(
        &self,
        element: usize,
        within: Within,
    ) -> Result<(Option<usize>, Spanned<String>, Read)> {
        let found = self.element(element);
        let kind = found
            .local
            .strip_prefix("ATTRIBUTE-VALUE-")
            .and_then(Kind::of_tag)
            .ok_or_else(|| {
                refuse(
                    "reqif_schema",
                    format!("{} is no attribute value", found.name),
                    found.span.start,
                )
            })?;
        let reference = self.held(element, "DEFINITION")?;
        let another = |at: usize| {
            refuse(
                "reqif_reference",
                "a default value names another definition than the one it belongs to",
                at,
            )
        };
        let (index, at) = match (self.local(reference)?, within) {
            ((Target::Definition(index), at), _) => (index, at),
            ((Target::Missing, at), Within::Type(_)) => {
                return Ok((None, at, Read::Unit(self.unit(element)?)));
            }
            ((Target::Missing, at), Within::Default(_)) => {
                return Err(another(at.span.map_or(0, |span| span.start)));
            }
            ((other, at), _) => {
                return Err(self.mismatch(reference, other, at.span.map_or(0, |span| span.start)));
            }
        };
        let definition = &self.definitions[index];
        let place = at.span.as_ref().map_or(found.span.start, |span| span.start);
        let key = Spanned {
            value: definition.name.key.value.clone(),
            span: at.span,
        };
        if definition.kind != kind {
            return Err(refuse(
                "reqif_reference",
                format!(
                    "{} names a definition of kind {}",
                    self.element(reference).name,
                    definition.kind.word()
                ),
                place,
            ));
        }
        match within {
            Within::Default(own) if own != index => return Err(another(place)),
            Within::Type(owner) if owner != Some(definition.owner) => {
                return Err(refuse(
                    "reqif_reference",
                    format!(
                        "the definition {} is not one of the element's type",
                        definition.name.key.value
                    ),
                    place,
                ));
            }
            _ => {}
        }
        let datatype = self.datatype(definition)?;
        // A value outside the bounds of its datatype (10.8.25, 10.8.26, 10.8.28) is carried: the schema cannot state the
        // bounds, so the document is valid, and what the value is does not depend on them.
        let read = match kind {
            Kind::String => Read::String(self.exact(element, "THE-VALUE").ok_or_else(|| {
                refuse(
                    "reqif_schema",
                    "an attribute value requires THE-VALUE",
                    found.span.start,
                )
            })?),
            Kind::Integer => Read::Integer(self.number(element, "THE-VALUE", false)?),
            Kind::Real => Read::Real(self.number(element, "THE-VALUE", true)?),
            Kind::Boolean => {
                Read::Boolean(self.boolean(element, "THE-VALUE").ok_or_else(|| {
                    refuse(
                        "reqif_schema",
                        "an attribute value requires THE-VALUE",
                        found.span.start,
                    )
                })?)
            }
            Kind::Date => Read::Date(self.lexeme(element, "THE-VALUE")?),
            Kind::Enumeration => {
                let Some(datatype) = datatype else {
                    return Ok((Some(index), key, Read::Unit(self.unit(element)?)));
                };
                let mut names: Vec<Spanned<String>> = Vec::new();
                for reference in self.wrapped(element, "VALUES") {
                    // 10.8.15 constraint [2]: each value is one of the datatype's specified values.
                    match self.local(reference)? {
                        (Target::EnumValue(owner, position), at)
                            if std::ptr::eq(&self.datatypes[owner], datatype) =>
                        {
                            names.push(Spanned {
                                value: datatype.values[position].1.key.value.clone(),
                                span: at.span,
                            })
                        }
                        (Target::Missing, _) => {
                            return Ok((Some(index), key, Read::Unit(self.unit(element)?)));
                        }
                        (other, at) => {
                            return Err(self.mismatch(
                                reference,
                                other,
                                at.span.map_or(place, |span| span.start),
                            ));
                        }
                    }
                }
                // 10.8.15 constraint [1] gives a single-valued enumeration at most one value; more are carried as a set, as stated.
                Read::Enumeration(names, definition.multi)
            }
            Kind::Xhtml => {
                let holder = self.child(element, "THE-VALUE").ok_or_else(|| {
                    refuse(
                        "reqif_schema",
                        "an XHTML value requires THE-VALUE",
                        found.span.start,
                    )
                })?;
                let original = match self.child(element, "THE-ORIGINAL-VALUE") {
                    Some(holder) => Some(xhtml::read(self.document, holder)?),
                    None => None,
                };
                Read::Xhtml {
                    value: xhtml::read(self.document, holder)?,
                    simplified: self.boolean(element, "IS-SIMPLIFIED"),
                    original,
                }
            }
        };
        Ok((Some(index), key, read))
    }
    /// The element of an attribute value as one unit: canonical spelling of what is written, with every binding it uses.
    fn unit(&self, element: usize) -> Result<Spanned<String>> {
        let mut out = xml::Writer::new(self.carried);
        self.document
            .canonical(element, &super::ASSUMED, &mut out)?;
        let unit = String::from_utf8(out.finish())
            .map_err(|_| Error::invalid("utf8", "an attribute value is not UTF-8"))?;
        Ok(Spanned::new(unit, self.element(element).span.clone()))
    }
    /// The datatype of a definition: the one its `TYPE` names, of the definition's kind; none where the document does not hold it.
    fn datatype(&self, definition: &Definition) -> Result<Option<&Datatype<'d>>> {
        let reference = self.held(definition.element, "TYPE")?;
        match self.local(reference)? {
            (Target::Datatype(index), _) if self.datatypes[index].kind == definition.kind => {
                Ok(Some(&self.datatypes[index]))
            }
            (Target::Missing, _) => Ok(None),
            (other, at) => {
                Err(self.mismatch(reference, other, at.span.map_or(0, |span| span.start)))
            }
        }
    }
    /// The values of an element with attributes, in document order: at most one a definition (guide 2.19). Each with
    /// its definition and the key of that definition.
    fn values(&self, index: usize, owner: Option<usize>) -> Result<Vec<Valued>> {
        let (mut values, mut seen) = (Vec::new(), BTreeSet::new());
        for element in self.wrapped(index, "VALUES") {
            check_cancel(self.cancel)?;
            let (definition, name, read) = self.value(element, Within::Type(owner))?;
            // A key names one definition, or one identifier the document does not hold.
            if !seen.insert(name.value.clone()) {
                return Err(refuse(
                    "reqif_value",
                    format!("{} has two values", name.value),
                    self.element(element).span.start,
                ));
            }
            values.push((definition, name, read));
        }
        Ok(values)
    }
    fn values_residue(
        &self,
        index: usize,
        owner: Option<usize>,
        members: &mut Vec<Member>,
    ) -> Result<()> {
        let values = self.values(index, owner)?;
        if !values.is_empty() {
            members.push(fixed(
                "values",
                Residue::Map(
                    values
                        .into_iter()
                        .map(|(_, name, read)| Member {
                            name,
                            value: read.into_residue(),
                        })
                        .collect(),
                ),
            ));
        }
        Ok(())
    }
    fn header(&self) -> Result<Residue> {
        let root = self.document.root();
        let header = self
            .child(root, "THE-HEADER")
            .and_then(|holder| self.child(holder, "REQ-IF-HEADER"))
            .ok_or_else(|| {
                refuse(
                    "reqif_schema",
                    "REQ-IF requires THE-HEADER",
                    self.element(root).span.start,
                )
            })?;
        let mut members = vec![fixed(
            "identifier",
            Residue::Identifier(self.lexeme(header, "IDENTIFIER")?),
        )];
        for (element, name) in [
            ("COMMENT", "comment"),
            ("CREATION-TIME", "creation-time"),
            ("REPOSITORY-ID", "repository-id"),
            ("REQ-IF-TOOL-ID", "req-if-tool-id"),
            ("REQ-IF-VERSION", "req-if-version"),
            ("SOURCE-TOOL-ID", "source-tool-id"),
            ("TITLE", "title"),
        ] {
            let Some(found) = self.child(header, element) else {
                continue;
            };
            let (text, span) = self.content(found);
            members.push(fixed(
                name,
                match element {
                    "CREATION-TIME" => {
                        Residue::Time(Spanned::new(lexical::trim(text).to_owned(), span))
                    }
                    // 9.2.3 constraint [1]: the value of reqIFVersion is "1.0"; the schema fixes it.
                    "REQ-IF-VERSION" if text != "1.0" => {
                        return Err(refuse(
                            "reqif_version",
                            format!("REQ-IF-VERSION is {text:?}, not 1.0"),
                            span.start,
                        ));
                    }
                    _ => string(Spanned::new(text.to_owned(), span)),
                },
            ));
        }
        Ok(Residue::Map(members))
    }
    fn datatypes(&self) -> Result<Vec<Member>> {
        let mut members = Vec::new();
        for datatype in &self.datatypes {
            let element = datatype.element;
            let mut own = vec![fixed(
                "kind",
                string(Spanned::new(
                    datatype.kind.word().to_owned(),
                    self.tag(element),
                )),
            )];
            own.extend(self.common(element, false, true)?);
            match datatype.kind {
                Kind::String => own.push(fixed(
                    "max-length",
                    Residue::Number(self.number(element, "MAX-LENGTH", false)?),
                )),
                Kind::Integer => {
                    for (attribute, name) in [("MIN", "min"), ("MAX", "max")] {
                        own.push(fixed(
                            name,
                            Residue::Number(self.number(element, attribute, false)?),
                        ));
                    }
                }
                Kind::Real => {
                    own.push(fixed(
                        "accuracy",
                        Residue::Number(self.number(element, "ACCURACY", false)?),
                    ));
                    for (attribute, name) in [("MIN", "min"), ("MAX", "max")] {
                        own.push(fixed(
                            name,
                            Residue::Number(self.number(element, attribute, true)?),
                        ));
                    }
                }
                Kind::Enumeration => {
                    let mut values = Vec::new();
                    for (value, (_, name)) in self
                        .wrapped(element, "SPECIFIED-VALUES")
                        .into_iter()
                        .zip(&datatype.values)
                    {
                        let mut one = self.keyed(value, name)?;
                        let embedded = self.held(value, "PROPERTIES")?;
                        one.push(fixed(
                            "key",
                            Residue::Number(self.number(embedded, "KEY", false)?),
                        ));
                        one.push(fixed(
                            "other-content",
                            string(self.exact(embedded, "OTHER-CONTENT").ok_or_else(|| {
                                refuse(
                                    "reqif_schema",
                                    "EMBEDDED-VALUE requires OTHER-CONTENT",
                                    self.element(embedded).span.start,
                                )
                            })?),
                        ));
                        values.push(Member {
                            name: name.key.clone(),
                            value: Residue::Map(one),
                        });
                    }
                    if !values.is_empty() {
                        own.push(fixed("values", Residue::Map(values)));
                    }
                }
                Kind::Boolean | Kind::Date | Kind::Xhtml => {}
            }
            members.push(Member {
                name: self.lexeme(element, "IDENTIFIER")?,
                value: Residue::Map(own),
            });
        }
        Ok(members)
    }
    fn types(&self) -> Result<Vec<Member>> {
        let mut classes = Vec::new();
        for class in Class::ALL {
            let mut members = Vec::new();
            for spec_type in self
                .types
                .iter()
                .filter(|spec_type| spec_type.class == class)
            {
                check_cancel(self.cancel)?;
                let mut own = self.keyed(spec_type.element, &spec_type.name)?;
                let mut attributes = Vec::new();
                for definition in spec_type
                    .definitions
                    .iter()
                    .map(|definition| (*definition, &self.definitions[*definition]))
                {
                    let (position, definition) = definition;
                    let element = definition.element;
                    let mut one = vec![fixed(
                        "kind",
                        string(Spanned::new(
                            definition.kind.word().to_owned(),
                            self.tag(element),
                        )),
                    )];
                    one.extend(self.keyed(element, &definition.name)?);
                    // The identifier the reference names: the datatype's, or one the document does not hold.
                    self.datatype(definition)?;
                    let (named, span) = self.content(self.held(element, "TYPE")?);
                    one.push(fixed(
                        "datatype",
                        string(Spanned::new(lexical::trim(named).to_owned(), span)),
                    ));
                    for (attribute, name) in [
                        ("IS-EDITABLE", "is-editable"),
                        ("MULTI-VALUED", "multi-valued"),
                    ] {
                        if let Some(value) = self.boolean(element, attribute) {
                            one.push(fixed(name, Residue::Boolean(value)));
                        }
                    }
                    if let Some(default) = self.wrapped(element, "DEFAULT-VALUE").first() {
                        one.push(fixed(
                            "default",
                            self.value(*default, Within::Default(position))?
                                .2
                                .into_residue(),
                        ));
                    }
                    attributes.push(Member {
                        name: definition.name.key.clone(),
                        value: Residue::Map(one),
                    });
                }
                if !attributes.is_empty() {
                    own.push(fixed("attributes", Residue::Map(attributes)));
                }
                members.push(Member {
                    name: spec_type.name.key.clone(),
                    value: Residue::Map(own),
                });
            }
            if !members.is_empty() {
                classes.push(fixed(class.word(), Residue::Map(members)));
            }
        }
        Ok(classes)
    }
    fn items(&self, content: usize) -> Result<Vec<Item>> {
        let mut items = Vec::new();
        for element in self.wrapped(content, "SPEC-OBJECTS") {
            check_cancel(self.cancel)?;
            let (owner, kind) = self.spec_type(element, Class::Object)?;
            let mut item = Item {
                id: self.lexeme(element, "IDENTIFIER")?,
                kind: Some(kind),
                title: None,
                text: None,
                attributes: Vec::new(),
                residue: self.common(element, false, true)?,
            };
            let (mut beside, mut units) = (Vec::new(), Vec::new());
            for (definition, name, read) in self.values(element, owner)? {
                let kept = read.beside();
                if !kept.is_empty() {
                    beside.push(Member {
                        name: name.clone(),
                        value: Residue::Map(kept),
                    });
                }
                // Guide 2.4 (non-normative): ReqIF.Text is the text of a requirement and ReqIF.Name its short text. These
                // are long names: a definition keyed by its identifier is neither, whatever the identifier.
                let named = definition
                    .is_some_and(|definition| !self.definitions[definition].name.by_identifier);
                match read {
                    Read::Unit(unit) => units.push(Member {
                        name,
                        value: Residue::Opaque(unit),
                    }),
                    Read::Xhtml { value, .. } if named && name.value == self.options.text => {
                        item.text = Some(value)
                    }
                    Read::Xhtml { value, .. } if named && name.value == self.options.title => {
                        item.title = Some(match Read::plain(&value) {
                            Some(run) => Title::Plain(run.clone()),
                            None => Title::Marked(value),
                        })
                    }
                    Read::String(value) if named && name.value == self.options.title => {
                        item.title = Some(Title::Plain(value))
                    }
                    read => item.attributes.push(Attribute {
                        name,
                        value: read.into_value(),
                    }),
                }
            }
            if !units.is_empty() {
                item.residue.push(fixed("values", Residue::Map(units)));
            }
            if !beside.is_empty() {
                item.residue.push(fixed("xhtml", Residue::Map(beside)));
            }
            self.keep(&item)?;
            items.push(item);
        }
        Ok(items)
    }
    fn links(&self, content: usize) -> Result<Vec<Link>> {
        let (mut links, mut seen) = (Vec::new(), BTreeSet::new());
        for element in self.wrapped(content, "SPEC-RELATIONS") {
            check_cancel(self.cancel)?;
            let (owner, kind) = self.spec_type(element, Class::Relation)?;
            let (source, target) = (
                self.global(self.held(element, "SOURCE")?, Target::Object)?,
                self.global(self.held(element, "TARGET")?, Target::Object)?,
            );
            // The view identifies a link by type, source and target.
            if !seen.insert((
                kind.value.clone(),
                source.value.clone(),
                target.value.clone(),
            )) {
                return Err(refuse(
                    "reqif_relation_duplicate",
                    format!(
                        "two relations read {} {} {}",
                        source.value, kind.value, target.value
                    ),
                    self.element(element).span.start,
                ));
            }
            let mut residue = self.common(element, true, true)?;
            self.values_residue(element, owner, &mut residue)?;
            let link = Link {
                kind,
                source,
                target,
                condition: None,
                residue,
            };
            self.keep(&link)?;
            links.push(link);
        }
        Ok(links)
    }
    fn outline(&self, nodes: Vec<usize>, depth: u64) -> Result<Vec<Outline>> {
        if depth > xml::MAX_DEPTH {
            return Err(Error::limit("ReqIF hierarchy depth"));
        }
        let mut outline = Vec::new();
        for element in nodes {
            check_cancel(self.cancel)?;
            let reference = self.held(element, "OBJECT")?;
            let object = match self.local(reference)? {
                (Target::Object | Target::Missing, object) => object,
                (other, at) => {
                    return Err(self.mismatch(
                        reference,
                        other,
                        at.span.map_or(0, |span| span.start),
                    ));
                }
            };
            let mut residue = self.common(element, true, true)?;
            for (attribute, name) in [
                ("IS-EDITABLE", "is-editable"),
                ("IS-TABLE-INTERNAL", "is-table-internal"),
            ] {
                if let Some(value) = self.boolean(element, attribute) {
                    residue.push(fixed(name, Residue::Boolean(value)));
                }
            }
            let mut editable = Vec::new();
            for reference in self.wrapped(element, "EDITABLE-ATTS") {
                let kind = self
                    .element(reference)
                    .local
                    .strip_prefix("ATTRIBUTE-DEFINITION-")
                    .and_then(|rest| rest.strip_suffix("-REF"))
                    .and_then(Kind::of_tag);
                match self.local(reference)? {
                    (Target::Definition(index), at)
                        if Some(self.definitions[index].kind) == kind =>
                    {
                        editable.push(string(at))
                    }
                    (Target::Missing, at) => editable.push(string(at)),
                    (other, at) => {
                        return Err(self.mismatch(
                            reference,
                            other,
                            at.span.map_or(0, |span| span.start),
                        ));
                    }
                }
            }
            if !editable.is_empty() {
                residue.push(fixed("editable-atts", Residue::List(editable)));
            }
            outline.push(Outline {
                content: Content::Item(object),
                outline: self.outline(self.wrapped(element, "CHILDREN"), depth + 1)?,
                residue,
            });
        }
        Ok(outline)
    }
    fn documents(&self, content: usize) -> Result<Vec<Specification>> {
        let mut documents = Vec::new();
        for element in self.wrapped(content, "SPECIFICATIONS") {
            let (owner, kind) = self.spec_type(element, Class::Specification)?;
            let mut residue = self.common(element, false, false)?;
            self.values_residue(element, owner, &mut residue)?;
            let document = Specification {
                id: Some(self.lexeme(element, "IDENTIFIER")?),
                title: self.exact(element, "LONG-NAME"),
                kind: Some(kind),
                outline: self.outline(self.wrapped(element, "CHILDREN"), 0)?,
                residue,
            };
            self.keep(&document)?;
            documents.push(document);
        }
        Ok(documents)
    }
    fn groups(&self, content: usize) -> Result<Vec<Member>> {
        let mut members = Vec::new();
        for element in self.wrapped(content, "SPEC-RELATION-GROUPS") {
            check_cancel(self.cancel)?;
            let mut own = self.common(element, false, true)?;
            own.push(fixed(
                "type",
                string(self.spec_type(element, Class::Group)?.1),
            ));
            for (wrapper, name) in [
                ("SOURCE-SPECIFICATION", "source"),
                ("TARGET-SPECIFICATION", "target"),
            ] {
                own.push(fixed(
                    name,
                    string(self.global(self.held(element, wrapper)?, Target::Specification)?),
                ));
            }
            let mut relations = Vec::new();
            for reference in self.wrapped(element, "SPEC-RELATIONS") {
                match self.local(reference)? {
                    (Target::Relation | Target::Missing, relation) => {
                        relations.push(string(relation))
                    }
                    (other, at) => {
                        return Err(self.mismatch(
                            reference,
                            other,
                            at.span.map_or(0, |span| span.start),
                        ));
                    }
                }
            }
            if !relations.is_empty() {
                own.push(fixed("relations", Residue::List(relations)));
            }
            members.push(Member {
                name: self.lexeme(element, "IDENTIFIER")?,
                value: Residue::Map(own),
            });
        }
        Ok(members)
    }
    /// Each `REQ-IF-TOOL-EXTENSION` as one opaque unit: its content in canonical spelling (9.2.4: content unspecified).
    fn extensions(&self) -> Result<Vec<Residue>> {
        let (mut units, mut left) = (Vec::new(), self.carried);
        for extension in self.wrapped(self.document.root(), "TOOL-EXTENSIONS") {
            check_cancel(self.cancel)?;
            // A unit declares every binding in scope, so it can be longer than its source: the sum is bounded.
            let mut out = xml::Writer::new(left);
            for child in self.children(extension) {
                self.document.canonical(child, &super::ASSUMED, &mut out)?;
            }
            left -= out.len() as u64;
            let unit = String::from_utf8(out.finish())
                .map_err(|_| Error::invalid("utf8", "a tool extension is not UTF-8"))?;
            units.push(Residue::Opaque(Spanned::new(
                unit,
                self.element(extension).span.clone(),
            )));
        }
        Ok(units)
    }
}
/// The view of a well-formed document; the document is held to the schema first. `budget` is charged for what the
/// view keeps, as it is read.
pub(crate) fn view<'d>(
    document: &'d Document<'_>,
    options: &'d Options,
    carried: u64,
    budget: Budget<'d>,
    cancel: &'d dyn Cancellation,
) -> Result<View> {
    schema::validate(document, cancel)?;
    let root = document.root();
    let reqif = document.namespace(schema::REQIF_NAMESPACE).unwrap_or(0);
    let mut reader = Reader {
        document,
        reqif,
        options,
        cancel,
        carried,
        targets: HashMap::new(),
        unresolved: BTreeMap::new(),
        occurrences: 0,
        datatypes: Vec::new(),
        definitions: Vec::new(),
        types: Vec::new(),
        budget: Some(std::cell::RefCell::new(budget)),
    };
    let content = reader
        .child(root, "CORE-CONTENT")
        .and_then(|holder| reader.child(holder, "REQ-IF-CONTENT"))
        .ok_or_else(|| {
            refuse(
                "reqif_schema",
                "REQ-IF requires CORE-CONTENT",
                document.element(root).span.start,
            )
        })?;
    reader.collect(content)?;
    let reader = reader;
    let mut residue = vec![fixed("header", reader.header()?)];
    reader.keep(&residue)?;
    for attribute in &document.element(root).attributes {
        let name = match (
            document.namespace_name(attribute.namespace),
            attribute.local,
        ) {
            (xml::XML_NAMESPACE, "lang") => "lang",
            (schema::XSI_NAMESPACE, "schemaLocation") => "schema-location",
            _ => continue,
        };
        residue.push(fixed(
            name,
            string(Spanned::new(
                attribute.value.to_string(),
                attribute.span.clone(),
            )),
        ));
    }
    // The root's two attributes in a fixed order, whatever order the document writes them in.
    residue[1..].sort_by(|left, right| left.name.value.cmp(&right.name.value));
    for (name, members) in [
        ("datatypes", reader.datatypes()?),
        ("types", reader.types()?),
    ] {
        reader.keep(&members)?;
        if !members.is_empty() {
            residue.push(fixed(name, Residue::Map(members)));
        }
    }
    let (items, links, documents) = (
        reader.items(content)?,
        reader.links(content)?,
        reader.documents(content)?,
    );
    let groups = reader.groups(content)?;
    reader.keep(&groups)?;
    if !groups.is_empty() {
        residue.push(fixed("relation-groups", Residue::Map(groups)));
    }
    let extensions = reader.extensions()?;
    reader.keep(&extensions)?;
    if !extensions.is_empty() {
        residue.push(fixed("tool-extensions", Residue::List(extensions)));
    }
    let unresolved: Vec<Member> = reader
        .unresolved
        .iter()
        .map(|(identifier, (reference, span))| Member {
            name: Spanned::new((*identifier).to_owned(), span.clone()),
            value: string(Spanned::new((*reference).to_owned(), span.clone())),
        })
        .collect();
    if !unresolved.is_empty() {
        residue.push(fixed("unresolved", Residue::Map(unresolved)));
    }
    Ok(View {
        items,
        links,
        documents,
        residue,
    })
}
/// How many `LOCAL-REF`s of a schema-valid document name an element the document does not hold.
pub(crate) fn unresolved_references(
    document: &Document<'_>,
    options: &Options,
    cancel: &dyn Cancellation,
) -> Result<usize> {
    schema::validate(document, cancel)?;
    let reqif = document.namespace(schema::REQIF_NAMESPACE).unwrap_or(0);
    let mut reader = Reader {
        document,
        reqif,
        options,
        cancel,
        carried: 0,
        targets: HashMap::new(),
        unresolved: BTreeMap::new(),
        occurrences: 0,
        datatypes: Vec::new(),
        definitions: Vec::new(),
        types: Vec::new(),
        budget: None,
    };
    let Some(content) = reader
        .child(document.root(), "CORE-CONTENT")
        .and_then(|holder| reader.child(holder, "REQ-IF-CONTENT"))
    else {
        return Ok(0);
    };
    reader.collect(content)?;
    Ok(reader.occurrences)
}
