// SPDX-License-Identifier: Apache-2.0
//! ReqIF 1.2 (`reqif12-xsd20110401-utf8`): one XML 1.0 document in UTF-8 whose root is `REQ-IF` in the
//! namespace `http://www.omg.org/spec/ReqIF/20110401/reqif.xsd`, read into the requirements view and
//! written from it.
//!
//! Grounds: OMG *Requirements Interchange Format (ReqIF)* 1.2, formal/2016-07-01; `reqif.xsd`
//! (dtc/11-04-05) and its XHTML driver (dtc/11-04-06); the prostep ivip *ReqIF Implementation
//! Guideline* 1.10 (non-normative), cited as "guide".
//!
//! | Module | Does |
//! | --- | --- |
//! | [`crate::xml`] | Well-formedness and namespaces, with no DTD, no entity expansion and no fetch |
//! | `schema` | The named complex types of the schema as a table; an element, attribute or value the schema does not allow |
//! | `xhtml` | The XHTML of an attribute value: the elements and content models of the driver's modules, the profile's attributes |
//! | `read` | Identifiers and references; the keys of the view, a name or an identifier; the view |
//! | `write` | The view held to all of the above, then the canonical spelling |
//!
//! The profile implements the exchange document of clauses 9 to 11 and no exchange protocol (clause 8),
//! so it claims the profile and not compliance with clause 2.
//!
//! Evidence boundary. A file this module wrote is read back by this module's reader: that the two
//! agree shows nothing about a file of another tool, and nothing here validates against the schema with
//! an independent engine.
use crate::requirements::{
    self, kinds,
    tree::Tree,
    view::{Context, Format, Member, Residue, TextNode, Title, Value, View},
};
use crate::rules::{Adapter, Effect, HeldBy, RoundTrip, Rule};
use crate::source::{Inventory, unsupported};
use crate::{Profile, json, xml};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{EquivalencePolicy, EquivalencePolicyTrivia, Limits, UnitRef, Universe},
};

mod read;
pub mod schema;
mod write;
mod xhtml;

/// The bindings the canonical spelling makes at the root, which an opaque unit therefore need not repeat.
pub(crate) const ASSUMED: [(&str, &str); 2] = [
    ("", schema::REQIF_NAMESPACE),
    ("xhtml", schema::XHTML_NAMESPACE),
];

/// The two attributes the view reads apart from the others (guide 2.4): the long names of the
/// attribute definitions that hold a requirement's text and its short text. A mapping resource
/// (`regen.requirements-mapping/1`: `reqif.text_attribute`, `reqif.title_attribute`) names others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub text: String,
    pub title: String,
}
impl Options {
    fn of(context: &Context<'_>, limits: &Limits) -> Result<Self> {
        let mut options = Self {
            text: "ReqIF.Text".to_owned(),
            title: "ReqIF.Name".to_owned(),
        };
        let Some(bytes) = context.mapping else {
            return Ok(options);
        };
        let document = json::Document::parse(bytes, limits)?;
        let root = document.root();
        // Another mapping (the records mapping) is not this format's resource.
        if !root.get("format").is_some_and(|format| {
            format
                .string()
                .is_ok_and(|format| format == "regen.requirements-mapping/1")
        }) {
            return Ok(options);
        }
        if root.get("identity").is_some_and(|identity| {
            identity
                .string()
                .is_ok_and(|identity| identity == "foreign-id")
        }) {
            return Err(unsupported(
                "requirements_mapping",
                "identity foreign-id is not implemented: an item is keyed by its IDENTIFIER",
                0,
            ));
        }
        if let Some(reqif) = root.get("reqif") {
            for (member, option) in [
                ("text_attribute", &mut options.text),
                ("title_attribute", &mut options.title),
            ] {
                if let Some(name) = reqif.get(member) {
                    *option = name.string()?.to_owned();
                }
            }
        }
        Ok(options)
    }
}
/// Whether the run selects `residue: exclude` (`regen.requirements-loss/1`), under which a member of another format is dropped.
fn excludes_foreign(context: &Context<'_>, limits: &Limits) -> Result<bool> {
    let Some(bytes) = context.loss else {
        return Ok(false);
    };
    let document = json::Document::parse(bytes, limits)?;
    Ok(document
        .root()
        .get("residue")
        .is_some_and(|residue| residue.string().is_ok_and(|residue| residue == "exclude")))
}

