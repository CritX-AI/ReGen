// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
//! Explicitly composed, source-bound format operations. No global registry and
//! no universal serde_json data value; JSON retains its exact-number API.
pub const CONFIG_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/config.schema.json");
pub const XML_PROFILES_BYTES: &[u8] = include_bytes!("../contracts/xml-profiles.json");
pub const RESULT_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/results.schema.json");
pub const CONVERSION_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/conversion.schema.json");
pub const LOSS_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/loss.schema.json");
pub const COMMONMARK_HTML_POLICY_BYTES: &[u8] =
    include_bytes!("../contracts/commonmark-html-policy.json");
#[cfg(feature = "csv")]
pub mod csv;
#[cfg(feature = "html-convert")]
pub mod html_conversion;
#[cfg(feature = "rst")]
pub mod id_pattern;
#[cfg(feature = "json")]
pub mod json;
#[cfg(feature = "json")]
pub mod json_support;
#[cfg(feature = "jsonl")]
pub mod jsonl;
#[cfg(feature = "markdown")]
pub mod markdown;
#[cfg(feature = "json")]
pub mod measure;
#[cfg(feature = "json")]
pub mod model;
#[cfg(feature = "rst")]
pub mod needs_config;
#[cfg(feature = "rst")]
pub mod needs_json;
#[cfg(feature = "json")]
pub mod provider;
#[cfg(feature = "json")]
pub mod records;
#[cfg(feature = "reqif")]
pub mod reqif;
#[cfg(feature = "requirements")]
pub mod requirements;
#[cfg(feature = "rst")]
pub mod rst;
#[cfg(feature = "json")]
pub mod rules;
#[cfg(feature = "json")]
mod semantic;
#[cfg(feature = "json")]
pub use semantic::{SourceAddressPart, SourceAddressValue, SourceIndexNode, source_index};
#[cfg(feature = "report-map")]
pub mod report_map;
#[cfg(feature = "requirement-set")]
pub mod requirement_set;
pub mod source;
#[cfg(feature = "sysml")]
pub mod sysml;
#[cfg(feature = "sysml-json")]
pub mod sysml_json;
#[cfg(feature = "toml")]
pub mod toml;
#[cfg(any(feature = "reqif", feature = "xml"))]
pub mod xml;
#[cfg(feature = "yaml")]
pub mod yaml;
use regen_core::{Cancellation, Error, Result, contracts::*};

