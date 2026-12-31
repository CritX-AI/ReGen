// SPDX-License-Identifier: Apache-2.0
//! Writing: a view in the profile's canonical spelling, a pure function of the view.
//!
//! Everything is validated before the first byte: names, texts, values, placement and every reference.
//! A reference is spelled only where the reader's own scope rules resolve it to the intended item
//! (`read::Scope::resolve` on the namespaces the output will have). After writing, the reader reads
//! the output and the result is held to the view: an output that would read differently is refused.
//!
//! Canonical spelling. Four spaces a level, one member a line, names always quoted. A body holds, in
//! this order: `doc`, attributes, `satisfy` statements, the `objective`, then nested items and opaque
//! units in their order. A part holds its `satisfy` statements when all of them resolve from inside it;
//! any other relation stands after the last document, at the root, with references qualified from a
//! top-level package. Several paragraphs of documentation are written one a line behind ` * `, with a
//! line that holds only ` *` between two: paragraphs are split at blank lines when read back, and the
//! star keeps a paragraph that begins with `*` intact (KerML 8.2.3.3.2, note 1).
use super::lex::{self, quote};
use super::read::{DERIVATION_IMPORT, Decl, LINK_TYPES, REFINEMENT_IMPORT, Scope, escaped};
use super::skim::{self, Class, Ctx, ItemKind};
use crate::requirements::json::json_number;
use crate::requirements::view::*;
use crate::source::{append, check_cancel, unsupported};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::collections::BTreeMap;
use std::ops::Range;

/// Who asks: decides the refusal codes and how strictly the output is held to the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// A view another conversion built: `req_sysml_*` codes; item and link order are the output's.
    View,
    /// `json-to-sysml-checked`: the four codes of its table; the output reads back as the same JSON.
    Json,
    /// Same-profile normalization of a file this reader read.
    Same,
}
#[derive(Clone, Copy)]
enum What {
    Shape,
    Name,
    Opaque,
    Null,
    CommentEnd,
    List,
    Undeclared,
    VerifySource,
    Placement,
    Type,
    LinkType,
}
type Span = Option<Range<usize>>;
const RESIDUE_ORDER: [&str; 9] = [
    "root",
    "key",
    "short_name",
    "visibility",
    "abstract",
    "specialization",
    "attribute_types",
    "imports",
    "same_connection",
];