const fn held(test: &'static str, corpus: &'static str) -> HeldBy {
    HeldBy {
        test,
        file: "crates/regen-formats/tests/reqif.rs",
        corpus,
    }
}
const CORPUS: &str = "examples/transformations/inputs/requirements/reqif/* and lock.reqif";
/// Formatting ReqIF as ReqIF ([`Format::serialize`]): every value keeps its kind and address; only the spelling is rewritten.
pub const REQIF_FORMAT: Adapter = Adapter {
    id: "same-profile",
    source: Profile::Reqif,
    target: Profile::Reqif,
    rules: &[
        Rule {
            universe: "typed_values",
            source: Some(&[]),
            when: "",
            effect: Effect::Mapped { target: &[] },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "root"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "root"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "member"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "member"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "items"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "items"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "item-id"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "item-id"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "item"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "item"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "type-ref"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "type-ref"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "title"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "title"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "attributes"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "attributes"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "attribute-name"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "attribute-name"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "string"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "integer"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "integer"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "real"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "real"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "boolean"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "boolean"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "link-map"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "link-map"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "link-type"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "link-type"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "link-source"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "link-source"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "link-target"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "link-target"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "link"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "link"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "documents"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "documents"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "doc"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "doc"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "doc-id"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "doc-id"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "outline"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "outline"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "node"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "node"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "node-item"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "node-item"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "text"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-run"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "text-run"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-node"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "text-node"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-tag"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "text-tag"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-children"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "text-children"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "plain"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "plain"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "date"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "date"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "enum"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "enum"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "enum-set"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "enum-set"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-attr-name"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "text-attr-name"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-attr"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "text-attr"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "meta"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta-list"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "meta-list"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta-key"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "meta-key"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "id"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "id"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "time"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "time"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta-string"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "meta-string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta-number"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "meta-number"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta-boolean"]),
            when: "",
            effect: Effect::Mapped {
                target: &["reqif", "meta-boolean"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "opaque"]),
            when: "tool extension or untyped value",
            effect: Effect::Mapped {
                target: &["reqif", "opaque"],
            },
        },
        crate::rules::SPELLING[0],
        crate::rules::SPELLING[1],
        crate::rules::SPELLING[2],
    ],
    round_trip: None,
    held_by: &[held("tables_are_held_to_the_conversions", CORPUS)],
};
/// The general rules of [`to_json_checked`], as data: the frozen table `contracts/requirements/rules/reqif-to-json-checked.rules.json`.
pub const REQIF_TO_JSON: Adapter = Adapter {
    id: "reqif-to-json-checked",
    source: Profile::Reqif,
    target: Profile::Json,
    rules: &[
        Rule {
            universe: "typed_values",
            source: Some(&[]),
            when: "",
            effect: Effect::Mapped { target: &[] },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "root"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "object"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "member"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string-key"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "items"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "object"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "item-id"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string-key"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "item"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "object"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "type-ref"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "title"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "attributes"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "object"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "attribute-name"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string-key"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "string"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "integer"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "number"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "real"]),
            when: "finite",
            effect: Effect::Mapped {
                target: &["json", "number"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "boolean"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "boolean"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "link-map"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "object"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "link-type"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string-key"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "link-source"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string-key"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "link-target"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string-key"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "link"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "object"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "documents"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "array"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "doc"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "object"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "doc-id"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "outline"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "array"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "node"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "object"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "node-item"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "array"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-run"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-node"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "object"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-tag"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-children"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "array"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "plain"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "date"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "enum"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "enum-set"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "array"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-attr-name"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string-key"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "text-attr"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "object"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta-list"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "array"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta-key"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string-key"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "id"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "time"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta-string"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta-number"]),
            when: "finite",
            effect: Effect::Mapped {
                target: &["json", "number"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "meta-boolean"]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", "boolean"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["reqif", "opaque"]),
            when: "tool extension or untyped value",
            effect: Effect::Mapped {
                target: &["json", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: None,
            when: "real that is INF, -INF or NaN",
            effect: Effect::Refused {
                code: "reqif_json_nonfinite",
            },
        },
        Rule {
            universe: "syntax",
            source: None,
            when: "",
            effect: Effect::Excluded,
        },
        Rule {
            universe: "lexical_trivia",
            source: None,
            when: "",
            effect: Effect::Excluded,
        },
        Rule {
            universe: "source_bytes",
            source: None,
            when: "",
            effect: Effect::Excluded,
        },
    ],
    round_trip: Some(RoundTrip {
        inverse: "json-to-reqif-checked",
        preformatted: "bytes",
        otherwise: "reqif-values",
        except: "",
    }),
    held_by: &[
        held("tables_are_held_to_the_conversions", CORPUS),
        held("round_trip_relations_hold_as_declared", CORPUS),
    ],
};
/// The general rules of [`from_json_checked`], as data: the frozen table `contracts/requirements/rules/json-to-reqif-checked.rules.json`.
pub const JSON_TO_REQIF: Adapter = Adapter {
    id: "json-to-reqif-checked",
    source: Profile::Json,
    target: Profile::Reqif,
    rules: &[
        Rule {
            universe: "typed_values",
            source: Some(&[]),
            when: "",
            effect: Effect::Mapped { target: &[] },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "object"]),
            when: "as reqif/root",
            effect: Effect::Mapped {
                target: &["reqif", "root"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string-key"]),
            when: "as reqif/member",
            effect: Effect::Mapped {
                target: &["reqif", "member"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "object"]),
            when: "as reqif/items",
            effect: Effect::Mapped {
                target: &["reqif", "items"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string-key"]),
            when: "as reqif/item-id",
            effect: Effect::Mapped {
                target: &["reqif", "item-id"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "object"]),
            when: "as reqif/item",
            effect: Effect::Mapped {
                target: &["reqif", "item"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/type-ref",
            effect: Effect::Mapped {
                target: &["reqif", "type-ref"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/title",
            effect: Effect::Mapped {
                target: &["reqif", "title"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "object"]),
            when: "as reqif/attributes",
            effect: Effect::Mapped {
                target: &["reqif", "attributes"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string-key"]),
            when: "as reqif/attribute-name",
            effect: Effect::Mapped {
                target: &["reqif", "attribute-name"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/string",
            effect: Effect::Mapped {
                target: &["reqif", "string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "number"]),
            when: "as reqif/integer",
            effect: Effect::Mapped {
                target: &["reqif", "integer"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "number"]),
            when: "as reqif/real",
            effect: Effect::Mapped {
                target: &["reqif", "real"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "boolean"]),
            when: "as reqif/boolean",
            effect: Effect::Mapped {
                target: &["reqif", "boolean"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "object"]),
            when: "as reqif/link-map",
            effect: Effect::Mapped {
                target: &["reqif", "link-map"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string-key"]),
            when: "as reqif/link-type",
            effect: Effect::Mapped {
                target: &["reqif", "link-type"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string-key"]),
            when: "as reqif/link-source",
            effect: Effect::Mapped {
                target: &["reqif", "link-source"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string-key"]),
            when: "as reqif/link-target",
            effect: Effect::Mapped {
                target: &["reqif", "link-target"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "object"]),
            when: "as reqif/link",
            effect: Effect::Mapped {
                target: &["reqif", "link"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "array"]),
            when: "as reqif/documents",
            effect: Effect::Mapped {
                target: &["reqif", "documents"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "object"]),
            when: "as reqif/doc",
            effect: Effect::Mapped {
                target: &["reqif", "doc"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/doc-id",
            effect: Effect::Mapped {
                target: &["reqif", "doc-id"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "array"]),
            when: "as reqif/outline",
            effect: Effect::Mapped {
                target: &["reqif", "outline"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "object"]),
            when: "as reqif/node",
            effect: Effect::Mapped {
                target: &["reqif", "node"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/node-item",
            effect: Effect::Mapped {
                target: &["reqif", "node-item"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "array"]),
            when: "as reqif/text",
            effect: Effect::Mapped {
                target: &["reqif", "text"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/text-run",
            effect: Effect::Mapped {
                target: &["reqif", "text-run"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "object"]),
            when: "as reqif/text-node",
            effect: Effect::Mapped {
                target: &["reqif", "text-node"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/text-tag",
            effect: Effect::Mapped {
                target: &["reqif", "text-tag"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "array"]),
            when: "as reqif/text-children",
            effect: Effect::Mapped {
                target: &["reqif", "text-children"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/plain",
            effect: Effect::Mapped {
                target: &["reqif", "plain"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/date",
            effect: Effect::Mapped {
                target: &["reqif", "date"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/enum",
            effect: Effect::Mapped {
                target: &["reqif", "enum"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "array"]),
            when: "as reqif/enum-set",
            effect: Effect::Mapped {
                target: &["reqif", "enum-set"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string-key"]),
            when: "as reqif/text-attr-name",
            effect: Effect::Mapped {
                target: &["reqif", "text-attr-name"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/text-attr",
            effect: Effect::Mapped {
                target: &["reqif", "text-attr"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "object"]),
            when: "as reqif/meta",
            effect: Effect::Mapped {
                target: &["reqif", "meta"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "array"]),
            when: "as reqif/meta-list",
            effect: Effect::Mapped {
                target: &["reqif", "meta-list"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string-key"]),
            when: "as reqif/meta-key",
            effect: Effect::Mapped {
                target: &["reqif", "meta-key"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/id",
            effect: Effect::Mapped {
                target: &["reqif", "id"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/time",
            effect: Effect::Mapped {
                target: &["reqif", "time"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/meta-string",
            effect: Effect::Mapped {
                target: &["reqif", "meta-string"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "number"]),
            when: "as reqif/meta-number",
            effect: Effect::Mapped {
                target: &["reqif", "meta-number"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "boolean"]),
            when: "as reqif/meta-boolean",
            effect: Effect::Mapped {
                target: &["reqif", "meta-boolean"],
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "string"]),
            when: "as reqif/opaque",
            effect: Effect::Mapped {
                target: &["reqif", "opaque"],
            },
        },
        Rule {
            universe: "typed_values",
            source: None,
            when: "not the profile's document shape",
            effect: Effect::Refused {
                code: "json_reqif_shape",
            },
        },
        Rule {
            universe: "typed_values",
            source: None,
            when: "value not of its datatype",
            effect: Effect::Refused {
                code: "json_reqif_value",
            },
        },
        Rule {
            universe: "typed_values",
            source: None,
            when: "identifier repeated or no NCName",
            effect: Effect::Refused {
                code: "json_reqif_identifier",
            },
        },
        Rule {
            universe: "typed_values",
            source: None,
            when: "reference without its element",
            effect: Effect::Refused {
                code: "json_reqif_reference",
            },
        },
        Rule {
            universe: "typed_values",
            source: Some(&["json", "null"]),
            when: "",
            effect: Effect::Refused {
                code: "json_reqif_null",
            },
        },
        Rule {
            universe: "syntax",
            source: None,
            when: "",
            effect: Effect::Excluded,
        },
        Rule {
            universe: "lexical_trivia",
            source: None,
            when: "",
            effect: Effect::Excluded,
        },
        Rule {
            universe: "source_bytes",
            source: None,
            when: "",
            effect: Effect::Excluded,
        },
    ],
    round_trip: Some(RoundTrip {
        inverse: "reqif-to-json-checked",
        preformatted: "bytes",
        otherwise: "json-values",
        except: "fixed members return in the profile's order",
    }),
    held_by: &[
        held(
            "tables_are_held_to_the_conversions",
            "every JSON the forward conversion wrote from the corpus, and one witness a refusal",
        ),
        held("round_trip_relations_hold_as_declared", CORPUS),
    ],
};

fn read(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<View> {
    let options = Options::of(context, limits)?;
    if let Some(view) = requirements::validated(Profile::Reqif, bytes, context, limits) {
        return Ok(view);
    }
    // The elements are charged as the document grows. The view's budget starts from the bytes and the document it is
    // read from, and is charged for each item, link and document as it is read.
    let document = xml::Document::parse(bytes, limits, cancel)?;
    let budget = crate::source::Budget::new(
        limits,
        cancel,
        (bytes.len() as u64).saturating_add(document_storage(&document)),
    )?;
    read::view(&document, &options, limits.memory_bytes / 4, budget, cancel)
}
/// The bytes a parsed document holds beside the text it borrows: its elements, their attributes, declarations and
/// children, and the text and attribute values it decoded.
fn document_storage(document: &xml::Document<'_>) -> u64 {
    let mut bytes = 0usize;
    for index in 0..document.elements() {
        let element = document.element(index);
        bytes += size_of::<xml::Element<'_>>()
            + element.attributes.capacity() * size_of::<xml::Attribute<'_>>()
            + element.declarations.capacity() * size_of::<(&str, xml::Namespace)>()
            + element.children.capacity() * size_of::<xml::Child>();
        for attribute in &element.attributes {
            if let std::borrow::Cow::Owned(value) = &attribute.value {
                bytes += value.capacity();
            }
        }
        for child in &element.children {
            if let xml::Child::Text(text) = child {
                bytes += size_of::<xml::Text<'_>>();
                if let std::borrow::Cow::Owned(value) = &document.text(*text).value {
                    bytes += value.capacity();
                }
            }
        }
    }
    bytes as u64
}
/// How many `LOCAL-REF`s of a ReqIF document name an element the document does not hold: a fragment of a tool's
/// model, which the profile reads and a record says it read (the caveat `unresolved_references`).
pub fn unresolved_references(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<usize> {
    let document = xml::Document::parse(bytes, limits, cancel)?;
    read::unresolved_references(
        &document,
        &Options::of(&Context::default(), limits)?,
        cancel,
    )
}
/// The first number of the view that JSON has no number for: `INF`, `-INF` or `NaN`, as a real value or a bound.
fn nonfinite(view: &View) -> Option<&crate::requirements::view::Spanned<String>> {
    fn residue(members: &[Member]) -> Option<&crate::requirements::view::Spanned<String>> {
        members.iter().find_map(|member| one(&member.value))
    }
    fn one(value: &Residue) -> Option<&crate::requirements::view::Spanned<String>> {
        match value {
            Residue::Number(lexeme) if !schema::lexical::finite(&lexeme.value) => Some(lexeme),
            Residue::Map(members) => residue(members),
            Residue::List(values) => values.iter().find_map(one),
            _ => None,
        }
    }
    fn outline(
        nodes: &[crate::requirements::view::Node],
    ) -> Option<&crate::requirements::view::Spanned<String>> {
        nodes
            .iter()
            .find_map(|node| residue(&node.residue).or_else(|| outline(&node.outline)))
    }
    residue(&view.residue)
        .or_else(|| {
            view.items.iter().find_map(|item| {
                item.attributes
                    .iter()
                    .find_map(|attribute| match &attribute.value {
                        Value::Real(lexeme) if !schema::lexical::finite(&lexeme.value) => {
                            Some(lexeme)
                        }
                        _ => None,
                    })
                    .or_else(|| residue(&item.residue))
            })
        })
        .or_else(|| view.links.iter().find_map(|link| residue(&link.residue)))
        .or_else(|| {
            view.documents.iter().find_map(|document| {
                residue(&document.residue).or_else(|| outline(&document.outline))
            })
        })
}
/// `reqif-to-json-checked`: the view of a ReqIF document as JSON. Everything is carried; a real that is
/// `INF`, `-INF` or `NaN` is refused (`reqif_json_nonfinite`), as `toml_json_nonfinite` is. A date is
/// written as its lexeme in a string: the definitions in the same document say which strings are dates.
pub fn to_json_checked(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let view = read(bytes, context, limits, cancel)?;
    if let Some(lexeme) = nonfinite(&view) {
        return Err(unsupported(
            "reqif_json_nonfinite",
            format!("JSON has no number for {}", lexeme.value),
            lexeme.span.as_ref().map_or(0, |span| span.start),
        ));
    }
    requirements::json::write(&view, Reqif::RESIDUE, limits, cancel)
}
/// Two JSON documents with equal values, the order of an object's members aside.
fn same_json(left: &json::Node<'_>, right: &json::Node<'_>) -> bool {
    use json::Kind;
    match (&left.kind, &right.kind) {
        (Kind::Null, Kind::Null) => true,
        (Kind::Bool(left), Kind::Bool(right)) => left == right,
        (Kind::Number(left), Kind::Number(right)) => left == right,
        (Kind::String(left), Kind::String(right)) => left == right,
        (Kind::Array(left), Kind::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| same_json(left, right))
        }
        (Kind::Object(left), Kind::Object(right)) => {
            // Member names are unique in the JSON profile: sorted by name, the two lists pair off.
            let sorted = |members: &'_ [json::Member<'_>]| {
                let mut order: Vec<usize> = (0..members.len()).collect();
                order.sort_by(|a, b| members[*a].key.cmp(&members[*b].key));
                order
            };
            left.len() == right.len()
                && sorted(left).into_iter().zip(sorted(right)).all(|(a, b)| {
                    left[a].key == right[b].key && same_json(&left[a].value, &right[b].value)
                })
        }
        _ => false,
    }
}
/// State every member of another format that the conversion drops, at its address in the view, under `format-residue-loss`.
fn state_foreign(root: &json::Node<'_>, context: &Context<'_>) {
    fn members<'n, 'a>(node: &'n json::Node<'a>) -> &'n [json::Member<'a>] {
        match &node.kind {
            json::Kind::Object(members) => members,
            _ => &[],
        }
    }
    fn escaped(key: &str) -> String {
        key.replace('~', "~0").replace('/', "~1")
    }
    fn own(node: &json::Node<'_>, at: &str, context: &Context<'_>) {
        for member in members(node).iter().filter(|member| {
            member.key != Reqif::RESIDUE
                && requirements::json::OWN_MEMBERS.contains(&member.key.as_ref())
        }) {
            context.exclude(&format!("{at}/{}", member.key), "format-residue-loss");
        }
    }
    fn outline(node: &json::Node<'_>, at: &str, context: &Context<'_>, depth: u64) {
        let json::Kind::Array(nodes) = &node.kind else {
            return;
        };
        for (ordinal, node) in nodes.iter().enumerate().filter(|_| depth <= xml::MAX_DEPTH) {
            let at = format!("{at}/{ordinal}");
            own(node, &at, context);
            if let Some(inner) = node.get("outline") {
                outline(inner, &format!("{at}/outline"), context, depth + 1);
            }
        }
    }
    own(root, "", context);
    for item in root.get("items").map(members).unwrap_or_default() {
        own(
            &item.value,
            &format!("/items/{}", escaped(&item.key)),
            context,
        );
    }
    for kind in root.get("links").map(members).unwrap_or_default() {
        for source in members(&kind.value) {
            for target in members(&source.value) {
                own(
                    &target.value,
                    &format!(
                        "/links/{}/{}/{}",
                        escaped(&kind.key),
                        escaped(&source.key),
                        escaped(&target.key)
                    ),
                    context,
                );
            }
        }
    }
    if let Some(json::Kind::Array(documents)) =
        root.get("documents").map(|documents| &documents.kind)
    {
        for (ordinal, document) in documents.iter().enumerate() {
            let at = format!("/documents/{ordinal}");
            own(document, &at, context);
            if let Some(inner) = document.get("outline") {
                outline(inner, &format!("{at}/outline"), context, 0);
            }
        }
    }
}
/// `json-to-reqif-checked`: the ReqIF document of a view given as JSON. The JSON holds the profile's
/// residue (header, definitions, identifiers of relations and hierarchy nodes); a view without it is
/// refused (`json_reqif_shape`), since this conversion derives nothing. A member of another format is
/// refused too, unless the run selects `residue: exclude` (policy `format-residue-loss`).
///
/// The declared relation is held here and not assumed: the written document is read back, and a JSON
/// that would not return with equal values (an empty member, a text spelled another way than the
/// profile writes it) is refused with `json_reqif_shape`. With `residue: exclude` the dropped members
/// cannot return, and the check is not made.
pub fn from_json_checked(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let foreign = excludes_foreign(context, limits)?;
    if foreign {
        state_foreign(
            json::Document::parse_with_cancel(bytes, limits, cancel)?.root(),
            context,
        );
    }
    // The document is valid JSON; that it is no view is this conversion's refusal (the shared reader answers it so), as a root that is no object is `json_toml_root`.
    let view = requirements::json::read(
        bytes,
        Reqif::RESIDUE,
        write::JSON.shape,
        foreign,
        limits,
        cancel,
    )?;
    let output = write::document(
        &view,
        &Options::of(context, limits)?,
        &write::JSON,
        limits,
        cancel,
    )?;
    if !foreign {
        let shape = |message: String| unsupported(write::JSON.shape, message, 0);
        let back = to_json_checked(&output, context, limits, cancel).map_err(|error| {
            if matches!(error.code, "limit_exceeded" | "cancelled") {
                error
            } else {
                shape(format!(
                    "the view is not one the profile reads back ({}: {})",
                    error.code, error.message
                ))
            }
        })?;
        let (given, returned) = (
            json::Document::parse_with_cancel(bytes, limits, cancel)?,
            json::Document::parse_with_cancel(&back, limits, cancel)?,
        );
        if !same_json(given.root(), returned.root()) {
            return Err(shape("the view holds a member, an empty container or a spelling the profile does not write: it would not return with equal values".to_owned()));
        }
    }
    Ok(output)
}

/// XML white space collapsed: each run of it is one space.
fn collapsed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\r' | '\n') {
            space = true;
            continue;
        }
        if std::mem::take(&mut space) {
            out.push(' ');
        }
        out.push(c);
    }
    if space {
        out.push(' ');
    }
    out
}
fn collapse(nodes: &mut [TextNode], preformatted: bool) {
    for node in nodes {
        match node {
            TextNode::Run(run) => {
                if !preformatted {
                    run.value = collapsed(&run.value);
                }
            }
            TextNode::Element { tag, children, .. } => {
                collapse(children, preformatted || tag.value == "pre")
            }
        }
    }
}
/// The value relation `reqif-values` on a view: XHTML runs with their white space collapsed outside
/// `pre`, in the title, the text and the attributes of an item. The residue is compared as it stands.
fn normalized(mut view: View, options: &Options) -> View {
    // A title is XHTML where the item's type defines it so; a string title is compared exactly.
    fn find<'m>(members: &'m [Member], name: &str) -> Option<&'m [Member]> {
        members
            .iter()
            .find(|member| member.name.value == name)
            .and_then(|member| match &member.value {
                Residue::Map(members) => Some(members.as_slice()),
                _ => None,
            })
    }
    let marked = |kind: Option<&str>| -> bool {
        let definition = kind.and_then(|kind| {
            find(&view.residue, "types")
                .and_then(|types| find(types, "spec-object"))
                .and_then(|types| find(types, kind))
                .and_then(|own| find(own, "attributes"))
                .and_then(|attributes| find(attributes, &options.title))
        });
        definition.is_some_and(|definition| {
            definition.iter().any(|member| {
                member.name.value == "kind"
                    && matches!(&member.value, Residue::String(kind) if kind.value == "xhtml")
            })
        })
    };
    let titles: Vec<bool> = view
        .items
        .iter()
        .map(|item| marked(item.kind.as_ref().map(|kind| kind.value.as_str())))
        .collect();
    for (item, marked) in view.items.iter_mut().zip(titles) {
        match &mut item.title {
            Some(Title::Marked(text)) => collapse(text, false),
            Some(Title::Plain(run)) if marked => run.value = collapsed(&run.value),
            _ => {}
        }
        if let Some(text) = &mut item.text {
            collapse(text, false);
        }
        for attribute in &mut item.attributes {
            match &mut attribute.value {
                Value::Text(text) => collapse(text, false),
                Value::Plain(run) => run.value = collapsed(&run.value),
                _ => {}
            }
        }
    }
    view
}

/// A typed value of a tree with its depth: depth, place, kind, text and boolean.
type Ordered<'t> = (
    usize,
    &'t requirements::tree::At,
    &'static str,
    Option<&'t str>,
    Option<bool>,
);
/// The typed values of a tree in the order of the tree, each with its depth: a parent, then its children as they
/// were added. The nodes of a tree stand in the order they were found, which for links is the document's and not the
/// tree's, so two equal trees need not list their nodes alike.
fn ordered(tree: &Tree) -> Vec<Ordered<'_>> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); tree.nodes.len()];
    let mut roots = Vec::new();
    for (index, node) in tree.nodes.iter().enumerate() {
        match node.parent {
            Some(parent) => children[parent].push(index),
            None => roots.push(index),
        }
    }
    let (mut found, mut pending): (Vec<_>, Vec<(usize, usize)>) = (
        Vec::with_capacity(tree.nodes.len()),
        roots.into_iter().rev().map(|root| (root, 0)).collect(),
    );
    while let Some((index, depth)) = pending.pop() {
        let node = &tree.nodes[index];
        found.push((
            depth,
            &node.at,
            node.kind,
            node.text.as_deref(),
            node.boolean,
        ));
        pending.extend(
            children[index]
                .iter()
                .rev()
                .map(|child| (*child, depth + 1)),
        );
    }
    found
}

/// The ReqIF profile.
pub struct Reqif;
impl Format for Reqif {
    const NAME: &'static str = "reqif";
    const PROFILE: Profile = Profile::Reqif;
    const RESIDUE: &'static str = "reqif";
    const KINDS: &'static [(&'static str, &'static str)] = kinds::REQIF;
    const VALUE_RELATION: &'static str = "reqif-values";
    const VALIDITY: &'static str = "A ReqIF document is held to the XML subset of the profile, to every element, attribute and simple type of reqif.xsd, to the XHTML modules of its driver for attribute values, and to the profile's own rules for identifiers and references: an identifier is given once in the document, and a reference names an element of the kind it asks for. What the schema cannot state is carried and not checked: a spec type, an attribute definition or an enumeration value without a LONG-NAME of its own is keyed by its identifier, a value may lie outside the bounds of its datatype, and a single-valued enumeration may hold several values. The content of a tool extension is carried as one opaque unit: it is well-formed, namespace-well-formed and of other namespaces, and is held to no schema, although the ReqIF schema validates it laxly where a declaration is known. A URI is a string and is not checked, and the names in an XHTML headers attribute are not resolved.";
    const IMPLEMENTED: bool = true;
    fn tables() -> &'static [&'static Adapter] {
        &[&REQIF_FORMAT, &REQIF_TO_JSON, &JSON_TO_REQIF]
    }
    /// The lexical leaves of the text and one syntax unit a token of the XML reader. Input that is not
    /// well-formed keeps the units read before the refusal.
    fn source_inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        bytes: &[u8],
        _: &Context<'_>,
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
        let mut tokens = xml::Tokenizer::new(bytes, limits, cancel)?;
        while let Some(token) = tokens.next()? {
            let role = match &token {
                xml::Token::Declaration { .. } => "declaration",
                xml::Token::Start { empty: true, .. } => "empty-element-tag",
                xml::Token::Start { .. } => "start-tag",
                xml::Token::End { .. } => "end-tag",
                xml::Token::Text { .. } => "text",
                xml::Token::CData { .. } => "cdata-section",
                xml::Token::Comment { .. } => "comment",
                xml::Token::Instruction { .. } => "processing-instruction",
                xml::Token::Space { .. } => "space",
            };
            inventory.emit(Universe::Syntax, Some(token.span()), &["xml", role])?;
            if let xml::Token::Start { attributes, .. } = &token {
                for attribute in attributes {
                    inventory.emit(
                        Universe::Syntax,
                        Some(attribute.at..attribute.span.end + 1),
                        &["xml", "attribute"],
                    )?;
                }
            }
        }
        Ok(())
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
        write::document(
            view,
            &Options::of(context, limits)?,
            &write::VIEW,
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
        Self::from_view(
            &read(bytes, context, limits, cancel)?,
            context,
            limits,
            cancel,
        )
    }
    fn to_json(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        to_json_checked(bytes, context, limits, cancel)
    }
    fn from_json(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        from_json_checked(bytes, context, limits, cancel)
    }
    /// `reqif-values`: the trees of the two views are equal, member order significant, numbers and dates
    /// by lexeme, XHTML runs after the white space rule of [`normalized`]. Spelling is not compared,
    /// unless the policy holds trivia significant.
    fn compare(
        left: &[u8],
        right: &[u8],
        context: &Context<'_>,
        policy: &EquivalencePolicy<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        crate::json_support::validate_policy(policy)?;
        let options = Options::of(context, limits)?;
        let tree = |bytes: &[u8]| {
            Tree::of(
                &normalized(read(bytes, context, limits, cancel)?, &options),
                Self::KINDS,
                limits.units,
            )
        };
        let (left_tree, right_tree) = (tree(left)?, tree(right)?);
        if policy.trivia == EquivalencePolicyTrivia::Significant && left != right {
            return Ok(false);
        }
        Ok(ordered(&left_tree) == ordered(&right_tree))
    }
}
