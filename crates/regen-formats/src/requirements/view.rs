// SPDX-License-Identifier: Apache-2.0
//! The requirements view and the interface a format implements. Frozen by the contract package;
//! schema `contracts/requirements/requirements-view.schema.json`.
//!
//! Addresses. `/items/ID/type`, `/items/ID/title`, `/items/ID/text`, `/items/ID/attributes/NAME`,
//! `/links/TYPE/SOURCE/TARGET`, `/documents/N/outline/K`. Identifiers are carried as written. A link is
//! the triple of type, source and target, read "source type target". A member the source does not
//! state is absent: nothing here has a default that stands for a value.
use crate::{Profile, rules::Adapter, source::Inventory};
use regen_core::{
    Cancellation, Result,
    contracts::{EquivalencePolicy, Limits, UnitRef},
};
use std::ops::Range;

/// A value with the bytes of the artifact it was read from; `None` for a value a conversion derived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spanned<T> {
    pub value: T,
    pub span: Option<Range<usize>>,
}
impl<T> Spanned<T> {
    pub fn new(value: T, span: Range<usize>) -> Self {
        Self {
            value,
            span: Some(span),
        }
    }
    pub fn derived(value: T) -> Self {
        Self { value, span: None }
    }
}
/// One artifact as the requirements view. Order is document order everywhere.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub items: Vec<Item>,
    pub links: Vec<Link>,
    pub documents: Vec<Document>,
    /// What only the source format has at the top: header, definitions, relation groups, envelope.
    pub residue: Vec<Member>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The key: ReqIF `IDENTIFIER`, need `:id:`, SysML short name or qualified name.
    pub id: Spanned<String>,
    /// The name of the item's type.
    pub kind: Option<Spanned<String>>,
    pub title: Option<Title>,
    pub text: Option<Text>,
    pub attributes: Vec<Attribute>,
    pub residue: Vec<Member>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Title {
    Plain(Spanned<String>),
    /// A title that carries markup (ReqIF only).
    Marked(Text),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute {
    pub name: Spanned<String>,
    pub value: Value,
}
/// An attribute value. Numbers and dates keep their lexeme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    String(Spanned<String>),
    /// ReqIF XHTML that is one `div` with one run.
    Plain(Spanned<String>),
    Integer(Spanned<String>),
    Real(Spanned<String>),
    Boolean(Spanned<bool>),
    /// An `xsd:dateTime` or a date field, as written.
    Date(Spanned<String>),
    /// An enumeration value by its name.
    Enum(Spanned<String>),
    EnumSet(Vec<Spanned<String>>),
    List(Vec<Spanned<String>>),
    Null(Option<Range<usize>>),
    Text(Text),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub kind: Spanned<String>,
    pub source: Spanned<String>,
    pub target: Spanned<String>,
    /// A Sphinx-Needs link condition, as written and never evaluated.
    pub condition: Option<Spanned<String>>,
    pub residue: Vec<Member>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    pub id: Option<Spanned<String>>,
    pub title: Option<Spanned<String>>,
    pub kind: Option<Spanned<String>>,
    pub outline: Vec<Node>,
    pub residue: Vec<Member>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub content: Content,
    pub outline: Vec<Node>,
    pub residue: Vec<Member>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// The identifier of an item placed here.
    Item(Spanned<String>),
    Heading {
        text: Spanned<String>,
        label: Option<Spanned<String>>,
    },
    /// Text outside every item (RST).
    Body(Text),
    /// A unit carried verbatim and not interpreted.
    Opaque(Spanned<String>),
}
/// Rich text: block nodes. Shared constructs use the XHTML names `p ul ol li em strong code pre a sub sup br`.
pub type Text = Vec<TextNode>;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextNode {
    Run(Spanned<String>),
    Element {
        tag: Spanned<String>,
        attributes: Vec<(Spanned<String>, Spanned<String>)>,
        children: Vec<TextNode>,
        span: Option<Range<usize>>,
    },
}
/// One member of a format's residue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub name: Spanned<String>,
    pub value: Residue,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Residue {
    Map(Vec<Member>),
    List(Vec<Residue>),
    String(Spanned<String>),
    /// An identifier of the format's own (`reqif/id`).
    Identifier(Spanned<String>),
    /// A timestamp of the format's own (`reqif/time`), as written.
    Time(Spanned<String>),
    Number(Spanned<String>),
    Boolean(Spanned<bool>),
    Null(Option<Range<usize>>),
    /// A unit carried verbatim (`opaque`).
    Opaque(Spanned<String>),
}
/// The resources a run binds beside the artifact (the crate's [`crate::Context`]).
pub use crate::Context;
/// What a format package implements for its profile. The shared dispatch in `lib.rs`, `model.rs`,
/// `rules.rs` and `requirements.rs` calls only this.
pub trait Format {
    /// The command name: `reqif`, `rst-needs`, `needs-json`, `sysml`.
    const NAME: &'static str;
    const PROFILE: Profile;
    /// The member that holds the format's residue: `reqif`, `rst`, `needs`, `sysml`.
    const RESIDUE: &'static str;
    /// The frozen kinds of the format model, from [`super::kinds`].
    const KINDS: &'static [(&'static str, &'static str)];
    /// The value relation two files of the profile are compared under.
    const VALUE_RELATION: &'static str;
    /// What the profile checks of an artifact and what it only delimits, where it carries opaque units it does not
    /// check against the format's grammar; empty for a profile that validates all it reads. A record whose source
    /// or target is such a profile carries the caveat `opaque_not_validated`.
    const VALIDITY: &'static str = "";
    /// False in the contract package's stub. The format's package sets it once the reader, the writer
    /// and the typed-value tree exist; until then the profile is unavailable (`format_feature`).
    const IMPLEMENTED: bool;
    /// The rule tables of the conversions this module implements, each beside its conversion.
    fn tables() -> &'static [&'static Adapter];
    /// Emit the lexical leaves that partition the bytes, and the syntax units. Typed values are not emitted
    /// here: they are the tree of [`Format::to_view`] (`requirements::tree`), which the shared dispatch emits after
    /// this returns, with the spans the view carries. A typed-value unit emitted here is refused (`semantic_tree`).
    fn source_inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        bytes: &[u8],
        context: &Context<'_>,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()>;
    /// Read the artifact into the view.
    fn to_view(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<View>;
    /// Write a view in the profile's canonical spelling; a pure function of its arguments.
    fn from_view(
        view: &View,
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>>;
    /// Same-profile normalization: the artifact in canonical spelling, residue and opaque units kept.
    fn serialize(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>>;
    /// `X-to-json-checked`: the view of the artifact as JSON, in the JSON profile's spelling. A format overrides this
    /// where it declares a refusal of its own for a value JSON cannot spell.
    fn to_json(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        super::json::write(
            &Self::to_view(bytes, context, limits, cancel)?,
            Self::RESIDUE,
            limits,
            cancel,
        )
    }
    /// `json-to-X-checked`: the artifact of a view given as JSON. A member of another format is refused here; a
    /// format overrides this to exclude it under a selected policy (`super::json::read` with `foreign`).
    fn from_json(
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        Self::from_view(
            &super::json::read(
                bytes,
                Self::RESIDUE,
                Self::json_shape(),
                false,
                limits,
                cancel,
            )?,
            context,
            limits,
            cancel,
        )
    }
    /// The refusal for a JSON document that is not the view: `json_reqif_shape`, `json_rst_shape`, `json_needs_shape`, `json_sysml_shape`.
    fn json_shape() -> &'static str {
        match Self::RESIDUE {
            "reqif" => "json_reqif_shape",
            "rst" => "json_rst_shape",
            "needs" => "json_needs_shape",
            _ => "json_sysml_shape",
        }
    }
    /// A conversion into this profile from another profile that the format's own package implements, by its mode
    /// (for the `needs.json` profile: `rst-needs-to-needs-json`). `None` where the mode is not this package's; the
    /// shared dispatch then asks `requirements::convert::run`.
    fn convert_into(
        mode: &str,
        source: Profile,
        bytes: &[u8],
        context: &Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Option<Result<Vec<u8>>> {
        let _ = (mode, source, bytes, context, limits, cancel);
        None
    }
    /// Whether two artifacts hold equal values under the policy.
    fn compare(
        left: &[u8],
        right: &[u8],
        context: &Context<'_>,
        policy: &EquivalencePolicy<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool>;
}
/// What a stub answers: the profile is declared but unavailable in this build.
pub fn unimplemented(name: &str) -> regen_core::Error {
    crate::source::unsupported(
        "format_feature",
        format!("{name} is declared and not implemented in this build"),
        0,
    )
}

/// Bytes a part of a view holds beside its own size. Strings and vectors count their capacity.
pub(crate) trait Footprint {
    fn footprint(&self) -> usize;
}
impl Footprint for String {
    fn footprint(&self) -> usize {
        self.capacity()
    }
}
impl Footprint for bool {
    fn footprint(&self) -> usize {
        0
    }
}
impl<T: Footprint> Footprint for Spanned<T> {
    fn footprint(&self) -> usize {
        self.value.footprint()
    }
}
impl<T: Footprint> Footprint for Option<T> {
    fn footprint(&self) -> usize {
        self.as_ref().map_or(0, Footprint::footprint)
    }
}
impl<T: Footprint> Footprint for Vec<T> {
    fn footprint(&self) -> usize {
        self.capacity() * size_of::<T>() + self.iter().map(Footprint::footprint).sum::<usize>()
    }
}
impl<A: Footprint, B: Footprint> Footprint for (A, B) {
    fn footprint(&self) -> usize {
        self.0.footprint() + self.1.footprint()
    }
}
impl Footprint for TextNode {
    fn footprint(&self) -> usize {
        match self {
            Self::Run(run) => run.footprint(),
            Self::Element {
                tag,
                attributes,
                children,
                ..
            } => tag.footprint() + attributes.footprint() + children.footprint(),
        }
    }
}
impl Footprint for Title {
    fn footprint(&self) -> usize {
        match self {
            Self::Plain(run) => run.footprint(),
            Self::Marked(text) => text.footprint(),
        }
    }
}
impl Footprint for Value {
    fn footprint(&self) -> usize {
        match self {
            Self::String(value)
            | Self::Plain(value)
            | Self::Integer(value)
            | Self::Real(value)
            | Self::Date(value)
            | Self::Enum(value) => value.footprint(),
            Self::Boolean(_) | Self::Null(_) => 0,
            Self::EnumSet(values) | Self::List(values) => values.footprint(),
            Self::Text(text) => text.footprint(),
        }
    }
}
impl Footprint for Attribute {
    fn footprint(&self) -> usize {
        self.name.footprint() + self.value.footprint()
    }
}
impl Footprint for Residue {
    fn footprint(&self) -> usize {
        match self {
            Self::Map(members) => members.footprint(),
            Self::List(values) => values.footprint(),
            Self::String(value)
            | Self::Identifier(value)
            | Self::Time(value)
            | Self::Number(value)
            | Self::Opaque(value) => value.footprint(),
            Self::Boolean(_) | Self::Null(_) => 0,
        }
    }
}
impl Footprint for Member {
    fn footprint(&self) -> usize {
        self.name.footprint() + self.value.footprint()
    }
}
impl Footprint for Item {
    fn footprint(&self) -> usize {
        self.id.footprint()
            + self.kind.footprint()
            + self.title.footprint()
            + self.text.footprint()
            + self.attributes.footprint()
            + self.residue.footprint()
    }
}
impl Footprint for Link {
    fn footprint(&self) -> usize {
        self.kind.footprint()
            + self.source.footprint()
            + self.target.footprint()
            + self.condition.footprint()
            + self.residue.footprint()
    }
}
impl Footprint for Content {
    fn footprint(&self) -> usize {
        match self {
            Self::Item(id) | Self::Opaque(id) => id.footprint(),
            Self::Heading { text, label } => text.footprint() + label.footprint(),
            Self::Body(text) => text.footprint(),
        }
    }
}
impl Footprint for Node {
    fn footprint(&self) -> usize {
        self.content.footprint() + self.outline.footprint() + self.residue.footprint()
    }
}
impl Footprint for Document {
    fn footprint(&self) -> usize {
        self.id.footprint()
            + self.title.footprint()
            + self.kind.footprint()
            + self.outline.footprint()
            + self.residue.footprint()
    }
}
impl Footprint for View {
    fn footprint(&self) -> usize {
        self.items.footprint()
            + self.links.footprint()
            + self.documents.footprint()
            + self.residue.footprint()
    }
}
