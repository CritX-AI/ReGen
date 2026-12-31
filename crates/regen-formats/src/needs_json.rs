// SPDX-License-Identifier: Apache-2.0
//! The needs exchange file (`needs-json-format1`), read as *The needs.json exchange contract* specifies
//! (`ub-needs-exchange` 1.1.0, in Sphinx-Needs 9.2.0 at `packages/ub-needs-exchange/design/exchange-contract.md`;
//! section numbers below are that document's). Work package C.
//!
//! Read: a JSON object; `format_version` absent or `1` (§3.1); `versions`; `current_version` and the version
//! it names (§4: the profile has no "version asked for"); the records of that version keyed by identifier
//! (§6); `needs_schema` defaults merged under each record (§7); the legacy `description` as `content` (§6.3).
//!
//! A record becomes an item: its key, `type`, `title` and `content`, the last parsed as reStructuredText.
//! Link fields are those whose schema property has `field_type: links`; without a schema, the link types of a
//! supplied configuration, else `links`. Back links, the fields a build computes and every value that is an
//! object are the item's residue; the envelope and the versions not selected are the view's residue. Every
//! other field is an attribute, `null` included.
//!
//! Stricter than the contract, each a refusal: a duplicated key (`duplicate_key`; §2.2 keeps the last); what
//! the contract reports and reads past (`needs_json_record_not_object`, `needs_json_id_mismatch`,
//! `needs_json_defaults_removed_without_schema`; §8.2), because ReGen has no warning channel; `NaN`,
//! `Infinity`, lone surrogates and a number that is not finite as binary64 (§2.4 leaves them out of
//! contract). A record without a string `title` and `type`, or with a `content` that is not a string, is
//! `needs_json_record` (§6.4 leaves the check to the ingest layer; Sphinx-Needs refuses the record).
//!
//! Written as the needs builder writes (§10): keys sorted, `", "` and `": "`, non-ASCII escaped, numbers as
//! Python writes them, link lists in natural order, one line. A need without a title is written with
//! `"title": ""`, the one value the format demands. From RST the envelope is the least that reads back:
//! `current_version` `""`, one version, its `needs`, `needs_amount` and a `needs_schema` that names the link
//! types; no `project`, `created` or `creator`, which no input states.
use crate::json::{Document, Kind, Node as Json};
use crate::needs_config::{COMPUTED_FIELDS, Configuration, Declared, Kind as FieldKind};
use crate::requirements::loss;
use crate::requirements::{
    kinds,
    view::{
        Attribute, Content, Context, Document as Outline, Footprint, Format, Item, Link, Member,
        Node, Residue, Spanned, TextNode, Title, Value, View,
    },
};
use crate::rst::{self, Loss, concat, refused};
use crate::rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, SPELLING};
use crate::{
    Profile,
    source::{Inventory, unsupported},
};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{Disposition, EquivalencePolicy, Limits, UnitRef, Universe},
};
use std::cmp::Ordering;

/// A same-profile write of a file that holds more than one version.
pub const VERSIONS: &str = "needs_json_versions";
/// A link list whose order the needs builder decides by Unicode case folding.
pub const LINK_ORDER: &str = "needs_json_link_order";
/// A loss selection that states `residue: refuse` where the conversion has residue to exclude.
pub const RESIDUE_REFUSED: &str = "req_residue_refused";

