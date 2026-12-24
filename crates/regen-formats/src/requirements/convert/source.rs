// SPDX-License-Identifier: Apache-2.0
//! Out of a format: the view its package read, without what only that format has. Each function refuses
//! what its format states and no other format can take, drops residue and opaque units outside items
//! under `format-residue-loss`, and leaves names and text as the source wrote them for the target's step.
use super::super::loss::{AUTHORED, Loss, Losses, NORMALIZATION, RESIDUE, token};
use super::super::mapping::Mapping;
use super::super::view::{Attribute, Content, Member, Node, Residue, Spanned, Title, Value, View};
use super::Codes;
use crate::source::unsupported;
use crate::{Context, Profile};
use regen_core::{Cancellation, Result, contracts::Limits};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// The excluding rules of the tables out of ReqIF, by kind and condition: residue, and the key written a second time.
const REQIF_RESIDUE: super::super::loss::By = ("reqif/meta", "also a specification's type");
const FOREIGN_ID: super::super::loss::By = ("reqif/string", "ReqIF.ForeignID equal to the id");
fn at(span: &Option<Range<usize>>) -> usize {
    span.as_ref().map_or(0, |span| span.start)
}
fn find<'m>(members: &'m [Member], name: &str) -> &'m [Member] {
    members
        .iter()
        .find(|member| member.name.value == name)
        .and_then(|member| match &member.value {
            Residue::Map(members) => Some(members.as_slice()),
            _ => None,
        })
        .unwrap_or(&[])
}
/// The first `DEFAULT-VALUE` among the attribute definitions of a ReqIF view.
fn default_value(residue: &[Member]) -> Option<&Spanned<String>> {
    find(residue, "types")
        .iter()
        .filter_map(|class| match &class.value {
            Residue::Map(types) => Some(types),
            _ => None,
        })
        .flatten()
        .filter_map(|kind| match &kind.value {
            Residue::Map(fields) => Some(find(fields, "attributes")),
            _ => None,
        })
        .flatten()
        .find_map(|definition| match &definition.value {
            Residue::Map(fields) => fields
                .iter()
                .find(|field| field.name.value == "default")
                .map(|field| &field.name),
            _ => None,
        })
}
/// The definitions of a ReqIF view that are keyed by their identifier, because the document gives them no name that is
/// present and unique in its scope. An identifier is no name: a conversion presents one as a name only where the
/// mapping says which name it is.
#[derive(Default)]
struct Unnamed {
    types: BTreeSet<String>,
    links: BTreeSet<String>,
    /// By type and attribute.
    attributes: BTreeSet<(String, String)>,
    /// The enumeration values of an attribute, by type and attribute.
    values: BTreeMap<(String, String), BTreeSet<String>>,
    /// The spec object and relation types the document defines. A type it names and does not define is an unresolved
    /// reference of a fragment: the view holds its identifier, which is no name either.
    defined_types: BTreeSet<String>,
    defined_links: BTreeSet<String>,
}
impl Unnamed {
    fn type_unnamed(&self, kind: &str) -> bool {
        self.types.contains(kind) || !self.defined_types.contains(kind)
    }
    fn link_unnamed(&self, kind: &str) -> bool {
        self.links.contains(kind) || !self.defined_links.contains(kind)
    }
}
/// The excluding row of the uninterpreted units of a ReqIF document. A value whose definition, datatype or enumeration value the
/// document lacks (an unresolved reference of a fragment) is such a unit, under its holder's residue at `values/IDENT`.
const REQIF_UNIT: super::super::loss::By = ("reqif/opaque", "");
/// State a holder's residue as dropped: its uninterpreted units by their own row, the rest as residue.
fn residue(members: &[Member], base: &str, loss: &Loss, losses: &mut Losses) -> Result<()> {
    if let Some(values) = members.iter().find(|member| member.name.value == "values")
        && let Residue::Map(entries) = &values.value
    {
        for entry in entries
            .iter()
            .filter(|entry| matches!(entry.value, Residue::Opaque(_)))
        {
            loss.require(
                RESIDUE,
                &format!(
                    "the value of {}, whose definition the document lacks",
                    entry.name.value
                ),
                at(&entry.name.span),
            )?;
            losses.drop_by(
                format!("{base}/values/{}", token(&entry.name.value)),
                RESIDUE,
                REQIF_UNIT,
            );
        }
    }
    losses.drop_by(base.to_owned(), RESIDUE, REQIF_RESIDUE);
    Ok(())
}
fn keyed_by_identifier(fields: &[Member]) -> bool {
    fields.iter().any(|field| {
        field.name.value == "keyed-by"
            && matches!(&field.value, Residue::String(text) if text.value == "identifier")
    })
}
impl Unnamed {
    fn of(residue: &[Member]) -> Self {
        let mut unnamed = Self::default();
        let (datatypes, types) = (find(residue, "datatypes"), find(residue, "types"));
        unnamed.defined_types = find(types, "spec-object")
            .iter()
            .map(|kind| kind.name.value.clone())
            .collect();
        unnamed.defined_links = find(types, "spec-relation")
            .iter()
            .map(|kind| kind.name.value.clone())
            .collect();
        for kind in find(types, "spec-relation") {
            if matches!(&kind.value, Residue::Map(fields) if keyed_by_identifier(fields)) {
                unnamed.links.insert(kind.name.value.clone());
            }
        }
        for kind in find(types, "spec-object") {
            let Residue::Map(fields) = &kind.value else {
                continue;
            };
            if keyed_by_identifier(fields) {
                unnamed.types.insert(kind.name.value.clone());
            }
            for definition in find(fields, "attributes") {
                let Residue::Map(own) = &definition.value else {
                    continue;
                };
                let key = (kind.name.value.clone(), definition.name.value.clone());
                if keyed_by_identifier(own) {
                    unnamed.attributes.insert(key.clone());
                }
                let datatype = own
                    .iter()
                    .find(|field| field.name.value == "datatype")
                    .and_then(|field| match &field.value {
                        Residue::String(id) | Residue::Identifier(id) => Some(id.value.as_str()),
                        _ => None,
                    });
                let flagged: BTreeSet<String> = datatype.map_or(&[][..], |id| find(find(datatypes, id), "values")).iter().filter(|value| matches!(&value.value, Residue::Map(fields) if keyed_by_identifier(fields))).map(|value| value.name.value.clone()).collect();
                if !flagged.is_empty() {
                    unnamed.values.insert(key, flagged);
                }
            }
        }
        unnamed
    }
}
/// Whether the mapping says which shared name a name of the format is.
fn mapped(names: &super::super::mapping::Names, own: &str) -> bool {
    names.0.iter().any(|(_, name)| name.as_deref() == Some(own))
}
/// A ReqIF document as the shared view. A spec object that holds only a chapter name (guide 2.4: `ReqIF.ChapterName`) and is
/// placed once is the heading of its place, labelled with its identifier.
#[cfg(feature = "reqif")]
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: independent source, target and execution controls on the existing conversion interface"
)]
pub(super) fn reqif(
    bytes: &[u8],
    context: &Context<'_>,
    mapping: &Mapping,
    loss: &Loss,
    losses: &mut Losses,
    codes: &Codes,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<View> {
    let mut view = super::super::to_view(Profile::Reqif, bytes, context, limits, cancel)?;
    if let Some(first) = view.residue.first() {
        loss.require(
            RESIDUE,
            "the header, the definitions and the identifiers of a ReqIF document",
            at(&first.name.span),
        )?;
        losses.drop_by("/reqif", RESIDUE, REQIF_RESIDUE);
    }
    if let Some(default) = default_value(&view.residue) {
        loss.require(AUTHORED, "a DEFAULT-VALUE, which stands for values the document does not state and is not applied", at(&default.span))?;
    }
    let unnamed = Unnamed::of(&view.residue);
    view.residue.clear();
    // Headings: placed once, no title, no text, no link, nothing but the chapter name and the foreign identifier.
    let heading = mapping.reqif.heading_attribute.as_str();
    let foreign = |id: &str, attribute: &Attribute| {
        attribute.name.value == "ReqIF.ForeignID"
            && matches!(&attribute.value, Value::String(text) if text.value == id)
    };
    let headings: BTreeMap<String, Spanned<String>> = {
        let linked: BTreeSet<&str> = view
            .links
            .iter()
            .flat_map(|link| [link.source.value.as_str(), link.target.value.as_str()])
            .collect();
        let mut placed: BTreeMap<&str, usize> = BTreeMap::new();
        let mut stack: Vec<&Node> = view
            .documents
            .iter()
            .flat_map(|document| document.outline.iter())
            .collect();
        while let Some(node) = stack.pop() {
            if let Content::Item(id) = &node.content {
                *placed.entry(id.value.as_str()).or_default() += 1;
            }
            stack.extend(node.outline.iter());
        }
        view.items
            .iter()
            .filter(|item| {
                item.title.is_none()
                    && item.text.is_none()
                    && !linked.contains(item.id.value.as_str())
                    && placed.get(item.id.value.as_str()) == Some(&1)
            })
            .filter_map(|item| {
                let mut chapter = None;
                for attribute in &item.attributes {
                    match &attribute.value {
                        Value::Plain(text) | Value::String(text)
                            if attribute.name.value == heading =>
                        {
                            chapter = Some(text.clone())
                        }
                        _ if foreign(&item.id.value, attribute) => {}
                        _ => return None,
                    }
                }
                chapter.map(|chapter| (item.id.value.clone(), chapter))
            })
            .collect()
    };
    let mut items = Vec::with_capacity(view.items.len());
    for mut item in std::mem::take(&mut view.items) {
        let (id, base) = (
            item.id.value.clone(),
            format!("/items/{}", token(&item.id.value)),
        );
        if !item.residue.is_empty() {
            residue(&item.residue, &format!("{base}/reqif"), loss, losses)?;
            item.residue.clear();
        }
        if headings.contains_key(&id) {
            if item
                .attributes
                .iter()
                .any(|attribute| foreign(&id, attribute))
            {
                losses.drop_by(
                    format!("{base}/attributes/ReqIF.ForeignID"),
                    RESIDUE,
                    FOREIGN_ID,
                );
            }
            // The heading object is ReqIF's spelling of a section: the object goes, value by value; its chapter name and its
            // identifier are moved to the section where the outline places it. The chapter attribute's key does not return.
            if let Some(rule) = codes.heading {
                for part in ["", "/type", "/attributes"] {
                    losses.drop_by(format!("{base}{part}"), RESIDUE, rule);
                }
                losses.drop_by(
                    format!("{base}/attributes/{}", token(heading)),
                    NORMALIZATION,
                    rule,
                );
            }
            continue;
        }
        if let Some(Title::Marked(_)) = &item.title {
            return Err(unsupported(
                codes.markup,
                format!("the title of {id} carries markup, and a title is plain in the target"),
                at(&item.id.span),
            ));
        }
        let kind = item
            .kind
            .as_ref()
            .map(|kind| kind.value.clone())
            .unwrap_or_default();
        if unnamed.type_unnamed(&kind) && !mapped(&mapping.reqif.types, &kind) {
            return Err(unsupported(
                codes.kind,
                format!(
                    "the type of {id} has no name in the document, or no definition, and is held by its identifier {kind}: the mapping says under reqif.types which type it is, or nothing presents the identifier as a name"
                ),
                at(&item.kind.as_ref().and_then(|kind| kind.span.clone())),
            ));
        }
        let (mut attributes, had) = (
            Vec::with_capacity(item.attributes.len()),
            !item.attributes.is_empty(),
        );
        for attribute in std::mem::take(&mut item.attributes) {
            // The key written a second time (guide 2.4) is read back as the key.
            if foreign(&id, &attribute) {
                losses.drop_by(
                    format!("{base}/attributes/ReqIF.ForeignID"),
                    RESIDUE,
                    FOREIGN_ID,
                );
                continue;
            }
            let named = (kind.clone(), attribute.name.value.clone());
            if unnamed.attributes.contains(&named) && !mapped(&mapping.reqif.attributes, &named.1) {
                return Err(unsupported(
                    codes.field,
                    format!(
                        "an attribute of {id} has no name in the document and is keyed by its identifier {}: the mapping says under reqif.attributes which attribute it is, or nothing presents the identifier as a name",
                        named.1
                    ),
                    at(&attribute.name.span),
                ));
            }
            if let Some(flagged) = unnamed.values.get(&named) {
                let values: Vec<&Spanned<String>> = match &attribute.value {
                    Value::Enum(value) => vec![value],
                    Value::EnumSet(values) => values.iter().collect(),
                    _ => Vec::new(),
                };
                if let Some(value) = values
                    .into_iter()
                    .find(|value| flagged.contains(&value.value))
                {
                    return Err(unsupported(
                        codes.value,
                        format!(
                            "the value {} of {} of {id} has no name in the document and is keyed by its identifier: an identifier is no value of the target",
                            value.value, named.1
                        ),
                        at(&value.span),
                    ));
                }
            }
            let value = match attribute.value {
                Value::Plain(text) | Value::Enum(text) => Value::String(text),
                Value::EnumSet(values) => Value::List(values),
                Value::Text(_) => {
                    return Err(unsupported(
                        codes.markup,
                        format!(
                            "the attribute {} of {id} carries markup, and an attribute value is plain in the target",
                            attribute.name.value
                        ),
                        at(&attribute.name.span),
                    ));
                }
                other => other,
            };
            attributes.push(Attribute {
                name: attribute.name,
                value,
            });
        }
        // An item that held nothing but its second key holds no attributes: the container goes with it.
        if had && attributes.is_empty() {
            losses.drop_by(format!("{base}/attributes"), RESIDUE, FOREIGN_ID);
        }
        item.attributes = attributes;
        items.push(item);
    }
    view.items = items;
    for link in &mut view.links {
        if unnamed.link_unnamed(&link.kind.value) && !mapped(&mapping.reqif.links, &link.kind.value)
        {
            return Err(unsupported(
                codes.link_type,
                format!(
                    "a relation type has no name in the document and is keyed by its identifier {}: the mapping says under reqif.links which link type it is, or nothing presents the identifier as a name",
                    link.kind.value
                ),
                at(&link.kind.span),
            ));
        }
        if !link.residue.is_empty() {
            residue(
                &link.residue,
                &format!(
                    "/links/{}/{}/{}/reqif",
                    token(&link.kind.value),
                    token(&link.source.value),
                    token(&link.target.value)
                ),
                loss,
                losses,
            )?;
            link.residue.clear();
        }
    }
    fn outline(
        nodes: &mut [Node],
        address: &str,
        headings: &BTreeMap<String, Spanned<String>>,
        chapter: &str,
        codes: &Codes,
        losses: &mut Losses,
    ) {
        for (ordinal, node) in nodes.iter_mut().enumerate() {
            let here = format!("{address}/{ordinal}");
            if !node.residue.is_empty() {
                losses.drop_by(format!("{here}/reqif"), RESIDUE, REQIF_RESIDUE);
                node.residue.clear();
            }
            if let Content::Item(id) = &node.content
                && let Some(text) = headings.get(&id.value)
            {
                // The chapter name is the section's heading; where the target labels a section, the object's place is its label.
                losses.moved(
                    format!("/items/{}/attributes/{}", token(&id.value), token(chapter)),
                    format!("{here}/heading"),
                    ("reqif/plain", "chapter name of a heading"),
                );
                if let (Some(label), Some(rule)) = (codes.label, codes.heading) {
                    losses.moved(format!("{here}/item"), format!("{here}/label"), label);
                    losses.drop_by(format!("{here}/item"), NORMALIZATION, rule);
                }
                node.content = Content::Heading {
                    text: text.clone(),
                    label: Some(id.clone()),
                };
            }
            outline(
                &mut node.outline,
                &format!("{here}/outline"),
                headings,
                chapter,
                codes,
                losses,
            );
        }
    }
    for (ordinal, document) in view.documents.iter_mut().enumerate() {
        let base = format!("/documents/{ordinal}");
        // A specification's type is a definition of ReqIF's own.
        if document.kind.take().is_some() {
            losses.drop_by(format!("{base}/type"), RESIDUE, REQIF_RESIDUE);
        }
        if !document.residue.is_empty() {
            residue(&document.residue, &format!("{base}/reqif"), loss, losses)?;
            document.residue.clear();
        }
        outline(
            &mut document.outline,
            &format!("{base}/outline"),
            &headings,
            heading,
            codes,
            losses,
        );
    }
    Ok(view)
}
/// An RST file with need directives as the shared view. What a build would compute is refused; text and carried units
/// outside every need have no place in another format.
#[cfg(feature = "rst")]
pub(super) fn rst(
    bytes: &[u8],
    context: &Context<'_>,
    loss: &Loss,
    losses: &mut Losses,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<View> {
    let configuration = crate::rst::configuration(context, limits, cancel)?;
    let reading = crate::rst::read(bytes, context, limits, cancel)?;
    if let Some(computed) = reading.computed.first() {
        return Err(unsupported(
            computed.code,
            format!(
                "{}: a build would compute from it, and nothing is computed that the file does not state",
                computed.what
            ),
            computed.offset,
        ));
    }
    if let Some(key) = configuration.computed.first()
        && !loss.authored_only
    {
        return Err(unsupported(
            "rst_needs_config_computed",
            format!(
                "the configuration computes values the document does not state ({key}); select computed: authored-only to convert the values as written"
            ),
            0,
        ));
    }
    let mut view = reading.view;
    if let Some(condition) = view.links.iter().find_map(|link| link.condition.as_ref()) {
        return Err(unsupported(
            "needs_link_condition",
            format!(
                "a link holds the condition {:?}: a conditional link is another claim than a link, and no other format states it",
                condition.value
            ),
            at(&condition.span),
        ));
    }
    // A node after a dropped one stands one place earlier: it is moved there, with everything below it.
    fn prune(
        nodes: &mut Vec<Node>,
        address: &str,
        view: &str,
        loss: &Loss,
        losses: &mut Losses,
    ) -> Result<()> {
        let mut kept = Vec::with_capacity(nodes.len());
        for (ordinal, mut node) in std::mem::take(nodes).into_iter().enumerate() {
            let here = format!("{address}/{ordinal}");
            match &node.content {
                Content::Body(_) => {
                    loss.require(RESIDUE, "text outside every need", 0)?;
                    losses.drop_by(here, RESIDUE, ("rst/text", "body outside needs"));
                }
                Content::Opaque(unit) => {
                    loss.require(RESIDUE, "a carried unit outside every need", at(&unit.span))?;
                    losses.drop_by(here, RESIDUE, ("rst/opaque", "outside needs"));
                }
                _ => {
                    let there = format!("{view}/{}", kept.len());
                    if kept.len() != ordinal {
                        losses.moved(here.clone(), there.clone(), ("rst/node", ""));
                    }
                    prune(
                        &mut node.outline,
                        &format!("{here}/outline"),
                        &format!("{there}/outline"),
                        loss,
                        losses,
                    )?;
                    kept.push(node);
                }
            }
        }
        *nodes = kept;
        Ok(())
    }
    for (ordinal, document) in view.documents.iter_mut().enumerate() {
        let base = format!("/documents/{ordinal}/outline");
        prune(&mut document.outline, &base, &base, loss, losses)?;
    }
    // What stood before the first section and held no need is no document of another format.
    view.documents.retain(|document| {
        document.id.is_some() || document.title.is_some() || !document.outline.is_empty()
    });
    Ok(view)
}
#[cfg(feature = "sysml")]
fn prune_sysml(
    nodes: &mut Vec<Node>,
    address: &str,
    view: &str,
    loss: Loss,
    losses: &mut Losses,
) -> Result<()> {
    let mut kept = Vec::with_capacity(nodes.len());
    for (ordinal, mut node) in std::mem::take(nodes).into_iter().enumerate() {
        let here = format!("{address}/{ordinal}");
        if let Content::Opaque(unit) = &node.content {
            loss.require(
                RESIDUE,
                "a member the profile carries and does not read",
                at(&unit.span),
            )?;
            losses.drop_by(
                here,
                RESIDUE,
                ("sysml/opaque", "no requirement keyword inside"),
            );
            continue;
        }
        // A node after a dropped one stands one place earlier.
        let there = format!("{view}/{}", kept.len());
        if kept.len() != ordinal {
            losses.moved(here.clone(), there.clone(), ("sysml/node", ""));
        }
        // The short name of a nested package identifies its section: it is moved to the label, and its key does not return.
        let short = node
            .residue
            .iter()
            .position(|member| member.name.value == "short_name");
        if let (Content::Heading { label, .. }, Some(short)) = (&mut node.content, short)
            && let Residue::String(name) = node.residue.remove(short).value
        {
            *label = Some(name);
            losses.moved(
                format!("{here}/sysml/short_name"),
                format!("{there}/label"),
                ("sysml/meta-string", "short name of a package"),
            );
            if node.residue.is_empty() {
                losses.drop_by(format!("{here}/sysml"), NORMALIZATION, ("sysml/meta", ""));
            }
        }
        if let Some(first) = node.residue.first() {
            loss.require(
                RESIDUE,
                &format!("the SysML member {}", first.name.value),
                at(&first.name.span),
            )?;
            losses.drop_by(format!("{here}/sysml"), RESIDUE, ("sysml/meta", ""));
            node.residue.clear();
        }
        prune_sysml(
            &mut node.outline,
            &format!("{here}/outline"),
            &format!("{there}/outline"),
            loss,
            losses,
        )?;
        kept.push(node);
    }
    *nodes = kept;
    Ok(())
}

/// A SysML file as the shared view. An opaque member that may own or relate requirements refuses; every other one, and
/// what the notation states beside names, texts and values, is dropped. A nested package keeps its short name as its label.
#[cfg(feature = "sysml")]
pub(super) fn sysml(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    loss: &Loss,
    losses: &mut Losses,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<View> {
    let mut view = super::super::to_view(profile, bytes, context, limits, cancel)?;
    if let Some(unit) = crate::sysml::opaque_requirements(&view).first() {
        return Err(unsupported(
            crate::sysml::OPAQUE_REQUIREMENT,
            "a member the profile does not read names a requirement, a verification or a relation between them: converting around it could lose a requirement",
            at(&unit.span),
        ));
    }
    let residue = |members: &mut Vec<Member>, address: String, losses: &mut Losses| -> Result<()> {
        if let Some(first) = members.first() {
            loss.require(
                RESIDUE,
                &format!("the SysML member {}", first.name.value),
                at(&first.name.span),
            )?;
            losses.drop_by(address, RESIDUE, ("sysml/meta", ""));
            members.clear();
        }
        Ok(())
    };
    residue(&mut view.residue, "/sysml".to_owned(), losses)?;
    for item in &mut view.items {
        residue(
            &mut item.residue,
            format!("/items/{}/sysml", token(&item.id.value)),
            losses,
        )?;
    }
    for link in &mut view.links {
        residue(
            &mut link.residue,
            format!(
                "/links/{}/{}/{}/sysml",
                token(&link.kind.value),
                token(&link.source.value),
                token(&link.target.value)
            ),
            losses,
        )?;
    }
    for (ordinal, document) in view.documents.iter_mut().enumerate() {
        // `root` says the members stand outside every package: the document without identifier and title says the same.
        document
            .residue
            .retain(|member| member.name.value != "root");
        residue(
            &mut document.residue,
            format!("/documents/{ordinal}/sysml"),
            losses,
        )?;
        let base = format!("/documents/{ordinal}/outline");
        prune_sysml(&mut document.outline, &base, &base, *loss, losses)?;
    }
    view.documents.retain(|document| {
        document.id.is_some() || document.title.is_some() || !document.outline.is_empty()
    });
    Ok(view)
}
