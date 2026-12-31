// SPDX-License-Identifier: Apache-2.0
//! SysML v2 textual notation (`sysml20-textual-requirements`): OMG SysML 2.0, Part 1 (formal/2026-03-02) with the
//! lexical structure of KerML 1.0 (formal/2026-03-01). Work package D.
//!
//! What is read. The whole lexical grammar ([`lex`]). Of the members: packages, imports, requirement, part and
//! verification definitions and usages with their documentation and literal attributes, and the relation statements
//! `satisfy`, `objective { verify }`, `#derivation connection`, `#refinement dependency` and `dependency` ([`skim`]).
//! Every other member is delimited and carried as source text.
//!
//! Validity claimed. Tokens, bracket balance and the grammar of the members read. A carried member is delimited,
//! not checked against the grammar: a weaker statement than the JSON or TOML profile makes. A record over this
//! profile says so; [`VALIDITY`] is its wording.
//!
//! The JSON serialization of the Systems Modeling API is neither read nor written here.
pub mod lex;
mod read;
#[cfg(feature = "sysml-json")]
pub(crate) use read::escaped;
mod skim;
mod write;
use crate::{
    Profile,
    requirements::{
        json, kinds,
        view::{Content, Context, Format, Node, View},
    },
    rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, SPELLING},
    source::{Inventory, unsupported},
};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{EquivalencePolicy, Limits, UnitRef, Universe},
};

/// The validity statement a record over this profile carries: what is checked, and the two limits of the reading.
/// The second limit is stated, not refused: the names a usage inherits are the closure of one release of the model
/// libraries, which this build does not carry, and a list written by hand would be neither complete nor stable.
pub const VALIDITY: &str = "sysml20-textual-requirements: tokens, bracket balance and the grammar of the members read are checked; an opaque member is delimited and not checked against the SysML grammar. References are resolved lexically, without the members a definition or usage inherits from the model libraries: a name that equals an inherited library feature (for example self, subj, start, done) is read as the file's own element.";
/// The refusal a conversion out of SysML answers for an opaque unit that may own or relate requirements.
pub const OPAQUE_REQUIREMENT: &str = "sysml_opaque_requirement";