macro_rules! kinds {
    ($rule:ident) => {
        &[
            Rule {
                universe: "typed_values",
                source: Some(&[]),
                when: "",
                effect: Effect::Mapped { target: &[] },
            },
            $rule!("root"),
            $rule!("member"),
            $rule!("items"),
            $rule!("item-id"),
            $rule!("item"),
            $rule!("type-ref"),
            $rule!("title"),
            $rule!("attributes"),
            $rule!("attribute-name"),
            $rule!("string"),
            $rule!("integer"),
            $rule!("real"),
            $rule!("boolean"),
            $rule!("link-map"),
            $rule!("link-type"),
            $rule!("link-source"),
            $rule!("link-target"),
            $rule!("link"),
            $rule!("text"),
            $rule!("text-run"),
            $rule!("text-node"),
            $rule!("text-tag"),
            $rule!("text-children"),
            $rule!("list"),
            $rule!("null"),
            $rule!("link-condition"),
            $rule!("text-attr-name"),
            $rule!("text-attr"),
            $rule!("opaque"),
            $rule!("meta"),
            $rule!("meta-list"),
            $rule!("meta-key"),
            $rule!("meta-string"),
            $rule!("meta-number"),
            $rule!("meta-boolean"),
            $rule!("meta-null"),
        ]
    };
}
macro_rules! same {
    ($kind:literal) => {
        Rule {
            universe: "typed_values",
            source: Some(&["needs", $kind]),
            when: "",
            effect: Effect::Mapped {
                target: &["needs", $kind],
            },
        }
    };
}
const fn carried(
    from: &'static [&'static str],
    when: &'static str,
    to: &'static [&'static str],
) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(from),
        when,
        effect: Effect::Mapped { target: to },
    }
}
const fn excluded(from: &'static [&'static str], when: &'static str) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(from),
        when,
        effect: Effect::Excluded,
    }
}
const HELD: &[HeldBy] = &[
    HeldBy {
        test: "tables_agree_with_the_conversions",
        file: "crates/regen-formats/tests/needs_json.rs",
        corpus: "examples/transformations/inputs/requirements/rst/* and one witness a rule",
    },
    HeldBy {
        test: "round_trip_laws_hold_on_the_fixtures",
        file: "crates/regen-formats/tests/needs_json.rs",
        corpus: "examples/transformations/inputs/requirements/rst/*",
    },
];
/// Normalizing a needs exchange file as itself: every value keeps its kind and address.
pub const NEEDS_JSON_FORMAT: Adapter = Adapter {
    id: "same-profile",
    source: Profile::NeedsJson,
    target: Profile::NeedsJson,
    round_trip: None,
    held_by: HELD,
    rules: &concat::<37, 6, 43>(
        kinds!(same),
        &[
            refused(None, "file with more than one version", VERSIONS),
            refused(None, "non-ASCII target in a link list", LINK_ORDER),
            refused(None, "canonical form does not return", rst::CANONICAL_FORM),
            SPELLING[0],
            SPELLING[1],
            SPELLING[2],
        ],
    ),
};
/// `rst-needs-to-needs-json`: the needs of an RST file as the exchange file a build would write for them; a real number is
/// respelled as the builder writes it (Python's `float` repr: `1.50` as `1.5`, `1e3` as `1000.0`), its row says so. The frozen table
/// `contracts/requirements/rules/rst-needs-to-needs-json.rules.json`.
pub const RST_NEEDS_TO_NEEDS_JSON: Adapter = Adapter {
    id: "rst-needs-to-needs-json",
    source: Profile::RstNeeds,
    target: Profile::NeedsJson,
    round_trip: None,
    held_by: HELD,
    rules: &[
        carried(&[], "", &[]),
        carried(&["rst", "root"], "", &["needs", "root"]),
        carried(&["rst", "member"], "inside a need", &["needs", "member"]),
        excluded(&["rst", "member"], "outside needs"),
        carried(&["rst", "items"], "", &["needs", "items"]),
        carried(&["rst", "item-id"], "", &["needs", "item-id"]),
        carried(&["rst", "item"], "", &["needs", "item"]),
        carried(&["rst", "type-ref"], "", &["needs", "type-ref"]),
        carried(&["rst", "title"], "inside a need", &["needs", "title"]),
        excluded(&["rst", "title"], "outside needs"),
        carried(&["rst", "attributes"], "", &["needs", "attributes"]),
        carried(&["rst", "attribute-name"], "", &["needs", "attribute-name"]),
        carried(&["rst", "string"], "", &["needs", "string"]),
        carried(&["rst", "integer"], "", &["needs", "integer"]),
        Rule {
            universe: "typed_values",
            source: Some(&["rst", "real"]),
            when: "",
            effect: Effect::Rewritten {
                target: &["needs", "real"],
            },
        },
        carried(&["rst", "boolean"], "", &["needs", "boolean"]),
        carried(&["rst", "link-map"], "", &["needs", "link-map"]),
        carried(&["rst", "link-type"], "", &["needs", "link-type"]),
        carried(&["rst", "link-source"], "", &["needs", "link-source"]),
        carried(&["rst", "link-target"], "", &["needs", "link-target"]),
        carried(&["rst", "link"], "", &["needs", "link"]),
        excluded(&["rst", "documents"], ""),
        excluded(&["rst", "doc"], ""),
        excluded(&["rst", "doc-id"], ""),
        excluded(&["rst", "outline"], ""),
        excluded(&["rst", "node"], ""),
        excluded(&["rst", "node-item"], ""),
        carried(&["rst", "text"], "content of a need", &["needs", "text"]),
        excluded(&["rst", "text"], "body outside needs"),
        carried(
            &["rst", "text-run"],
            "inside a need",
            &["needs", "text-run"],
        ),
        excluded(&["rst", "text-run"], "outside needs"),
        carried(
            &["rst", "text-node"],
            "inside a need",
            &["needs", "text-node"],
        ),
        excluded(&["rst", "text-node"], "outside needs or a need's place"),
        carried(
            &["rst", "text-tag"],
            "inside a need",
            &["needs", "text-tag"],
        ),
        excluded(&["rst", "text-tag"], "outside needs"),
        carried(
            &["rst", "text-children"],
            "inside a need",
            &["needs", "text-children"],
        ),
        excluded(&["rst", "text-children"], "outside needs"),
        carried(&["rst", "date"], "", &["needs", "string"]),
        carried(&["rst", "list"], "", &["needs", "list"]),
        excluded(&["rst", "node-heading"], ""),
        excluded(&["rst", "node-label"], ""),
        carried(&["rst", "link-condition"], "", &["needs", "link-condition"]),
        carried(
            &["rst", "text-attr-name"],
            "inside a need",
            &["needs", "text-attr-name"],
        ),
        excluded(&["rst", "text-attr-name"], "outside needs"),
        carried(
            &["rst", "text-attr"],
            "inside a need",
            &["needs", "text-attr"],
        ),
        excluded(&["rst", "text-attr"], "outside needs"),
        carried(
            &["rst", "opaque"],
            "inside the content of a need",
            &["needs", "opaque"],
        ),
        excluded(&["rst", "opaque"], "outside needs"),
        refused(
            None,
            "option holds a dynamic function",
            "rst_needs_dynamic_value",
        ),
        refused(None, "template or jinja content", "rst_needs_template"),
        refused(
            None,
            "need-changing directive",
            "rst_needs_computed_directive",
        ),
        refused(
            None,
            "configuration computes values",
            "rst_needs_config_computed",
        ),
        refused(
            None,
            "non-ASCII target in a link list",
            "needs_json_link_order",
        ),
        refused(None, "residue selected as refuse", "req_residue_refused"),
        refused(None, "canonical form does not return", "rst_canonical_form"),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};
/// `needs-json-to-rst-needs`: the records of an exchange file as need directives. The frozen table
/// `contracts/requirements/rules/needs-json-to-rst-needs.rules.json`.
pub const NEEDS_JSON_TO_RST_NEEDS: Adapter = Adapter {
    id: "needs-json-to-rst-needs",
    source: Profile::NeedsJson,
    target: Profile::RstNeeds,
    held_by: HELD,
    round_trip: Some(RoundTrip {
        inverse: "rst-needs-to-needs-json",
        preformatted: "bytes",
        otherwise: "needs-json-values",
        except: "back links and the fields a build computes do not return",
    }),
    rules: &[
        carried(&[], "", &[]),
        carried(&["needs", "root"], "", &["rst", "root"]),
        carried(
            &["needs", "member"],
            "every other member name",
            &["rst", "member"],
        ),
        excluded(&["needs", "member"], "the envelope's needs member"),
        carried(&["needs", "items"], "", &["rst", "items"]),
        carried(
            &["needs", "item-id"],
            "id admitted by id_regex",
            &["rst", "item-id"],
        ),
        refused(
            Some(&["needs", "item-id"]),
            "id not admitted by id_regex",
            "needs_json_rst_id",
        ),
        carried(&["needs", "item"], "", &["rst", "item"]),
        carried(
            &["needs", "type-ref"],
            "type is a configured directive",
            &["rst", "type-ref"],
        ),
        refused(
            Some(&["needs", "type-ref"]),
            "type without a directive",
            "needs_json_rst_type",
        ),
        carried(&["needs", "title"], "title with text", &["rst", "title"]),
        excluded(&["needs", "title"], "empty title, written for none"),
        carried(&["needs", "attributes"], "", &["rst", "attributes"]),
        carried(
            &["needs", "attribute-name"],
            "name is a configured field",
            &["rst", "attribute-name"],
        ),
        refused(
            Some(&["needs", "attribute-name"]),
            "name without a field",
            "needs_json_rst_field",
        ),
        excluded(&["needs", "attribute-name"], "name of a null value"),
        carried(&["needs", "string"], "any other field", &["rst", "string"]),
        carried(
            &["needs", "string"],
            "field declared as a date",
            &["rst", "date"],
        ),
        carried(&["needs", "integer"], "", &["rst", "integer"]),
        carried(&["needs", "real"], "", &["rst", "real"]),
        carried(&["needs", "boolean"], "", &["rst", "boolean"]),
        carried(&["needs", "link-map"], "", &["rst", "link-map"]),
        carried(
            &["needs", "link-type"],
            "name is a configured link",
            &["rst", "link-type"],
        ),
        refused(
            Some(&["needs", "link-type"]),
            "name without a link type",
            "needs_json_rst_link_type",
        ),
        carried(&["needs", "link-source"], "", &["rst", "link-source"]),
        carried(&["needs", "link-target"], "", &["rst", "link-target"]),
        carried(&["needs", "link"], "", &["rst", "link"]),
        carried(&["needs", "text"], "", &["rst", "text"]),
        carried(&["needs", "text-run"], "", &["rst", "text-run"]),
        carried(&["needs", "text-node"], "", &["rst", "text-node"]),
        carried(&["needs", "text-tag"], "", &["rst", "text-tag"]),
        carried(&["needs", "text-children"], "", &["rst", "text-children"]),
        carried(&["needs", "list"], "", &["rst", "list"]),
        excluded(&["needs", "null"], ""),
        carried(&["needs", "link-condition"], "", &["rst", "link-condition"]),
        carried(&["needs", "text-attr-name"], "", &["rst", "text-attr-name"]),
        carried(&["needs", "text-attr"], "", &["rst", "text-attr"]),
        carried(&["needs", "opaque"], "", &["rst", "opaque"]),
        excluded(&["needs", "meta"], ""),
        excluded(&["needs", "meta-list"], ""),
        excluded(&["needs", "meta-key"], ""),
        excluded(&["needs", "meta-string"], ""),
        excluded(&["needs", "meta-number"], ""),
        excluded(&["needs", "meta-boolean"], ""),
        excluded(&["needs", "meta-null"], ""),
        refused(None, "need without a title", "req_needs_title_missing"),
        refused(None, "list member holds a separator", "req_needs_list_item"),
        refused(
            None,
            "value or text RST cannot spell",
            "needs_json_rst_value",
        ),
        refused(None, "residue selected as refuse", "req_residue_refused"),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
};

fn refuse(code: &'static str, message: impl Into<String>, offset: usize) -> Error {
    Error::invalid(code, message).at(offset)
}
/// The position of an excluding rule in a table, found by its source kind and condition, never by a remembered number.
fn excluding(table: &Adapter, kind: &[&str], when: &str) -> usize {
    table
        .rules
        .iter()
        .position(|rule| {
            matches!(rule.effect, Effect::Excluded)
                && rule.when == when
                && rule.source == Some(kind)
        })
        .expect("the table declares the exclusion")
}
/// State the sections, headings and bodies outside needs that the exchange file has no place for: the structure under
/// `outline-loss`, a body or a carried unit under `format-residue-loss`.
fn outside(nodes: &[Node], base: &str, context: &Context<'_>) {
    for (ordinal, node) in nodes.iter().enumerate() {
        let here = format!("{base}/{ordinal}");
        match &node.content {
            Content::Body(_) => context.exclude(&format!("{here}/body"), loss::RESIDUE),
            Content::Opaque(_) => context.exclude(&format!("{here}/opaque"), loss::RESIDUE),
            Content::Item(_) | Content::Heading { .. } => {}
        }
        outside(&node.outline, &format!("{here}/outline"), context);
    }
}
fn spanned(text: &str, node: &Json<'_>, stated: bool) -> Spanned<String> {
    Spanned {
        value: text.to_owned(),
        span: stated.then(|| node.span.clone()),
    }
}
/// A number as Python's `json` writes it: an integer by its digits, any other by the shortest decimal that
/// returns the same binary64 (`repr(float)`: fixed notation for exponents from -4 to 15, else `e+NN`).
fn python_number(lexeme: &str) -> Option<String> {
    if !lexeme.contains(['.', 'e', 'E']) {
        return Some(if lexeme == "-0" {
            "0".to_owned()
        } else {
            lexeme.to_owned()
        });
    }
    let value: f64 = lexeme
        .parse()
        .ok()
        .filter(|value: &f64| value.is_finite())?;
    let shortest = format!("{value:e}");
    let (mantissa, exponent) = shortest.split_once('e')?;
    let exponent: i32 = exponent.parse().ok()?;
    let (sign, mantissa) = mantissa
        .strip_prefix('-')
        .map_or(("", mantissa), |rest| ("-", rest));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    Some(if (-4..16).contains(&exponent) {
        if exponent >= 0 {
            let whole = exponent as usize + 1;
            let padded = format!("{digits:0<whole$}");
            format!(
                "{sign}{}.{}",
                &padded[..whole],
                if padded.len() > whole {
                    &padded[whole..]
                } else {
                    "0"
                }
            )
        } else {
            format!("{sign}0.{}{digits}", "0".repeat((-exponent - 1) as usize))
        }
    } else {
        let fraction = if digits.len() > 1 {
            format!(".{}", &digits[1..])
        } else {
            String::new()
        };
        format!(
            "{sign}{}{fraction}e{}{:02}",
            &digits[..1],
            if exponent < 0 { '-' } else { '+' },
            exponent.abs()
        )
    })
}
/// Any JSON value as residue.
fn residue(
    node: &Json<'_>,
    stated: bool,
    depth: u64,
    budget: &mut crate::source::Budget<'_>,
) -> Result<Residue> {
    if depth > 64 {
        return Err(crate::source::exceeded(
            "depth",
            "needs exchange file nesting depth",
            depth,
            64,
            regen_core::Quantity::Levels,
        ));
    }
    let span = stated.then(|| node.span.clone());
    let bytes = match &node.kind {
        Kind::String(text) => text.len(),
        Kind::Number(text) => text.len(),
        Kind::Array(values) => values.len() * size_of::<Residue>(),
        Kind::Object(fields) => {
            fields.len() * size_of::<Member>() + fields.iter().map(|m| m.key.len()).sum::<usize>()
        }
        Kind::Bool(_) | Kind::Null => 0,
    };
    budget.charge_named(bytes, "needs JSON residue storage")?;
    Ok(match &node.kind {
        Kind::Null => Residue::Null(span),
        Kind::Bool(value) => Residue::Boolean(Spanned {
            value: *value,
            span,
        }),
        Kind::Number(lexeme) => {
            if python_number(lexeme).is_none() {
                return Err(refuse(
                    "needs_json_number",
                    "a number that is not finite as binary64",
                    node.span.start,
                ));
            }
            Residue::Number(Spanned {
                value: (*lexeme).to_owned(),
                span,
            })
        }
        Kind::String(text) => Residue::String(Spanned {
            value: text.to_string(),
            span,
        }),
        Kind::Array(values) => {
            let mut list = Vec::with_capacity(values.len());
            for value in values {
                list.push(residue(value, stated, depth + 1, budget)?);
            }
            Residue::List(list)
        }
        Kind::Object(members) => {
            let mut map = Vec::with_capacity(members.len());
            for member in members {
                map.push(Member {
                    name: Spanned {
                        value: member.key.to_string(),
                        span: stated.then(|| member.key_span.clone()),
                    },
                    value: residue(&member.value, stated, depth + 1, budget)?,
                });
            }
            Residue::Map(map)
        }
    })
}
/// What Python treats as false (§6.3).
fn falsy(node: &Json<'_>) -> bool {
    match &node.kind {
        Kind::Null | Kind::Bool(false) => true,
        Kind::String(text) => text.is_empty(),
        Kind::Number(lexeme) => lexeme.parse::<f64>().is_ok_and(|value| value == 0.0),
        Kind::Array(values) => values.is_empty(),
        Kind::Object(members) => members.is_empty(),
        Kind::Bool(true) => false,
    }
}
/// §3.1: absent or the integer 1; a later format is refused as unsupported, anything else as invalid.
fn format_version(node: &Json<'_>) -> Result<()> {
    let digits = |text: &str| {
        !text.is_empty() && !text.starts_with('0') && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    let later = match &node.kind {
        Kind::Number(lexeme) if *lexeme == "1" => return Ok(()),
        Kind::Number(lexeme) => digits(lexeme),
        Kind::String(text) => ["rc", "a", "b"].iter().any(|stage| {
            text.split_once(stage)
                .is_some_and(|(format, release)| digits(format) && digits(release))
        }),
        _ => false,
    };
    Err(if later {
        refuse(
            "needs_json_format_version_unsupported",
            "the file is of a later format than 1",
            node.span.start,
        )
    } else {
        refuse(
            "needs_json_format_version_invalid",
            "format_version is neither the integer 1 nor a later format",
            node.span.start,
        )
    })
}
/// The configuration under which the `content` of a record is read and written: no need type, so a need directive inside it is carried as written.
fn content_configuration(
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Option<Configuration>, Configuration)> {
    let configuration = match context.needs_configuration {
        Some(bytes) => Some(Configuration::parse(bytes, limits, cancel)?),
        None => None,
    };
    let content = Configuration {
        types: Vec::new(),
        ..configuration.clone().unwrap_or_else(Configuration::none)
    };
    Ok((configuration, content))
}
/// Read a needs exchange file into the view: the version `current_version` names.
pub fn read(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<View> {
    read_version(bytes, None, context, limits, cancel)
}
/// Read one version of a needs exchange file: the version asked for by name, or the one `current_version` names (§4). The view
/// of a version that is not the current one cannot be written back as a file: the writer writes the current version.
pub fn read_version(
    bytes: &[u8],
    asked: Option<&str>,
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<View> {
    if asked.is_none()
        && let Some(view) =
            crate::requirements::validated(Profile::NeedsJson, bytes, context, limits)
    {
        return Ok(view);
    }
    let document = Document::parse_with_cancel(bytes, limits, cancel)?;
    // Document storage already includes its borrowed input.
    let mut budget = crate::source::Budget::new(limits, cancel, document.storage_bytes())?;
    let root = document.root();
    let Kind::Object(envelope) = &root.kind else {
        return Err(refuse(
            "needs_json_not_an_object",
            "the top level is not a JSON object",
            root.span.start,
        ));
    };
    if let Some(version) = root.get("format_version") {
        format_version(version)?;
    }
    let Some(Kind::Object(versions)) = root.get("versions").map(|node| &node.kind) else {
        return Err(refuse(
            "needs_json_versions_missing",
            "versions is absent or not an object",
            root.span.start,
        ));
    };
    let current = match (asked, root.get("current_version").map(|node| &node.kind)) {
        // §4.1: a version asked for is read, whatever current_version says, and the file needs none.
        (Some(asked), _) => asked,
        // §4.2: an empty current_version names the version called "" where the file has one.
        (None, Some(Kind::String(name)))
            if !name.is_empty() || versions.iter().any(|version| version.key.is_empty()) =>
        {
            name.as_ref()
        }
        _ => {
            return Err(refuse(
                "needs_json_current_version_missing",
                "current_version is absent, not a string, or empty without a version of that name",
                root.span.start,
            ));
        }
    };
    let selected = versions
        .iter()
        .find(|version| version.key == current)
        .ok_or_else(|| {
            refuse(
                "needs_json_version_not_found",
                format!("the version {current:?} is no version of the file"),
                root.span.start,
            )
        })?;
    let (Kind::Object(version), Some(Kind::Object(needs))) = (
        &selected.value.kind,
        selected.value.get("needs").map(|node| &node.kind),
    ) else {
        return Err(refuse(
            "needs_json_needs_missing",
            "the selected version is not an object with a needs object",
            selected.value.span.start,
        ));
    };
    // §7: of a property only `default` is read here; `field_type` names the link fields (the profile's reading of them).
    let schema = selected.value.get("needs_schema");
    if schema.is_none()
        && matches!(
            selected
                .value
                .get("needs_defaults_removed")
                .map(|node| &node.kind),
            Some(Kind::Bool(true))
        )
    {
        return Err(refuse(
            "needs_json_defaults_removed_without_schema",
            "needs_defaults_removed is true and the version has no needs_schema to restore them from",
            selected.value.span.start,
        ));
    }
    let properties = schema
        .and_then(|schema| schema.get("properties"))
        .and_then(|properties| match &properties.kind {
            Kind::Object(members) => Some(members.as_slice()),
            _ => None,
        });
    let (configuration, content) = content_configuration(context, limits, cancel)?;
    let (mut link_types, mut back_links, mut defaults): (
        Vec<String>,
        Vec<String>,
        Vec<(&str, &Json<'_>)>,
    ) = (Vec::new(), Vec::new(), Vec::new());
    match properties {
        Some(properties) => {
            for property in properties {
                if !matches!(property.value.kind, Kind::Object(_)) {
                    continue;
                }
                if let Some(default) = property.value.get("default") {
                    defaults.push((property.key.as_ref(), default));
                }
                match property
                    .value
                    .get("field_type")
                    .and_then(|kind| kind.string().ok())
                {
                    Some("links") => link_types.push(property.key.to_string()),
                    Some("backlinks") => back_links.push(property.key.to_string()),
                    _ => {}
                }
            }
        }
        None => {
            link_types = configuration.as_ref().map_or_else(
                || vec!["links".to_owned()],
                |configuration| {
                    configuration
                        .links
                        .iter()
                        .map(|link| link.name.clone())
                        .chain(
                            configuration
                                .types
                                .iter()
                                .flat_map(|kind| kind.links.iter().map(|link| link.name.clone())),
                        )
                        .collect()
                },
            );
            back_links = link_types
                .iter()
                .map(|name| format!("{name}_back"))
                .collect();
        }
    }
    let mut view = View::default();
    budget.charge_named(needs.len() * size_of::<Item>(), "needs JSON view storage")?;
    view.items.reserve_exact(needs.len());
    for record in needs {
        crate::source::check_cancel(cancel)?;
        let key = record.key.as_ref();
        let Kind::Object(stated) = &record.value.kind else {
            return Err(refuse(
                "needs_json_record_not_object",
                format!("the value of needs.{key} is not an object"),
                record.value.span.start,
            ));
        };
        // §6.2: the key is the identifier; a stated id that differs is a finding the contract reads past and the profile refuses.
        if let Some(id) = record.value.get("id")
            && !matches!(&id.kind, Kind::String(id) if id == key)
        {
            return Err(refuse(
                "needs_json_id_mismatch",
                format!("the record {key} states another id"),
                id.span.start,
            ));
        }
        // §7.2: a default fills a field the record does not have. §6.3: then a `description` is the `content` where that is absent or false.
        let slots = stated.len().saturating_add(defaults.len());
        let scratch =
            slots.saturating_mul(size_of::<(&str, Option<std::ops::Range<usize>>, &Json<'_>)>());
        budget.charge_named(scratch, "needs JSON field storage")?;
        let mut fields = Vec::with_capacity(slots);
        fields.extend(stated.iter().map(|member| {
            (
                member.key.as_ref(),
                Some(member.key_span.clone()),
                &member.value,
            )
        }));
        for (name, default) in &defaults {
            if !fields.iter().any(|(key, ..)| key == name) {
                fields.push((name, None, default));
            }
        }
        if fields.iter().any(|(name, ..)| *name == "description")
            && fields
                .iter()
                .find(|(name, ..)| *name == "content")
                .is_none_or(|(.., value)| falsy(value))
        {
            fields.retain(|(name, ..)| *name != "content");
            for field in &mut fields {
                if field.0 == "description" {
                    field.0 = "content";
                }
            }
        }
        budget.charge_named(key.len(), "needs JSON view storage")?;
        let mut item = Item {
            id: Spanned::new(key.to_owned(), record.key_span.clone()),
            kind: None,
            title: None,
            text: None,
            attributes: Vec::new(),
            residue: Vec::new(),
        };
        let (mut doctype, mut body) = (None, None);
        for (name, name_span, value) in fields {
            let stated = name_span.is_some();
            budget.charge_named(name.len(), "needs JSON field name")?;
            let label = Spanned {
                value: name.to_owned(),
                span: name_span,
            };
            let record_error = |what: &str| {
                refuse(
                    "needs_json_record",
                    format!("the record {key}: {what}"),
                    value.span.start,
                )
            };
            match (name, &value.kind) {
                ("id", _) => {}
                ("type", Kind::String(kind)) => {
                    budget.charge_named(kind.len(), "needs JSON view storage")?;
                    item.kind = Some(spanned(kind, value, stated));
                }
                ("title", Kind::String(title)) => {
                    budget.charge_named(title.len(), "needs JSON view storage")?;
                    item.title = Some(Title::Plain(spanned(title, value, stated)))
                }
                ("content", Kind::String(text)) => body = Some((text, value)),
                ("type" | "title" | "content", _) => {
                    return Err(record_error("type, title and content are strings"));
                }
                ("doctype", Kind::String(kind)) => {
                    doctype = Some(kind.as_ref());
                    let value = residue(value, stated, 0, &mut budget)?;
                    budget.push(&mut item.residue, Member { name: label, value })?;
                }
                // A link list that holds nothing states no link, and is still a member of the record: empty is not absent.
                (name, Kind::Array(targets))
                    if targets.is_empty() && link_types.iter().any(|kind| kind == name) =>
                {
                    let value = residue(value, stated, 0, &mut budget)?;
                    budget.push(&mut item.residue, Member { name: label, value })?;
                }
                (name, Kind::Array(targets))
                    if link_types.iter().any(|kind| kind == name) && name != "parent_needs" =>
                {
                    for target in targets {
                        let Kind::String(target_text) = &target.kind else {
                            return Err(record_error("a link list holds strings"));
                        };
                        let (address, condition) = rst::read::link_parts(target_text, true)
                            .map_err(|what| {
                                record_error(&format!("the link {target_text:?}: {what}"))
                            })?;
                        if address.is_empty() {
                            return Err(record_error("a link has a target"));
                        }
                        if view
                            .links
                            .iter()
                            .rev()
                            .take_while(|link: &&Link| link.source.value == key)
                            .any(|link| link.kind.value == name && link.target.value == address)
                        {
                            return Err(record_error(
                                "a link is stated twice, or with two conditions",
                            ));
                        }
                        budget.charge_named(
                            name.len() + key.len() + address.len() + condition.map_or(0, str::len),
                            "needs JSON view storage",
                        )?;
                        budget.push(
                            &mut view.links,
                            Link {
                                kind: label.clone(),
                                source: item.id.clone(),
                                target: spanned(address, target, stated),
                                condition: condition
                                    .map(|condition| spanned(condition, target, false)),
                                residue: Vec::new(),
                            },
                        )?;
                    }
                }
                (name, _)
                    if link_types.iter().any(|kind| kind == name)
                        || back_links.iter().any(|kind| kind == name)
                        || matches!(name, "parent_needs" | "parent_needs_back")
                        || COMPUTED_FIELDS.contains(&name) =>
                {
                    let value = residue(value, stated, 0, &mut budget)?;
                    budget.push(&mut item.residue, Member { name: label, value })?;
                }
                (_, Kind::String(text)) => {
                    budget.charge_named(text.len(), "needs JSON attribute storage")?;
                    budget.push(
                        &mut item.attributes,
                        Attribute {
                            name: label,
                            value: Value::String(spanned(text, value, stated)),
                        },
                    )?;
                }
                (_, Kind::Number(lexeme)) => {
                    budget.charge_named(lexeme.len(), "needs JSON attribute storage")?;
                    if python_number(lexeme).is_none() {
                        return Err(refuse(
                            "needs_json_number",
                            "a number that is not finite as binary64",
                            value.span.start,
                        ));
                    }
                    budget.push(
                        &mut item.attributes,
                        Attribute {
                            name: label,
                            value: if lexeme.contains(['.', 'e', 'E']) {
                                Value::Real(spanned(lexeme, value, stated))
                            } else {
                                Value::Integer(spanned(lexeme, value, stated))
                            },
                        },
                    )?;
                }
                (_, Kind::Bool(flag)) => budget.push(
                    &mut item.attributes,
                    Attribute {
                        name: label,
                        value: Value::Boolean(Spanned {
                            value: *flag,
                            span: stated.then(|| value.span.clone()),
                        }),
                    },
                )?,
                (_, Kind::Null) => budget.push(
                    &mut item.attributes,
                    Attribute {
                        name: label,
                        value: Value::Null(stated.then(|| value.span.clone())),
                    },
                )?,
                (_, Kind::Array(members))
                    if members
                        .iter()
                        .all(|member| matches!(member.kind, Kind::String(_))) =>
                {
                    budget.charge_named(
                        members.len() * size_of::<Spanned<String>>()
                            + members
                                .iter()
                                .map(|m| m.string().map_or(0, str::len))
                                .sum::<usize>(),
                        "needs JSON attribute storage",
                    )?;
                    budget.push(
                        &mut item.attributes,
                        Attribute {
                            name: label,
                            value: Value::List(
                                members
                                    .iter()
                                    .map(|member| {
                                        spanned(member.string().unwrap_or_default(), member, stated)
                                    })
                                    .collect(),
                            ),
                        },
                    )?;
                }
                _ => {
                    let value = residue(value, stated, 0, &mut budget)?;
                    budget.push(&mut item.residue, Member { name: label, value })?;
                }
            }
        }
        if item.kind.is_none() || item.title.is_none() {
            return Err(refuse(
                "needs_json_record",
                format!("the record {key} has no string title or type"),
                record.value.span.start,
            ));
        }
        budget.release(scratch);
        if let Some((text, node)) = body.filter(|(text, _)| !text.is_empty()) {
            if doctype.is_some_and(|doctype| doctype != ".rst") {
                return Err(refuse(
                    "needs_json_doctype",
                    format!(
                        "the content of {key} is not reStructuredText (doctype {})",
                        doctype.unwrap_or_default()
                    ),
                    node.span.start,
                ));
            }
            // The content is the record's own text: an error inside it is located at the string that holds it.
            let nodes = rst::read::content(text, &content, budget.charged(), limits, cancel)
                .map_err(|mut error| {
                    if error.disposition == Disposition::InvalidInput {
                        error.message = format!("the content of {key}: {}", error.message);
                        error.at(node.span.start)
                    } else {
                        error
                    }
                })?;
            budget.charge_named(nodes.footprint(), "needs JSON view storage")?;
            item.text = (!nodes.is_empty()).then_some(nodes);
        }
        view.items.push(item);
    }
    // The residue of the file: the envelope as it stands, without the records that are the items.
    for member in envelope {
        budget.charge_named(member.key.len(), "needs JSON envelope storage")?;
        let value = if member.key == "versions" {
            budget.charge_named(
                4 * size_of::<Member>() * versions.len(),
                "needs JSON envelope storage",
            )?;
            Residue::Map(
                versions
                    .iter()
                    .map(|other| {
                        budget.charge_named(other.key.len(), "needs JSON envelope storage")?;
                        Ok(Member {
                            name: Spanned::new(other.key.to_string(), other.key_span.clone()),
                            value: if std::ptr::eq(other, selected) {
                                budget.charge_named(
                                    4 * size_of::<Member>() * version.len(),
                                    "needs JSON envelope storage",
                                )?;
                                Residue::Map(
                                    version
                                        .iter()
                                        .filter(|member| member.key != "needs")
                                        .map(|member| {
                                            budget.charge_named(
                                                member.key.len(),
                                                "needs JSON envelope storage",
                                            )?;
                                            Ok(Member {
                                                name: Spanned::new(
                                                    member.key.to_string(),
                                                    member.key_span.clone(),
                                                ),
                                                value: residue(
                                                    &member.value,
                                                    true,
                                                    2,
                                                    &mut budget,
                                                )?,
                                            })
                                        })
                                        .collect::<Result<_>>()?,
                                )
                            } else {
                                residue(&other.value, true, 1, &mut budget)?
                            },
                        })
                    })
                    .collect::<Result<_>>()?,
            )
        } else {
            residue(&member.value, true, 0, &mut budget)?
        };
        let member = Member {
            name: Spanned::new(member.key.to_string(), member.key_span.clone()),
            value,
        };
        budget.push(&mut view.residue, member)?;
    }
    Ok(view)
}

/// A JSON value to write.
#[derive(Clone, PartialEq, Eq)]
enum Tree {
    Null,
    Boolean(bool),
    Number(String),
    String(String),
    Array(Vec<Tree>),
    Object(Vec<(String, Tree)>),
}
/// Equal as JSON values of the same type, members in any order (§7.4: `1.0` is not `1`).
fn same_tree(left: &Tree, right: &Tree) -> bool {
    match (left, right) {
        (Tree::Array(a), Tree::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_tree(a, b))
        }
        (Tree::Object(a), Tree::Object(b)) => {
            a.len() == b.len()
                && a.iter().all(|(key, value)| {
                    b.iter()
                        .any(|(other, found)| other == key && same_tree(value, found))
                })
        }
        _ => left == right,
    }
}
fn tree(value: &Residue) -> Result<Tree> {
    Ok(match value {
        Residue::Null(_) => Tree::Null,
        Residue::Boolean(flag) => Tree::Boolean(flag.value),
        Residue::Number(lexeme) => Tree::Number(python_number(&lexeme.value).ok_or_else(|| {
            unsupported("needs_view_shape", "a number that JSON cannot spell", 0)
        })?),
        Residue::String(text)
        | Residue::Identifier(text)
        | Residue::Time(text)
        | Residue::Opaque(text) => Tree::String(text.value.clone()),
        Residue::List(values) => Tree::Array(values.iter().map(tree).collect::<Result<_>>()?),
        Residue::Map(members) => Tree::Object(
            members
                .iter()
                .map(|member| Ok((member.name.value.clone(), tree(&member.value)?)))
                .collect::<Result<_>>()?,
        ),
    })
}
struct Out {
    bytes: Vec<u8>,
    maximum: u64,
}
impl Out {
    fn raw(&mut self, bytes: &[u8]) -> Result<()> {
        crate::source::append(&mut self.bytes, bytes, self.maximum)
    }
    /// `json.dumps(text)` with `ensure_ascii=True`.
    fn string(&mut self, text: &str) -> Result<()> {
        let mut escaped = String::with_capacity(text.len() + 2);
        escaped.push('"');
        for c in text.chars() {
            match c {
                '"' => escaped.push_str("\\\""),
                '\\' => escaped.push_str("\\\\"),
                '\n' => escaped.push_str("\\n"),
                '\r' => escaped.push_str("\\r"),
                '\t' => escaped.push_str("\\t"),
                '\u{8}' => escaped.push_str("\\b"),
                '\u{c}' => escaped.push_str("\\f"),
                ' '..='~' | '\u{7f}' => escaped.push(c),
                c => {
                    let mut units = [0u16; 2];
                    for unit in c.encode_utf16(&mut units) {
                        escaped.push_str(&format!("\\u{unit:04x}"));
                    }
                }
            }
        }
        escaped.push('"');
        self.raw(escaped.as_bytes())
    }
    /// `json.dumps(value, sort_keys=True)`: members by key, `", "` and `": "`.
    fn value(&mut self, value: &mut Tree, depth: u64) -> Result<()> {
        if depth > 128 {
            return Err(crate::source::exceeded(
                "depth",
                "needs exchange file nesting depth",
                depth,
                128,
                regen_core::Quantity::Levels,
            ));
        }
        match value {
            Tree::Null => self.raw(b"null"),
            Tree::Boolean(flag) => self.raw(if *flag { b"true" } else { b"false" }),
            Tree::Number(lexeme) => self.raw(lexeme.as_bytes()),
            Tree::String(text) => self.string(text),
            Tree::Array(values) => {
                self.raw(b"[")?;
                for (index, value) in values.iter_mut().enumerate() {
                    if index > 0 {
                        self.raw(b", ")?;
                    }
                    self.value(value, depth + 1)?;
                }
                self.raw(b"]")
            }
            Tree::Object(members) => {
                members.sort_by(|left, right| left.0.cmp(&right.0));
                if members.windows(2).any(|pair| pair[0].0 == pair[1].0) {
                    return Err(unsupported(
                        "needs_view_shape",
                        format!(
                            "two members are named {}",
                            members
                                .windows(2)
                                .find(|pair| pair[0].0 == pair[1].0)
                                .map_or("", |pair| pair[0].0.as_str())
                        ),
                        0,
                    ));
                }
                self.raw(b"{")?;
                for (index, (key, value)) in members.iter_mut().enumerate() {
                    if index > 0 {
                        self.raw(b", ")?;
                    }
                    self.string(key)?;
                    self.raw(b": ")?;
                    self.value(value, depth + 1)?;
                }
                self.raw(b"}")
            }
        }
    }
}
/// The order of a link list (9.2.0 `need_item.py`, `_link_natural_sort_key`): digit runs by value, the text between them ignoring case, then the link as written.
fn natural(left: &str, right: &str) -> Ordering {
    fn tokens(text: &str) -> Vec<(bool, String)> {
        let mut tokens = vec![(false, String::new())];
        for c in text.chars() {
            let digit = c.is_ascii_digit();
            if tokens.last().is_some_and(|last| last.0 != digit) {
                tokens.push((digit, String::new()));
            }
            tokens
                .last_mut()
                .expect("a token")
                .1
                .push(c.to_ascii_lowercase());
        }
        // `re.split` with a captured group ends with the text after the last digit run, empty or not.
        if tokens.last().is_some_and(|last| last.0) {
            tokens.push((false, String::new()));
        }
        tokens
    }
    let (left_tokens, right_tokens) = (tokens(left), tokens(right));
    for (a, b) in left_tokens.iter().zip(&right_tokens) {
        let order = if a.0 {
            let (a, b) = (a.1.trim_start_matches('0'), b.1.trim_start_matches('0'));
            a.len().cmp(&b.len()).then_with(|| a.cmp(b))
        } else {
            a.1.cmp(&b.1)
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left_tokens
        .len()
        .cmp(&right_tokens.len())
        .then_with(|| left.cmp(right))
}
fn same_text(left: &[TextNode], right: &[TextNode]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|pair| match pair {
            (TextNode::Run(a), TextNode::Run(b)) => a.value == b.value,
            (
                TextNode::Element {
                    tag: a,
                    attributes: a_attributes,
                    children: a_children,
                    ..
                },
                TextNode::Element {
                    tag: b,
                    attributes: b_attributes,
                    children: b_children,
                    ..
                },
            ) => {
                a.value == b.value
                    && a_attributes.len() == b_attributes.len()
                    && a_attributes
                        .iter()
                        .zip(b_attributes)
                        .all(|(a, b)| a.0.value == b.0.value && a.1.value == b.1.value)
                    && same_text(a_children, b_children)
            }
            _ => false,
        })
}
/// The view as a needs exchange file in the builder's spelling. `content` is the configuration its text is spelled under.
fn write(
    view: &View,
    content: &Configuration,
    many: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let shape = |message: String| unsupported("needs_view_shape", message, 0);
    // §7.4, the writer's half of the merge: where the version says its defaults are removed, a value equal to the default of its
    // field's property in the version's own schema is left out, as it was in the file that was read.
    let member = |members: &'_ [Member], name: &str| {
        members
            .iter()
            .find(|member| member.name.value == name)
            .map(|member| member.value.clone())
    };
    let mut defaults: Vec<(String, Tree)> = Vec::new();
    if let (Some(Residue::String(current)), Some(Residue::Map(versions))) = (
        member(&view.residue, "current_version"),
        member(&view.residue, "versions"),
    ) && let Some(Residue::Map(version)) = member(&versions, &current.value)
        && let (Some(Residue::Boolean(Spanned { value: true, .. })), Some(Residue::Map(schema))) = (
            member(&version, "needs_defaults_removed"),
            member(&version, "needs_schema"),
        )
        && let Some(Residue::Map(properties)) = member(&schema, "properties")
    {
        for property in &properties {
            if let Residue::Map(fields) = &property.value
                && let Some(default) = member(fields, "default")
            {
                defaults.push((property.name.value.clone(), tree(&default)?));
            }
        }
    }
    let mut needs = Vec::new();
    let mut link_types: Vec<&str> = Vec::new();
    // Keep source-local order (including the first offending span) without rescanning
    // every edge for every need. Only the references are sorted.
    let mut by_source: Vec<&Link> = view.links.iter().collect();
    by_source.sort_by_key(|link| link.source.value.as_str());
    for item in &view.items {
        crate::source::check_cancel(cancel)?;
        let identifier = item.id.value.as_str();
        let mut record = vec![("id".to_owned(), Tree::String(identifier.to_owned()))];
        record.push((
            "type".to_owned(),
            Tree::String(
                item.kind
                    .as_ref()
                    .ok_or_else(|| shape(format!("the item {identifier} has no type")))?
                    .value
                    .clone(),
            ),
        ));
        // The one value this format demands: a need without a title has the empty title, as the needs builder writes it.
        record.push((
            "title".to_owned(),
            Tree::String(match &item.title {
                None => String::new(),
                Some(Title::Plain(title)) => title.value.clone(),
                Some(Title::Marked(_)) => {
                    return Err(shape(format!("the title of {identifier} carries markup")));
                }
            }),
        ));
        // A refusal of the writer is located at the item it concerns.
        let at = item.id.span.as_ref().map_or(0, |span| span.start);
        let text = match &item.text {
            Some(text) => {
                let spelled =
                    rst::write::spell(text, content, limits, cancel).map_err(|error| {
                        if error.disposition == Disposition::Unsupported {
                            error.with_code(rst::CANONICAL_FORM).at(at)
                        } else {
                            error
                        }
                    })?;
                // The reader reads the canonical spelling back: content that would return as other text is refused, never written.
                let back = rst::read::content(
                    &spelled,
                    content,
                    spelled.len() as u64,
                    limits,
                    cancel,
                )
                .map_err(|error| {
                    if error.disposition == Disposition::InvalidInput {
                        unsupported(
                            rst::CANONICAL_FORM,
                            format!(
                                "the content of {identifier} has no spelling that reads back: {}",
                                error.message
                            ),
                            at,
                        )
                    } else {
                        error
                    }
                })?;
                if !same_text(text, &back) {
                    return Err(unsupported(
                        rst::CANONICAL_FORM,
                        format!(
                            "the content of {identifier} has no spelling that reads back as the same text"
                        ),
                        at,
                    ));
                }
                spelled
            }
            None => String::new(),
        };
        record.push(("content".to_owned(), Tree::String(text)));
        for attribute in &item.attributes {
            record.push((
                attribute.name.value.clone(),
                match &attribute.value {
                    Value::String(text)
                    | Value::Date(text)
                    | Value::Plain(text)
                    | Value::Enum(text) => Tree::String(text.value.clone()),
                    Value::Integer(lexeme) | Value::Real(lexeme) => Tree::Number(
                        python_number(&if matches!(attribute.value, Value::Real(_))
                            && !lexeme.value.contains(['.', 'e', 'E'])
                        {
                            format!("{}.0", lexeme.value)
                        } else {
                            lexeme.value.clone()
                        })
                        .ok_or_else(|| {
                            shape(format!(
                                "the number {} of {identifier} is not finite as binary64",
                                lexeme.value
                            ))
                        })?,
                    ),
                    Value::Boolean(flag) => Tree::Boolean(flag.value),
                    Value::Null(_) => Tree::Null,
                    Value::List(members) | Value::EnumSet(members) => Tree::Array(
                        members
                            .iter()
                            .map(|member| Tree::String(member.value.clone()))
                            .collect(),
                    ),
                    Value::Text(_) => {
                        return Err(shape(format!(
                            "the attribute {} of {identifier} is rich text",
                            attribute.name.value
                        )));
                    }
                },
            ));
        }
        let start = by_source.partition_point(|link| link.source.value.as_str() < identifier);
        let (_, links) = by_source.split_at(start);
        let (links, _) =
            links.split_at(links.partition_point(|link| link.source.value == identifier));
        let mut types: Vec<&str> = Vec::new();
        for link in links {
            if !types.contains(&link.kind.value.as_str()) {
                types.push(&link.kind.value);
            }
        }
        for kind in types {
            if !link_types.contains(&kind) {
                link_types.push(kind);
            }
            // `NeedLink.to_link_string`: a condition in brackets, one more than its longest run of closing brackets.
            let mut targets: Vec<(&str, String)> = links
                .iter()
                .filter(|link| link.kind.value == kind)
                .map(|link| {
                    (
                        link.target.value.as_str(),
                        match &link.condition {
                            Some(condition) => {
                                let depth = condition
                                    .value
                                    .split(|c| c != ']')
                                    .map(str::len)
                                    .max()
                                    .unwrap_or(0)
                                    + 1;
                                format!(
                                    "{}{}{}{}",
                                    link.target.value,
                                    "[".repeat(depth),
                                    condition.value,
                                    "]".repeat(depth)
                                )
                            }
                            None => link.target.value.clone(),
                        },
                    )
                })
                .collect();
            // The builder folds case with Unicode tables (`str.casefold`); ReGen carries none, so it orders ASCII targets only.
            if targets.len() > 1 && targets.iter().any(|(_, written)| !written.is_ascii()) {
                return Err(unsupported(
                    LINK_ORDER,
                    format!(
                        "the {kind} links of {identifier} hold a non-ASCII character: their order in the exchange file needs Unicode case folding"
                    ),
                    links
                        .iter()
                        .find(|link| link.kind.value == kind)
                        .and_then(|link| link.target.span.as_ref())
                        .map_or(at, |span| span.start),
                ));
            }
            targets
                .sort_by(|left, right| natural(left.0, right.0).then_with(|| left.1.cmp(&right.1)));
            record.push((
                kind.to_owned(),
                Tree::Array(
                    targets
                        .into_iter()
                        .map(|(_, written)| Tree::String(written))
                        .collect(),
                ),
            ));
        }
        for member in &item.residue {
            record.push((member.name.value.clone(), tree(&member.value)?));
        }
        record.retain(|(name, value)| {
            !defaults
                .iter()
                .any(|(field, default)| field == name && same_tree(value, default))
        });
        needs.push((identifier.to_owned(), Tree::Object(record)));
    }
    let amount = needs.len();
    let mut envelope: Vec<(String, Tree)> = view
        .residue
        .iter()
        .map(|member| Ok((member.name.value.clone(), tree(&member.value)?)))
        .collect::<Result<_>>()?;
    if envelope.is_empty() {
        // No envelope to carry: the least that reads back. The version is named as Sphinx-Needs names that of a project without a version (§4.2).
        let mut version = vec![("needs_amount".to_owned(), Tree::Number(amount.to_string()))];
        if !link_types.is_empty() {
            let property = |_: &&str| {
                Tree::Object(vec![
                    ("default".to_owned(), Tree::Array(Vec::new())),
                    ("field_type".to_owned(), Tree::String("links".to_owned())),
                    (
                        "items".to_owned(),
                        Tree::Object(vec![("type".to_owned(), Tree::String("string".to_owned()))]),
                    ),
                    ("type".to_owned(), Tree::String("array".to_owned())),
                ])
            };
            // A record states no empty link list, so the version says that defaults are left out (§7.4): the schema restores them.
            version.push(("needs_defaults_removed".to_owned(), Tree::Boolean(true)));
            version.push((
                "needs_schema".to_owned(),
                Tree::Object(vec![
                    (
                        "$schema".to_owned(),
                        Tree::String("http://json-schema.org/draft-07/schema#".to_owned()),
                    ),
                    (
                        "properties".to_owned(),
                        Tree::Object(
                            link_types
                                .iter()
                                .map(|kind| ((*kind).to_owned(), property(kind)))
                                .collect(),
                        ),
                    ),
                ]),
            ));
        }
        envelope = vec![
            ("current_version".to_owned(), Tree::String(String::new())),
            (
                "versions".to_owned(),
                Tree::Object(vec![(String::new(), Tree::Object(version))]),
            ),
        ];
    }
    let current = envelope
        .iter()
        .find_map(|(key, value)| match value {
            Tree::String(name) if key == "current_version" => Some(name.clone()),
            _ => None,
        })
        .ok_or_else(|| shape("the envelope names no current_version".to_owned()))?;
    let Some(Tree::Object(versions)) = envelope
        .iter_mut()
        .find(|(key, _)| key == "versions")
        .map(|(_, value)| value)
    else {
        return Err(shape("the envelope holds no versions".to_owned()));
    };
    if versions.len() > 1 && !many {
        return Err(unsupported(
            VERSIONS,
            "the file holds more than one version; the profile writes one",
            0,
        ));
    }
    let Some(Tree::Object(version)) = versions
        .iter_mut()
        .find(|(key, _)| *key == current)
        .map(|(_, value)| value)
    else {
        return Err(shape(
            "current_version names no version of the envelope".to_owned(),
        ));
    };
    if version.iter().any(|(key, _)| key == "needs") {
        return Err(shape(
            "the view was read from another version than current_version names".to_owned(),
        ));
    }
    version.push(("needs".to_owned(), Tree::Object(needs)));
    let mut out = Out {
        bytes: Vec::new(),
        maximum: limits.output_bytes,
    };
    out.value(&mut Tree::Object(envelope), 0)?;
    Ok(out.bytes)
}
/// `rst-needs-to-needs-json`: the needs an RST file states, as the exchange file. Sections, nesting and what stands
/// outside needs do not go into the file (`outline-loss`, `format-residue-loss`): a need nested in another is a record of
/// its own, and the content of the other is the text around it. What a build would compute from refuses.
pub fn from_rst_needs(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let loss = Loss::parse(context, limits, cancel)?;
    let (configuration, content) = content_configuration(context, limits, cancel)?;
    let configuration = configuration.unwrap_or_else(Configuration::none);
    if let Some(key) = configuration
        .computed
        .first()
        .filter(|_| !loss.authored_only)
    {
        return Err(unsupported(
            "rst_needs_config_computed",
            format!(
                "the configuration computes values the document does not state ({key}); select computed: authored-only to convert the authored values"
            ),
            0,
        ));
    }
    let reading = rst::read::read(bytes, &configuration, limits, cancel)?;
    if let Some(found) = reading
        .computed
        .iter()
        .find(|found| found.code != "rst_needs_config_computed" || !loss.authored_only)
    {
        return Err(unsupported(
            found.code,
            format!(
                "{}: a build would compute other needs or values than the file states",
                found.what
            ),
            found.offset,
        ));
    }
    let mut view = reading.view;
    if context.loss.is_some()
        && !loss.residue
        && let Some(document) = view.documents.iter().find(|document| {
            document.title.is_some()
                || document.outline.iter().any(|node| {
                    !matches!(node.content, Content::Item(_)) || !node.outline.is_empty()
                })
        })
    {
        // Located at the section title, or at the first need that is nested in another.
        let nested = document.outline.iter().find_map(|node| {
            node.outline.iter().find_map(|child| match &child.content {
                Content::Item(identifier) => identifier.span.as_ref(),
                _ => None,
            })
        });
        return Err(unsupported(
            RESIDUE_REFUSED,
            "the loss selection refuses residue, and the file holds sections, nesting or text outside needs that the exchange file has no place for",
            document
                .title
                .as_ref()
                .and_then(|title| title.span.as_ref())
                .or(nested)
                .map_or(0, |span| span.start),
        ));
    }
    // What does not go into the file is stated to the run. A statement covers a value and everything below it; one without a rule
    // is attributed to the one excluding row of each unit's kind, so a member's name and its value, which share a pointer, each
    // take their own row. The place of a nested need, a text node inside a need, is stated with the row that excludes it.
    if !view.documents.is_empty() {
        context.exclude("/documents", loss::OUTLINE);
    }
    for (ordinal, document) in view.documents.iter().enumerate() {
        outside(
            &document.outline,
            &format!("/documents/{ordinal}/outline"),
            context,
        );
    }
    view.documents.clear();
    let place = excluding(
        &RST_NEEDS_TO_NEEDS_JSON,
        &["rst", "text-node"],
        "outside needs or a need's place",
    );
    for item in &mut view.items {
        for attribute in &mut item.attributes {
            // A date is a string in the exchange file (`rst/date` to `needs/string`).
            if let Value::Date(text) = &attribute.value {
                attribute.value = Value::String(text.clone());
            }
        }
        // The place of a nested need ends with the outline (`outline-loss`): the nested need is a record of its own, the content is the text around it.
        if let Some(text) = &mut item.text {
            let at = format!("/items/{}/text", loss::token(&item.id.value));
            for (ordinal, node) in text.iter().enumerate() {
                if matches!(node, TextNode::Element { tag, .. } if tag.value == "need") {
                    context.exclude_by(&format!("{at}/{ordinal}"), loss::OUTLINE, place);
                }
            }
            text.retain(
                |node| !matches!(node, TextNode::Element { tag, .. } if tag.value == "need"),
            );
            // A text that held only places ends with them.
            if text.is_empty() {
                item.text = None;
                context.exclude_by(&at, loss::OUTLINE, place);
            }
        }
    }
    write(&view, &content, false, limits, cancel)
}
/// `needs-json-to-rst-needs`: the records of an exchange file as need directives in file order (a content that holds a need
/// directive, as a build writes for a nested need, is refused), under the supplied
/// configuration. Back links, computed fields and the envelope do not go into RST (`needs-computed-fields`).
pub fn to_rst_needs(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    const CODES: &[(&str, &str)] = &[
        (rst::TYPE, "needs_json_rst_type"),
        (rst::FIELD, "needs_json_rst_field"),
        (rst::LINK_TYPE, "needs_json_rst_link_type"),
        (rst::ID, "needs_json_rst_id"),
        (rst::TEXT, "needs_json_rst_value"),
        (rst::VALUE, "needs_json_rst_value"),
        (rst::SHAPE, "needs_json_rst_value"),
        (rst::PLACEMENT, "needs_json_rst_value"),
        (rst::NULL, "needs_json_rst_value"),
    ];
    let loss = Loss::parse(context, limits, cancel)?;
    let configuration = rst::configuration(context, limits, cancel)?;
    let mut view = read(bytes, context, limits, cancel)?;
    if context.loss.is_some()
        && !loss.residue
        && let Some(member) = view
            .items
            .iter()
            .flat_map(|item| item.residue.first())
            .next()
    {
        return Err(unsupported(
            RESIDUE_REFUSED,
            format!(
                "the loss selection refuses residue, and the file holds {}, which reStructuredText has no place for",
                member.name.value
            ),
            member.name.span.as_ref().map_or(0, |span| span.start),
        ));
    }
    // What does not go into RST is stated to the run, each statement without a rule where a member's name and its value take their
    // own rows: the envelope, the fields a build computes, a null value. The empty title written for none, name and value, by its row.
    if !view.residue.is_empty() {
        context.exclude("/needs", loss::RESIDUE);
    }
    let untitled = excluding(
        &NEEDS_JSON_TO_RST_NEEDS,
        &["needs", "title"],
        "empty title, written for none",
    );
    for item in &view.items {
        let at = format!("/items/{}", loss::token(&item.id.value));
        if !item.residue.is_empty() {
            context.exclude(&format!("{at}/needs"), loss::COMPUTED_FIELDS);
        }
        if matches!(&item.title, Some(Title::Plain(title)) if title.value.is_empty()) {
            context.exclude_by(&format!("{at}/title"), loss::NORMALIZATION, untitled);
        }
        for attribute in item
            .attributes
            .iter()
            .filter(|attribute| matches!(attribute.value, Value::Null(_)))
        {
            context.exclude(
                &format!("{at}/attributes/{}", loss::token(&attribute.name.value)),
                loss::NORMALIZATION,
            );
        }
    }
    view.residue.clear();
    // A build keeps a nested need in the content of the need that holds it, and writes it as a record as well. Written into
    // reStructuredText the content would state that need a second time: such a file is refused, the nesting is not guessed.
    for item in &view.items {
        for node in item.text.iter().flatten() {
            let TextNode::Element {
                tag, attributes, ..
            } = node
            else {
                continue;
            };
            let Some(name) = attributes
                .iter()
                .find(|(name, _)| name.value == "name")
                .map(|(_, value)| value.value.as_str())
            else {
                continue;
            };
            if tag.value == "directive" && configuration.need_type(name).is_some() {
                return Err(unsupported(
                    "needs_json_rst_value",
                    format!(
                        "the content of {} holds the need directive {name}: a need nested in another, which reStructuredText would state a second time",
                        item.id.value
                    ),
                    item.id.span.as_ref().map_or(0, |span| span.start),
                ));
            }
        }
    }
    let mut outline = Vec::new();
    for item in &mut view.items {
        item.residue.clear();
        // An empty title was written for none; a null says a field has no value: both are absent in RST.
        if matches!(&item.title, Some(Title::Plain(title)) if title.value.is_empty()) {
            item.title = None;
        }
        item.attributes
            .retain(|attribute| !matches!(attribute.value, Value::Null(_)));
        if let Some(kind) = item.kind.as_ref().and_then(|kind| {
            configuration
                .types
                .iter()
                .find(|declared| declared.directive == kind.value)
        }) {
            for attribute in &item.attributes {
                // A number field writes its value as a float in the exchange file: an integer there would not return.
                if let (Some(Declared::Field(field)), Value::Integer(lexeme)) = (
                    configuration.option(kind, &attribute.name.value),
                    &attribute.value,
                ) && field.kind == FieldKind::Number
                {
                    return Err(unsupported(
                        "needs_json_rst_value",
                        format!(
                            "the number field {} of {} holds the integer {}, which the exchange file writes as a float",
                            field.name, item.id.value, lexeme.value
                        ),
                        lexeme.span.as_ref().map_or(0, |span| span.start),
                    ));
                }
            }
        }
        outline.push(Node {
            content: Content::Item(item.id.clone()),
            outline: Vec::new(),
            residue: Vec::new(),
        });
    }
    if !outline.is_empty() {
        view.documents.push(Outline {
            id: None,
            title: None,
            kind: None,
            outline,
            residue: Vec::new(),
        });
    }
    let recode = |error: Error| match CODES
        .iter()
        .find(|(from, _)| *from == error.code)
        .filter(|_| error.disposition == Disposition::Unsupported)
    {
        Some((_, code)) => error.with_code(code),
        None => error,
    };
    rst::from_view_checked(&view, &configuration, true, limits, cancel).map_err(recode)
}
/// The `needs.json` profile.
#[derive(Debug)]
pub struct NeedsJson;
impl Format for NeedsJson {
    const NAME: &'static str = "needs-json";
    const PROFILE: Profile = Profile::NeedsJson;
    const RESIDUE: &'static str = "needs";
    const KINDS: &'static [(&'static str, &'static str)] = kinds::NEEDS_JSON;
    const VALUE_RELATION: &'static str = "needs-json-values";
    const IMPLEMENTED: bool = true;
    const VALIDITY: &'static str = "needs-json-format1: the envelope, the selected version and its records are checked, and the content of a record as reStructuredText; a carried unit inside a content is delimited and not validated. Written from reStructuredText, the file differs from a Sphinx-Needs build of the same source in two declared ways: a need nested in another is a record of its own and the content of the need that holds it is the text around it, where a build keeps the nested directive in that content too; and the options hide and collapse are written as stated, where a build leaves them out.";
    fn tables() -> &'static [&'static Adapter] {
        &[
            &NEEDS_JSON_FORMAT,
            &RST_NEEDS_TO_NEEDS_JSON,
            &NEEDS_JSON_TO_RST_NEEDS,
        ]
    }
    fn source_inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        bytes: &[u8],
        context: &Context<'_>,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        let source = match std::str::from_utf8(bytes) {
            Ok(source) => source,
            Err(error) => {
                inventory.emit(
                    Universe::LexicalTrivia,
                    Some(0..bytes.len()),
                    &["invalid-utf8", "unknown-original-interval"],
                )?;
                return Err(Error::invalid("utf8", "malformed UTF-8").at(error.valid_up_to()));
            }
        };
        crate::source::lexical(source, 0, inventory)?;
        let (limits, cancel) = (inventory.budget.limits, inventory.budget.cancel);
        // Syntax: the JSON structure of the file; the profile is checked on top of it.
        let document = Document::parse_with_cancel(bytes, limits, cancel)?;
        let mut stack = vec![document.root()];
        while let Some(node) = stack.pop() {
            crate::source::check_cancel(cancel)?;
            let role = match &node.kind {
                Kind::Object(members) => {
                    stack.extend(members.iter().rev().map(|member| &member.value));
                    "object"
                }
                Kind::Array(values) => {
                    stack.extend(values.iter().rev());
                    "array"
                }
                Kind::String(_) => "string",
                Kind::Number(_) => "number",
                Kind::Bool(_) => "boolean",
                Kind::Null => "null",
            };
            inventory.emit(Universe::Syntax, Some(node.span.clone()), &["needs", role])?;
        }
        read(bytes, context, limits, cancel).map(|_| ())
    }
    fn to_view(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<View> {
        read(bytes, context, limits, cancel)
    }
    fn from_view(
        view: &View,
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        if !view.documents.is_empty() {
            return Err(unsupported(
                "needs_view_shape",
                "the exchange file has no place for documents and their outline",
                0,
            ));
        }
        write(
            view,
            &content_configuration(context, limits, cancel)?.1,
            false,
            limits,
            cancel,
        )
    }
    fn serialize(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        write(
            &read(bytes, context, limits, cancel)?,
            &content_configuration(context, limits, cancel)?.1,
            false,
            limits,
            cancel,
        )
    }
    fn convert_into(
        mode: &str,
        source: Profile,
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Option<Result<Vec<u8>>> {
        (mode == "rst-needs-to-needs-json" && source == Profile::RstNeeds)
            .then(|| from_rst_needs(bytes, context, limits, cancel))
    }
    /// `needs-json-values`: equal views whatever the order of members, which the builder sorts (§10).
    fn compare(
        left: &[u8],
        right: &[u8],
        context: &Context<'_>,
        _: &EquivalencePolicy<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        if left == right {
            return Ok(true);
        }
        let content = content_configuration(context, limits, cancel)?.1;
        Ok(write(
            &read(left, context, limits, cancel)?,
            &content,
            true,
            limits,
            cancel,
        )? == write(
            &read(right, context, limits, cancel)?,
            &content,
            true,
            limits,
            cancel,
        )?)
    }
}