/// The resources a run binds beside the artifact. Each is the bytes of a closed document; absent
/// where the run binds none. A format refuses where it needs one that is absent; the formats that
/// read no resource ignore it. One context serves every artifact of a run: the source, the output
/// and a reference are read under the same resources.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context<'a> {
    /// The embedding's HTML reader. No reader is discovered or installed globally.
    #[cfg(feature = "html-convert")]
    pub html: Option<&'a dyn html_conversion::Reader>,
    /// The Sphinx-Needs configuration: TOML with a `[needs]` table. Read by `rst-needs`; never by `rst`.
    pub needs_configuration: Option<&'a [u8]>,
    /// `regen.requirements-mapping/1`; `regen.records-mapping/1` for the two record conversions.
    pub mapping: Option<&'a [u8]>,
    /// `regen.requirements-loss/1`.
    pub loss: Option<&'a [u8]>,
    /// Where a conversion states what it dropped and under which named policy, and what it moved to another
    /// address of its output; absent where nobody records it.
    pub excluded: Option<&'a Exclusions>,
}
impl Context<'_> {
    /// State that the conversion drops the typed value at `address` of the source, and everything below it,
    /// under the named policy (`format-residue-loss`, `rich-text-reduction`, `mapping-exclusion`, ...). The
    /// address is the JSON pointer the source's tree gives the value (`requirements::tree::Tree::address`:
    /// `/items/LOCK-R01/reqif`, `/reqif/header`). The provider then records each such unit as excluded with
    /// that policy; a unit that ends without a statement stays `unknown`. Stating a value that is carried
    /// changes nothing: a carried unit is recorded as mapped.
    pub fn exclude(&self, address: &str, policy: &str) {
        if let Some(sink) = self.excluded {
            sink.excluded
                .borrow_mut()
                .push((address.to_owned(), policy.to_owned(), None));
        }
    }
    /// [`Context::exclude`] with the rule that excludes the value: its position in the rule table of the
    /// conversion. The provider then records the value with the reason of that rule ([`exclusion_reason`]), and a
    /// measurement attributes the exclusion to exactly that rule; a statement without a rule is attributed, as
    /// before, to the first excluding rule of the value's kind. A value below it takes the most specific rule the
    /// table declares for it: the one excluding row of its own kind where the table has exactly one, else the
    /// statement's rule. A statement about the value below wins over the one it inherits.
    pub fn exclude_by(&self, address: &str, policy: &str, rule: usize) {
        if let Some(sink) = self.excluded {
            sink.excluded
                .borrow_mut()
                .push((address.to_owned(), policy.to_owned(), Some(rule)));
        }
    }
    /// State that the conversion carries the typed value at `from` of the source, and everything below it, to the
    /// address `to` of its output, under the rule at position `rule` of its table (as [`Context::exclude_by`] names
    /// one): a ReqIF paragraph that leaves the `div` holding it, a heading object that becomes a section. Both are
    /// JSON pointers as the trees give them (`/items/REQ-R01/text/0/c/1`); a value below `from` keeps its place
    /// under `to`. The provider records the value as mapped to the unit found at that address of the output, with
    /// the reason of the rule ([`moved_reason`]), and the trace links the two addresses under that rule. The value
    /// is compared as everywhere: a value that differs is failed unless the rule rewrites it. Where nothing stands
    /// at the address, the value is unknown. Of two statements that apply to one unit the first stands.
    ///
    /// The rule's kinds say which unit at each address the statement is about. Where the unit of the rule's source
    /// kind is a member name and the unit of its target kind at `to` a value, or the reverse (an enumeration value's
    /// name written as a string of an array, an identifier written as a member name), the two are paired and compared
    /// by their text, with the reason [`renamed_reason`]. Such a statement moves that one unit: the other unit at
    /// `from` and the values below it follow another statement for `from` (an item's name written as an identifier
    /// beside the item written as a record), and stay where they are without one.
    pub fn moved(&self, from: &str, to: &str, rule: usize) {
        if let Some(sink) = self.excluded {
            sink.moved
                .borrow_mut()
                .push((from.to_owned(), to.to_owned(), rule));
        }
    }
}
/// The reason a disposition record states for a value that rule `rule` excludes: the rule at that position of
/// the table of `conversion` from the profile `source` to the profile `target`. It is derived from the rule's
/// identity alone and begins with it in a fixed form, `rule <conversion>/<source>/<target>#<rule>: `, so every
/// value one rule excludes states the same reason (one entry of a compact record's reasons), no two rules of
/// any table share one, and a reader attributes the exclusion by equality with this text, never by reading prose.
pub fn exclusion_reason(conversion: &str, source: &str, target: &str, rule: usize) -> String {
    format!(
        "rule {conversion}/{source}/{target}#{rule}: this rule of the conversion's table excludes the value under the named policy; the value stays in the denominator."
    )
}
/// The reason a disposition record states for a value the conversion moved ([`Context::moved`]) under rule `rule`:
/// mapped to the unit at another address of the output. In the fixed form of [`exclusion_reason`], one a rule.
pub fn moved_reason(conversion: &str, source: &str, target: &str, rule: usize) -> String {
    format!(
        "rule {conversion}/{source}/{target}#{rule}: the conversion states that this rule of its table carries the value to another address of the output, where the unit it is mapped to stands."
    )
}
/// The reason a disposition record states for a value the conversion moved ([`Context::moved`]) under rule `rule` where
/// one side is a member name and the other a value (an enumeration value's name written as a string, an identifier
/// written as a member name): the two are compared by their text. In the fixed form of [`exclusion_reason`].
pub fn renamed_reason(conversion: &str, source: &str, target: &str, rule: usize) -> String {
    format!(
        "rule {conversion}/{source}/{target}#{rule}: the conversion states that this rule carries the value to another address of the output, a member name as a value or a value as a member name; the two are compared by their text."
    )
}
/// The reason a disposition record states for a value whose pair in the output the build cannot compare: the values
/// of the two profiles have no relation in it, so the value is neither shown carried nor shown changed.
pub fn incomparable_reason(source: &str, target: &str) -> String {
    format!(
        "The values of {source} and {target} have no comparison in this build: the unit at the paired address of the output is neither shown to carry this value nor to change it."
    )
}
/// The reason a disposition record states for a value that differs from the unit at the same address of the output
/// where rule `rule`, which maps that kind pair, declares that it rewrites the value (`"value": "rewritten"`). In the
/// fixed form of [`exclusion_reason`], one a rule.
pub fn rewritten_reason(conversion: &str, source: &str, target: &str, rule: usize) -> String {
    format!(
        "rule {conversion}/{source}/{target}#{rule}: this rule of the conversion's table rewrites the value; the unit at the same address of the output holds it with another value."
    )
}
/// The statements of one conversion about what it dropped (address of a source value, named policy, rule) and
/// what it moved (address in the source, address in the output, rule).
#[derive(Debug, Default)]
pub struct Exclusions {
    excluded: std::cell::RefCell<Vec<(String, String, Option<usize>)>>,
    moved: std::cell::RefCell<Vec<(String, String, usize)>>,
}
impl Exclusions {
    /// The statements so far, by address; of two statements for one address the first stands.
    pub fn take(&self) -> std::collections::BTreeMap<String, String> {
        self.take_stated()
            .into_iter()
            .map(|(address, (policy, _))| (address, policy))
            .collect()
    }
    /// [`Exclusions::take`] with the rule each statement names, where it names one.
    pub fn take_stated(&self) -> std::collections::BTreeMap<String, (String, Option<usize>)> {
        let mut found = std::collections::BTreeMap::new();
        for (address, policy, rule) in self.excluded.borrow_mut().drain(..) {
            found.entry(address).or_insert((policy, rule));
        }
        found
    }
    /// The moves stated so far, by their address in the source: each address in the output with its rule, in the
    /// order stated. A member name and its value share an address, so one address can hold a statement for each.
    pub fn take_moved(&self) -> std::collections::BTreeMap<String, Vec<(String, usize)>> {
        let mut found: std::collections::BTreeMap<String, Vec<(String, usize)>> =
            std::collections::BTreeMap::new();
        for (from, to, rule) in self.moved.borrow_mut().drain(..) {
            let statements = found.entry(from).or_default();
            if !statements.contains(&(to.clone(), rule)) {
                statements.push((to, rule));
            }
        }
        found
    }
}
/// Test support, not an interface, and absent from release builds. On this thread, while `body` runs, `table`
/// stands for the rule table of the conversion it describes (by mode and profiles), and where `moves` is given it
/// stands for what every conversion the provider runs states it moved (`from`, `to`, rule), as [`Context::moved`]
/// states it; `Some(&[])` stands for no move. Tests hold with it what a rewriting rule and a stated move make of a
/// run's records whatever the conversions of this build declare.
#[cfg(all(debug_assertions, feature = "json"))]
#[doc(hidden)]
pub fn with_supplied<R>(
    table: Option<&'static rules::Adapter>,
    moves: Option<&[(&str, &str, usize)]>,
    body: impl FnOnce() -> R,
) -> R {
    let moves = moves.map(|moves| {
        moves
            .iter()
            .map(|(from, to, rule)| ((*from).to_owned(), (*to).to_owned(), *rule))
            .collect()
    });
    let earlier = SUPPLIED.with(|supplied| supplied.replace((table, moves)));
    let result = body();
    SUPPLIED.with(|supplied| supplied.replace(earlier));
    result
}
#[cfg(all(debug_assertions, feature = "json"))]
type Supplied = (
    Option<&'static rules::Adapter>,
    Option<Vec<(String, String, usize)>>,
);
#[cfg(all(debug_assertions, feature = "json"))]
thread_local! { static SUPPLIED: std::cell::RefCell<Supplied> = const { std::cell::RefCell::new((None, None)) }; }
/// The table [`with_supplied`] stands in for one conversion, where it does.
#[cfg(all(debug_assertions, feature = "json"))]
pub(crate) fn supplied_table(
    id: &str,
    source: Profile,
    target: Profile,
) -> Option<&'static rules::Adapter> {
    SUPPLIED.with(|supplied| {
        supplied
            .borrow()
            .0
            .filter(|table| table.id == id && table.source == source && table.target == target)
    })
}
/// The moves [`with_supplied`] states for every conversion in place of its own, where it states any.
#[cfg(all(debug_assertions, feature = "json"))]
pub(crate) fn supplied_moves() -> Option<Vec<(String, String, usize)>> {
    SUPPLIED.with(|supplied| supplied.borrow().1.clone())
}
/// The named loss policies of the requirements conversions (`contracts/requirements/requirements-loss.schema.json`),
/// beside `normalization-loss`: what a run allows a conversion to exclude a typed value under.
pub const REQUIREMENTS_POLICIES: [&str; 6] = [
    "format-residue-loss",
    "rich-text-reduction",
    "authored-values-only",
    "needs-computed-fields",
    "outline-loss",
    "mapping-exclusion",
];

