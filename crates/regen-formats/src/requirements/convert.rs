// SPDX-License-Identifier: Apache-2.0
//! The conversions between the requirements formats, the Sphinx-Needs configuration of a ReqIF file's definitions and
//! the two record conversions: each through the view, each with its rule table.
//! Declared by the contract package; implemented by work package E, which owns this module.
//!
//! A conversion between two formats runs in three steps. The source's package reads the artifact into
//! the view. This module then turns that view into the target's: what only the source has is dropped
//! under a named policy the run selected (`loss`), names pass through the mapping (`mapping`), text is
//! respelled (`text`), and what ReqIF demands and no other format holds is derived (`target`). The
//! target's package writes the result and holds it to its own reader. Nothing is computed that the
//! source does not state, and every unit that ends is stated with its policy ([`Context::exclude`]).
//!
//! | Conversion | Declared inverse |
//! | --- | --- |
//! | `reqif-to-rst-needs` | `rst-needs-to-reqif`: the source returns where its residue is this module's derivation |
//! | `rst-needs-to-reqif` | `reqif-to-rst-needs` |
//! | `sysml-to-reqif`, `sysml-to-rst-needs` | `reqif-to-sysml`, `rst-needs-to-sysml` |
//! | `reqif-to-sysml`, `rst-needs-to-sysml` | none: text markup, kinds and excluded types do not return |
//! | `reqif-to-needs-config` | none |
//! | `json-records-to-requirements` | `requirements-to-json-records` |
#![cfg_attr(
    not(all(feature = "reqif", feature = "rst", feature = "sysml")),
    allow(dead_code, unused_imports, unused_variables)
)]
#[cfg(all(feature = "reqif", feature = "rst"))]
mod config;
pub mod records;
mod source;
mod tables;
mod target;
mod text;
use super::loss::{Extent, Loss, Losses};
use super::mapping::Mapping;
use crate::{Context, Profile};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{Disposition, Limits},
};

/// The rule tables of the conversions this module implements, each beside its conversion.
pub fn tables() -> &'static [&'static crate::rules::Adapter] {
    tables::all()
}

