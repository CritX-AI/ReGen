// SPDX-License-Identifier: Apache-2.0
//! reStructuredText with Sphinx-Needs (`rst-sphinx-needs92`; `rst-docutils023-blocks` is the same reader with no
//! configuration). Work package C, with `crate::needs_config`, `crate::id_pattern` and `crate::needs_json`.
//!
//! Two things are read: the block structure of reStructuredText as Docutils 0.23 defines it ([`block`],
//! [`inline`]), and need directives as Sphinx-Needs 9.2.0 defines them under a supplied configuration
//! ([`read`], [`crate::needs_config`]). Nothing is computed that the file does not state: no Python, no
//! template, no filter, no dynamic function. An include directive is carried as written and not expanded
//! ([`is_include`]; a record counts them, `unexpanded_includes`). What a build would compute from is read,
//! carried as written and reported in [`Reading::computed`]; a conversion out of RST refuses on it.
//!
//! The view of an RST file. A top-level section is a document (title, and the label before it as `id`); what
//! stands before the first section is a first document without a title. Under a document or heading the
//! outline holds, in order: an `item` for a need (its nested needs below it, and in its text a node
//! `{e: need, id}` where each stands), a `heading` for a deeper
//! section, a `body` for a run of text blocks, an `opaque` unit for a directive the profile does not
//! interpret and for a comment, target, substitution definition, footnote, citation, table, line block,
//! option list or doctest block, each as written. Inside text (a body, the content of a need, a list item) a
//! carried unit is a node `{e, raw}`, and a directive `{e: directive, name, raw}`; a directive of the
//! built-in table is `{e: directive, name, arguments, c}` with its content parsed. Titles and option values
//! are carried as written, never inline-parsed.
//!
//! Validity claimed. The block structure and the inline markup of what is parsed; a carried unit is
//! delimited, not validated. [`VALIDITY`] is the wording a record over these profiles carries.
mod block;
mod inline;
mod lines;
pub mod read;
pub(crate) mod write;
use crate::{
    Profile,
    needs_config::Configuration,
    requirements::{
        json, kinds,
        view::{Content, Context, Format, Node, TextNode, Value, View},
    },
    rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, SPELLING},
    source::{Inventory, unsupported},
};
use inline::element;
pub use read::{Computed, Reading};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{Disposition, EquivalencePolicy, Limits, UnitRef, Universe},
};
pub use write::{
    FIELD, ID, LINK_TYPE, LIST_ITEM, NULL, PLACEMENT, SHAPE, TEXT, TITLE_MISSING, TYPE, VALUE,
};