/// The roles under which a run binds the resources of [`Context`], in the order of its members: the
/// Sphinx-Needs configuration, the mapping and the loss selection. The provider reads them from the
/// invocation's resources by the artifact's role.
pub const RESOURCE_ROLES: [&str; 3] = [
    "needs-configuration",
    "requirements-mapping",
    "requirements-loss",
];
/// Every conversion of the requirements formats (`contracts/requirements/conversions.json`): mode,
/// source, target. `rst` is `rst-needs` with an empty configuration and shares its JSON pair. The two
/// record conversions read and write JSON, so a command selects them by their mode.
pub const REQUIREMENTS_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    ("reqif-to-json-checked", Profile::Reqif, Profile::Json),
    ("json-to-reqif-checked", Profile::Json, Profile::Reqif),
    (
        "rst-needs-to-json-checked",
        Profile::RstNeeds,
        Profile::Json,
    ),
    (
        "json-to-rst-needs-checked",
        Profile::Json,
        Profile::RstNeeds,
    ),
    ("rst-needs-to-json-checked", Profile::Rst, Profile::Json),
    ("json-to-rst-needs-checked", Profile::Json, Profile::Rst),
    (
        "sysml-json-to-json-checked",
        Profile::SysmlJson,
        Profile::Json,
    ),
    (
        "json-to-sysml-json-checked",
        Profile::Json,
        Profile::SysmlJson,
    ),
    ("sysml-json-to-sysml", Profile::SysmlJson, Profile::Sysml),
    ("sysml-to-sysml-json", Profile::Sysml, Profile::SysmlJson),
    ("sysml-json-to-reqif", Profile::SysmlJson, Profile::Reqif),
    ("reqif-to-sysml-json", Profile::Reqif, Profile::SysmlJson),
    (
        "sysml-json-to-rst-needs",
        Profile::SysmlJson,
        Profile::RstNeeds,
    ),
    (
        "rst-needs-to-sysml-json",
        Profile::RstNeeds,
        Profile::SysmlJson,
    ),
    ("sysml-to-json-checked", Profile::Sysml, Profile::Json),
    ("json-to-sysml-checked", Profile::Json, Profile::Sysml),
    ("reqif-to-rst-needs", Profile::Reqif, Profile::RstNeeds),
    ("rst-needs-to-reqif", Profile::RstNeeds, Profile::Reqif),
    ("reqif-to-sysml", Profile::Reqif, Profile::Sysml),
    ("sysml-to-reqif", Profile::Sysml, Profile::Reqif),
    ("rst-needs-to-sysml", Profile::RstNeeds, Profile::Sysml),
    ("sysml-to-rst-needs", Profile::Sysml, Profile::RstNeeds),
    (
        "rst-needs-to-needs-json",
        Profile::RstNeeds,
        Profile::NeedsJson,
    ),
    (
        "needs-json-to-rst-needs",
        Profile::NeedsJson,
        Profile::RstNeeds,
    ),
    ("reqif-to-needs-config", Profile::Reqif, Profile::Toml),
    ("json-records-to-requirements", Profile::Json, Profile::Json),
    ("requirements-to-json-records", Profile::Json, Profile::Json),
];
/// Checked conversions of the header-bearing CSV profile.
pub const CSV_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    ("csv-to-jsonl-checked", Profile::Csv, Profile::Jsonl),
    ("csv-to-json-checked", Profile::Csv, Profile::Json),
    ("jsonl-to-csv-checked", Profile::Jsonl, Profile::Csv),
];
/// The conversion modes of the requirements formats (`contracts/conversion.schema.json`).
pub const REQUIREMENTS_MODES: [&str; 25] = [
    "reqif-to-json-checked",
    "json-to-reqif-checked",
    "rst-needs-to-json-checked",
    "json-to-rst-needs-checked",
    "sysml-json-to-json-checked",
    "json-to-sysml-json-checked",
    "sysml-json-to-sysml",
    "sysml-to-sysml-json",
    "sysml-json-to-reqif",
    "reqif-to-sysml-json",
    "sysml-json-to-rst-needs",
    "rst-needs-to-sysml-json",
    "sysml-to-json-checked",
    "json-to-sysml-checked",
    "reqif-to-rst-needs",
    "rst-needs-to-reqif",
    "reqif-to-sysml",
    "sysml-to-reqif",
    "rst-needs-to-sysml",
    "sysml-to-rst-needs",
    "rst-needs-to-needs-json",
    "needs-json-to-rst-needs",
    "reqif-to-needs-config",
    "json-records-to-requirements",
    "requirements-to-json-records",
];
// The plain RST alias adds two registry rows, not two new modes.
const _: () = assert!(REQUIREMENTS_CONVERSIONS.len() == REQUIREMENTS_MODES.len() + 2);
/// Whether a profile is one of the requirements formats, installed or not.
pub const fn is_requirements(profile: Profile) -> bool {
    matches!(
        profile,
        Profile::Reqif
            | Profile::Rst
            | Profile::RstNeeds
            | Profile::NeedsJson
            | Profile::Sysml
            | Profile::SysmlJson
    )
}
pub const XML_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    ("xml-to-json-checked", Profile::Xml, Profile::Json),
    ("json-to-xml-checked", Profile::Json, Profile::Xml),
    ("xml-to-xhtml-checked", Profile::Xml, Profile::Xhtml),
    ("xhtml-to-xml-checked", Profile::Xhtml, Profile::Xml),
];
/// Checked conversions between the structured data profiles.
pub const DATA_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    ("json-to-toml-checked", Profile::Json, Profile::Toml),
    ("yaml-to-json-checked", Profile::Yaml, Profile::Json),
    ("toml-to-json-checked", Profile::Toml, Profile::Json),
    ("json-to-yaml-checked", Profile::Json, Profile::Yaml),
    ("yaml-to-toml-checked", Profile::Yaml, Profile::Toml),
    ("toml-to-yaml-checked", Profile::Toml, Profile::Yaml),
    ("jsonl-to-json-checked", Profile::Jsonl, Profile::Json),
    ("json-to-jsonl-checked", Profile::Json, Profile::Jsonl),
];
/// Checked conversions between markup profiles.
pub const MARKUP_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    (
        "commonmark-to-html-checked",
        Profile::CommonMark,
        Profile::Html,
    ),
    (
        "html-to-commonmark-checked",
        Profile::Html,
        Profile::CommonMark,
    ),
];
/// Checked data and markup conversions, including feature-gated profiles.
pub fn data_conversions() -> impl Iterator<Item = &'static (&'static str, Profile, Profile)> {
    DATA_CONVERSIONS
        .iter()
        .chain(CSV_CONVERSIONS)
        .chain(MARKUP_CONVERSIONS)
        .chain(XML_CONVERSIONS)
}
/// The mode of the one conversion this build declares between two different profiles, where there is one.
pub fn conversion_mode(source: Profile, target: Profile) -> Option<&'static str> {
    if source == target {
        return None;
    }
    data_conversions()
        .chain(REQUIREMENTS_CONVERSIONS)
        .find(|(_, from, to)| *from == source && *to == target)
        .map(|(mode, ..)| *mode)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Json,
    Yaml,
    Toml,
    Jsonl,
    Csv,
    CommonMark,
    Html,
    YamlFrontmatter,
    TomlFrontmatter,
    Xml,
    Xhtml,
    /// ReqIF 1.2.
    Reqif,
    /// reStructuredText block structure; every directive is carried uninterpreted.
    Rst,
    /// reStructuredText with need directives under a Sphinx-Needs configuration resource.
    RstNeeds,
    /// The needs exchange file.
    NeedsJson,
    /// SysML v2 textual notation.
    Sysml,
    /// Systems Modeling API element array.
    SysmlJson,
}
struct ProfileDocument {
    bytes: &'static [u8],
    digest: std::sync::OnceLock<String>,
}
impl ProfileDocument {
    const fn new(bytes: &'static [u8]) -> Self {
        Self {
            bytes,
            digest: std::sync::OnceLock::new(),
        }
    }
}
impl Profile {
    fn document(self) -> &'static ProfileDocument {
        static CORE: ProfileDocument = ProfileDocument::new(regen_core::PROFILES_BYTES);
        static EXTENSIONS: [(Profile, ProfileDocument); 5] = [
            (
                Profile::Csv,
                ProfileDocument::new(include_bytes!("../contracts/csv-profile.json")),
            ),
            (
                Profile::Html,
                ProfileDocument::new(include_bytes!("../contracts/html-profile.json")),
            ),
            (Profile::Xml, ProfileDocument::new(XML_PROFILES_BYTES)),
            (Profile::Xhtml, ProfileDocument::new(XML_PROFILES_BYTES)),
            (
                Profile::SysmlJson,
                ProfileDocument::new(include_bytes!(
                    "../contracts/requirements/sysml-api-profile.json"
                )),
            ),
        ];
        EXTENSIONS
            .iter()
            .find(|(profile, _)| *profile == self)
            .map_or(&CORE, |(_, doc)| doc)
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Json => "json-rfc8259-unique-utf8",
            Self::Yaml => "yaml12-core-single-string-keys",
            Self::Toml => "toml11",
            Self::Jsonl => "jsonl-utf8-any-value",
            Self::Csv => "csv-rfc4180-header-utf8",
            Self::CommonMark => "commonmark0312",
            Self::Html => "whatwg-html-body-fragment-utf8-noscript",
            Self::YamlFrontmatter | Self::TomlFrontmatter => "commonmark0312-frontmatter",
            Self::Xml => "xml10-ns10-utf8",
            Self::Xhtml => "xhtml10-entities-utf8",
            Self::Reqif => "reqif12-xsd20110401-utf8",
            Self::Rst => "rst-docutils023-blocks",
            Self::RstNeeds => "rst-sphinx-needs92",
            Self::NeedsJson => "needs-json-format1",
            Self::Sysml => "sysml20-textual-requirements",
            Self::SysmlJson => "sysml20-api-20250201-elements",
        }
    }
    /// Contract bytes bound by this profile. An optional extension leaves the frozen core catalog unchanged.
    #[must_use]
    pub fn contract(self) -> &'static [u8] {
        self.document().bytes
    }
    /// Digest used in operation and artifact bindings for this contract.
    #[must_use]
    pub fn contract_digest(self) -> &'static str {
        let doc = self.document();
        doc.digest.get_or_init(|| regen_core::sha256(doc.bytes))
    }
    pub fn available(self) -> bool {
        match self {
            Self::Json => cfg!(feature = "json"),
            Self::Yaml => cfg!(feature = "yaml"),
            Self::Toml => cfg!(feature = "toml"),
            Self::Jsonl => cfg!(feature = "jsonl"),
            Self::Csv => cfg!(feature = "csv"),
            Self::CommonMark => cfg!(feature = "markdown"),
            Self::Html => cfg!(feature = "html-convert"),
            Self::YamlFrontmatter => cfg!(feature = "markdown") && cfg!(feature = "yaml"),
            Self::TomlFrontmatter => cfg!(feature = "markdown") && cfg!(feature = "toml"),
            Self::Xml => cfg!(feature = "xml"),
            Self::Xhtml => cfg!(feature = "xhtml"),
            // A requirements profile is available once its feature is selected and its package has implemented it.
            #[cfg(feature = "requirements")]
            _ => requirements::implemented(self),
            #[cfg(not(feature = "requirements"))]
            _ => false,
        }
    }
    #[cfg(feature = "xml")]
    pub(crate) fn grammar(self) -> Option<xml::Grammar> {
        match self {
            Self::Xml => Some(xml::Grammar::Xml),
            #[cfg(feature = "xhtml")]
            Self::Xhtml => Some(xml::Grammar::Xhtml),
            _ => None,
        }
    }
    fn require(self) -> Result<()> {
        if self.available() {
            Ok(())
        } else {
            Err(source::unsupported(
                "format_feature",
                format!("{} is not installed in this embedding", self.id()),
                0,
            ))
        }
    }
    #[cfg(feature = "markdown")]
    fn frontmatter(self) -> markdown::Frontmatter {
        match self {
            Self::YamlFrontmatter => markdown::Frontmatter::Yaml,
            Self::TomlFrontmatter => markdown::Frontmatter::Toml,
            _ => markdown::Frontmatter::None,
        }
    }
}