fn code(route: Route, what: What) -> &'static str {
    match (route, what) {
        (_, What::CommentEnd) => "req_sysml_text_comment_end",
        (Route::Json, What::Name) => "json_sysml_name",
        (Route::Json, What::Opaque) => "json_sysml_opaque",
        (Route::Json, What::Null) => "json_sysml_null",
        (Route::Json, _) => "json_sysml_shape",
        (_, What::Name) => "req_sysml_name",
        (_, What::List) => "req_sysml_list",
        (_, What::Undeclared) => "req_sysml_reference_undeclared",
        (_, What::VerifySource) => "req_sysml_verify_source",
        (_, What::Placement) => "req_sysml_item_placement",
        (_, What::Type) => "req_sysml_type",
        (_, What::LinkType) => "req_sysml_link_type",
        (_, What::Shape | What::Opaque | What::Null) => "req_sysml_view",
    }
}
#[derive(Default)]
struct Own<'v> {
    root: bool,
    qualified_key: bool,
    short_name: Option<&'v Spanned<String>>,
    visibility: Option<&'v str>,
    is_abstract: bool,
    specialization: Option<&'v str>,
    types: Vec<(&'v str, &'v str)>,
    imports: Vec<&'v str>,
    same_connection: bool,
}
struct Placed {
    kind: ItemKind,
    space: usize,
    owner: usize,
    /// The name a reference uses for the item: its short name, else its name.
    segment: String,
    /// The segments from a top-level package; `None` where an owner has no name.
    path: Option<Vec<String>>,
}
struct Writer<'v> {
    view: &'v View,
    route: Route,
    limits: &'v Limits,
    cancel: &'v dyn Cancellation,
    scope: Scope,
    index: BTreeMap<&'v str, usize>,
    placed: Vec<Option<Placed>>,
    /// The objective namespace of a verification case that verifies something.
    objective: Vec<Option<usize>>,
    /// The sources of the `verifies` links.
    verifying: std::collections::BTreeSet<&'v str>,
    /// The statements written inside an item's body.
    hosted: Vec<Vec<String>>,
    out: Vec<u8>,
}
impl<'v> Writer<'v> {
    fn refuse(&self, what: What, message: impl Into<String>, span: &Span) -> Error {
        unsupported(
            code(self.route, what),
            message,
            span.as_ref().map_or(0, |span| span.start),
        )
    }
    fn name(&self, name: &Spanned<String>) -> Result<String> {
        quote(&name.value, '\'').ok_or_else(|| self.refuse(What::Name, format!("the notation cannot spell the name {:?}: it holds a character that is not printable and has no escape sequence", name.value), &name.span))
    }
    /// The notation of residue or of an opaque unit: it must tokenize with balanced brackets.
    fn notation(&self, text: &'v Spanned<String>) -> Result<lex::Lexed<'v>> {
        let lexed = lex::lex(text.value.as_bytes(), self.limits, self.cancel, |_, _| {
            Ok(())
        })
        .map_err(|error| {
            self.refuse(
                What::Opaque,
                format!(
                    "carried notation does not tokenize ({}): {}",
                    error.code, error.message
                ),
                &text.span,
            )
        })?;
        if lexed.tokens.is_empty() {
            return Err(self.refuse(What::Opaque, "carried notation holds no token", &text.span));
        }
        Ok(lexed)
    }
    fn own(&self, members: &'v [Member], allowed: &[&str]) -> Result<Own<'v>> {
        let mut own = Own::default();
        for member in members {
            let key = member.name.value.as_str();
            let bad = |what: &str| {
                self.refuse(
                    What::Shape,
                    format!("the sysml member {key} {what}"),
                    &member.name.span,
                )
            };
            if !allowed.contains(&key) {
                return Err(bad("does not belong here"));
            }
            let flag = |value: &Residue| match value {
                Residue::Boolean(value) if value.value => Ok(true),
                _ => Err(bad("is true where it is stated")),
            };
            let string = |value: &'v Residue| match value {
                Residue::String(value) => Ok(value),
                _ => Err(bad("is a string")),
            };
            match key {
                "root" => own.root = flag(&member.value)?,
                "abstract" => own.is_abstract = flag(&member.value)?,
                "same_connection" => own.same_connection = flag(&member.value)?,
                "key" => {
                    if string(&member.value)?.value != "qualified-name" {
                        return Err(bad("is qualified-name where it is stated"));
                    }
                    own.qualified_key = true;
                }
                "short_name" => own.short_name = Some(string(&member.value)?),
                "visibility" => {
                    let value = string(&member.value)?;
                    if !matches!(value.value.as_str(), "public" | "private" | "protected") {
                        return Err(bad("is public, private or protected"));
                    }
                    own.visibility = Some(&value.value);
                }
                "specialization" => {
                    let value = string(&member.value)?;
                    self.notation(value)?;
                    own.specialization = Some(&value.value);
                }
                "imports" => {
                    let Residue::List(values) = &member.value else {
                        return Err(bad("is a list of imports"));
                    };
                    if values.is_empty() {
                        return Err(bad("holds an import where it is stated"));
                    }
                    for value in values {
                        let value = string(value)?;
                        self.notation(value)?;
                        own.imports.push(&value.value);
                    }
                }
                _ => {
                    let Residue::Map(types) = &member.value else {
                        return Err(bad("maps attribute names to their declared types"));
                    };
                    if types.is_empty() {
                        return Err(bad("holds a type where it is stated"));
                    }
                    for declared in types {
                        let value = string(&declared.value)?;
                        self.notation(value)?;
                        own.types.push((&declared.name.value, &value.value));
                    }
                }
            }
        }
        Ok(own)
    }
    /// What an opaque unit does to lookups through its namespace, as the reader will see it.
    fn blocks(&self, text: &'v Spanned<String>, ctx: Ctx, verifies: bool) -> Result<bool> {
        let lexed = self.notation(text)?;
        let (mut at, mut blocked) = (0, false);
        while at < lexed.tokens.len() {
            let (end, class) =
                skim::member(&lexed, at, lexed.tokens.len(), ctx).map_err(|error| {
                    self.refuse(
                        What::Opaque,
                        format!(
                            "an opaque unit is not one delimited member: {}",
                            error.message
                        ),
                        &text.span,
                    )
                })?;
            blocked |= match class {
                Class::Opaque { blocking } => blocking,
                Class::Satisfy { by: None, .. } => !matches!(ctx, Ctx::Item(kind) if kind.part()),
                Class::Objective { .. } => verifies,
                Class::Import
                | Class::Package { .. }
                | Class::Item { .. }
                | Class::Attribute { .. } => true,
                _ => false,
            };
            at = end;
        }
        Ok(blocked)
    }
    fn qualify(owner: Option<&str>, name: Option<&str>) -> Option<String> {
        match (owner, name.and_then(escaped)) {
            (Some(""), Some(name)) => Some(name),
            (Some(owner), Some(name)) => Some(format!("{owner}::{name}")),
            _ => None,
        }
    }
    /// Declare the members of one body in the scope the output will have.
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: recursive outline walk; the arguments are the scope state of one level"
    )]
    fn declare(
        &mut self,
        nodes: &'v [Node],
        space: usize,
        ctx: Ctx,
        qualified: Option<&str>,
        path: Option<&[String]>,
        verifies: bool,
        depth: u64,
    ) -> Result<()> {
        if depth > self.limits.depth {
            return Err(crate::source::exceeded(
                "depth",
                "SysML outline depth",
                depth,
                self.limits.depth,
                regen_core::Quantity::Levels,
            ));
        }
        for node in nodes {
            check_cancel(self.cancel)?;
            match &node.content {
                Content::Item(id) => {
                    let Some(&ordinal) = self.index.get(id.value.as_str()) else {
                        return Err(self.refuse(
                            What::Placement,
                            format!(
                                "an outline places {:?}, which is no item of the view",
                                id.value
                            ),
                            &id.span,
                        ));
                    };
                    if self.placed[ordinal].is_some() {
                        return Err(self.refuse(
                            What::Placement,
                            format!("the item {:?} is placed twice", id.value),
                            &id.span,
                        ));
                    }
                    if !node.residue.is_empty() {
                        return Err(self.refuse(
                            What::Shape,
                            "a placed item holds no sysml member of its own",
                            &id.span,
                        ));
                    }
                    let item = &self.view.items[ordinal];
                    let kind = item.kind.as_ref().and_then(|kind| ItemKind::of(&kind.value)).ok_or_else(|| self.refuse(What::Type, format!("the item {:?} needs one of the types requirement, requirement def, part, part def, verification, verification def", item.id.value), &item.kind.as_ref().map_or(item.id.span.clone(), |kind| kind.span.clone())))?;
                    let own = self.own(
                        &item.residue,
                        &[
                            "key",
                            "short_name",
                            "visibility",
                            "abstract",
                            "specialization",
                            "attribute_types",
                        ],
                    )?;
                    let title = match &item.title {
                        None => None,
                        Some(Title::Plain(title)) => Some(title),
                        Some(Title::Marked(_)) => {
                            return Err(self.refuse(
                                What::Shape,
                                "a title is a name, not a text",
                                &item.id.span,
                            ));
                        }
                    };
                    self.name(&item.id)?;
                    if let Some(title) = title {
                        self.name(title)?;
                    }
                    let name = title.map(|title| title.value.as_str());
                    // The key is the short name, or the qualified name of an item that has none or shares it with another item.
                    if let Some(short) = own.short_name {
                        if !own.qualified_key {
                            return Err(self.refuse(
                                What::Shape,
                                "short_name belongs to an item that is keyed by its qualified name",
                                &short.span,
                            ));
                        }
                        self.name(short)?;
                    }
                    let short = if own.qualified_key {
                        own.short_name.map(|short| short.value.as_str())
                    } else {
                        Some(item.id.value.as_str())
                    };
                    let own_qualified = Self::qualify(qualified, name.or(short));
                    if item.id.value.is_empty()
                        || (own.qualified_key
                            && own_qualified.as_deref() != Some(item.id.value.as_str()))
                    {
                        return Err(self.refuse(What::Shape, format!("the key {:?} is not the qualified name of the item where it is placed", item.id.value), &item.id.span));
                    }
                    let segment = short.or(name).unwrap_or_default().to_owned();
                    let own_path = path.map(|path| {
                        path.iter()
                            .cloned()
                            .chain(std::iter::once(segment.clone()))
                            .collect::<Vec<_>>()
                    });
                    let inner = self.scope.open(Some(space), true);
                    self.scope.spaces[inner].blocked = own.specialization.is_some();
                    self.scope.declare(
                        space,
                        Decl {
                            short: short.map(str::to_owned),
                            name: name.map(str::to_owned),
                            private: own
                                .visibility
                                .is_some_and(|visibility| visibility != "public"),
                            item: Some(ordinal),
                            space: Some(inner),
                        },
                    );
                    let mut stated = std::collections::HashSet::new();
                    for attribute in &item.attributes {
                        self.name(&attribute.name)?;
                        if !stated.insert(attribute.name.value.as_str()) {
                            return Err(self.refuse(
                                What::Shape,
                                format!("the attribute {:?} is stated twice", attribute.name.value),
                                &attribute.name.span,
                            ));
                        }
                        self.scope.declare(
                            inner,
                            Decl {
                                short: None,
                                name: Some(attribute.name.value.clone()),
                                private: false,
                                item: None,
                                space: None,
                            },
                        );
                    }
                    if let Some((name, _)) = own.types.iter().find(|(name, _)| {
                        item.attributes
                            .iter()
                            .all(|attribute| attribute.name.value != *name)
                    }) {
                        return Err(self.refuse(
                            What::Shape,
                            format!(
                                "a type is declared for {name:?}, which is no attribute of the item"
                            ),
                            &item.id.span,
                        ));
                    }
                    let hosts =
                        kind.verification() && self.verifying.contains(item.id.value.as_str());
                    if hosts {
                        self.objective[ordinal] = Some(self.scope.open(Some(inner), true));
                    }
                    self.placed[ordinal] = Some(Placed {
                        kind,
                        space: inner,
                        owner: space,
                        segment,
                        path: own_path.clone(),
                    });
                    self.declare(
                        &node.outline,
                        inner,
                        Ctx::Item(kind),
                        own_qualified.as_deref(),
                        own_path.as_deref(),
                        hosts,
                        depth + 1,
                    )?;
                }
                Content::Heading { text, label } => {
                    if ctx != Ctx::Package || label.is_some() {
                        return Err(self.refuse(
                            What::Shape,
                            "a heading is a package inside a package and has no label",
                            &text.span,
                        ));
                    }
                    let own = self.own(&node.residue, &["short_name", "visibility", "imports"])?;
                    self.name(text)?;
                    if let Some(short) = own.short_name {
                        self.name(short)?;
                    }
                    let inner = self.scope.open(Some(space), false);
                    self.scope.spaces[inner].blocked = !own.imports.is_empty();
                    self.scope.declare(
                        space,
                        Decl {
                            short: own.short_name.map(|short| short.value.clone()),
                            name: Some(text.value.clone()),
                            private: own
                                .visibility
                                .is_some_and(|visibility| visibility != "public"),
                            item: None,
                            space: Some(inner),
                        },
                    );
                    let segment = own
                        .short_name
                        .map_or(text.value.clone(), |short| short.value.clone());
                    let own_path = path.map(|path| {
                        path.iter()
                            .cloned()
                            .chain(std::iter::once(segment))
                            .collect::<Vec<_>>()
                    });
                    let own_qualified = Self::qualify(qualified, Some(&text.value));
                    self.declare(
                        &node.outline,
                        inner,
                        Ctx::Package,
                        own_qualified.as_deref(),
                        own_path.as_deref(),
                        false,
                        depth + 1,
                    )?;
                }
                Content::Opaque(text) => {
                    if !node.outline.is_empty() || !node.residue.is_empty() {
                        return Err(self.refuse(
                            What::Shape,
                            "an opaque unit holds nothing but its notation",
                            &text.span,
                        ));
                    }
                    if self.blocks(text, ctx, verifies)? {
                        self.scope.spaces[space].blocked = true;
                    }
                }
                Content::Body(_) => {
                    return Err(self.refuse(
                        What::Shape,
                        "the notation has no body text outside an item",
                        &None,
                    ));
                }
            }
        }
        Ok(())
    }
    /// The reference to an item as written in namespace `from`, where the reader resolves it to that item.
    /// `feature`: the notation refers to a feature there (see `read`), so the name does not go into another item.
    fn reference(&self, from: usize, target: usize, feature: bool) -> Option<String> {
        let placed = self.placed[target].as_ref()?;
        let resolves = |segments: &[String]| {
            self.scope
                .resolve(from, segments, feature)
                .and_then(|decl| decl.item)
                == Some(target)
        };
        let spell = |segments: &[String]| {
            segments
                .iter()
                .map(|segment| quote(segment, '\''))
                .collect::<Option<Vec<_>>>()
                .map(|parts| parts.join("::"))
        };
        // The simple name where the item is a member of an enclosing namespace, else qualified from the top.
        let mut enclosing = Some(from);
        while let Some(space) = enclosing {
            if space == placed.owner {
                let simple = [placed.segment.clone()];
                if resolves(&simple) {
                    return spell(&simple);
                }
                break;
            }
            enclosing = self.scope.spaces[space].parent;
        }
        placed
            .path
            .as_ref()
            .filter(|path| resolves(path))
            .and_then(|path| spell(path))
    }
    fn line(&mut self, depth: usize, text: &str) -> Result<()> {
        let maximum = self.limits.output_bytes.min(self.limits.memory_bytes / 4);
        for _ in 0..depth {
            append(&mut self.out, b"    ", maximum)?;
        }
        append(&mut self.out, text.as_bytes(), maximum)?;
        append(&mut self.out, b"\n", maximum)
    }
    /// A declaration with its body: `;` where the body is empty.
    fn block(
        &mut self,
        depth: usize,
        head: &str,
        body: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let start = self.out.len();
        self.line(depth, &format!("{head} {{"))?;
        let opened = self.out.len();
        body(self)?;
        if self.out.len() == opened {
            self.out.truncate(start);
            self.line(depth, &format!("{head};"))
        } else {
            self.line(depth, "}")
        }
    }
    fn doc(&mut self, depth: usize, text: &'v Text, at: &Span) -> Result<()> {
        let mut runs = Vec::new();
        for node in text {
            let run = match node {
                TextNode::Element {
                    tag,
                    attributes,
                    children,
                    ..
                } if tag.value == "p" && attributes.is_empty() => match children.as_slice() {
                    [TextNode::Run(run)] => run,
                    _ => {
                        return Err(self.refuse(
                            What::Shape,
                            "a paragraph of documentation is one run of text",
                            &tag.span,
                        ));
                    }
                },
                TextNode::Element { tag, .. } => {
                    return Err(self.refuse(
                        What::Shape,
                        format!(
                            "documentation is paragraphs; the notation has no {} construct",
                            tag.value
                        ),
                        &tag.span,
                    ));
                }
                TextNode::Run(run) => {
                    return Err(self.refuse(
                        What::Shape,
                        "documentation is paragraphs; a run stands inside one",
                        &run.span,
                    ));
                }
            };
            // KerML 8.2.2.2: comment text excludes the sequence */ and the notation has no escape for it.
            if run.value.contains("*/") {
                return Err(self.refuse(
                    What::CommentEnd,
                    "a text holds */, which ends a comment; the notation cannot carry it",
                    &run.span,
                ));
            }
            let blank = |character: char| matches!(character, ' ' | '\t' | '\u{c}');
            if run.value.is_empty()
                || run.value.contains(['\n', '\r'])
                || run.value.starts_with(blank)
                || run.value.ends_with(blank)
            {
                return Err(self.refuse(What::Shape, "a paragraph is one line of text without white space at its ends; a line break inside it would read back as a space", &run.span));
            }
            runs.push(run.value.as_str());
        }
        let _ = at;
        match runs.as_slice() {
            [] => self.line(depth, "doc /* */"),
            [run] => self.line(depth, &format!("doc /* {run} */")),
            runs => {
                self.line(depth, "doc /*")?;
                for (index, run) in runs.iter().enumerate() {
                    if index > 0 {
                        self.line(depth, " *")?;
                    }
                    self.line(depth, &format!(" * {run}"))?;
                }
                self.line(depth, " */")
            }
        }
    }
    fn value(&self, attribute: &'v Attribute) -> Result<String> {
        let bad = |what: What, message: &str, span: &Span| {
            Err(self.refuse(
                what,
                format!("the attribute {:?} {message}", attribute.name.value),
                span,
            ))
        };
        match &attribute.value {
            Value::String(value) => quote(&value.value, '"').map_or_else(
                || {
                    bad(
                        What::Shape,
                        "holds a character that is not printable and has no escape sequence",
                        &value.span,
                    )
                },
                Ok,
            ),
            Value::Integer(value)
                if json_number(&value.value) && !value.value.contains(['.', 'e', 'E']) =>
            {
                Ok(value.value.clone())
            }
            Value::Real(value)
                if json_number(&value.value) && value.value.contains(['.', 'e', 'E']) =>
            {
                Ok(value.value.clone())
            }
            Value::Integer(value) | Value::Real(value) => bad(
                What::Shape,
                "is a number the notation and JSON do not both spell",
                &value.span,
            ),
            Value::Boolean(value) => Ok(if value.value { "true" } else { "false" }.to_owned()),
            Value::Null(span) => bad(What::Null, "is null; the notation has no null", span),
            Value::List(values) | Value::EnumSet(values) => bad(
                What::List,
                "is a list; an attribute of this profile holds one literal",
                &values.first().and_then(|value| value.span.clone()),
            ),
            Value::Plain(value) | Value::Date(value) | Value::Enum(value) => bad(
                What::Shape,
                "is not a string, a number or a boolean",
                &value.span,
            ),
            Value::Text(_) => bad(
                What::Shape,
                "is a text; an attribute of this profile holds one literal",
                &attribute.name.span,
            ),
        }
    }
    fn nodes(&mut self, nodes: &'v [Node], depth: usize) -> Result<()> {
        for node in nodes {
            check_cancel(self.cancel)?;
            match &node.content {
                Content::Opaque(text) => self.line(depth, &text.value)?,
                Content::Heading { text, .. } => {
                    let own = self.own(&node.residue, &["short_name", "visibility", "imports"])?;
                    let mut head = own
                        .visibility
                        .map_or(String::new(), |visibility| format!("{visibility} "));
                    head.push_str("package");
                    if let Some(short) = own.short_name {
                        head.push_str(&format!(" <{}>", self.name(short)?));
                    }
                    head.push_str(&format!(" {}", self.name(text)?));
                    self.block(depth, &head, |writer| {
                        for import in &own.imports {
                            writer.line(depth + 1, import)?;
                        }
                        writer.nodes(&node.outline, depth + 1)
                    })?;
                }
                Content::Item(id) => {
                    let ordinal = self.index[id.value.as_str()];
                    let item = &self.view.items[ordinal];
                    let own = self.own(
                        &item.residue,
                        &[
                            "key",
                            "short_name",
                            "visibility",
                            "abstract",
                            "specialization",
                            "attribute_types",
                        ],
                    )?;
                    let kind = self.placed[ordinal]
                        .as_ref()
                        .map_or(ItemKind::Requirement, |placed| placed.kind);
                    let mut head = own
                        .visibility
                        .map_or(String::new(), |visibility| format!("{visibility} "));
                    if own.is_abstract {
                        head.push_str("abstract ");
                    }
                    head.push_str(kind.name());
                    if !own.qualified_key {
                        head.push_str(&format!(" <{}>", self.name(&item.id)?));
                    } else if let Some(short) = own.short_name {
                        head.push_str(&format!(" <{}>", self.name(short)?));
                    }
                    if let Some(Title::Plain(title)) = &item.title {
                        head.push_str(&format!(" {}", self.name(title)?));
                    }
                    if let Some(specialization) = own.specialization {
                        head.push_str(&format!(" {specialization}"));
                    }
                    self.block(depth, &head, |writer| {
                        if let Some(text) = &item.text {
                            writer.doc(depth + 1, text, &item.id.span)?;
                        }
                        for attribute in &item.attributes {
                            let declared = own
                                .types
                                .iter()
                                .find(|(name, _)| *name == attribute.name.value)
                                .map_or(String::new(), |(_, declared)| format!(" : {declared}"));
                            let line = format!(
                                "attribute {}{declared} = {};",
                                writer.name(&attribute.name)?,
                                writer.value(attribute)?
                            );
                            writer.line(depth + 1, &line)?;
                        }
                        for statement in std::mem::take(&mut writer.hosted[ordinal]) {
                            writer.line(depth + 1, &statement)?;
                        }
                        writer.nodes(&node.outline, depth + 1)
                    })?;
                }
                Content::Body(_) => {}
            }
        }
        Ok(())
    }
    /// Place every link: in the body of its source where the notation has such a place, else at the root.
    fn relations(&mut self, links: &[&'v Link]) -> Result<Vec<String>> {
        let root = 0;
        let mut ends = Vec::with_capacity(links.len());
        for link in links {
            if !LINK_TYPES.contains(&link.kind.value.as_str()) {
                return Err(self.refuse(What::LinkType, format!("{:?} is no relation of this profile: satisfies, verifies, derives, refines, dependency", link.kind.value), &link.kind.span));
            }
            if link.condition.is_some() {
                return Err(self.refuse(
                    What::Shape,
                    "a link of this profile has no condition",
                    &link.kind.span,
                ));
            }
            let end = |name: &Spanned<String>| {
                self.index
                    .get(name.value.as_str())
                    .copied()
                    .filter(|ordinal| self.placed[*ordinal].is_some())
                    .ok_or_else(|| {
                        self.refuse(
                            What::Undeclared,
                            format!(
                                "a link names {:?}, which the file would not declare",
                                name.value
                            ),
                            &name.span,
                        )
                    })
            };
            ends.push((end(&link.source)?, end(&link.target)?));
        }
        let undeclared = |writer: &Self, link: &Link| {
            writer.refuse(What::Undeclared, format!("the reference from {:?} to {:?} cannot be written so that it certainly names that element: one of them is nested in another item and not accessible from outside it, a namespace between them imports, specializes or holds a member this profile does not read, a name is private or missing, or another member has the same name", link.source.value, link.target.value), &link.target.span)
        };
        let mut lines: Vec<String> = Vec::new();
        let mut carriers = [false; 2];
        // A part hosts its satisfy statements when every one of them resolves from inside it.
        let mut inside: BTreeMap<usize, Option<usize>> = BTreeMap::new();
        for (index, _) in links
            .iter()
            .enumerate()
            .filter(|(_, link)| link.kind.value == LINK_TYPES[0])
        {
            let (source, target) = ends[index];
            let space = self.placed[source]
                .as_ref()
                .filter(|placed| placed.kind.part())
                .map(|placed| placed.space);
            let hosted = inside.entry(source).or_insert(space);
            if hosted.is_some_and(|space| self.reference(space, target, true).is_none()) {
                *hosted = None;
            }
        }
        for (index, link) in links.iter().enumerate() {
            let (source, target) = ends[index];
            let own = self.own(&link.residue, &["same_connection"])?;
            let rank = LINK_TYPES
                .iter()
                .position(|name| *name == link.kind.value)
                .unwrap_or_default();
            if own.same_connection
                && !(rank == 2
                    && index > 0
                    && links[index - 1].kind.value == link.kind.value
                    && ends[index - 1].1 == target)
            {
                return Err(self.refuse(What::Shape, "same_connection continues the derivation of the link before it, which has the same original requirement", &link.target.span));
            }
            match rank {
                0 => {
                    if let Some(space) = inside.get(&source).copied().flatten() {
                        let statement = format!(
                            "satisfy {};",
                            self.reference(space, target, true)
                                .ok_or_else(|| undeclared(self, link))?
                        );
                        self.hosted[source].push(statement);
                    } else {
                        // `by` is written inside the satisfy usage, which inherits the requirement's members (see `read`).
                        let (requirement, by) = (
                            self.placed[target].as_ref().map(|placed| placed.space),
                            self.placed[source].as_ref().and_then(|placed| {
                                placed.path.as_ref().and_then(|path| path.first().cloned())
                            }),
                        );
                        let certain = requirement.zip(by).is_some_and(|(space, first)| {
                            !self.scope.spaces[space].blocked
                                && matches!(self.scope.owned(space, &first), Ok(None))
                        });
                        let (to, from) = (
                            self.reference(root, target, true),
                            self.reference(root, source, true),
                        );
                        match (to, from) {
                            (Some(to), Some(from)) if certain => {
                                lines.push(format!("satisfy {to} by {from};"))
                            }
                            _ => return Err(undeclared(self, link)),
                        }
                    }
                }
                1 => {
                    let Some(space) = self.objective[source] else {
                        return Err(self.refuse(
                            What::VerifySource,
                            format!(
                                "{:?} verifies a requirement and is no verification case",
                                link.source.value
                            ),
                            &link.source.span,
                        ));
                    };
                    let statement = format!(
                        "    verify {};",
                        self.reference(space, target, true)
                            .ok_or_else(|| undeclared(self, link))?
                    );
                    let hosted = &mut self.hosted[source];
                    if hosted.last().is_some_and(|last| last == "}") {
                        hosted.pop();
                    } else {
                        hosted.push("objective {".to_owned());
                    }
                    hosted.extend([statement, "}".to_owned()]);
                }
                _ => {
                    let (from, to) = (
                        self.reference(root, source, rank == 2)
                            .ok_or_else(|| undeclared(self, link))?,
                        self.reference(root, target, rank == 2)
                            .ok_or_else(|| undeclared(self, link))?,
                    );
                    if rank == 2 {
                        if own.same_connection {
                            lines.pop();
                        } else {
                            if !std::mem::replace(&mut carriers[0], true) {
                                lines.push(DERIVATION_IMPORT.to_owned());
                            }
                            lines.extend([
                                "#derivation connection {".to_owned(),
                                format!("    end #original ::> {to};"),
                            ]);
                        }
                        lines.extend([format!("    end #derive ::> {from};"), "}".to_owned()]);
                    } else if rank == 3 {
                        if !std::mem::replace(&mut carriers[1], true) {
                            lines.push(REFINEMENT_IMPORT.to_owned());
                        }
                        lines.push(format!("#refinement dependency {from} to {to};"));
                    } else {
                        lines.push(format!("dependency {from} to {to};"));
                    }
                }
            }
        }
        Ok(lines)
    }
}
fn rank(link: &Link) -> usize {
    LINK_TYPES
        .iter()
        .position(|name| *name == link.kind.value)
        .unwrap_or(LINK_TYPES.len())
}
/// The view in the member order the reader produces: link types in the profile's order, the fixed
/// members of `sysml` in theirs. `loose` also orders items by key and links by source and target.
fn normal(view: &View, loose: bool) -> View {
    fn order(members: &mut [Member]) {
        members.sort_by_key(|member| {
            RESIDUE_ORDER
                .iter()
                .position(|name| *name == member.name.value)
                .unwrap_or(RESIDUE_ORDER.len())
        });
    }
    fn outline(nodes: &mut [Node]) {
        for node in nodes {
            order(&mut node.residue);
            outline(&mut node.outline);
        }
    }
    let mut view = view.clone();
    order(&mut view.residue);
    for item in &mut view.items {
        order(&mut item.residue);
    }
    for document in &mut view.documents {
        order(&mut document.residue);
        outline(&mut document.outline);
    }
    view.links.sort_by_key(rank);
    if loose {
        view.items
            .sort_by(|left, right| left.id.value.cmp(&right.id.value));
        view.links.sort_by(|left, right| {
            (rank(left), &left.source.value, &left.target.value).cmp(&(
                rank(right),
                &right.source.value,
                &right.target.value,
            ))
        });
        // A derivation continued across the reordering is the same set of links.
        for link in &mut view.links {
            link.residue.clear();
        }
    }
    view
}
/// The JSON of a view: the form two views are compared in, spans aside.
pub(crate) fn values(view: &View, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
    crate::requirements::json::write(view, "sysml", limits, cancel)
}
/// Write `view` in the canonical spelling.
pub(crate) fn write(
    view: &View,
    route: Route,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let mut writer = Writer {
        view,
        route,
        limits,
        cancel,
        scope: Scope::default(),
        index: BTreeMap::new(),
        placed: (0..view.items.len()).map(|_| None).collect(),
        objective: vec![None; view.items.len()],
        verifying: view
            .links
            .iter()
            .filter(|link| link.kind.value == LINK_TYPES[1])
            .map(|link| link.source.value.as_str())
            .collect(),
        hosted: vec![Vec::new(); view.items.len()],
        out: Vec::new(),
    };
    for (ordinal, item) in view.items.iter().enumerate() {
        if writer.index.insert(&item.id.value, ordinal).is_some() {
            return Err(writer.refuse(
                What::Shape,
                format!("two items have the key {:?}", item.id.value),
                &item.id.span,
            ));
        }
    }
    let top = writer.own(&view.residue, &["imports"])?;
    let root = writer.scope.open(None, false);
    let mut links: Vec<&Link> = view.links.iter().collect();
    links.sort_by_key(|link| rank(link));
    // A derivation or a refinement brings its library import to the root: the root then imports.
    writer.scope.spaces[root].blocked =
        !top.imports.is_empty() || links.iter().any(|link| matches!(rank(link), 2 | 3));
    let mut heads = Vec::with_capacity(view.documents.len());
    for document in &view.documents {
        let own = writer.own(&document.residue, &["root", "visibility", "imports"])?;
        let at = document
            .id
            .as_ref()
            .or(document.title.as_ref())
            .and_then(|name| name.span.clone());
        if document.kind.is_some() {
            return Err(writer.refuse(What::Shape, "a package has no type", &at));
        }
        if own.root {
            if document.id.is_some()
                || document.title.is_some()
                || own.visibility.is_some()
                || !own.imports.is_empty()
                || document.outline.is_empty()
            {
                return Err(writer.refuse(What::Shape, "the members outside every package have no name, visibility or import of their own, and there is at least one", &at));
            }
            writer.declare(
                &document.outline,
                root,
                Ctx::Root,
                Some(""),
                Some(&[]),
                false,
                0,
            )?;
            heads.push(None);
            continue;
        }
        let mut head = own
            .visibility
            .map_or(String::new(), |visibility| format!("{visibility} "));
        head.push_str("package");
        if let Some(id) = &document.id {
            head.push_str(&format!(" <{}>", writer.name(id)?));
        }
        if let Some(title) = &document.title {
            head.push_str(&format!(" {}", writer.name(title)?));
        }
        let (short, name) = (
            document.id.as_ref().map(|id| id.value.clone()),
            document.title.as_ref().map(|title| title.value.clone()),
        );
        let inner = writer.scope.open(Some(root), false);
        writer.scope.spaces[inner].blocked = !own.imports.is_empty();
        let segment = short.clone().or(name.clone());
        let qualified = name.as_deref().or(short.as_deref()).and_then(escaped);
        writer.scope.declare(
            root,
            Decl {
                short,
                name,
                private: own
                    .visibility
                    .is_some_and(|visibility| visibility != "public"),
                item: None,
                space: Some(inner),
            },
        );
        let path = segment.map(|segment| vec![segment]);
        writer.declare(
            &document.outline,
            inner,
            Ctx::Package,
            qualified.as_deref(),
            path.as_deref(),
            false,
            0,
        )?;
        heads.push(Some((head, own.imports)));
    }
    if let Some(ordinal) = writer.placed.iter().position(Option::is_none) {
        let item = &view.items[ordinal];
        return Err(writer.refuse(
            What::Placement,
            format!("the item {:?} is placed in no outline", item.id.value),
            &item.id.span,
        ));
    }
    // The members of a namespace have distinct names (KerML 7.2.5.2); a file this reader accepted is carried as it is.
    if let Some(name) = writer.scope.repeated().filter(|_| route != Route::Same) {
        return Err(writer.refuse(
            What::Name,
            format!("the name {name:?} is declared twice in one namespace"),
            &None,
        ));
    }
    let statements = writer.relations(&links)?;
    for import in &top.imports {
        writer.line(0, import)?;
    }
    for (document, head) in view.documents.iter().zip(heads) {
        match head {
            None => writer.nodes(&document.outline, 0)?,
            Some((head, imports)) => writer.block(0, &head, |writer| {
                for import in &imports {
                    writer.line(1, import)?;
                }
                writer.nodes(&document.outline, 1)
            })?,
        }
    }
    for statement in &statements {
        writer.line(0, statement)?;
    }
    // The reader reads what was written; the output stands only if it is the view.
    let differs = |writer: &Writer<'_>, message: String| {
        if route == Route::Same {
            unsupported("sysml_normal_form", message, 0)
        } else {
            writer.refuse(What::Shape, message, &None)
        }
    };
    let again = super::read::view(
        &lex::lex(&writer.out, limits, cancel, |_, _| Ok(())).map_err(|error| {
            differs(
                &writer,
                format!("the written notation does not tokenize: {}", error.message),
            )
        })?,
        limits,
        cancel,
    )
    .map_err(|error| {
        differs(
            &writer,
            format!(
                "the written notation does not read ({}): {}",
                error.code, error.message
            ),
        )
    })?;
    let loose = route == Route::View;
    if !crate::requirements::json::same(
        || normal(view, loose),
        || normal(&again, loose),
        "sysml",
        limits,
        cancel,
    )? {
        return Err(differs(&writer, "the notation written for this view reads back as another view: an opaque unit is not one delimited member, a name is declared twice in a namespace, or items and links are not in document order".to_owned()));
    }
    Ok(writer.out)
}
/// The first null of a view: an attribute value or a member of `sysml`.
pub(crate) fn null(view: &View) -> Span {
    fn residue(members: &[Member]) -> Option<Range<usize>> {
        fn first(value: &Residue) -> Option<Range<usize>> {
            match value {
                Residue::Null(span) => Some(span.clone().unwrap_or(0..0)),
                Residue::Map(members) => residue(members),
                Residue::List(values) => values.iter().find_map(first),
                _ => None,
            }
        }
        members.iter().find_map(|member| first(&member.value))
    }
    fn outline(nodes: &[Node]) -> Option<Range<usize>> {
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
                        Value::Null(span) => Some(span.clone().unwrap_or(0..0)),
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
