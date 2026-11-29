// SPDX-License-Identifier: Apache-2.0
//! `reqif-to-needs-config`: the definitions of a ReqIF document as the `[needs]` table Sphinx-Needs loads
//! (`needs_from_toml`), so that the RST written from the same document reads under it and a later
//! `rst-needs-to-reqif` derives the same datatypes (design 5.4, "carried in the configuration").
//!
//! Written, in definition order (design 5.6): `[needs]` with `id_required`, an `id_regex` that admits
//! every ASCII NCName, which is what a ReqIF identifier is, and `title_optional`; one
//! `[needs.types.NAME]` for each spec object type, titled by its description, else its name; one
//! `[needs.fields.NAME]` for each attribute definition that is neither the text, the title, the chapter
//! name nor the foreign identifier, with the kind, the bounds and the enumeration values of its datatype
//! as a schema, and its default value; one `[needs.links.NAME]` for each spec relation type.
//! Everything else of the document is left out: this conversion writes definitions.
//!
//! The spelling is the configuration's own, not the normal form of the TOML profile, which writes one inline table
//! on one line with every key quoted (`"needs" = {"id_required" = true, ...}`): a Sphinx-Needs configuration is a file
//! a person reads and edits beside `conf.py`, and its documented form is tables. `regen normalize --format toml`
//! over the output therefore rewrites it; both spellings hold equal values (`toml-values`) and read as the same
//! configuration, which `tests/requirements.rs` holds.
//!
//! The result is held to the reader of the configuration before it is returned: a name no option can
//! spell, or two definitions of one name that differ, is refused (`reqif_needs_config_name`).
use super::super::loss::{By, Losses, RESIDUE, token};
use super::super::mapping::{Mapping, Named};
use super::super::view::{Member, Residue};
use crate::source::unsupported;
use crate::{Context, Profile};
use regen_core::{Cancellation, Result, contracts::Limits};

const NAME: &str = "reqif_needs_config_name";
const NONFINITE: &str = "reqif_needs_config_nonfinite";
const DEFAULT: &str = "reqif_needs_config_default";
/// The identifiers a need may have under the written configuration: the ASCII NCNames.
pub(crate) const ID_REGEX: &str = "^[A-Za-z_][A-Za-z0-9_.-]*$";