/// Stream frozen UnitRef views while original bytes remain borrowed. Lexical
/// leaves independently own every byte exactly once; syntax/typed parents do not
/// enter that leaf denominator. Domain obligations require a supplied schema.
pub fn source_units(
    profile: Profile,
    bytes: &[u8],
    artifact_id: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    source_units_in(
        profile,
        bytes,
        &Context::default(),
        artifact_id,
        limits,
        cancel,
        visitor,
    )
}
/// [`source_units`] under the resources of a run.
pub fn source_units_in(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    artifact_id: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    source_units_as(
        profile,
        bytes,
        context,
        false,
        artifact_id,
        limits,
        cancel,
        visitor,
    )
}
/// [`source_units_in`] with the lexical leaves and syntax units of any profile recorded as groups with exact
/// counts: one lexical unit a contiguous run, one syntax unit a type path. Typed values stay one unit each. A
/// requirements profile is always recorded so; for the others this is the record of a conversion with one.
pub fn source_units_grouped(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    artifact_id: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    source_units_as(
        profile,
        bytes,
        context,
        true,
        artifact_id,
        limits,
        cancel,
        visitor,
    )
}
#[allow(clippy::too_many_arguments)]
fn source_units_as(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    grouped: bool,
    artifact_id: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    profile.require()?;
    let _ = context;
    #[cfg(feature = "html-convert")]
    if profile == Profile::Html || (profile == Profile::CommonMark && context.html.is_some()) {
        let model = semantic::Model::parse_in(profile, bytes, context, limits, cancel)?
            .ok_or_else(|| Error::missing("the composed markup model"))?;
        return model.visit_as(
            profile,
            bytes,
            grouped,
            artifact_id,
            limits,
            cancel,
            visitor,
        );
    }
    let mut inventory = source::Inventory::new(artifact_id, bytes, limits, cancel, visitor)?;
    inventory.root(profile.id())?;
    inventory.emit(Universe::Syntax, Some(0..bytes.len()), &[])?;
    inventory.emit(Universe::TypedValues, Some(0..bytes.len()), &[])?;
    if grouped {
        inventory.begin_groups();
    }
    let result: Result<()> = match profile {
        #[cfg(feature = "yaml")]
        Profile::Yaml => yaml::source_inventory(bytes, &mut inventory),
        #[cfg(feature = "markdown")]
        Profile::CommonMark | Profile::YamlFrontmatter | Profile::TomlFrontmatter => {
            markdown::source_inventory(bytes, profile.frontmatter(), &mut inventory)
        }
        // A requirements format emits its lexical leaves and syntax units; its typed values are the tree of its view.
        #[cfg(feature = "requirements")]
        profile if requirements::is(profile) => {
            requirements::source_inventory(profile, bytes, context, &mut inventory)
                .and_then(|()| requirements::tree(profile, bytes, context, limits, cancel))
                .and_then(|tree| tree.inventory(&mut inventory, &mut semantic::Ignore, None))
        }
        _ => {
            let source = match std::str::from_utf8(bytes) {
                Ok(source) => source,
                Err(error) => {
                    inventory.emit(
                        Universe::LexicalTrivia,
                        Some(0..bytes.len()),
                        &["invalid-utf8", "unknown-original-interval"],
                    )?;
                    inventory.emit(
                        Universe::Syntax,
                        Some(error.valid_up_to()..bytes.len()),
                        &["malformed", "unknown-original-interval"],
                    )?;
                    inventory.end_groups()?;
                    return Err(Error::invalid("utf8", "malformed UTF-8").at(error.valid_up_to()));
                }
            };
            source::lexical(source, 0, &mut inventory)?;
            match profile {
                #[cfg(feature = "xml")]
                p if let Some(grammar) = p.grammar() => {
                    let doc = xml::Document::read(bytes, limits, cancel, grammar, true)?;
                    xml::inventory::syntax(bytes, grammar, limits, cancel, &mut inventory)?;
                    xml::inventory::values(&doc, bytes, &mut inventory, &mut semantic::Ignore, None)
                }
                #[cfg(feature = "json")]
                Profile::Json => json::Document::parse_with_cancel(bytes, limits, cancel)
                    .and_then(|d| json_support::inventory(&d, 0, &mut inventory)),
                #[cfg(feature = "csv")]
                Profile::Csv => csv::Document::parse(bytes, limits, cancel)
                    .and_then(|d| d.inventory(&mut inventory, &mut semantic::Ignore, None)),
                #[cfg(feature = "jsonl")]
                Profile::Jsonl => jsonl::Document::parse_with_cancel(bytes, limits, cancel)
                    .and_then(|d| d.inventory(&mut inventory)),
                #[cfg(feature = "toml")]
                Profile::Toml => toml::Document::parse_with_cancel(bytes, limits, cancel)
                    .and_then(|d| d.inventory(0, &mut inventory)),
                #[allow(unreachable_patterns)]
                _ => Err(source::unsupported(
                    "format_feature",
                    "format is not installed",
                    0,
                )),
            }
        }
    };
    // What a grouped inventory read before a failure is recorded before the malformed interval.
    let flushed = inventory.end_groups();
    if let Err(error) = &result
        && error.disposition == Disposition::InvalidInput
    {
        inventory.emit(
            Universe::Syntax,
            Some(0..bytes.len()),
            &["malformed", "unknown-original-interval"],
        )?;
    }
    result.and(flushed)
}
pub fn compare(
    profile: Profile,
    left: &[u8],
    right: &[u8],
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    compare_in(
        profile,
        left,
        right,
        &Context::default(),
        policy,
        limits,
        cancel,
    )
}
/// [`compare`] under the resources of a run.
pub fn compare_in(
    profile: Profile,
    left: &[u8],
    right: &[u8],
    context: &Context<'_>,
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    profile.require()?;
    let _ = (left, right, context, policy, limits, cancel);
    match profile {
        #[cfg(feature = "html-convert")]
        Profile::Html => {
            html_conversion::reader(context)?.compare(left, right, policy, limits, cancel)
        }
        #[cfg(feature = "xml")]
        p if let Some(grammar) = p.grammar() => xml::profile::equal(
            left,
            right,
            grammar,
            policy.trivia == EquivalencePolicyTrivia::Significant,
            limits,
            cancel,
        ),
        #[cfg(feature = "json")]
        Profile::Json => json_support::compare(left, right, policy, limits, cancel),
        #[cfg(feature = "csv")]
        Profile::Csv => csv::equal(left, right, limits, cancel),
        #[cfg(feature = "jsonl")]
        Profile::Jsonl => jsonl::compare(left, right, policy, limits, cancel),
        #[cfg(feature = "yaml")]
        Profile::Yaml => yaml::compare(left, right, policy, limits, cancel),
        #[cfg(feature = "toml")]
        Profile::Toml => toml::compare(left, right, policy, limits, cancel),
        #[cfg(feature = "markdown")]
        Profile::CommonMark | Profile::YamlFrontmatter | Profile::TomlFrontmatter => {
            markdown::compare(left, right, profile.frontmatter(), policy, limits, cancel)
        }
        #[cfg(feature = "requirements")]
        profile if requirements::is(profile) => {
            requirements::compare(profile, left, right, context, policy, limits, cancel)
        }
        #[allow(unreachable_patterns)]
        _ => Err(source::unsupported(
            "format_feature",
            "format is not installed",
            0,
        )),
    }
}
pub fn serialize(
    profile: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
    final_newline: bool,
) -> Result<Vec<u8>> {
    serialize_in(
        profile,
        bytes,
        &Context::default(),
        limits,
        cancel,
        final_newline,
    )
}
/// [`serialize`] under the resources of a run.
pub fn serialize_in(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    final_newline: bool,
) -> Result<Vec<u8>> {
    profile.require()?;
    let _ = (bytes, context, cancel);
    let output: Vec<u8> = match profile {
        Profile::Html => Err(source::unsupported(
            "conversion_profile",
            "HTML has no canonical serializer; select CommonMark as the target",
            0,
        )),
        #[cfg(feature = "xml")]
        p if let Some(grammar) = p.grammar() => {
            xml::profile::serialize_in(bytes, grammar, grammar, limits, cancel, context)
        }
        #[cfg(feature = "json")]
        Profile::Json => json_support::serialize(bytes, limits, cancel),
        #[cfg(feature = "csv")]
        Profile::Csv => {
            return csv::Document::parse(bytes, limits, cancel)?.serialize(
                final_newline,
                limits,
                cancel,
            );
        }
        #[cfg(feature = "jsonl")]
        Profile::Jsonl => {
            return jsonl::Document::parse_with_cancel(bytes, limits, cancel)?.serialize(
                final_newline,
                limits,
                cancel,
            );
        }
        #[cfg(feature = "yaml")]
        Profile::Yaml => {
            yaml::Document::parse_with_cancel(bytes, limits, cancel)?.serialize(limits, cancel)
        }
        #[cfg(feature = "toml")]
        Profile::Toml => {
            toml::Document::parse_with_cancel(bytes, limits, cancel)?.serialize(limits, cancel)
        }
        #[cfg(feature = "markdown")]
        Profile::CommonMark | Profile::YamlFrontmatter | Profile::TomlFrontmatter => {
            markdown::Document::parse_with_cancel(bytes, profile.frontmatter(), limits, cancel)?
                .serialize(limits, cancel)
        }
        #[cfg(feature = "requirements")]
        profile if requirements::is(profile) => {
            requirements::serialize(profile, bytes, context, limits, cancel)
        }
        #[allow(unreachable_patterns)]
        _ => Err(source::unsupported(
            "format_feature",
            "format is not installed",
            0,
        )),
    }?;
    finish_lines(output, final_newline, limits)
}
fn finish_lines(mut output: Vec<u8>, final_newline: bool, limits: &Limits) -> Result<Vec<u8>> {
    if final_newline && !output.ends_with(b"\n") {
        source::append(&mut output, b"\n", limits.output_bytes)?;
    }
    if !final_newline {
        while output.last() == Some(&b'\n') {
            output.pop();
        }
    }
    Ok(output)
}
pub fn render_markdown(
    profile: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    profile.require()?;
    #[cfg(feature = "markdown")]
    if matches!(
        profile,
        Profile::CommonMark | Profile::YamlFrontmatter | Profile::TomlFrontmatter
    ) {
        return markdown::Document::parse_with_cancel(
            bytes,
            profile.frontmatter(),
            limits,
            cancel,
        )?
        .render_html(limits, cancel);
    }
    let _ = (bytes, limits, cancel);
    Err(source::unsupported(
        "render_profile",
        "render requires an explicitly selected CommonMark profile",
        0,
    ))
}