macro_rules! kinds {
    ($rule:ident) => {
        &[
            Rule {
                universe: "typed_values",
                source: Some(&[]),
                when: "",
                effect: Effect::Mapped { target: &[] },
            },
            $rule!("root", "object"),
            $rule!("member", "string-key"),
            $rule!("items", "object"),
            $rule!("item-id", "string-key"),
            $rule!("item", "object"),
            $rule!("type-ref", "string"),
            $rule!("title", "string"),
            $rule!("attributes", "object"),
            $rule!("attribute-name", "string-key"),
            $rule!("string", "string"),
            $rule!("integer", "number"),
            $rule!("real", "number"),
            $rule!("boolean", "boolean"),
            $rule!("link-map", "object"),
            $rule!("link-type", "string-key"),
            $rule!("link-source", "string-key"),
            $rule!("link-target", "string-key"),
            $rule!("link", "object"),
            $rule!("documents", "array"),
            $rule!("doc", "object"),
            $rule!("doc-id", "string"),
            $rule!("outline", "array"),
            $rule!("node", "object"),
            $rule!("node-item", "string"),
            $rule!("text", "array"),
            $rule!("text-run", "string"),
            $rule!("text-node", "object"),
            $rule!("text-tag", "string"),
            $rule!("text-children", "array"),
            $rule!("node-heading", "string"),
            $rule!("opaque", "string"),
            $rule!("meta", "object"),
            $rule!("meta-list", "array"),
            $rule!("meta-key", "string-key"),
            $rule!("meta-string", "string"),
            $rule!("meta-boolean", "boolean"),
        ]
    };
}
macro_rules! same {
    ("item-id", $json:literal) => {
        Rule {
            universe: "typed_values",
            source: Some(&["sysml", "item-id"]),
            when: "short if unique, else qualified",
            effect: Effect::Mapped {
                target: &["sysml", "item-id"],
            },
        }
    };
    ($kind:literal, $json:literal) => {
        Rule {
            universe: "typed_values",
            source: Some(&["sysml", $kind]),
            when: "",
            effect: Effect::Mapped {
                target: &["sysml", $kind],
            },
        }
    };
}
macro_rules! out {
    ($kind:literal, $json:literal) => {
        Rule {
            universe: "typed_values",
            source: Some(&["sysml", $kind]),
            when: "",
            effect: Effect::Mapped {
                target: &["json", $json],
            },
        }
    };
}
macro_rules! back {
    ($kind:literal, $json:literal) => {
        Rule {
            universe: "typed_values",
            source: Some(&["json", $json]),
            when: concat!("as sysml/", $kind),
            effect: Effect::Mapped {
                target: &["sysml", $kind],
            },
        }
    };
}
const fn refused(
    source: Option<&'static [&'static str]>,
    when: &'static str,
    code: &'static str,
) -> Rule {
    Rule {
        universe: "typed_values",
        source,
        when,
        effect: Effect::Refused { code },
    }
}
const fn concat<const A: usize, const B: usize, const N: usize>(
    left: &[Rule; A],
    right: &[Rule; B],
) -> [Rule; N] {
    let mut all = [SPELLING[0]; N];
    let mut at = 0;
    while at < A {
        all[at] = left[at];
        at += 1;
    }
    while at < N {
        all[at] = right[at - A];
        at += 1;
    }
    all
}
const HELD: &[HeldBy] = &[
    HeldBy {
        test: "tables_agree_with_the_conversions",
        file: "crates/regen-formats/tests/sysml.rs",
        corpus: "examples/transformations/inputs/requirements/sysml/* and one witness a rule",
    },
    HeldBy {
        test: "round_trip_laws_hold_on_the_fixtures",
        file: "crates/regen-formats/tests/sysml.rs",
        corpus: "examples/transformations/inputs/requirements/sysml/*",
    },
];
/// Normalizing SysML as SysML: every value keeps its kind and address; spelling, notes and the place of a relation statement are rewritten.
pub const SYSML_FORMAT: Adapter = Adapter {
    id: "same-profile",
    source: Profile::Sysml,
    target: Profile::Sysml,
    rules: &concat::<37, 3, 40>(kinds!(same), &SPELLING),
    round_trip: None,
    held_by: HELD,
};
/// `sysml-to-json-checked`: the view as JSON. Nothing is refused: opaque units and unresolved statements are carried.
pub const SYSML_TO_JSON: Adapter = Adapter {
    id: "sysml-to-json-checked",
    source: Profile::Sysml,
    target: Profile::Json,
    rules: &concat::<37, 3, 40>(kinds!(out), &SPELLING),
    round_trip: Some(RoundTrip {
        inverse: "json-to-sysml-checked",
        preformatted: "bytes",
        otherwise: "sysml-values",
        except: "",
    }),
    held_by: HELD,
};
/// `json-to-sysml-checked`: the notation of a view given as JSON.
pub const JSON_TO_SYSML: Adapter = Adapter {
    id: "json-to-sysml-checked",
    source: Profile::Json,
    target: Profile::Sysml,
    rules: &concat::<37, 8, 45>(
        kinds!(back),
        &[
            refused(None, "not the profile's document shape", "json_sysml_shape"),
            refused(None, "name that SysML cannot spell", "json_sysml_name"),
            refused(None, "opaque member that does not lex", "json_sysml_opaque"),
            refused(None, "text that holds */", "req_sysml_text_comment_end"),
            refused(Some(&["json", "null"]), "", "json_sysml_null"),
            SPELLING[0],
            SPELLING[1],
            SPELLING[2],
        ],
    ),
    round_trip: Some(RoundTrip {
        inverse: "sysml-to-json-checked",
        preformatted: "bytes",
        otherwise: "json-values",
        except: "fixed members return in the profile's order",
    }),
    held_by: HELD,
};