fn map<'m>(members: &'m [Member], name: &str) -> &'m [Member] {
    members
        .iter()
        .find(|member| member.name.value == name)
        .and_then(|member| match &member.value {
            Residue::Map(members) => Some(members.as_slice()),
            _ => None,
        })
        .unwrap_or(&[])
}
fn value<'m>(members: &'m [Member], name: &str) -> Option<&'m Residue> {
    members
        .iter()
        .find(|member| member.name.value == name)
        .map(|member| &member.value)
}
fn text<'m>(members: &'m [Member], name: &str) -> Option<&'m str> {
    match value(members, name)? {
        Residue::String(text) | Residue::Identifier(text) | Residue::Time(text) => {
            Some(&text.value)
        }
        _ => None,
    }
}
/// Whether a definition is keyed by its identifier because the document gives it no usable name.
fn unnamed(members: &[Member]) -> bool {
    matches!(value(members, "keyed-by"), Some(Residue::String(text)) if text.value == "identifier")
}
fn mapped(names: &super::super::mapping::Names, own: &str) -> bool {
    names.0.iter().any(|(_, name)| name.as_deref() == Some(own))
}
/// The carrying rules of the table by what they carry: a definition, one of its strings, a bound, a list of values.
const DEFINITION: By = ("reqif/meta", "type, attribute or link type");
const STRING: By = ("reqif/meta-string", "kind, default or description");
const INTEGER: By = ("reqif/meta-number", "integer bound or length");
const REAL: By = ("reqif/meta-number", "finite real bound");
const LIST: By = ("reqif/meta-list", "enumeration values");
/// The excluding rule of a member of a definition the configuration has no place for, by what it holds.
fn unplaced(value: &Residue) -> By {
    match value {
        Residue::Map(_) => ("reqif/meta", "any other definition"),
        Residue::List(_) => ("reqif/meta-list", "any other list"),
        Residue::String(_) => ("reqif/meta-string", "any other string"),
        Residue::Identifier(_) => ("reqif/id", ""),
        Residue::Time(_) => ("reqif/time", ""),
        Residue::Number(_) => ("reqif/meta-number", "enumeration key, accuracy"),
        Residue::Boolean(_) => ("reqif/meta-boolean", "access flag or multi-valued"),
        Residue::Null(_) | Residue::Opaque(_) => ("reqif/opaque", ""),
    }
}
/// State the members of a definition at `address` that the configuration does not carry: each but those named in `kept`.
fn unkept(members: &[Member], address: &str, kept: &[&str], losses: &mut Losses) {
    for member in members
        .iter()
        .filter(|member| !kept.contains(&member.name.value.as_str()))
    {
        losses.drop_by(
            format!("{address}/{}", token(&member.name.value)),
            RESIDUE,
            unplaced(&member.value),
        );
    }
}
fn number<'m>(members: &'m [Member], name: &str) -> Option<&'m str> {
    match value(members, name)? {
        Residue::Number(lexeme) => Some(&lexeme.value),
        _ => None,
    }
}
/// A TOML basic string.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
/// A TOML key: bare where it may be.
fn key(name: &str) -> String {
    if !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        name.to_owned()
    } else {
        quoted(name)
    }
}
fn strings(values: &[&str]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| quoted(value))
            .collect::<Vec<_>>()
            .join(", ")
    )
}
/// A bound as a TOML number: an integer of 64 bits, or a finite float.
fn bound(lexeme: &str, real: bool, what: &str) -> Result<String> {
    if matches!(lexeme, "INF" | "-INF" | "NaN") {
        return Err(unsupported(
            NONFINITE,
            format!("{what} is {lexeme}, and a schema has no number for it"),
            0,
        ));
    }
    if !real {
        return lexeme
            .parse::<i64>()
            .map(|value| value.to_string())
            .map_err(|_| {
                unsupported(
                    NONFINITE,
                    format!("{what} is {lexeme}, which TOML has no integer for"),
                    0,
                )
            });
    }
    if !lexeme.parse::<f64>().is_ok_and(f64::is_finite) {
        return Err(unsupported(
            NONFINITE,
            format!("{what} is {lexeme}, which no finite float holds"),
            0,
        ));
    }
    Ok(if lexeme.contains(['.', 'e', 'E']) {
        lexeme.to_owned()
    } else {
        format!("{lexeme}.0")
    })
}
struct Field {
    name: String,
    lines: Vec<String>,
}
/// `reqif-to-needs-config`.
pub(super) fn write(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    losses: &mut Losses,
) -> Result<Vec<u8>> {
    let mapping = Mapping::of(context, limits)?;
    let view = super::super::to_view(Profile::Reqif, bytes, context, limits, cancel)?;
    let (datatypes, types) = (map(&view.residue, "datatypes"), map(&view.residue, "types"));
    let shared = |source: &'_ super::super::mapping::Names,
                  target: &'_ super::super::mapping::Names,
                  own: &str| match target.into_format(source.out_of_format(own)) {
        Named::Name(name) => name.to_owned(),
        Named::Excluded => own.to_owned(),
    };
    let mut out = format!(
        "[needs]\nid_required = true\nid_regex = {}\ntitle_optional = true\n",
        quoted(ID_REGEX)
    );
    let mut fields: Vec<Field> = Vec::new();
    let (mut bounds, mut used, mut enums) = (
        std::collections::BTreeSet::new(),
        std::collections::BTreeSet::new(),
        std::collections::BTreeMap::new(),
    );
    for kind in map(types, "spec-object") {
        let Residue::Map(members) = &kind.value else {
            continue;
        };
        let nameless = |what: &str, key: &str, at: &Option<std::ops::Range<usize>>| {
            unsupported(
                NAME,
                format!(
                    "{what} has no name in the document and is keyed by its identifier {key}: the mapping names it, or no option presents the identifier as a name"
                ),
                at.as_ref().map_or(0, |span| span.start),
            )
        };
        if unnamed(members) && !mapped(&mapping.reqif.types, &kind.name.value) {
            return Err(nameless(
                "a spec object type",
                &kind.name.value,
                &kind.name.span,
            ));
        }
        let directive = shared(&mapping.reqif.types, &mapping.needs.types, &kind.name.value);
        if directive.is_empty()
            || !directive.split(['-', '.', '_', '+', ':']).all(|part| {
                !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
            })
        {
            return Err(unsupported(
                NAME,
                format!(
                    "the type name {directive:?} is no directive name: ASCII letters and digits joined by single - . _ + or :"
                ),
                kind.name.span.as_ref().map_or(0, |span| span.start),
            ));
        }
        out.push_str(&format!(
            "\n[needs.types.{}]\ntitle = {}\nprefix = \"\"\n",
            key(&directive),
            quoted(text(members, "desc").unwrap_or(&kind.name.value))
        ));
        // Each definition the configuration carries is moved to its entry, and with it what the entry holds of it.
        let (from, to) = (
            format!("/reqif/types/spec-object/{}", token(&kind.name.value)),
            format!("/needs/types/{}", token(&directive)),
        );
        losses.moved(from.clone(), to.clone(), DEFINITION);
        if text(members, "desc").is_some() {
            losses.moved(format!("{from}/desc"), format!("{to}/title"), STRING);
        }
        unkept(members, &from, &["desc", "attributes"], losses);
        for definition in map(members, "attributes") {
            let Residue::Map(own) = &definition.value else {
                continue;
            };
            let (name, kind) = (
                definition.name.value.as_str(),
                text(own, "kind").unwrap_or_default(),
            );
            // The text, the title, the chapter name and the foreign identifier have their own places in a need.
            let definition_at = format!("{from}/attributes/{}", token(name));
            if name == mapping.reqif.text_attribute
                || name == mapping.reqif.title_attribute
                || name == mapping.reqif.heading_attribute
                || name == "ReqIF.ForeignID"
            {
                losses.drop_by(definition_at, RESIDUE, unplaced(&definition.value));
                continue;
            }
            if unnamed(own) && !mapped(&mapping.reqif.attributes, name) {
                return Err(nameless(
                    "an attribute definition",
                    name,
                    &definition.name.span,
                ));
            }
            let datatype = text(own, "datatype")
                .map(|identifier| map(datatypes, identifier))
                .unwrap_or(&[]);
            if let Some(value) = map(datatype, "values")
                .iter()
                .find(|value| matches!(&value.value, Residue::Map(fields) if unnamed(fields)))
            {
                return Err(nameless(
                    "an enumeration value",
                    &value.name.value,
                    &value.name.span,
                ));
            }
            let multi =
                matches!(value(own, "multi-valued"), Some(Residue::Boolean(flag)) if flag.value);
            let mut schema: Vec<String> = Vec::new();
            match kind {
                "string" => {
                    schema.push("type = \"string\"".to_owned());
                    if let Some(length) = number(datatype, "max-length") {
                        schema.push(format!(
                            "maxLength = {}",
                            bound(length, false, "MAX-LENGTH")?
                        ));
                    }
                }
                "xhtml" => schema.push("type = \"string\"".to_owned()),
                "integer" | "real" => {
                    schema.push(format!(
                        "type = \"{}\"",
                        if kind == "integer" {
                            "integer"
                        } else {
                            "number"
                        }
                    ));
                    if let Some(minimum) = number(datatype, "min") {
                        schema.push(format!(
                            "minimum = {}",
                            bound(minimum, kind == "real", "MIN")?
                        ));
                    }
                    if let Some(maximum) = number(datatype, "max") {
                        schema.push(format!(
                            "maximum = {}",
                            bound(maximum, kind == "real", "MAX")?
                        ));
                    }
                }
                "boolean" => schema.push("type = \"boolean\"".to_owned()),
                "date" => schema.push("type = \"string\", format = \"date-time\"".to_owned()),
                _ => {
                    let names: Vec<&str> = map(datatype, "values")
                        .iter()
                        .map(|value| value.name.value.as_str())
                        .collect();
                    schema.push(if multi {
                        format!(
                            "type = \"array\", items = {{ type = \"string\", enum = {} }}",
                            strings(&names)
                        )
                    } else {
                        format!("type = \"string\", enum = {}", strings(&names))
                    });
                }
            }
            let mut lines = vec!["nullable = true".to_owned()];
            if let Some(description) = text(own, "desc") {
                lines.push(format!("description = {}", quoted(description)));
            }
            lines.push(format!("schema = {{ {} }}", schema.join(", ")));
            if let Some(default) = value(own, "default") {
                let unfit = || {
                    unsupported(
                        DEFAULT,
                        format!(
                            "the default of {name} carries XHTML markup, and a field default is a plain value"
                        ),
                        definition.name.span.as_ref().map_or(0, |span| span.start),
                    )
                };
                lines.push(format!(
                    "default = {}",
                    match default {
                        Residue::String(text) | Residue::Time(text) => quoted(&text.value),
                        Residue::Number(lexeme) =>
                            bound(&lexeme.value, kind == "real", "a default")?,
                        Residue::Boolean(flag) => flag.value.to_string(),
                        Residue::List(names) => {
                            let names: Vec<&str> = names
                                .iter()
                                .filter_map(|name| match name {
                                    Residue::String(name) => Some(name.value.as_str()),
                                    _ => None,
                                })
                                .collect();
                            match (multi, names.as_slice()) {
                                (false, [only]) => quoted(only),
                                _ => strings(&names),
                            }
                        }
                        // XHTML: one `div` or `p` with one run is a plain sentence.
                        Residue::Map(members) => match value(members, "value") {
                            Some(Residue::List(nodes)) => match nodes.as_slice() {
                                [Residue::Map(root)]
                                    if root.iter().all(|member| matches!(
                                        member.name.value.as_str(),
                                        "e" | "c"
                                    )) =>
                                    match value(root, "c") {
                                        Some(Residue::List(runs)) => match runs.as_slice() {
                                            [Residue::String(run)] => quoted(&run.value),
                                            _ => return Err(unfit()),
                                        },
                                        _ => return Err(unfit()),
                                    },
                                _ => return Err(unfit()),
                            },
                            _ => return Err(unfit()),
                        },
                        _ => return Err(unfit()),
                    }
                ));
            }
            let field = shared(&mapping.reqif.attributes, &mapping.needs.fields, name);
            match fields.iter().find(|other| other.name == field) {
                Some(other) if other.lines != lines => {
                    return Err(unsupported(
                        NAME,
                        format!(
                            "two types define the attribute {field} differently, and one option name cannot hold both"
                        ),
                        definition.name.span.as_ref().map_or(0, |span| span.start),
                    ));
                }
                // Another type's equal definition: its field is written once, from the first.
                Some(_) => losses.drop_by(definition_at, RESIDUE, unplaced(&definition.value)),
                None => {
                    let to = format!("/needs/fields/{}", token(&field));
                    losses.moved(definition_at.clone(), to.clone(), DEFINITION);
                    let mut kept = vec!["desc"];
                    if text(own, "desc").is_some() {
                        losses.moved(
                            format!("{definition_at}/desc"),
                            format!("{to}/description"),
                            STRING,
                        );
                    }
                    // A kind that is its schema's type as written; the others are spelled by the schema in other words.
                    if matches!(kind, "string" | "integer" | "boolean") {
                        kept.push("kind");
                        losses.moved(
                            format!("{definition_at}/kind"),
                            format!("{to}/schema/type"),
                            STRING,
                        );
                    }
                    let carried = match value(own, "default") {
                        Some(Residue::String(_) | Residue::Time(_)) => Some(STRING),
                        Some(Residue::List(_)) => Some(LIST),
                        Some(Residue::Number(_)) => {
                            Some(if kind == "real" { REAL } else { INTEGER })
                        }
                        _ => None,
                    };
                    if let Some(rule) = carried {
                        kept.push("default");
                        losses.moved(
                            format!("{definition_at}/default"),
                            format!("{to}/default"),
                            rule,
                        );
                    }
                    unkept(own, &definition_at, &kept, losses);
                    // The bounds of its datatype, the first time a field holds them.
                    if let Some(identifier) = text(own, "datatype") {
                        let at = format!("/reqif/datatypes/{}", token(identifier));
                        for (bound, written, rule) in [
                            ("max-length", "maxLength", INTEGER),
                            (
                                "min",
                                "minimum",
                                if kind == "real" { REAL } else { INTEGER },
                            ),
                            (
                                "max",
                                "maximum",
                                if kind == "real" { REAL } else { INTEGER },
                            ),
                        ] {
                            if number(datatype, bound).is_some()
                                && bounds.insert(format!("{at}/{bound}"))
                            {
                                losses.moved(
                                    format!("{at}/{bound}"),
                                    format!("{to}/schema/{written}"),
                                    rule,
                                );
                            }
                        }
                        used.insert(identifier.to_owned());
                        enums.entry(identifier.to_owned()).or_insert_with(|| {
                            format!("{to}/schema/{}enum", if multi { "items/" } else { "" })
                        });
                    }
                    fields.push(Field { name: field, lines });
                }
            }
        }
    }
    for field in &fields {
        out.push_str(&format!(
            "\n[needs.fields.{}]\n{}\n",
            key(&field.name),
            field.lines.join("\n")
        ));
    }
    for kind in map(types, "spec-relation") {
        if matches!(&kind.value, Residue::Map(members) if unnamed(members))
            && !mapped(&mapping.reqif.links, &kind.name.value)
        {
            return Err(unsupported(
                NAME,
                format!(
                    "a relation type has no name in the document and is keyed by its identifier {}: the mapping names it, or no option presents the identifier as a name",
                    kind.name.value
                ),
                kind.name.span.as_ref().map_or(0, |span| span.start),
            ));
        }
        let link = shared(&mapping.reqif.links, &mapping.needs.links, &kind.name.value);
        out.push_str(&format!("\n[needs.links.{}]\n", key(&link)));
        let (from, to) = (
            format!("/reqif/types/spec-relation/{}", token(&kind.name.value)),
            format!("/needs/links/{}", token(&link)),
        );
        losses.moved(from.clone(), to.clone(), DEFINITION);
        if let Residue::Map(members) = &kind.value {
            if text(members, "desc").is_some() {
                losses.moved(format!("{from}/desc"), format!("{to}/description"), STRING);
            }
            unkept(members, &from, &["desc"], losses);
        }
        if let Residue::Map(members) = &kind.value
            && let Some(description) = text(members, "desc")
        {
            out.push_str(&format!("description = {}\n", quoted(description)));
        }
    }
    // What the configuration has no place for: the definitions of what a need does not hold, and of the datatypes what no field holds.
    for class in types
        .iter()
        .filter(|class| !matches!(class.name.value.as_str(), "spec-object" | "spec-relation"))
    {
        losses.drop_by(
            format!("/reqif/types/{}", token(&class.name.value)),
            RESIDUE,
            unplaced(&class.value),
        );
    }
    for datatype in datatypes {
        let at = format!("/reqif/datatypes/{}", token(&datatype.name.value));
        if !used.contains(&datatype.name.value) {
            losses.drop_by(at, RESIDUE, unplaced(&datatype.value));
            continue;
        }
        let Residue::Map(members) = &datatype.value else {
            continue;
        };
        let kept: Vec<&str> = ["max-length", "min", "max", "values"]
            .into_iter()
            .filter(|bound| *bound == "values" || bounds.contains(&format!("{at}/{bound}")))
            .collect();
        unkept(members, &at, &kept, losses);
        // An enumeration value is a string of the schema's enum, written under its name; what the value holds besides is not.
        for (position, entry) in map(members, "values").iter().enumerate() {
            let value_at = format!("{at}/values/{}", token(&entry.name.value));
            if let Some(field) = enums.get(&datatype.name.value) {
                losses.moved(
                    value_at.clone(),
                    format!("{field}/{position}"),
                    ("reqif/meta-key", "name of an enumeration value"),
                );
            }
            if let Residue::Map(fields) = &entry.value {
                unkept(fields, &value_at, &[], losses);
            }
            losses.drop_by(value_at, RESIDUE, unplaced(&entry.value));
        }
        // The containers of what the configuration holds otherwise: a datatype and its values.
        if let Some(values) = members.iter().find(|member| member.name.value == "values") {
            losses.drop_by(format!("{at}/values"), RESIDUE, unplaced(&values.value));
        }
        losses.drop_by(at, RESIDUE, unplaced(&datatype.value));
    }
    for (address, rule) in [
        ("/reqif/header", ("reqif/meta", "any other definition")),
        (
            "/reqif/relation-groups",
            ("reqif/meta", "any other definition"),
        ),
        (
            "/reqif/tool-extensions",
            ("reqif/meta-list", "any other list"),
        ),
        ("/items", ("reqif/items", "")),
        ("/links", ("reqif/link-map", "")),
        ("/documents", ("reqif/documents", "")),
    ] {
        losses.drop_by(address, RESIDUE, rule);
    }
    // The containers ReqIF groups its definitions in; what they hold is stated above.
    let class = ("reqif/meta", "any other definition");
    for kind in map(types, "spec-object") {
        losses.drop_by(
            format!(
                "/reqif/types/spec-object/{}/attributes",
                token(&kind.name.value)
            ),
            RESIDUE,
            class,
        );
    }
    for address in [
        "/reqif/types/spec-object",
        "/reqif/types/spec-relation",
        "/reqif/types",
        "/reqif/datatypes",
        "/reqif",
    ] {
        losses.drop_by(address, RESIDUE, class);
    }
    // Held to the reader: what Sphinx-Needs would not load as written is refused here, never written.
    crate::needs_config::Configuration::parse(out.as_bytes(), limits, cancel).map_err(|error| {
        if error.disposition == regen_core::contracts::Disposition::InvalidInput {
            unsupported(
                NAME,
                format!(
                    "the definitions have no spelling as a Sphinx-Needs configuration: {}",
                    error.message
                ),
                0,
            )
        } else {
            error
        }
    })?;
    Ok(out.into_bytes())
}