/// The refusals one conversion declares for what its two formats cannot say to each other.
pub(crate) struct Codes {
    /// An item key the target cannot take.
    identifier: &'static str,
    /// A type, an attribute or a link type the Sphinx-Needs configuration does not declare.
    kind: &'static str,
    field: &'static str,
    link_type: &'static str,
    /// A title or an attribute value that carries markup.
    markup: &'static str,
    /// A text construct no selection keeps.
    construct: &'static str,
    /// A reducible construct where the table names the refusal itself.
    unreduced: Option<&'static str>,
    /// A directive or a carried unit inside the content of a need.
    directive: &'static str,
    /// An enumeration value the source keys by an identifier because it gives it no name.
    value: &'static str,
    /// The excluding rules of the table for a text construct and for an attribute of one, where it has them.
    construct_rule: Option<super::loss::By>,
    /// The carrying rule of a text block, for a block the conversion places at another address.
    block_rule: Option<super::loss::By>,
    attribute_rule: Option<super::loss::By>,
    /// The excluding rule of a run that a reduction joins with others, of a heading object's own values and of the key of a value
    /// a heading moves (the source's key does not return under the target's), where the table has one.
    joined: Option<super::loss::By>,
    heading: Option<super::loss::By>,
    /// The carrying rule of the node item of a heading object, which RST writes as the label of its section.
    label: Option<super::loss::By>,
}
const NONE: &str = "conversion_profile";
/// The excluding rules of any kind: of a joined run, and of what a heading object or a heading's key leaves behind.
const HEADING_RST: super::loss::By = ("*", "heading object or joined run");
const HEADING_KEY: super::loss::By = ("*", "heading key or joined run");
const EXCLUDED: super::loss::By = ("*", "excluded item/link or joined run");
fn codes(mode: &str) -> Codes {
    let mode = match mode {
        "sysml-json-to-reqif" => "sysml-to-reqif",
        "reqif-to-sysml-json" => "reqif-to-sysml",
        "sysml-json-to-rst-needs" => "sysml-to-rst-needs",
        "rst-needs-to-sysml-json" => "rst-needs-to-sysml",
        other => other,
    };
    let base = Codes {
        identifier: NONE,
        kind: NONE,
        field: NONE,
        link_type: NONE,
        markup: NONE,
        construct: super::loss::UNSELECTED,
        unreduced: None,
        directive: NONE,
        value: NONE,
        construct_rule: None,
        attribute_rule: None,
        block_rule: None,
        joined: None,
        heading: None,
        label: None,
    };
    match mode {
        "reqif-to-rst-needs" => Codes {
            identifier: "reqif_needs_id",
            kind: "reqif_needs_type",
            field: "reqif_needs_field",
            link_type: "reqif_needs_link_type",
            markup: "reqif_needs_markup_value",
            construct: "reqif_rst_text_construct",
            value: "req_needs_value",
            construct_rule: Some(("reqif/text-node", "formatting without counterpart")),
            block_rule: Some(("reqif/text-node", "construct RST spells")),
            attribute_rule: Some(("reqif/text-attr-name", "any other attribute")),
            joined: Some(HEADING_RST),
            heading: Some(HEADING_RST),
            label: Some(("reqif/node-item", "heading item")),
            ..base
        },
        "rst-needs-to-reqif" => Codes {
            identifier: "needs_reqif_identifier",
            construct: "rst_reqif_text_construct",
            unreduced: Some("rst_reqif_text_construct"),
            directive: "rst_reqif_content_directive",
            construct_rule: Some(("rst/text-node", "reduced, or a need's place")),
            block_rule: Some(("rst/text-node", "construct XHTML spells")),
            attribute_rule: Some(("rst/text-attr-name", "of a reduced construct")),
            joined: Some(HEADING_KEY),
            heading: Some(HEADING_KEY),
            ..base
        },
        "reqif-to-sysml" => Codes {
            kind: "req_sysml_type",
            field: "req_sysml_attribute",
            link_type: "req_sysml_link_type",
            value: "req_sysml_value",
            markup: "reqif_sysml_markup_value",
            construct_rule: Some(("reqif/text-node", "any other construct")),
            block_rule: Some(("reqif/text-node", "paragraph")),
            attribute_rule: Some(("reqif/text-attr-name", "")),
            joined: Some(EXCLUDED),
            heading: Some(EXCLUDED),
            ..base
        },
        "sysml-to-reqif" => Codes {
            identifier: "sysml_reqif_identifier",
            block_rule: Some(("sysml/text-node", "")),
            heading: Some(("*", "heading key")),
            ..base
        },
        "rst-needs-to-sysml" => Codes {
            directive: "rst_sysml_content_directive",
            construct_rule: Some(("rst/text-node", "other construct, a need's place")),
            attribute_rule: Some(("rst/text-attr-name", "")),
            joined: Some(EXCLUDED),
            ..base
        },
        _ => Codes {
            identifier: "sysml_needs_id",
            kind: "sysml_needs_type",
            field: "sysml_needs_field",
            link_type: "sysml_needs_link_type",
            ..base
        },
    }
}
/// A refusal of the target's writer under the code this conversion declares for it.
fn recode(error: Error, codes: &[(&str, &'static str)]) -> Error {
    if error.disposition != Disposition::Unsupported {
        return error;
    }
    match codes.iter().find(|(from, _)| *from == error.code) {
        Some((_, code)) => error.with_code(code),
        None => error,
    }
}
fn undeclared(mode: &str, source: Profile, target: Profile) -> Error {
    crate::source::unsupported(
        "conversion_profile",
        format!(
            "{mode} from {} to {} is declared and not implemented in this build",
            source.id(),
            target.id()
        ),
        0,
    )
}
/// One conversion between two of the formats: the source's view, turned into the target's, written by the target.
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: the independent inputs of one conversion, as in convert/source.rs"
)]
fn pair(
    mode: &str,
    source: Profile,
    target: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    losses: &mut Losses,
) -> Result<Vec<u8>> {
    let (loss, mapping, codes) = (
        Loss::of(context, limits)?,
        Mapping::of(context, limits)?,
        codes(mode),
    );
    let empty = super::mapping::Names::default();
    let names = |profile: Profile| match profile {
        Profile::Reqif => (
            &mapping.reqif.types,
            &mapping.reqif.links,
            &mapping.reqif.attributes,
        ),
        Profile::RstNeeds => (
            &mapping.needs.types,
            &mapping.needs.links,
            &mapping.needs.fields,
        ),
        Profile::Sysml | Profile::SysmlJson => (
            &mapping.sysml.types,
            &mapping.sysml.links,
            &mapping.sysml.attributes,
        ),
        _ => (&empty, &empty, &empty),
    };
    let (from, into) = (names(source), names(target));
    let renames = target::Renames {
        types: (from.0, into.0),
        links: (from.1, into.1),
        attributes: (from.2, into.2),
    };
    let view = match source {
        #[cfg(feature = "reqif")]
        Profile::Reqif => source::reqif(
            bytes, context, &mapping, &loss, losses, &codes, limits, cancel,
        )?,
        #[cfg(feature = "rst")]
        Profile::RstNeeds => source::rst(bytes, context, &loss, losses, limits, cancel)?,
        #[cfg(feature = "sysml")]
        Profile::Sysml | Profile::SysmlJson => {
            source::sysml(source, bytes, context, &loss, losses, limits, cancel)?
        }
        _ => return Err(undeclared(mode, source, target)),
    };
    // From here on the target's step states at addresses of the view.
    #[cfg(feature = "rst")]
    if source == Profile::SysmlJson
        && target == Profile::RstNeeds
        && let Some(item) = view
            .items
            .iter()
            .find(|i| i.text.as_ref().is_some_and(Vec::is_empty))
    {
        return Err(crate::source::unsupported(
            "req_needs_value",
            format!(
                "RST needs cannot distinguish empty documentation on {} from absent documentation",
                item.id.value
            ),
            item.id.span.as_ref().map_or(0, |s| s.start),
        ));
    }
    losses.view();
    let source = if source == Profile::SysmlJson {
        Profile::Sysml
    } else {
        source
    };
    let mut texts = text::Texts {
        loss: &loss,
        losses: &mut *losses,
        construct: codes.construct,
        unreduced: codes.unreduced,
        directive: codes.directive,
        scheme: "reqif_rst_link_scheme",
        block_rule: codes.block_rule,
        rule: codes.construct_rule,
        attribute_rule: codes.attribute_rule,
        joined: codes.joined,
        reduced: false,
    };
    let output = match target {
        #[cfg(feature = "rst")]
        Profile::RstNeeds => {
            let view = target::rst(view, source, &renames, &mut texts, &codes)?;
            let value = if source == Profile::Reqif {
                codes.construct
            } else {
                "req_needs_value"
            };
            super::from_view(target, &view, context, limits, cancel).map_err(|error| {
                recode(
                    error,
                    &[
                        (crate::rst::TYPE, codes.kind),
                        (crate::rst::FIELD, codes.field),
                        (crate::rst::LINK_TYPE, codes.link_type),
                        (crate::rst::ID, codes.identifier),
                        (crate::rst::TEXT, value),
                        (crate::rst::VALUE, "req_needs_value"),
                        (crate::rst::SHAPE, "req_needs_value"),
                        (crate::rst::NULL, "req_needs_value"),
                    ],
                )
            })
        }
        #[cfg(feature = "sysml")]
        Profile::Sysml | Profile::SysmlJson => super::from_view(
            target,
            &target::sysml(view, source, &renames, &mut texts)?,
            context,
            limits,
            cancel,
        )
        .map_err(|error| {
            recode(
                error,
                &[
                    ("json_sysml_json_shape", "req_sysml_graph"),
                    ("json_sysml_json_null", "req_sysml_graph"),
                ],
            )
        }),
        #[cfg(feature = "reqif")]
        Profile::Reqif => {
            #[cfg(feature = "rst")]
            let schemas = if source == Profile::RstNeeds {
                target::schemas(context, limits, cancel)?
            } else {
                Vec::new()
            };
            #[cfg(not(feature = "rst"))]
            let schemas = Vec::new();
            let view = target::reqif(
                view,
                source,
                &renames,
                &mapping.reqif,
                &schemas,
                &mut texts,
                &codes,
            )?;
            super::from_view(target, &view, context, limits, cancel).map_err(|error| {
                recode(
                    error,
                    &[
                        ("view_reqif_shape", target::REQIF_VALUE),
                        ("view_reqif_value", target::REQIF_VALUE),
                        ("view_reqif_identifier", target::REQIF_VALUE),
                        ("view_reqif_reference", target::REQIF_VALUE),
                        ("view_reqif_null", target::REQIF_VALUE),
                    ],
                )
            })
        }
        _ => Err(undeclared(mode, source, target)),
    };
    losses.finish();
    output
}
/// One conversion with what it dropped: the address of each dropped unit of the source and its named policy.
pub fn run_recorded(
    mode: &str,
    source: Profile,
    target: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Vec<u8>, Losses)> {
    let mut losses = Losses::default();
    let output = match (mode, source, target) {
        (_, _, Profile::Json) if table_source(mode) == Some(source) => {
            records::to_table_view(source, bytes, context, limits, cancel, Some(&mut losses))
        }
        ("json-records-to-requirements", Profile::Json, Profile::Json) => {
            records::to_requirements(bytes, context, limits, cancel, Some(&mut losses))
        }
        ("requirements-to-json-records", Profile::Json, Profile::Json) => {
            records::from_requirements(bytes, context, limits, cancel, &mut losses)
        }
        #[cfg(all(feature = "reqif", feature = "rst"))]
        ("reqif-to-needs-config", Profile::Reqif, Profile::Toml) => {
            config::write(bytes, context, limits, cancel, &mut losses)
        }
        #[cfg(feature = "sysml-json")]
        ("sysml-to-sysml-json", Profile::Sysml, Profile::SysmlJson)
        | ("sysml-json-to-sysml", Profile::SysmlJson, Profile::Sysml) => {
            crate::sysml_json::notation(source, target, bytes, context, limits, cancel, &mut losses)
        }
        ("reqif-to-sysml-json", Profile::Reqif, Profile::SysmlJson)
        | ("sysml-json-to-reqif", Profile::SysmlJson, Profile::Reqif)
        | ("rst-needs-to-sysml-json", Profile::RstNeeds, Profile::SysmlJson)
        | ("sysml-json-to-rst-needs", Profile::SysmlJson, Profile::RstNeeds)
        | ("reqif-to-rst-needs", Profile::Reqif, Profile::RstNeeds)
        | ("rst-needs-to-reqif", Profile::RstNeeds, Profile::Reqif)
        | ("reqif-to-sysml", Profile::Reqif, Profile::Sysml)
        | ("sysml-to-reqif", Profile::Sysml, Profile::Reqif)
        | ("rst-needs-to-sysml", Profile::RstNeeds, Profile::Sysml)
        | ("sysml-to-rst-needs", Profile::Sysml, Profile::RstNeeds)
            if super::implemented(source) && super::implemented(target) =>
        {
            pair(
                mode,
                source,
                target,
                bytes,
                context,
                limits,
                cancel,
                &mut losses,
            )
        }
        _ => Err(undeclared(mode, source, target)),
    }?;
    Ok((output, losses))
}
pub(crate) fn table_source(mode: &str) -> Option<Profile> {
    match mode {
        "json-table-to-requirements" => Some(Profile::Json),
        #[cfg(feature = "csv")]
        "csv-table-to-requirements" => Some(Profile::Csv),
        #[cfg(feature = "csv")]
        "tsv-table-to-requirements" => Some(Profile::Tsv),
        #[cfg(feature = "jsonl")]
        "jsonl-table-to-requirements" => Some(Profile::Jsonl),
        _ => None,
    }
}
// Table rows can make the same decision for several column roles.
fn table_rule(mode: &str, rule: super::loss::By) -> super::loss::By {
    if table_source(mode).is_none() {
        return rule;
    }
    let rule = match rule {
        ("json/string", "declared edge trim" | "contribution to joined text") => {
            ("*", "declared cell trim or join")
        }
        (
            "json/string",
            "empty identifier continues item"
            | "empty identifier selects note"
            | "empty companion cell"
            | "empty link cell",
        ) => ("json/string", "empty control cell"),
        ("json/array", "empty link cell" | "source table" | "array of link endpoints") => {
            ("json/array", "table or link list")
        }
        _ => rule,
    };
    match (mode, rule) {
        ("csv-table-to-requirements", ("json/string", why)) => ("csv/field", why),
        ("csv-table-to-requirements", ("json/string-key", why)) => ("csv/name", why),
        ("csv-table-to-requirements", ("json/object", why)) => ("csv/record", why),
        ("csv-table-to-requirements", ("json/array", why)) => ("csv/table", why),
        ("tsv-table-to-requirements", ("json/string", why)) => ("tsv/field", why),
        ("tsv-table-to-requirements", ("json/string-key", why)) => ("tsv/name", why),
        ("tsv-table-to-requirements", ("json/object", why)) => ("tsv/record", why),
        ("tsv-table-to-requirements", ("json/array", why)) => ("tsv/table", why),
        _ => rule,
    }
}
/// The position of an excluding rule in the table of one conversion, by its source kind (`*` for a rule of any kind) and its
/// condition; none where the table states no such rule.
pub fn carrying_rule(
    mode: &str,
    source: Profile,
    target: Profile,
    rule: super::loss::By,
) -> Option<usize> {
    let rule = table_rule(mode, rule);
    let table = tables()
        .iter()
        .find(|table| table.id == mode && table.source == source && table.target == target)?;
    table.rules.iter().position(|entry| {
        entry.universe == "typed_values"
            && entry.effect.is_mapped()
            && entry.when == rule.1
            && entry
                .source
                .map_or(rule.0 == "*", |path| path.join("/") == rule.0)
    })
}
/// The position of an excluding rule in the table of one conversion, by its source kind (`*` for a rule of any kind) and its
/// condition; none where the table states no such rule.
pub fn excluding_rule(
    mode: &str,
    source: Profile,
    target: Profile,
    rule: super::loss::By,
) -> Option<usize> {
    let rule = table_rule(mode, rule);
    let table = tables()
        .iter()
        .find(|table| table.id == mode && table.source == source && table.target == target)?;
    table.rules.iter().position(|entry| {
        entry.universe == "typed_values"
            && matches!(entry.effect, crate::rules::Effect::Excluded)
            && entry.when == rule.1
            && match entry.source {
                None => rule.0 == "*",
                Some(path) => path.join("/") == rule.0,
            }
    })
}
/// One conversion between two of the formats, or one of the record conversions, by its mode. The shared dispatch
/// (`requirements::conversion`) calls this for every mode but a format's JSON pair. What the conversion dropped is
/// stated to the run through [`Context::exclude`]: a dropped value with everything below it, and of a text construct
/// whose content the target keeps the construct's own name and attributes.
pub fn run(
    mode: &str,
    source: Profile,
    target: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if (mode, source, target) == ("json-records-to-requirements", Profile::Json, Profile::Json)
        && context.excluded.is_none()
    {
        return records::to_requirements(bytes, context, limits, cancel, None);
    }
    if table_source(mode) == Some(source) && target == Profile::Json && context.excluded.is_none() {
        return records::to_table_view(source, bytes, context, limits, cancel, None);
    }
    let (output, losses) = run_recorded(mode, source, target, bytes, context, limits, cancel)?;
    for dropped in &losses.dropped {
        let address = match dropped.extent {
            Extent::Subtree => dropped.address.clone(),
            Extent::Construct => format!("{}/e", dropped.address),
        };
        // The rule is found in the table by what identifies it, never by a remembered position: a table edit cannot shift it silently.
        match dropped
            .rule
            .and_then(|rule| excluding_rule(mode, source, target, rule))
        {
            Some(rule) => context.exclude_by(&address, dropped.policy, rule),
            None => context.exclude(&address, dropped.policy),
        }
    }
    for (from, to, rule) in losses.moved {
        if let Some(sink) = context.excluded
            && let Some(rule) = carrying_rule(mode, source, target, rule)
        {
            sink.moved.borrow_mut().push((from, to, rule));
        }
    }
    Ok(output)
}