#[cfg(test)]
#[test]
fn core_profile_catalog_is_frozen() {
    assert_eq!(
        regen_core::sha256(regen_core::PROFILES_BYTES),
        "64bf6137bb749ea8e5d2aad267b6bf2b2eed160b84b0d6210eef3f2db5af614c",
        "Bind a separate profile document for a new format instead of editing the core catalog."
    );
}

#[cfg(all(test, not(feature = "csv")))]
#[test]
fn csv_routes_in_a_build_without_the_reader_refuse_the_preview() {
    for &(mode, source, target) in CSV_CONVERSIONS {
        assert_eq!(conversion_mode(source, target), Some(mode));
        let missing = if source == Profile::Csv {
            source
        } else {
            target
        };
        let failure = serialize(
            missing,
            b"id\n007\n",
            &Limits::bounded(),
            &regen_core::NeverCancel,
            true,
        );
        assert!(failure.is_err_and(|error| error.code == "format_feature"));
    }
}

#[cfg(test)]
mod document_profile_tests {
    use super::{Profile, XML_CONVERSIONS, XML_PROFILES_BYTES};
    #[test]
    fn document_conversions_bind_the_declared_grammar() -> serde_json::Result<()> {
        let data: serde_json::Value = serde_json::from_slice(XML_PROFILES_BYTES)?;
        let schema: serde_json::Value = serde_json::from_slice(super::CONVERSION_SCHEMA_BYTES)?;
        let modes = schema
            .pointer("/properties/mode/enum")
            .and_then(serde_json::Value::as_array);
        for (mode, from, to) in XML_CONVERSIONS {
            assert!(
                modes.is_some_and(|items| items.iter().any(|item| item.as_str() == Some(*mode)))
            );
            for profile in [*from, *to] {
                if profile == Profile::Json {
                    assert_eq!(profile.contract(), regen_core::PROFILES_BYTES);
                } else {
                    let profiles = data.get("profiles").and_then(serde_json::Value::as_array);
                    assert!(profiles.is_some_and(|items| {
                        items.iter().any(|p| {
                            p.get("id").and_then(serde_json::Value::as_str) == Some(profile.id())
                        })
                    }));
                    assert_eq!(profile.contract(), XML_PROFILES_BYTES);
                }
            }
        }
        Ok(())
    }
}