/// Whether the unit selected by a loss resource excludes the members of other formats (`regen.requirements-loss/2`, `residue`).
fn excludes_foreign(
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    let Some(bytes) = context.loss else {
        return Ok(false);
    };
    let document = crate::json::Document::parse_with_cancel(bytes, limits, cancel)?;
    let bad = || {
        Error::invalid(
            "requirements_loss",
            "the loss selection is a regen.requirements-loss/2 document that states residue as exclude or refuse",
        )
    };
    match (
        document
            .root()
            .get("format")
            .and_then(|format| format.string().ok()),
        document
            .root()
            .get("residue")
            .and_then(|residue| residue.string().ok()),
    ) {
        (Some("regen.requirements-loss/2" | "regen.requirements-loss/1"), Some("exclude")) => {
            Ok(true)
        }
        (Some("regen.requirements-loss/2" | "regen.requirements-loss/1"), Some("refuse")) => {
            Ok(false)
        }
        _ => Err(bad()),
    }
}
/// The opaque units of a view that may own or relate requirements, in document order: what a conversion out of
/// SysML refuses with [`OPAQUE_REQUIREMENT`] (design 4.4).
pub fn opaque_requirements(view: &View) -> Vec<&crate::requirements::view::Spanned<String>> {
    let (mut found, mut stack): (Vec<_>, Vec<&Node>) = (
        Vec::new(),
        view.documents
            .iter()
            .rev()
            .flat_map(|document| document.outline.iter().rev())
            .collect(),
    );
    while let Some(node) = stack.pop() {
        if let Content::Opaque(unit) = &node.content
            && read::hides_requirement(&unit.value)
        {
            found.push(unit);
        }
        stack.extend(node.outline.iter().rev());
    }
    found
}
/// The SysML v2 profile.
#[derive(Debug)]
pub struct Sysml;
impl Format for Sysml {
    const NAME: &'static str = "sysml";
    const PROFILE: Profile = Profile::Sysml;
    const RESIDUE: &'static str = "sysml";
    const KINDS: &'static [(&'static str, &'static str)] = kinds::SYSML;
    const VALUE_RELATION: &'static str = "sysml-values";
    const IMPLEMENTED: bool = true;
    const VALIDITY: &'static str = VALIDITY;
    fn tables() -> &'static [&'static Adapter] {
        &[&SYSML_FORMAT, &SYSML_TO_JSON, &JSON_TO_SYSML]
    }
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
        // Syntax: every token and note by its lexical class, then every delimited member by what the reader took it for.
        let mut notes = Vec::new();
        let lexed = lex::lex(bytes, limits, cancel, |span, trivia| {
            if trivia != lex::Trivia::Space {
                notes.push(span);
            }
            Ok(())
        })?;
        let mut note = notes.into_iter().peekable();
        for token in &lexed.tokens {
            while let Some(span) = note.next_if(|span| span.start < token.start as usize) {
                inventory.emit(Universe::Syntax, Some(span), &["sysml", "note"])?;
            }
            let role = match token.kind {
                lex::Kind::Name | lex::Kind::Quoted => "name",
                lex::Kind::Keyword => "keyword",
                lex::Kind::Decimal | lex::Kind::Exponential => "number",
                lex::Kind::String => "string",
                lex::Kind::Comment => "comment",
                lex::Kind::Symbol => "symbol",
            };
            inventory.emit(
                Universe::Syntax,
                Some(token.start as usize..token.end as usize),
                &["sysml", role],
            )?;
        }
        for span in note {
            inventory.emit(Universe::Syntax, Some(span), &["sysml", "note"])?;
        }
        let mut members = Vec::new();
        read::view_with(&lexed, limits, cancel, Some(&mut members))?;
        for (span, role, _) in members {
            inventory.emit(Universe::Syntax, Some(span), &["sysml", "member", role])?;
        }
        Ok(())
    }
    fn to_view(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<View> {
        if let Some(view) = crate::requirements::validated(Profile::Sysml, bytes, context, limits) {
            return Ok(view);
        }
        read::view(
            &lex::lex(bytes, limits, cancel, |_, _| Ok(()))?,
            limits,
            cancel,
        )
    }
    fn from_view(
        view: &View,
        _: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        write::write(view, write::Route::View, limits, cancel)
    }
    fn serialize(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        write::write(
            &Self::to_view(bytes, context, limits, cancel)?,
            write::Route::Same,
            limits,
            cancel,
        )
    }
    /// `json-to-sysml-checked`. A document that is not the view, or whose notation would read back as another view,
    /// is refused; a member of another format is refused unless the loss selection excludes it.
    fn from_json(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let foreign = excludes_foreign(context, limits, cancel)?;
        let view = json::read(
            bytes,
            Self::RESIDUE,
            "json_sysml_shape",
            foreign,
            limits,
            cancel,
        )?;
        if let Some(span) = write::null(&view) {
            return Err(unsupported(
                "json_sysml_null",
                "the notation has no null: a member that has no value is absent",
                span.start,
            ));
        }
        // An empty container (items, links, attributes, a nested outline, the sysml member) is absent in the view and
        // would not return: the profile's document shape writes no empty member.
        if !foreign
            && crate::json_support::serialize(bytes, limits, cancel)?.len()
                != write::values(&view, limits, cancel)?.len()
        {
            return Err(unsupported(
                "json_sysml_shape",
                "not the profile's document shape: a member that holds nothing is written absent",
                0,
            ));
        }
        write::write(&view, write::Route::Json, limits, cancel)
    }
    /// `sysml-values`: two files are equal when their views are, in order; spelling, notes and the place of a relation statement are not compared.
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
        Ok(write::values(
            &Self::to_view(left, context, limits, cancel)?,
            limits,
            cancel,
        )? == write::values(
            &Self::to_view(right, context, limits, cancel)?,
            limits,
            cancel,
        )?)
    }
}