/// The validity statement a record over the RST profiles carries.
pub const VALIDITY: &str = "rst-docutils023-blocks, rst-sphinx-needs92: block structure, inline markup and need directives are checked; a carried unit (a directive outside the built-in table, a comment, target, substitution definition, footnote, citation, table, line block, option list or doctest block) is delimited and not validated.";
/// Whether a carried unit is an include directive (`.. include::`, the name in any case). The profile carries it as written
/// and does not expand it: the document is one file of several, and what the included files state is not in its view.
pub fn is_include(unit: &str) -> bool {
    unit.strip_prefix("..")
        .map(str::trim_start)
        .and_then(|rest| rest.split_once("::"))
        .is_some_and(|(name, _)| name.eq_ignore_ascii_case("include"))
}
/// A view whose canonical spelling does not read back as the same view (same-profile).
pub const CANONICAL_FORM: &str = "rst_canonical_form";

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
            $rule!("date", "string"),
            $rule!("list", "array"),
            $rule!("node-heading", "string"),
            $rule!("node-label", "string"),
            $rule!("link-condition", "string"),
            $rule!("text-attr-name", "string-key"),
            $rule!("text-attr", "string"),
            $rule!("opaque", "string"),
        ]
    };
}
macro_rules! same {
    ($kind:literal, $json:literal) => {
        Rule {
            universe: "typed_values",
            source: Some(&["rst", $kind]),
            when: "",
            effect: Effect::Mapped {
                target: &["rst", $kind],
            },
        }
    };
}
macro_rules! out {
    ($kind:literal, $json:literal) => {
        Rule {
            universe: "typed_values",
            source: Some(&["rst", $kind]),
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
            when: concat!("as rst/", $kind),
            effect: Effect::Mapped {
                target: &["rst", $kind],
            },
        }
    };
}
pub(crate) const fn refused(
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
pub(crate) const fn concat<const A: usize, const B: usize, const N: usize>(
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
        file: "crates/regen-formats/tests/rst_needs.rs",
        corpus: "examples/transformations/inputs/requirements/rst/* and one witness a rule",
    },
    HeldBy {
        test: "round_trip_laws_hold_on_the_fixtures",
        file: "crates/regen-formats/tests/rst_needs.rs",
        corpus: "examples/transformations/inputs/requirements/rst/*",
    },
];
const HELD_PLAIN: &[HeldBy] = &[HeldBy {
    test: "the_plain_profile_carries_every_directive",
    file: "crates/regen-formats/tests/rst.rs",
    corpus: "examples/transformations/inputs/requirements/rst/*.rst without a configuration",
}];
const SAME_RULES: [Rule; 42] = concat::<38, 4, 42>(
    kinds!(same),
    &[
        refused(None, "canonical form does not return", CANONICAL_FORM),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
);
const OUT_RULES: [Rule; 41] = concat::<38, 3, 41>(kinds!(out), &SPELLING);
const BACK_RULES: [Rule; 45] = concat::<38, 7, 45>(
    kinds!(back),
    &[
        refused(None, "not the profile's document shape", "json_rst_shape"),
        refused(
            None,
            "type, field or link unconfigured",
            "json_rst_configuration",
        ),
        refused(None, "text that RST cannot spell", "json_rst_text"),
        refused(Some(&["json", "null"]), "", "json_rst_null"),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
);
const OUT_TRIP: RoundTrip = RoundTrip {
    inverse: "json-to-rst-needs-checked",
    preformatted: "bytes",
    otherwise: "rst-needs-values",
    except: "",
};
const BACK_TRIP: RoundTrip = RoundTrip {
    inverse: "rst-needs-to-json-checked",
    preformatted: "bytes",
    otherwise: "json-values",
    except: "fixed members return in the profile's order",
};
/// Normalizing RST with needs as itself ([`Format::serialize`]): every value keeps its kind and address; only the spelling is rewritten.
pub const RST_NEEDS_FORMAT: Adapter = Adapter {
    id: "same-profile",
    source: Profile::RstNeeds,
    target: Profile::RstNeeds,
    rules: &SAME_RULES,
    round_trip: None,
    held_by: HELD,
};
/// `rst-needs-to-json-checked`: the view as JSON. Nothing is refused: what a build would compute from is carried as written.
pub const RST_NEEDS_TO_JSON: Adapter = Adapter {
    id: "rst-needs-to-json-checked",
    source: Profile::RstNeeds,
    target: Profile::Json,
    rules: &OUT_RULES,
    round_trip: Some(OUT_TRIP),
    held_by: HELD,
};
/// `json-to-rst-needs-checked`: the canonical RST of a view given as JSON.
pub const JSON_TO_RST_NEEDS: Adapter = Adapter {
    id: "json-to-rst-needs-checked",
    source: Profile::Json,
    target: Profile::RstNeeds,
    rules: &BACK_RULES,
    round_trip: Some(BACK_TRIP),
    held_by: HELD,
};
/// The same three tables for profile `rst`, which reads with no configuration: the kinds of items and links never occur there.
pub const RST_FORMAT: Adapter = Adapter {
    id: "same-profile",
    source: Profile::Rst,
    target: Profile::Rst,
    rules: &SAME_RULES,
    round_trip: None,
    held_by: HELD_PLAIN,
};
pub const RST_TO_JSON: Adapter = Adapter {
    id: "rst-needs-to-json-checked",
    source: Profile::Rst,
    target: Profile::Json,
    rules: &OUT_RULES,
    round_trip: Some(OUT_TRIP),
    held_by: HELD_PLAIN,
};
pub const JSON_TO_RST: Adapter = Adapter {
    id: "json-to-rst-needs-checked",
    source: Profile::Json,
    target: Profile::Rst,
    rules: &BACK_RULES,
    round_trip: Some(BACK_TRIP),
    held_by: HELD_PLAIN,
};

/// The configuration a run binds, or none: profile `rst`.
pub fn configuration(
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Configuration> {
    match context.needs_configuration {
        Some(bytes) => Configuration::parse(bytes, limits, cancel),
        None => Ok(Configuration::none()),
    }
}
/// Read an artifact with what a build would compute from. A conversion out of RST refuses where
/// [`Reading::computed`] is not empty, and on [`Configuration::computed`] unless the run selects `computed: authored-only`.
pub fn read(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Reading> {
    read::read(
        bytes,
        &configuration(context, limits, cancel)?,
        limits,
        cancel,
    )
}
/// The loss selection of a run (`regen.requirements-loss/2`), as far as this package reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Loss {
    /// `residue: exclude`.
    pub residue: bool,
    /// `computed: authored-only`.
    pub authored_only: bool,
}
impl Loss {
    pub fn parse(
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let Some(bytes) = context.loss else {
            return Ok(Self::default());
        };
        let bad = || {
            Error::invalid(
                "requirements_loss",
                "the loss selection is a regen.requirements-loss/2 document: residue exclude or refuse, text refuse or reduce, computed refuse or authored-only",
            )
        };
        let document = crate::json::Document::parse_with_cancel(bytes, limits, cancel)?;
        let root = document.root();
        root.closed(&["format", "residue", "text", "computed"])
            .map_err(|_| bad())?;
        let member = |name: &str| root.get(name).and_then(|value| value.string().ok());
        match (
            member("format"),
            member("residue"),
            member("text"),
            member("computed"),
        ) {
            (
                Some("regen.requirements-loss/2" | "regen.requirements-loss/1"),
                Some(residue @ ("exclude" | "refuse")),
                Some("refuse" | "reduce"),
                Some(computed @ ("refuse" | "authored-only")),
            ) => Ok(Self {
                residue: residue == "exclude",
                authored_only: computed == "authored-only",
            }),
            _ => Err(bad()),
        }
    }
}
/// The view as bytes that are equal for equal values: text attributes in name order, and items and links in key order where their order is not compared.
fn comparable(
    view: &View,
    ordered: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    json::write(
        &comparable_view(view, ordered),
        RstNeeds::RESIDUE,
        limits,
        cancel,
    )
}
/// Whether two views are equal as [`comparable`] compares them, with the same refusals.
fn same(
    left: &View,
    right: &View,
    ordered: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    json::same(
        || comparable_view(left, ordered),
        || comparable_view(right, ordered),
        RstNeeds::RESIDUE,
        limits,
        cancel,
    )
}
fn sort_text_attributes(view: &mut View) {
    let mut stack: Vec<&mut TextNode> = Vec::new();
    let mut outline: Vec<&mut Node> = view
        .documents
        .iter_mut()
        .flat_map(|document| document.outline.iter_mut())
        .collect();
    while let Some(node) = outline.pop() {
        if let Content::Body(text) = &mut node.content {
            stack.extend(text.iter_mut());
        }
        outline.extend(node.outline.iter_mut());
    }
    for item in &mut view.items {
        if let Some(text) = &mut item.text {
            stack.extend(text.iter_mut());
        }
        for attribute in &mut item.attributes {
            if let Value::Text(text) = &mut attribute.value {
                stack.extend(text.iter_mut());
            }
        }
    }
    while let Some(node) = stack.pop() {
        if let TextNode::Element {
            attributes,
            children,
            ..
        } = node
        {
            attributes.sort_by(|left, right| left.0.value.cmp(&right.0.value));
            stack.extend(children.iter_mut());
        }
    }
}
/// The view [`comparable`] writes.
fn comparable_view(view: &View, ordered: bool) -> View {
    let mut view = view.clone();
    sort_text_attributes(&mut view);
    if !ordered {
        // A nested need without a marker stands after its parent's text: the same view as one whose marker says so.
        let mut nested = std::collections::HashMap::<&str, Vec<&str>>::new();
        let mut outline: Vec<&Node> = view
            .documents
            .iter()
            .flat_map(|document| document.outline.iter())
            .collect();
        while let Some(node) = outline.pop() {
            if !node.outline.is_empty()
                && let Content::Item(parent) = &node.content
            {
                nested
                    .entry(&parent.value)
                    .or_default()
                    .extend(
                        node.outline
                            .iter()
                            .filter_map(|child| match &child.content {
                                Content::Item(id) => Some(id.value.as_str()),
                                _ => None,
                            }),
                    );
            }
            outline.extend(node.outline.iter().rev());
        }
        // Removing the group visits only the first item of a repeated identifier.
        for item in &mut view.items {
            let Some(children) = nested
                .remove(item.id.value.as_str())
                .filter(|ids| !ids.is_empty())
            else {
                continue;
            };
            let text = item.text.get_or_insert_with(Vec::new);
            let mut missing: std::collections::HashSet<_> = children.iter().copied().collect();
            for node in &*text {
                if let TextNode::Element {
                    tag, attributes, ..
                } = node
                    && tag.value == "need"
                {
                    for (_, id) in attributes.iter().filter(|(name, _)| name.value == "id") {
                        missing.remove(id.value.as_str());
                    }
                }
            }
            for child in children {
                if missing.remove(child) {
                    text.push(element(
                        "need",
                        vec![("id", child.to_owned())],
                        Vec::new(),
                        0..0,
                    ));
                }
            }
        }
        view.items
            .sort_by(|left, right| left.id.value.cmp(&right.id.value));
        view.links.sort_by(|left, right| {
            (&left.kind.value, &left.source.value, &left.target.value).cmp(&(
                &right.kind.value,
                &right.source.value,
                &right.target.value,
            ))
        });
    }
    view
}
/// Write a view and hold the output to it: the reader reads the canonical spelling back, and a view that
/// would return as another is refused with [`TEXT`], nothing written. `ordered` also holds the order of
/// items and links to the order of the outline.
pub fn from_view_checked(
    view: &View,
    configuration: &Configuration,
    ordered: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let bytes = write::write(view, configuration, limits, cancel)?;
    let back = match read::read(&bytes, configuration, limits, cancel) {
        Ok(reading) => reading.view,
        Err(error) if error.disposition == Disposition::InvalidInput => {
            return Err(unsupported(
                TEXT,
                format!(
                    "the view has no reStructuredText spelling that the profile reads: {} ({})",
                    error.message, error.code
                ),
                0,
            ));
        }
        Err(error) => return Err(error),
    };
    if !same(view, &back, false, limits, cancel)? {
        return Err(unsupported(
            TEXT,
            "the view has no reStructuredText spelling that reads back as the same view: it holds text, a value or a structure that reStructuredText cannot spell",
            0,
        ));
    }
    if ordered && !same(view, &back, true, limits, cancel)? {
        return Err(unsupported(
            SHAPE,
            "the items and links of the view are not in the order of the outline, which is the order reStructuredText states them in, or a nested need has no marker in its parent's text",
            0,
        ));
    }
    Ok(bytes)
}
fn recode(error: Error, codes: &[(&str, &'static str)]) -> Error {
    if error.disposition != Disposition::Unsupported {
        return error;
    }
    match codes.iter().find(|(from, _)| *from == error.code) {
        Some((_, code)) => error.with_code(code),
        None => error,
    }
}
/// The view of an artifact: the one the input check of this run read, or read now.
fn validated_view(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<View> {
    match crate::requirements::validated(Profile::RstNeeds, bytes, context, limits) {
        Some(view) => Ok(view),
        None => Ok(read(bytes, context, limits, cancel)?.view),
    }
}
/// `rst-needs-to-json-checked`, also for profile `rst`.
pub fn to_json_checked(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    json::write(
        &validated_view(bytes, context, limits, cancel)?,
        RstNeeds::RESIDUE,
        limits,
        cancel,
    )
}
/// `json-to-rst-needs-checked`. A document that is not the view, or whose spelling would read back as another
/// view, is refused; a member of another format is refused unless the loss selection excludes it.
pub fn from_json_checked(
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    const CODES: &[(&str, &str)] = &[
        (SHAPE, "json_rst_shape"),
        (PLACEMENT, "json_rst_shape"),
        (TYPE, "json_rst_configuration"),
        (FIELD, "json_rst_configuration"),
        (LINK_TYPE, "json_rst_configuration"),
        (ID, "json_rst_configuration"),
        (TITLE_MISSING, "json_rst_configuration"),
        (TEXT, "json_rst_text"),
        (LIST_ITEM, "json_rst_text"),
        (VALUE, "json_rst_text"),
        (NULL, "json_rst_null"),
    ];
    let foreign = Loss::parse(context, limits, cancel)?.residue;
    let view = json::read(
        bytes,
        RstNeeds::RESIDUE,
        "json_rst_shape",
        foreign,
        limits,
        cancel,
    )?;
    // A member that holds nothing (items, links, attributes, a text, an outline below a node) is absent in the view and would not return.
    if !foreign
        && crate::json_support::serialize(bytes, limits, cancel)?.len()
            != json::write(&view, RstNeeds::RESIDUE, limits, cancel)?.len()
    {
        return Err(unsupported(
            "json_rst_shape",
            "not the profile's document shape: a member that holds nothing is written absent",
            0,
        ));
    }
    from_view_checked(
        &view,
        &configuration(context, limits, cancel)?,
        true,
        limits,
        cancel,
    )
    .map_err(|error| recode(error, CODES))
}
/// The reStructuredText profile with a Sphinx-Needs configuration.
#[derive(Debug)]
pub struct RstNeeds;
impl Format for RstNeeds {
    const NAME: &'static str = "rst-needs";
    const PROFILE: Profile = Profile::RstNeeds;
    const RESIDUE: &'static str = "rst";
    const KINDS: &'static [(&'static str, &'static str)] = kinds::RST_NEEDS;
    const VALUE_RELATION: &'static str = "rst-needs-values";
    const IMPLEMENTED: bool = true;
    const VALIDITY: &'static str = VALIDITY;
    fn tables() -> &'static [&'static Adapter] {
        &[
            &RST_NEEDS_FORMAT,
            &RST_NEEDS_TO_JSON,
            &JSON_TO_RST_NEEDS,
            &RST_FORMAT,
            &RST_TO_JSON,
            &JSON_TO_RST,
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
        // Syntax: every marker, adornment, inline-free carrier and carried unit by what the reader took it for.
        let mut syntax = read(bytes, context, limits, cancel)?.syntax;
        syntax.sort_by_key(|(span, _)| (span.start, span.end));
        for (span, role) in syntax {
            inventory.emit(Universe::Syntax, Some(span), &["rst", role])?;
        }
        Ok(())
    }
    fn to_view(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<View> {
        validated_view(bytes, context, limits, cancel)
    }
    /// The canonical RST of a view. Items and links may stand in any order; a refusal names its class ([`TYPE`], [`FIELD`], [`TEXT`], ...), which a conversion maps to the code of its own table.
    fn from_view(
        view: &View,
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        from_view_checked(
            view,
            &configuration(context, limits, cancel)?,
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
        let configuration = configuration(context, limits, cancel)?;
        let view = match crate::requirements::validated(Profile::RstNeeds, bytes, context, limits) {
            Some(view) => view,
            None => read::read(bytes, &configuration, limits, cancel)?.view,
        };
        from_view_checked(&view, &configuration, true, limits, cancel).map_err(|error| {
            if error.disposition == Disposition::Unsupported {
                error.with_code(CANONICAL_FORM)
            } else {
                error
            }
        })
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
    fn convert_into(
        mode: &str,
        source: Profile,
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Option<Result<Vec<u8>>> {
        (mode == "needs-json-to-rst-needs" && source == Profile::NeedsJson)
            .then(|| crate::needs_json::to_rst_needs(bytes, context, limits, cancel))
    }
    /// `rst-needs-values`: equal views, member order significant, numbers and dates by lexeme, text runs after line wrapping is collapsed.
    fn compare(
        left: &[u8],
        right: &[u8],
        context: &Context<'_>,
        _: &EquivalencePolicy<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        Ok(left == right
            || comparable(
                &read(left, context, limits, cancel)?.view,
                true,
                limits,
                cancel,
            )? == comparable(
                &read(right, context, limits, cancel)?.view,
                true,
                limits,
                cancel,
            )?)
    }
}
