// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
#![cfg_attr(
    test,
    expect(
        dead_code_pub_in_binary,
        reason = "J-TEST: the unit test binary has no downstream callers of the library's public API"
    )
)]
//! Read, write and compare structured data and markup with a parser selected for each format.
//!
//! For the `regen` command, install [`regen-cli`](https://crates.io/crates/regen-cli)
//! with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).
pub const CONFIG_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/config.schema.json");
pub const XML_PROFILES_BYTES: &[u8] = include_bytes!("../contracts/xml-profiles.json");
pub const RESULT_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/results.schema.json");
pub const CONVERSION_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/conversion.schema.json");
/// The conversion policy contract of a route with a dump at either end, with every dump
/// conversion name. Present in every build, so a build without the dump formats can name the
/// feature a dump conversion needs.
pub const SQL_CONVERSION_SCHEMA_BYTES: &[u8] =
    include_bytes!("../contracts/sql-conversion.schema.json");
/// Whether `name` is a dump conversion (other than `same-profile`), in any build.
#[must_use]
pub fn sql_conversion_named(name: &str) -> bool {
    name != "same-profile"
        && serde_json::from_slice::<serde_json::Value>(SQL_CONVERSION_SCHEMA_BYTES)
            .ok()
            .and_then(|schema| schema.pointer("/properties/mode/enum").cloned())
            .and_then(|modes| modes.as_array().cloned())
            .is_some_and(|modes| modes.iter().any(|mode| mode.as_str() == Some(name)))
}
pub const LOSS_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/loss.schema.json");
pub const COMMONMARK_HTML_POLICY_BYTES: &[u8] =
    include_bytes!("../contracts/commonmark-html-policy.json");
/// Default Sphinx-Needs TOML configuration applied when converting between `rst-needs` and
/// tabular records (`csv`, `tsv`, `jsonl`) or `critx.plan/1` without an explicit `--needs-config`.
pub const DEFAULT_NEEDS_CONFIG: &[u8] =
    b"[needs]\nid_required = true\nid_regex = \"^[A-Za-z_][A-Za-z0-9_.:-]*$\"\ntitle_optional = true\n";
/// Default Sphinx-Needs TOML configuration applied when deriving `critx-cert-policy/1`
/// criteria from `rst-needs` or `needs-json` without an explicit `--needs-config`.
pub const DEFAULT_CERT_NEEDS_CONFIG: &[u8] = b"[needs]\nid_required = true\nid_regex = \"^[A-Za-z_][A-Za-z0-9_.:-]*$\"\ntitle_optional = true\nextra_options = [\"cert_check\", \"cert_path\", \"cert_pointer\", \"cert_expected\", \"cert_artifact\", \"check\", \"path\", \"pointer\", \"expected\", \"artifact_id\"]\n";
#[cfg(feature = "json")]
pub mod addressed_tree;
#[cfg(feature = "json")]
mod canonical;
#[cfg(feature = "json")]
pub mod edit;
#[cfg(feature = "json")]
use canonical::{canonical, json_value};
#[cfg(feature = "markdown")]
pub mod asciidoc;
#[cfg(feature = "csv")]
pub mod csv;
#[cfg(any(feature = "csv", feature = "report-map", kani))]
mod csv_record;
#[cfg(feature = "markdown")]
pub mod frontmatter;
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
#[cfg(feature = "reqif")]
pub mod reqifz;
#[cfg(feature = "requirements")]
pub mod requirements;
#[cfg(feature = "rst")]
pub mod rst;
#[cfg(all(feature = "rst", feature = "csv"))]
pub mod rst_csv;
#[cfg(feature = "requirements")]
#[path = "rst/markers.rs"]
mod rst_markers;
#[cfg(feature = "json")]
pub mod rules;
#[cfg(all(test, feature = "json"))]
mod schema_versions;
#[cfg(feature = "json")]
mod semantic;
#[cfg(feature = "json")]
pub use semantic::{SourceAddressPart, SourceAddressValue, SourceIndexNode, source_index};
#[cfg(feature = "report-map")]
pub mod report_map;
#[cfg(feature = "requirement-set")]
pub mod requirement_set;
#[cfg(feature = "workload")]
pub mod rollout;
pub mod route;
pub mod source;
#[cfg(any(feature = "sql", kani))]
pub mod sql;
#[cfg(feature = "workload")]
pub mod stack;
#[cfg(feature = "sysml")]
pub mod sysml;
#[cfg(feature = "sysml-json")]
pub mod sysml_json;
#[cfg(feature = "toml")]
pub mod toml;
#[cfg(all(feature = "toml", feature = "jsonl"))]
mod toml_records;
#[cfg(feature = "workload")]
pub mod workload;
#[cfg(feature = "workload")]
pub mod workload_spec;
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
    /// Select the block model only for checked RST markup peers. The JSON
    /// bridge and native RST normalization keep the Docutils document view.
    pub rst_markup: bool,
    /// The embedding's HTML reader. No reader is discovered or installed globally.
    #[cfg(feature = "html-convert")]
    pub html: Option<&'a dyn html_conversion::Reader>,
    #[cfg(feature = "sql")]
    pub sql: sql::Context<'a>,
    /// The Sphinx-Needs configuration: TOML with a `[needs]` table. Read by `rst-needs`; never by `rst`.
    pub needs_configuration: Option<&'a [u8]>,
    /// `regen.requirements-mapping/1`; `regen.records-mapping/2` for the two record conversions.
    pub mapping: Option<&'a [u8]>,
    /// `regen.requirements-loss/2`.
    pub loss: Option<&'a [u8]>,
    /// Where a conversion states what it dropped and under which named policy, and what it moved to another
    /// address of its output; absent where nobody records it.
    pub excluded: Option<&'a Exclusions>,
    /// Where a plain conversion's check leaves what it read of the artifact for the conversion of the same
    /// artifact in the same run ([`Handoff`]); absent where nothing is handed on, and then the conversion reads
    /// the artifact itself.
    pub handoff: Option<Handed<'a>>,
}
/// One run's slot for what the check of a plain conversion read: the validated view of a requirements artifact,
/// which the conversion of the same artifact takes instead of reading the artifact again. The provider's
/// embedding owns one per run, so nothing stays held after the run, also in a long-running server.
#[derive(Default)]
pub struct Handoff {
    #[cfg(feature = "requirements")]
    pub(crate) kept: std::cell::RefCell<Option<requirements::Validated>>,
}
impl std::fmt::Debug for Handoff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = f.debug_struct("Handoff");
        #[cfg(feature = "requirements")]
        out.field("holds_a_view", &self.kept.borrow().is_some());
        out.finish()
    }
}
#[cfg(feature = "requirements")]
impl Handoff {
    /// Bind a checked-view slot to these bytes. A different input cannot consume the view.
    #[must_use]
    pub fn bind<'a>(&'a self, bytes: &'a [u8]) -> Handed<'a> {
        Handed {
            slot: self,
            bytes,
            verified: None,
        }
    }
}
/// An opaque byte binding for a run's [`Handoff`].
#[derive(Clone, Copy)]
pub struct Handed<'a> {
    slot: &'a Handoff,
    bytes: &'a [u8],
    verified: Option<&'a str>,
}
impl std::fmt::Debug for Handed<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handed")
            .field("slot", &self.slot)
            .field("verified", &self.verified)
            .field("input_bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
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
                .push((from.to_owned(), Destination::from(to.to_owned()), rule));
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
/// An output pointer. Table contributions share their destination or its long item prefix.
#[derive(Clone, Debug, Eq)]
pub struct Destination {
    prefix: std::sync::Arc<String>,
    item: Option<std::sync::Arc<String>>,
    tail: Option<String>,
}
impl PartialEq for Destination {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}
impl From<String> for Destination {
    fn from(pointer: String) -> Self {
        Self {
            prefix: pointer.into(),
            item: None,
            tail: None,
        }
    }
}
impl Destination {
    // Compare or index pointers without joining their long item segment to each endpoint.
    fn last<'a>(head: &'a str, tail: &'a str) -> (&'a str, Option<&'a str>, Option<&'a str>) {
        head.rsplit_once('/')
            .map_or((head, None, Some(tail)), |(prefix, item)| {
                (prefix, Some(item), Some(tail))
            })
    }
    fn flat_key(pointer: &str) -> (&str, Option<&str>, Option<&str>) {
        pointer
            .rsplit_once('/')
            .map_or((pointer, None, None), |(head, tail)| Self::last(head, tail))
    }
    fn key(&self) -> (&str, Option<&str>, Option<&str>) {
        match (self.item.as_deref(), self.tail.as_deref()) {
            (Some(item), Some(tail)) => (&self.prefix, Some(item), Some(tail)),
            (None, Some(tail)) => Self::last(&self.prefix, tail),
            (Some(item), None) => Self::last(&self.prefix, item),
            (None, None) => Self::flat_key(&self.prefix),
        }
    }
    #[cfg(feature = "requirements")]
    fn child(&self, token: String) -> Self {
        Self {
            prefix: self.prefix.clone(),
            item: self.item.clone(),
            tail: Some(token),
        }
    }
    #[must_use]
    pub fn pointer(&self) -> std::borrow::Cow<'_, str> {
        match (self.item.as_deref(), self.tail.as_deref()) {
            (None, None) => std::borrow::Cow::Borrowed(self.prefix.as_str()),
            (Some(item), Some(tail)) => format!("{}/{item}/{tail}", self.prefix).into(),
            (Some(item), None) => format!("{}/{item}", self.prefix).into(),
            (None, Some(tail)) => format!("{}/{tail}", self.prefix).into(),
        }
    }
}
/// The statements of one conversion about what it dropped (address of a source value, named policy, rule) and
/// what it moved (address in the source, address in the output, rule).
#[derive(Debug, Default)]
pub struct Exclusions {
    excluded: std::cell::RefCell<Vec<(String, String, Option<usize>)>>,
    moved: std::cell::RefCell<Vec<(String, Destination, usize)>>,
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
    pub fn take_moved(&self) -> std::collections::BTreeMap<String, Vec<(Destination, usize)>> {
        let mut found: std::collections::BTreeMap<String, Vec<(Destination, usize)>> =
            std::collections::BTreeMap::new();
        for (from, to, rule) in self.moved.borrow_mut().drain(..) {
            let statements = found.entry(from).or_default();
            if !statements.iter().any(|(path, r)| path == &to && *r == rule) {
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
    ("json-table-to-requirements", Profile::Json, Profile::Json),
    ("csv-table-to-requirements", Profile::Csv, Profile::Json),
    ("tsv-table-to-requirements", Profile::Tsv, Profile::Json),
    ("jsonl-table-to-requirements", Profile::Jsonl, Profile::Json),
    ("requirements-to-json-records", Profile::Json, Profile::Json),
];
/// Checked conversions of header-bearing CSV and TSV tables.
pub const CSV_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    ("csv-to-jsonl-checked", Profile::Csv, Profile::Jsonl),
    ("csv-to-json-checked", Profile::Csv, Profile::Json),
    ("jsonl-to-csv-checked", Profile::Jsonl, Profile::Csv),
    ("json-to-csv-checked", Profile::Json, Profile::Csv),
    ("tsv-to-csv-checked", Profile::Tsv, Profile::Csv),
    ("csv-to-tsv-checked", Profile::Csv, Profile::Tsv),
    ("tsv-to-jsonl-checked", Profile::Tsv, Profile::Jsonl),
    ("tsv-to-json-checked", Profile::Tsv, Profile::Json),
    ("jsonl-to-tsv-checked", Profile::Jsonl, Profile::Tsv),
    ("json-to-tsv-checked", Profile::Json, Profile::Tsv),
];
/// The conversion modes of the requirements formats (`contracts/conversion.schema.json`).
pub const REQUIREMENTS_MODES: [&str; 29] = [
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
    "json-table-to-requirements",
    "csv-table-to-requirements",
    "tsv-table-to-requirements",
    "jsonl-table-to-requirements",
    "requirements-to-json-records",
];
// The plain RST alias adds two registry rows, not two new modes.
const _: () = assert!(REQUIREMENTS_CONVERSIONS.len() == REQUIREMENTS_MODES.len() + 2);
/// Whether a profile is one of the requirements formats, installed or not.
pub const fn is_requirements(profile: Profile) -> bool {
    matches!(
        profile,
        Profile::Reqif
            | Profile::RstNeeds
            | Profile::NeedsJson
            | Profile::Sysml
            | Profile::SysmlJson
    )
}
/// Formats with a document view, including the plain RST to JSON bridge.
pub const fn has_document_view(profile: Profile) -> bool {
    is_requirements(profile) || matches!(profile, Profile::Rst)
}
/// Select by endpoints, never by scanning the input for a directive.
pub const fn rst_markup_pair(a: Profile, b: Profile) -> bool {
    use Profile::{AsciiDoc, CommonMark, Html, Rst};
    matches!(
        (a, b),
        (Rst, AsciiDoc | CommonMark | Html) | (AsciiDoc | CommonMark | Html, Rst)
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
/// The single `records` array of tables.
pub const TOML_RECORD_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    ("toml-to-jsonl-checked", Profile::Toml, Profile::Jsonl),
    ("jsonl-to-toml-checked", Profile::Jsonl, Profile::Toml),
    ("toml-to-csv-checked", Profile::Toml, Profile::Csv),
    ("csv-to-toml-checked", Profile::Csv, Profile::Toml),
    ("toml-to-tsv-checked", Profile::Toml, Profile::Tsv),
    ("tsv-to-toml-checked", Profile::Tsv, Profile::Toml),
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
    (
        "asciidoc-to-commonmark-checked",
        Profile::AsciiDoc,
        Profile::CommonMark,
    ),
    (
        "commonmark-to-asciidoc-checked",
        Profile::CommonMark,
        Profile::AsciiDoc,
    ),
    ("asciidoc-to-html-checked", Profile::AsciiDoc, Profile::Html),
    ("html-to-asciidoc-checked", Profile::Html, Profile::AsciiDoc),
    (
        "rst-to-commonmark-checked",
        Profile::Rst,
        Profile::CommonMark,
    ),
    (
        "commonmark-to-rst-checked",
        Profile::CommonMark,
        Profile::Rst,
    ),
    ("rst-to-asciidoc-checked", Profile::Rst, Profile::AsciiDoc),
    ("asciidoc-to-rst-checked", Profile::AsciiDoc, Profile::Rst),
    ("rst-to-html-checked", Profile::Rst, Profile::Html),
    ("html-to-rst-checked", Profile::Html, Profile::Rst),
    ("csv-to-html-checked", Profile::Csv, Profile::Html),
    ("html-to-csv-checked", Profile::Html, Profile::Csv),
    ("html-to-xhtml-checked", Profile::Html, Profile::Xhtml),
    ("xhtml-to-html-checked", Profile::Xhtml, Profile::Html),
];
/// Checked bidirectional requirement-row projections between Sphinx-Needs RST and CSV.
pub const REQUIREMENTS_RECORD_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    ("rst-needs-to-csv-checked", Profile::RstNeeds, Profile::Csv),
    ("csv-to-rst-needs-checked", Profile::Csv, Profile::RstNeeds),
];
/// Checked conversions for YAML and TOML frontmatter CommonMark documents.
pub const FRONTMATTER_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    (
        "yaml-frontmatter-to-toml-frontmatter",
        Profile::YamlFrontmatter,
        Profile::TomlFrontmatter,
    ),
    (
        "toml-frontmatter-to-yaml-frontmatter",
        Profile::TomlFrontmatter,
        Profile::YamlFrontmatter,
    ),
    (
        "yaml-frontmatter-to-json-checked",
        Profile::YamlFrontmatter,
        Profile::Json,
    ),
    (
        "json-to-yaml-frontmatter-checked",
        Profile::Json,
        Profile::YamlFrontmatter,
    ),
    (
        "toml-frontmatter-to-json-checked",
        Profile::TomlFrontmatter,
        Profile::Json,
    ),
    (
        "json-to-toml-frontmatter-checked",
        Profile::Json,
        Profile::TomlFrontmatter,
    ),
];
macro_rules! workload_routes {
    (@cross $src_name:literal $src:ident; $(($dst_name:literal, $dst:ident)),+ $(,)?) => {
        &[
            $(
                (
                    concat!($src_name, "-to-", $dst_name, "-checked"),
                    Profile::$src,
                    Profile::$dst,
                ),
            )+
            (concat!($src_name, "-to-json-checked"), Profile::$src, Profile::Json),
            (concat!("json-to-", $src_name, "-checked"), Profile::Json, Profile::$src),
            (concat!($src_name, "-to-yaml-checked"), Profile::$src, Profile::Yaml),
            (concat!("yaml-to-", $src_name, "-checked"), Profile::Yaml, Profile::$src),
            (concat!($src_name, "-to-toml-checked"), Profile::$src, Profile::Toml),
            (concat!("toml-to-", $src_name, "-checked"), Profile::Toml, Profile::$src),
        ]
    };
}
const WL_COMPOSE: &[(&str, Profile, Profile)] = workload_routes!(@cross "compose" Compose; ("quadlet", Quadlet), ("k8s", K8s), ("pod", Pod), ("nixos", Nixos), ("ansible", Ansible), ("terraform", Terraform), ("puppet", Puppet), ("chef", Chef), ("salt", Salt));
const WL_QUADLET: &[(&str, Profile, Profile)] = workload_routes!(@cross "quadlet" Quadlet; ("compose", Compose), ("k8s", K8s), ("pod", Pod), ("nixos", Nixos), ("ansible", Ansible), ("terraform", Terraform), ("puppet", Puppet), ("chef", Chef), ("salt", Salt));
const WL_K8S: &[(&str, Profile, Profile)] = workload_routes!(@cross "k8s" K8s; ("compose", Compose), ("quadlet", Quadlet), ("pod", Pod), ("nixos", Nixos), ("ansible", Ansible), ("terraform", Terraform), ("puppet", Puppet), ("chef", Chef), ("salt", Salt));
const WL_POD: &[(&str, Profile, Profile)] = workload_routes!(@cross "pod" Pod; ("compose", Compose), ("quadlet", Quadlet), ("k8s", K8s), ("nixos", Nixos), ("ansible", Ansible), ("terraform", Terraform), ("puppet", Puppet), ("chef", Chef), ("salt", Salt));
const WL_NIXOS: &[(&str, Profile, Profile)] = workload_routes!(@cross "nixos" Nixos; ("compose", Compose), ("quadlet", Quadlet), ("k8s", K8s), ("pod", Pod), ("ansible", Ansible), ("terraform", Terraform), ("puppet", Puppet), ("chef", Chef), ("salt", Salt));
const WL_ANSIBLE: &[(&str, Profile, Profile)] = workload_routes!(@cross "ansible" Ansible; ("compose", Compose), ("quadlet", Quadlet), ("k8s", K8s), ("pod", Pod), ("nixos", Nixos), ("terraform", Terraform), ("puppet", Puppet), ("chef", Chef), ("salt", Salt));
const WL_TERRAFORM: &[(&str, Profile, Profile)] = workload_routes!(@cross "terraform" Terraform; ("compose", Compose), ("quadlet", Quadlet), ("k8s", K8s), ("pod", Pod), ("nixos", Nixos), ("ansible", Ansible), ("puppet", Puppet), ("chef", Chef), ("salt", Salt));
const WL_PUPPET: &[(&str, Profile, Profile)] = workload_routes!(@cross "puppet" Puppet; ("compose", Compose), ("quadlet", Quadlet), ("k8s", K8s), ("pod", Pod), ("nixos", Nixos), ("ansible", Ansible), ("terraform", Terraform), ("chef", Chef), ("salt", Salt));
const WL_CHEF: &[(&str, Profile, Profile)] = workload_routes!(@cross "chef" Chef; ("compose", Compose), ("quadlet", Quadlet), ("k8s", K8s), ("pod", Pod), ("nixos", Nixos), ("ansible", Ansible), ("terraform", Terraform), ("puppet", Puppet), ("salt", Salt));
const WL_SALT: &[(&str, Profile, Profile)] = workload_routes!(@cross "salt" Salt; ("compose", Compose), ("quadlet", Quadlet), ("k8s", K8s), ("pod", Pod), ("nixos", Nixos), ("ansible", Ansible), ("terraform", Terraform), ("puppet", Puppet), ("chef", Chef));

const WL_COMPOSE_RECORDS: &[(&str, Profile, Profile)] = &[
    ("compose-to-csv-checked", Profile::Compose, Profile::Csv),
    ("csv-to-compose-checked", Profile::Csv, Profile::Compose),
    ("compose-to-jsonl-checked", Profile::Compose, Profile::Jsonl),
    ("jsonl-to-compose-checked", Profile::Jsonl, Profile::Compose),
];

const fn build_workload_conversions() -> [(&'static str, Profile, Profile); 154] {
    let groups: [&[(&str, Profile, Profile)]; 11] = [
        WL_COMPOSE,
        WL_COMPOSE_RECORDS,
        WL_QUADLET,
        WL_K8S,
        WL_POD,
        WL_NIXOS,
        WL_ANSIBLE,
        WL_TERRAFORM,
        WL_PUPPET,
        WL_CHEF,
        WL_SALT,
    ];
    let mut out = [("", Profile::Json, Profile::Json); 154];
    let mut idx = 0;
    let mut g = 0;
    while g < 11 {
        let slice = groups[g];
        let mut i = 0;
        while i < slice.len() {
            out[idx] = slice[i];
            idx += 1;
            i += 1;
        }
        g += 1;
    }
    assert!(idx == 154);
    out
}
const WORKLOAD_CONVERSIONS_ARRAY: [(&str, Profile, Profile); 154] = build_workload_conversions();
/// Checked bidirectional conversions across all 10 deployment/IaC/CM profiles and JSON, YAML and TOML.
pub const WORKLOAD_CONVERSIONS: &[(&str, Profile, Profile)] = &WORKLOAD_CONVERSIONS_ARRAY;

/// Whether a profile is one of the 10 deployment/IaC/CM formats, installed or not.
#[must_use]
pub const fn is_workload(profile: Profile) -> bool {
    matches!(
        profile,
        Profile::Compose
            | Profile::Quadlet
            | Profile::K8s
            | Profile::Pod
            | Profile::Nixos
            | Profile::Ansible
            | Profile::Terraform
            | Profile::Puppet
            | Profile::Chef
            | Profile::Salt
    )
}

#[cfg(feature = "foundation")]
pub mod foundation;
#[must_use]
pub const fn is_foundation(p: Profile) -> bool {
    matches!(
        p,
        Profile::CritxInventory
            | Profile::CritxPacket
            | Profile::CritxBinder
            | Profile::CritxPlan
            | Profile::CritxAddBundle
            | Profile::CritxRecord
    )
}
pub const FOUNDATION_PROFILES: &[Profile] = &[
    Profile::CritxInventory,
    Profile::CritxPacket,
    Profile::CritxBinder,
    Profile::CritxPlan,
    Profile::CritxAddBundle,
    Profile::CritxRecord,
];
pub const FOUNDATION_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    (
        "critx-inventory-to-json-checked",
        Profile::CritxInventory,
        Profile::Json,
    ),
    (
        "critx-inventory-to-yaml-checked",
        Profile::CritxInventory,
        Profile::Yaml,
    ),
    (
        "critx-inventory-to-toml-checked",
        Profile::CritxInventory,
        Profile::Toml,
    ),
    (
        "critx-packet-to-json-checked",
        Profile::CritxPacket,
        Profile::Json,
    ),
    (
        "critx-packet-to-yaml-checked",
        Profile::CritxPacket,
        Profile::Yaml,
    ),
    (
        "critx-packet-to-toml-checked",
        Profile::CritxPacket,
        Profile::Toml,
    ),
    (
        "critx-binder-to-json-checked",
        Profile::CritxBinder,
        Profile::Json,
    ),
    (
        "critx-binder-to-yaml-checked",
        Profile::CritxBinder,
        Profile::Yaml,
    ),
    (
        "critx-binder-to-toml-checked",
        Profile::CritxBinder,
        Profile::Toml,
    ),
    (
        "critx-plan-to-json-checked",
        Profile::CritxPlan,
        Profile::Json,
    ),
    (
        "critx-plan-to-yaml-checked",
        Profile::CritxPlan,
        Profile::Yaml,
    ),
    (
        "critx-plan-to-toml-checked",
        Profile::CritxPlan,
        Profile::Toml,
    ),
    (
        "critx-add-bundle-to-json-checked",
        Profile::CritxAddBundle,
        Profile::Json,
    ),
    (
        "critx-add-bundle-to-yaml-checked",
        Profile::CritxAddBundle,
        Profile::Yaml,
    ),
    (
        "critx-add-bundle-to-toml-checked",
        Profile::CritxAddBundle,
        Profile::Toml,
    ),
    (
        "critx-record-to-json-checked",
        Profile::CritxRecord,
        Profile::Json,
    ),
    (
        "critx-record-to-yaml-checked",
        Profile::CritxRecord,
        Profile::Yaml,
    ),
    (
        "critx-record-to-toml-checked",
        Profile::CritxRecord,
        Profile::Toml,
    ),
    (
        "critx-record-to-csv-checked",
        Profile::CritxRecord,
        Profile::Csv,
    ),
    (
        "critx-record-to-jsonl-checked",
        Profile::CritxRecord,
        Profile::Jsonl,
    ),
    (
        "critx-record-to-critx-inventory-checked",
        Profile::CritxRecord,
        Profile::CritxInventory,
    ),
    (
        "critx-record-to-critx-packet-checked",
        Profile::CritxRecord,
        Profile::CritxPacket,
    ),
    (
        "critx-record-to-critx-binder-checked",
        Profile::CritxRecord,
        Profile::CritxBinder,
    ),
    (
        "critx-record-to-critx-plan-checked",
        Profile::CritxRecord,
        Profile::CritxPlan,
    ),
    (
        "critx-record-to-critx-add-bundle-checked",
        Profile::CritxRecord,
        Profile::CritxAddBundle,
    ),
    (
        "critx-inventory-to-jsonl-checked",
        Profile::CritxInventory,
        Profile::Jsonl,
    ),
    (
        "critx-inventory-to-csv-checked",
        Profile::CritxInventory,
        Profile::Csv,
    ),
    (
        "critx-inventory-to-critx-packet-checked",
        Profile::CritxInventory,
        Profile::CritxPacket,
    ),
    (
        "json-to-critx-inventory-checked",
        Profile::Json,
        Profile::CritxInventory,
    ),
    (
        "yaml-to-critx-inventory-checked",
        Profile::Yaml,
        Profile::CritxInventory,
    ),
    (
        "toml-to-critx-inventory-checked",
        Profile::Toml,
        Profile::CritxInventory,
    ),
    (
        "json-to-critx-packet-checked",
        Profile::Json,
        Profile::CritxPacket,
    ),
    (
        "yaml-to-critx-packet-checked",
        Profile::Yaml,
        Profile::CritxPacket,
    ),
    (
        "toml-to-critx-packet-checked",
        Profile::Toml,
        Profile::CritxPacket,
    ),
    (
        "json-to-critx-binder-checked",
        Profile::Json,
        Profile::CritxBinder,
    ),
    (
        "yaml-to-critx-binder-checked",
        Profile::Yaml,
        Profile::CritxBinder,
    ),
    (
        "toml-to-critx-binder-checked",
        Profile::Toml,
        Profile::CritxBinder,
    ),
    (
        "json-to-critx-plan-checked",
        Profile::Json,
        Profile::CritxPlan,
    ),
    (
        "yaml-to-critx-plan-checked",
        Profile::Yaml,
        Profile::CritxPlan,
    ),
    (
        "toml-to-critx-plan-checked",
        Profile::Toml,
        Profile::CritxPlan,
    ),
    (
        "json-to-critx-add-bundle-checked",
        Profile::Json,
        Profile::CritxAddBundle,
    ),
    (
        "yaml-to-critx-add-bundle-checked",
        Profile::Yaml,
        Profile::CritxAddBundle,
    ),
    (
        "toml-to-critx-add-bundle-checked",
        Profile::Toml,
        Profile::CritxAddBundle,
    ),
    (
        "json-to-critx-record-checked",
        Profile::Json,
        Profile::CritxRecord,
    ),
    (
        "yaml-to-critx-record-checked",
        Profile::Yaml,
        Profile::CritxRecord,
    ),
    (
        "toml-to-critx-record-checked",
        Profile::Toml,
        Profile::CritxRecord,
    ),
    (
        "critx-inventory-to-critx-record-checked",
        Profile::CritxInventory,
        Profile::CritxRecord,
    ),
    (
        "critx-packet-to-critx-record-checked",
        Profile::CritxPacket,
        Profile::CritxRecord,
    ),
    (
        "critx-binder-to-critx-record-checked",
        Profile::CritxBinder,
        Profile::CritxRecord,
    ),
    (
        "critx-plan-to-critx-record-checked",
        Profile::CritxPlan,
        Profile::CritxRecord,
    ),
    (
        "critx-add-bundle-to-critx-record-checked",
        Profile::CritxAddBundle,
        Profile::CritxRecord,
    ),
    (
        "jsonl-to-critx-inventory-checked",
        Profile::Jsonl,
        Profile::CritxInventory,
    ),
    (
        "csv-to-critx-inventory-checked",
        Profile::Csv,
        Profile::CritxInventory,
    ),
    (
        "critx-packet-to-critx-inventory-checked",
        Profile::CritxPacket,
        Profile::CritxInventory,
    ),
    (
        "critx-add-bundle-to-critx-inventory-checked",
        Profile::CritxAddBundle,
        Profile::CritxInventory,
    ),
    (
        "critx-add-bundle-to-critx-packet-checked",
        Profile::CritxAddBundle,
        Profile::CritxPacket,
    ),
    (
        "compose-to-critx-inventory-checked",
        Profile::Compose,
        Profile::CritxInventory,
    ),
    (
        "critx-plan-to-rst-needs-checked",
        Profile::CritxPlan,
        Profile::RstNeeds,
    ),
];

#[cfg(feature = "foundation")]
pub mod cert;
#[must_use]
pub const fn is_cert(p: Profile) -> bool {
    matches!(
        p,
        Profile::CertPolicy
            | Profile::CertTestDiscovery
            | Profile::CertAssuranceCase
            | Profile::CertExamination
    )
}
pub const CERT_PROFILES: &[Profile] = &[
    Profile::CertPolicy,
    Profile::CertTestDiscovery,
    Profile::CertAssuranceCase,
    Profile::CertExamination,
];
pub const CERT_CONVERSIONS: &[(&str, Profile, Profile)] = &[
    (
        "csv-to-critx-plan-checked",
        Profile::Csv,
        Profile::CritxPlan,
    ),
    (
        "csv-to-critx-examination-checked",
        Profile::Csv,
        Profile::CertExamination,
    ),
    (
        "csv-to-critx-assurance-case-checked",
        Profile::Csv,
        Profile::CertAssuranceCase,
    ),
    (
        "critx-assurance-case-to-csv-checked",
        Profile::CertAssuranceCase,
        Profile::Csv,
    ),
    (
        "critx-assurance-case-to-critx-inventory-checked",
        Profile::CertAssuranceCase,
        Profile::CritxInventory,
    ),
    (
        "critx-assurance-case-to-rst-needs-checked",
        Profile::CertAssuranceCase,
        Profile::RstNeeds,
    ),
    (
        "critx-cert-policy-to-rst-needs-checked",
        Profile::CertPolicy,
        Profile::RstNeeds,
    ),
    (
        "critx-cert-policy-to-json-checked",
        Profile::CertPolicy,
        Profile::Json,
    ),
    (
        "critx-cert-policy-to-yaml-checked",
        Profile::CertPolicy,
        Profile::Yaml,
    ),
    (
        "critx-cert-policy-to-toml-checked",
        Profile::CertPolicy,
        Profile::Toml,
    ),
    (
        "critx-test-discovery-to-json-checked",
        Profile::CertTestDiscovery,
        Profile::Json,
    ),
    (
        "critx-test-discovery-to-yaml-checked",
        Profile::CertTestDiscovery,
        Profile::Yaml,
    ),
    (
        "critx-test-discovery-to-toml-checked",
        Profile::CertTestDiscovery,
        Profile::Toml,
    ),
    (
        "critx-assurance-case-to-json-checked",
        Profile::CertAssuranceCase,
        Profile::Json,
    ),
    (
        "critx-assurance-case-to-yaml-checked",
        Profile::CertAssuranceCase,
        Profile::Yaml,
    ),
    (
        "critx-assurance-case-to-toml-checked",
        Profile::CertAssuranceCase,
        Profile::Toml,
    ),
    (
        "critx-examination-to-json-checked",
        Profile::CertExamination,
        Profile::Json,
    ),
    (
        "critx-examination-to-yaml-checked",
        Profile::CertExamination,
        Profile::Yaml,
    ),
    (
        "critx-examination-to-toml-checked",
        Profile::CertExamination,
        Profile::Toml,
    ),
    (
        "json-to-critx-cert-policy-checked",
        Profile::Json,
        Profile::CertPolicy,
    ),
    (
        "yaml-to-critx-cert-policy-checked",
        Profile::Yaml,
        Profile::CertPolicy,
    ),
    (
        "toml-to-critx-cert-policy-checked",
        Profile::Toml,
        Profile::CertPolicy,
    ),
    (
        "json-to-critx-test-discovery-checked",
        Profile::Json,
        Profile::CertTestDiscovery,
    ),
    (
        "yaml-to-critx-test-discovery-checked",
        Profile::Yaml,
        Profile::CertTestDiscovery,
    ),
    (
        "toml-to-critx-test-discovery-checked",
        Profile::Toml,
        Profile::CertTestDiscovery,
    ),
    (
        "json-to-critx-assurance-case-checked",
        Profile::Json,
        Profile::CertAssuranceCase,
    ),
    (
        "yaml-to-critx-assurance-case-checked",
        Profile::Yaml,
        Profile::CertAssuranceCase,
    ),
    (
        "toml-to-critx-assurance-case-checked",
        Profile::Toml,
        Profile::CertAssuranceCase,
    ),
    (
        "json-to-critx-examination-checked",
        Profile::Json,
        Profile::CertExamination,
    ),
    (
        "yaml-to-critx-examination-checked",
        Profile::Yaml,
        Profile::CertExamination,
    ),
    (
        "toml-to-critx-examination-checked",
        Profile::Toml,
        Profile::CertExamination,
    ),
    (
        "critx-cert-policy-to-critx-record-checked",
        Profile::CertPolicy,
        Profile::CritxRecord,
    ),
    (
        "critx-record-to-critx-cert-policy-checked",
        Profile::CritxRecord,
        Profile::CertPolicy,
    ),
    (
        "critx-test-discovery-to-critx-record-checked",
        Profile::CertTestDiscovery,
        Profile::CritxRecord,
    ),
    (
        "critx-record-to-critx-test-discovery-checked",
        Profile::CritxRecord,
        Profile::CertTestDiscovery,
    ),
    (
        "critx-assurance-case-to-critx-record-checked",
        Profile::CertAssuranceCase,
        Profile::CritxRecord,
    ),
    (
        "critx-record-to-critx-assurance-case-checked",
        Profile::CritxRecord,
        Profile::CertAssuranceCase,
    ),
    (
        "critx-examination-to-critx-record-checked",
        Profile::CertExamination,
        Profile::CritxRecord,
    ),
    (
        "critx-record-to-critx-examination-checked",
        Profile::CritxRecord,
        Profile::CertExamination,
    ),
    (
        "critx-cert-policy-to-csv-checked",
        Profile::CertPolicy,
        Profile::Csv,
    ),
    (
        "csv-to-critx-cert-policy-checked",
        Profile::Csv,
        Profile::CertPolicy,
    ),
    (
        "critx-test-discovery-to-csv-checked",
        Profile::CertTestDiscovery,
        Profile::Csv,
    ),
    (
        "csv-to-critx-test-discovery-checked",
        Profile::Csv,
        Profile::CertTestDiscovery,
    ),
    (
        "critx-examination-to-csv-checked",
        Profile::CertExamination,
        Profile::Csv,
    ),
    (
        "critx-examination-to-rst-needs-checked",
        Profile::CertExamination,
        Profile::RstNeeds,
    ),
    (
        "critx-examination-to-critx-inventory-checked",
        Profile::CertExamination,
        Profile::CritxInventory,
    ),
    (
        "reqif-to-critx-cert-policy-checked",
        Profile::Reqif,
        Profile::CertPolicy,
    ),
    (
        "rst-needs-to-critx-cert-policy-checked",
        Profile::RstNeeds,
        Profile::CertPolicy,
    ),
    (
        "needs-json-to-critx-cert-policy-checked",
        Profile::NeedsJson,
        Profile::CertPolicy,
    ),
    (
        "sysml-to-critx-cert-policy-checked",
        Profile::Sysml,
        Profile::CertPolicy,
    ),
    (
        "sysml-json-to-critx-cert-policy-checked",
        Profile::SysmlJson,
        Profile::CertPolicy,
    ),
    (
        "critx-plan-to-critx-cert-policy-checked",
        Profile::CritxPlan,
        Profile::CertPolicy,
    ),
    (
        "compose-to-critx-cert-policy-checked",
        Profile::Compose,
        Profile::CertPolicy,
    ),
    (
        "quadlet-to-critx-cert-policy-checked",
        Profile::Quadlet,
        Profile::CertPolicy,
    ),
    (
        "k8s-to-critx-cert-policy-checked",
        Profile::K8s,
        Profile::CertPolicy,
    ),
    (
        "pod-to-critx-cert-policy-checked",
        Profile::Pod,
        Profile::CertPolicy,
    ),
    (
        "nixos-to-critx-cert-policy-checked",
        Profile::Nixos,
        Profile::CertPolicy,
    ),
    (
        "ansible-to-critx-cert-policy-checked",
        Profile::Ansible,
        Profile::CertPolicy,
    ),
    (
        "terraform-to-critx-cert-policy-checked",
        Profile::Terraform,
        Profile::CertPolicy,
    ),
    (
        "puppet-to-critx-cert-policy-checked",
        Profile::Puppet,
        Profile::CertPolicy,
    ),
    (
        "chef-to-critx-cert-policy-checked",
        Profile::Chef,
        Profile::CertPolicy,
    ),
    (
        "salt-to-critx-cert-policy-checked",
        Profile::Salt,
        Profile::CertPolicy,
    ),
    (
        "critx-assurance-case-to-critx-cert-policy-checked",
        Profile::CertAssuranceCase,
        Profile::CertPolicy,
    ),
];
// A single declaration list supplies discovery and the selector's adjacency index.
const DATA_GROUPS: &[&[(&str, Profile, Profile)]] = &[
    DATA_CONVERSIONS,
    CSV_CONVERSIONS,
    TOML_RECORD_CONVERSIONS,
    MARKUP_CONVERSIONS,
    FRONTMATTER_CONVERSIONS,
    XML_CONVERSIONS,
    WORKLOAD_CONVERSIONS,
    REQUIREMENTS_RECORD_CONVERSIONS,
    FOUNDATION_CONVERSIONS,
    CERT_CONVERSIONS,
    #[cfg(any(feature = "sql", kani))]
    sql::PAIRS,
];
/// Checked data, markup, frontmatter and deployment conversions, including feature-gated profiles.
pub fn data_conversions() -> impl Iterator<Item = &'static (&'static str, Profile, Profile)> {
    DATA_GROUPS.iter().flat_map(|group| group.iter())
}
/// The conversion policy contract a route binds: its id and bytes. Only a route with a dump at
/// either end binds the dump contract; every other route binds [`CONVERSION_SCHEMA_BYTES`].
#[must_use]
pub fn conversion_contract(source: Profile, target: Profile) -> (&'static str, &'static [u8]) {
    #[cfg(feature = "sql")]
    if sql::is_dump(source) || sql::is_dump(target) {
        return sql::conversion_schema(source, target);
    }
    let _ = (source, target);
    ("urn:regen:formats:conversion:1", CONVERSION_SCHEMA_BYTES)
}
/// The mode of the one conversion this build declares between two different profiles, where there is one.
pub fn conversion_mode(source: Profile, target: Profile) -> Option<&'static str> {
    if source == target {
        return None;
    }
    route::Route::select(None, source, target).map(|route| route.key().0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Json,
    Yaml,
    Toml,
    Jsonl,
    Csv,
    Tsv,
    SqlPg,
    SqlSqlite,
    CommonMark,
    AsciiDoc,
    /// Plain Docutils markup. The JSON bridge retains opaque blocks.
    Rst,
    Html,
    YamlFrontmatter,
    TomlFrontmatter,
    Xml,
    Xhtml,
    /// ReqIF 1.2.
    Reqif,
    /// reStructuredText with need directives under a Sphinx-Needs configuration resource.
    RstNeeds,
    /// The needs exchange file.
    NeedsJson,
    /// SysML v2 textual notation.
    Sysml,
    /// Systems Modeling API element array.
    SysmlJson,
    /// Docker / OCI Compose multi-service YAML.
    Compose,
    /// Podman Quadlet systemd `.container` unit files.
    Quadlet,
    /// Kubernetes multi-document Deployment/Service/ConfigMap YAML.
    K8s,
    /// Standalone Kubernetes/Podman Pod v1 JSON.
    Pod,
    /// NixOS `virtualisation.oci-containers` JSON options.
    Nixos,
    /// Ansible container playbook YAML.
    Ansible,
    /// Terraform / OpenTofu HCL2 container resource configuration.
    Terraform,
    /// Puppet container resource manifest (`.pp`).
    Puppet,
    /// Chef container recipe (`.rb`).
    Chef,
    /// SaltStack `docker_container.running` SLS YAML (`.sls`).
    Salt,
    CritxInventory,
    CritxPacket,
    CritxBinder,
    CritxPlan,
    CritxAddBundle,
    CritxRecord,
    CertPolicy,
    CertTestDiscovery,
    CertAssuranceCase,
    CertExamination,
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
        static EXTENSIONS: [(Profile, ProfileDocument); 9] = [
            (
                Profile::Reqif,
                ProfileDocument::new(regen_core::CURRENT_PROFILES_BYTES),
            ),
            (
                Profile::Csv,
                ProfileDocument::new(include_bytes!("../contracts/csv-profile.json")),
            ),
            (
                Profile::Tsv,
                ProfileDocument::new(include_bytes!("../contracts/tsv-profile.json")),
            ),
            (
                Profile::AsciiDoc,
                ProfileDocument::new(include_bytes!("../contracts/asciidoc-profile.json")),
            ),
            (
                Profile::Rst,
                ProfileDocument::new(include_bytes!("../contracts/rst-profile.json")),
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
        if is_foundation(self) {
            static FOUNDATION: ProfileDocument =
                ProfileDocument::new(include_bytes!("../contracts/foundation-profiles.json"));
            return &FOUNDATION;
        }
        if is_cert(self) {
            static CERT: ProfileDocument =
                ProfileDocument::new(include_bytes!("../contracts/cert-profiles.json"));
            return &CERT;
        }
        if is_workload(self) {
            static WORKLOAD: ProfileDocument =
                ProfileDocument::new(include_bytes!("../contracts/workload-profiles.json"));
            return &WORKLOAD;
        }
        #[cfg(feature = "sql")]
        if sql::is_dump(self) {
            static SQL: ProfileDocument =
                ProfileDocument::new(include_bytes!("../contracts/sql-profiles.json"));
            return &SQL;
        }
        EXTENSIONS
            .iter()
            .find(|(profile, _)| *profile == self)
            .map_or(&CORE, |(_, doc)| doc)
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::CritxInventory => "critx-inventory",
            Self::CritxPacket => "critx-packet",
            Self::CritxBinder => "critx-binder",
            Self::CritxPlan => "critx-plan",
            Self::CritxAddBundle => "critx-add-bundle",
            Self::CritxRecord => "critx-record",
            Self::CertPolicy => "critx-cert-policy",
            Self::CertTestDiscovery => "critx-test-discovery",
            Self::CertAssuranceCase => "critx-assurance-case",
            Self::CertExamination => "critx-examination",
            Self::Json => "json-rfc8259-unique-utf8",
            Self::Yaml => "yaml12-core-single-string-keys",
            Self::Toml => "toml11",
            Self::Jsonl => "jsonl-utf8-any-value",
            Self::Csv => "csv-rfc4180-header-utf8",
            Self::Tsv => "tsv-header-utf8",
            Self::SqlPg => "sql-pg-plain-utf8",
            Self::SqlSqlite => "sql-sqlite-dump-utf8",
            Self::CommonMark => "commonmark0312",
            Self::AsciiDoc => "asciidoc-blocks-utf8",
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
            Self::Compose => "workload-compose-v2",
            Self::Quadlet => "workload-quadlet-v2",
            Self::K8s => "workload-k8s-v2",
            Self::Pod => "workload-pod-v2",
            Self::Nixos => "workload-nixos-v2",
            Self::Ansible => "workload-ansible-v2",
            Self::Terraform => "workload-terraform-v2",
            Self::Puppet => "workload-puppet-v2",
            Self::Chef => "workload-chef-v2",
            Self::Salt => "workload-salt-v2",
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
            Self::Csv | Self::Tsv => cfg!(feature = "csv"),
            Self::SqlPg | Self::SqlSqlite => cfg!(feature = "sql"),
            Self::CommonMark | Self::AsciiDoc => cfg!(feature = "markdown"),
            Self::Html => cfg!(feature = "html-convert"),
            Self::YamlFrontmatter => cfg!(feature = "markdown") && cfg!(feature = "yaml"),
            Self::TomlFrontmatter => cfg!(feature = "markdown") && cfg!(feature = "toml"),
            Self::Xml => cfg!(feature = "xml"),
            Self::Xhtml => cfg!(feature = "xhtml"),
            p if is_foundation(p) || is_cert(p) => cfg!(feature = "foundation"),
            p if is_workload(p) => cfg!(feature = "workload"),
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
        false,
        artifact_id,
        limits,
        cancel,
        visitor,
    )
}
/// Read the artifact as [`source_units_in`] (or grouped, as [`source_units_grouped`]) does and check its units
/// against the unit limit and their spans, without building or hashing a unit reference: the parse a run that
/// keeps no record needs, and nothing more.
///
/// # Errors
///
/// As [`source_units_in`]: the profile's feature is absent, the artifact is malformed, or a unit or byte limit
/// is exceeded.
pub fn source_units_checked(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    grouped: bool,
    artifact_id: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    source_units_as(
        profile,
        bytes,
        context,
        grouped,
        true,
        artifact_id,
        limits,
        cancel,
        |_| Ok(()),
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
        false,
        artifact_id,
        limits,
        cancel,
        visitor,
    )
}
/// Check the artifact with its profile's reader, without building an inventory or address index.
/// Pass the limits for the selected [`source::RunPath`]. A streaming check that discards
/// parsed values can succeed under a memory budget too small for a conversion that retains them.
///
/// # Errors
///
/// The profile's feature is absent, the artifact is malformed, or one of the reader's limits is exceeded
/// (attached to [`Error`] where the reader charges its budget).
#[cfg(feature = "json")]
pub fn check(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    profile.require()?;
    source::check_cancel(cancel)?;
    #[cfg(feature = "sql")]
    if sql::is_dump(profile) {
        return context
            .sql
            .reader()?
            .validate(profile, bytes, limits, cancel);
    }
    #[cfg(feature = "html-convert")]
    if profile == Profile::Html {
        return html_conversion::validate_in(
            html_conversion::reader(context)?,
            bytes,
            limits,
            cancel,
        );
    }
    #[cfg(feature = "xml")]
    if let Some(grammar) = profile.grammar() {
        return xml::Document::validate(bytes, limits, cancel, grammar);
    }
    #[cfg(feature = "requirements")]
    if has_document_view(profile) {
        #[cfg(all(feature = "rst", feature = "markdown"))]
        if profile == Profile::Rst && context.rst_markup {
            return asciidoc::rst_markup::check(bytes, limits, cancel);
        }
        return requirements::check(profile, bytes, context, limits, cancel);
    }
    let _ = context;
    match profile {
        #[cfg(feature = "foundation")]
        p if is_foundation(p) => foundation::read(p, bytes, limits, cancel).map(drop),
        #[cfg(feature = "foundation")]
        p if is_cert(p) => cert::read(p, bytes, limits, cancel).map(drop),
        #[cfg(feature = "json")]
        Profile::Json => json::check(bytes, limits, cancel),
        #[cfg(feature = "csv")]
        Profile::Csv | Profile::Tsv => {
            csv::Document::parse_as(profile, bytes, limits, cancel).map(drop)
        }
        #[cfg(feature = "jsonl")]
        Profile::Jsonl => jsonl::Document::parse_with_cancel(bytes, limits, cancel).map(drop),
        #[cfg(feature = "yaml")]
        Profile::Yaml => yaml::Document::parse_with_cancel(bytes, limits, cancel).map(drop),
        #[cfg(feature = "toml")]
        Profile::Toml => toml::Document::parse_with_cancel(bytes, limits, cancel).map(drop),
        #[cfg(feature = "markdown")]
        Profile::AsciiDoc => asciidoc::check(bytes, limits, cancel),
        #[cfg(feature = "markdown")]
        Profile::CommonMark | Profile::YamlFrontmatter | Profile::TomlFrontmatter => {
            markdown::check(bytes, profile.frontmatter(), limits, cancel)
        }
        #[cfg(feature = "workload")]
        p if is_workload(p) => workload_spec::profile::check(p, bytes, limits, cancel),
        _ => Err(source::unsupported(
            "format_feature",
            "format is not installed",
            0,
        )),
    }
}
#[cfg(feature = "json")]
pub use provider::convert_plain;

/// One checked conversion that can read and write a record at a time.
#[cfg(feature = "jsonl")]
#[derive(Clone, Copy, Debug)]
pub struct StreamingConversion {
    source: Profile,
    target: Profile,
}

#[cfg(feature = "jsonl")]
impl StreamingConversion {
    /// Select a row conversion by its exact mode and profiles. A named requirements
    /// conversion can share the same profiles but needs a complete table.
    #[must_use]
    pub fn select(mode: &str, source: Profile, target: Profile) -> Option<Self> {
        let named = (mode != "same-profile").then_some(mode);
        let route = route::Route::select(named, source, target)?;
        match route.plain()? {
            route::Plain::Records(stream) if route.key().0 == mode => Some(stream),
            _ => None,
        }
    }

    /// Convert using the plain parser budgets. Total input, output and record counts
    /// are not capped; the caller owns the buffers, disk-space admission and staging.
    ///
    /// # Errors
    ///
    /// Refuses invalid input, a record the target cannot represent, a parser limit,
    /// cancellation or failed I/O. Only install the staged output after success.
    pub fn convert(
        self,
        input: impl std::io::BufRead,
        output: impl std::io::Write,
        final_newline: bool,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<jsonl::Streamed> {
        let limits = source::RunPath::Plain.limits(limits);
        if self.target == Profile::Json && (self.source == Profile::Jsonl || limits.depth < 2) {
            // The array shifts the records' JSON depth by one. Check this while writing,
            // not by reducing the source's depth limit or rereading the entire output.
            let mut bounded = source::JsonOutputDepth::new(output, limits.depth);
            let result = self.write(input, &mut bounded, final_newline, &limits, cancel)?;
            bounded.check()?;
            Ok(result)
        } else {
            self.write(input, output, final_newline, &limits, cancel)
        }
    }

    fn write(
        self,
        input: impl std::io::BufRead,
        output: impl std::io::Write,
        final_newline: bool,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<jsonl::Streamed> {
        #[cfg(feature = "csv")]
        if matches!(self.source, Profile::Csv | Profile::Tsv) {
            return csv::stream::convert_budgeted(
                input,
                output,
                self.source,
                self.target,
                final_newline,
                source::Budget::new(limits, cancel, 0)?,
            );
        }
        jsonl::convert_stream(input, output, self.target, final_newline, limits, cancel)
    }
}

/// The provider retains both the captured input and the complete result, including for row conversions.
#[cfg(feature = "json")]
#[must_use]
pub fn holding(_mode: &str, _source: Profile, _target: Profile) -> source::Holding {
    source::Holding::Tree
}
/// A source that is not UTF-8: all its bytes one invalid lexical run, and from the first invalid byte one
/// malformed syntax unit; then the refusal, which names that byte.
fn invalid_utf8<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    inventory: &mut source::Inventory<'_, F>,
    length: usize,
    error: &std::str::Utf8Error,
) -> Result<()> {
    let at = error.valid_up_to();
    inventory.emit(
        Universe::LexicalTrivia,
        Some(0..length),
        &["invalid-utf8", "unknown-original-interval"],
    )?;
    inventory.emit(
        Universe::Syntax,
        Some(at..length),
        &["malformed", "unknown-original-interval"],
    )?;
    inventory.end_groups()?;
    Err(Error::invalid("utf8", "malformed UTF-8").at(at))
}
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: independent source, target and execution controls on the existing conversion interface"
)]
fn source_units_as(
    profile: Profile,
    bytes: &[u8],
    context: &Context<'_>,
    grouped: bool,
    counting: bool,
    artifact_id: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    visitor: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    profile.require()?;
    let _ = context;
    #[cfg(all(feature = "markdown", feature = "json"))]
    if profile == Profile::AsciiDoc
        || (context.rst_markup && matches!(profile, Profile::Rst | Profile::CommonMark))
    {
        let model = semantic::Model::parse_in(profile, bytes, context, limits, cancel)?
            .ok_or_else(|| Error::missing("the AsciiDoc occurrence model"))?;
        return if counting {
            model.check_as(profile, bytes, grouped, artifact_id, limits, cancel)
        } else {
            model.visit_as(
                profile,
                bytes,
                grouped,
                artifact_id,
                limits,
                cancel,
                visitor,
            )
        };
    }
    #[cfg(feature = "html-convert")]
    if profile == Profile::Html || (profile == Profile::CommonMark && context.html.is_some()) {
        let model = semantic::Model::parse_in(profile, bytes, context, limits, cancel)?
            .ok_or_else(|| Error::missing("the composed markup model"))?;
        return if counting {
            model.check_as(profile, bytes, grouped, artifact_id, limits, cancel)
        } else {
            model.visit_as(
                profile,
                bytes,
                grouped,
                artifact_id,
                limits,
                cancel,
                visitor,
            )
        };
    }
    let mut inventory =
        source::Inventory::with(counting, artifact_id, bytes, limits, cancel, visitor)?;
    inventory.root(profile.id())?;
    inventory.emit(Universe::Syntax, Some(0..bytes.len()), &[])?;
    inventory.emit(Universe::TypedValues, Some(0..bytes.len()), &[])?;
    if grouped {
        inventory.begin_groups();
    }
    let result: Result<()> = match profile {
        #[cfg(feature = "sql")]
        p if sql::is_dump(p) => context.sql.reader()?.validate(p, bytes, limits, cancel),
        #[cfg(feature = "yaml")]
        Profile::Yaml => yaml::source_inventory(bytes, &mut inventory),
        #[cfg(feature = "markdown")]
        Profile::CommonMark | Profile::YamlFrontmatter | Profile::TomlFrontmatter => {
            markdown::source_inventory(bytes, profile.frontmatter(), &mut inventory)
        }
        // A requirements format emits its lexical leaves and syntax units; its typed values are the tree of its view.
        #[cfg(feature = "requirements")]
        profile if has_document_view(profile) => {
            requirements::source_inventory(profile, bytes, context, &mut inventory)
                .and_then(|()| requirements::tree(profile, bytes, context, limits, cancel))
                .and_then(|tree| tree.inventory(&mut inventory, &mut semantic::Ignore, None))
        }
        #[cfg(all(feature = "workload", feature = "json"))]
        profile if is_workload(profile) => {
            workload_spec::profile::source_inventory(profile, bytes, &mut inventory)
                .and_then(|()| workload_spec::profile::tree(profile, bytes, limits, cancel))
                .and_then(|tree| tree.inventory(&mut inventory, &mut semantic::Ignore, None))
        }
        _ => {
            let source = match std::str::from_utf8(bytes) {
                Ok(source) => source,
                Err(error) => return invalid_utf8(&mut inventory, bytes.len(), &error),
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
                p if p == Profile::Json || is_foundation(p) || is_cert(p) => {
                    json::Document::parse_with_cancel(bytes, limits, cancel)
                        .and_then(|d| json_support::inventory(&d, 0, &mut inventory))
                }
                #[cfg(feature = "csv")]
                Profile::Csv | Profile::Tsv => {
                    csv::Document::parse_as(profile, bytes, limits, cancel)
                        .and_then(|d| d.inventory(&mut inventory, &mut semantic::Ignore, None))
                }
                #[cfg(feature = "jsonl")]
                Profile::Jsonl => jsonl::Document::parse_with_cancel(bytes, limits, cancel)
                    .and_then(|d| d.inventory(&mut inventory)),
                #[cfg(feature = "toml")]
                Profile::Toml => toml::Document::parse_with_cancel(bytes, limits, cancel)
                    .and_then(|d| d.inventory(0, &mut inventory)),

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
    #[cfg(all(feature = "rst", feature = "markdown"))]
    if context.rst_markup && matches!(profile, Profile::Rst | Profile::CommonMark | Profile::Html) {
        return asciidoc::rst_markup::compare(
            profile, left, right, context, policy, limits, cancel,
        );
    }
    match profile {
        #[cfg(feature = "sql")]
        p if sql::is_dump(p) => {
            if policy.trivia == EquivalencePolicyTrivia::Significant {
                return Ok(left == right);
            }
            context.sql.reader()?.equal(p, left, right, limits, cancel)
        }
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
        #[cfg(feature = "foundation")]
        p if is_foundation(p) => Ok(foundation::normalize(p, left, limits, cancel)?
            == foundation::normalize(p, right, limits, cancel)?),
        #[cfg(feature = "json")]
        #[cfg(feature = "foundation")]
        p if is_cert(p) => {
            Ok(cert::normalize(p, left, limits, cancel)?
                == cert::normalize(p, right, limits, cancel)?)
        }
        #[cfg(feature = "json")]
        Profile::Json => json_support::compare(left, right, policy, limits, cancel),
        #[cfg(feature = "csv")]
        Profile::Csv | Profile::Tsv => csv::equal(profile, left, right, limits, cancel),
        #[cfg(feature = "jsonl")]
        Profile::Jsonl => jsonl::compare(left, right, policy, limits, cancel),
        #[cfg(feature = "yaml")]
        Profile::Yaml => yaml::compare(left, right, policy, limits, cancel),
        #[cfg(feature = "toml")]
        Profile::Toml => toml::compare(left, right, policy, limits, cancel),
        #[cfg(feature = "markdown")]
        Profile::AsciiDoc => asciidoc::compare(left, right, policy, limits, cancel),
        #[cfg(feature = "markdown")]
        Profile::CommonMark | Profile::YamlFrontmatter | Profile::TomlFrontmatter => {
            markdown::compare(left, right, profile.frontmatter(), policy, limits, cancel)
        }
        #[cfg(feature = "workload")]
        p if is_workload(p) => {
            workload_spec::profile::compare(p, left, right, policy, limits, cancel)
        }
        #[cfg(feature = "requirements")]
        profile if has_document_view(profile) => {
            requirements::compare(profile, left, right, context, policy, limits, cancel)
        }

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
        #[cfg(feature = "sql")]
        p if sql::is_dump(p) => context.sql.reader()?.convert(
            (p, p),
            "same-profile",
            bytes,
            context.sql.options,
            limits,
            cancel,
        ),
        #[cfg(feature = "html-convert")]
        Profile::Html => return html_conversion::normalize(bytes, context, limits, cancel),
        #[cfg(feature = "xml")]
        p if let Some(grammar) = p.grammar() => {
            xml::profile::serialize_in(bytes, grammar, grammar, limits, cancel, context)
        }
        #[cfg(feature = "json")]
        #[cfg(feature = "foundation")]
        p if is_foundation(p) => return foundation::normalize(p, bytes, limits, cancel),
        #[cfg(feature = "json")]
        #[cfg(feature = "foundation")]
        p if is_cert(p) => return cert::normalize(p, bytes, limits, cancel),
        #[cfg(feature = "json")]
        Profile::Json => json_support::serialize(bytes, limits, cancel),
        #[cfg(feature = "csv")]
        Profile::Csv | Profile::Tsv => {
            return csv::Document::parse_as(profile, bytes, limits, cancel)?.serialize(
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
        Profile::AsciiDoc => asciidoc::serialize(bytes, limits, cancel),
        #[cfg(feature = "markdown")]
        Profile::CommonMark | Profile::YamlFrontmatter | Profile::TomlFrontmatter => {
            markdown::serialize(bytes, profile.frontmatter(), limits, cancel)
        }
        #[cfg(feature = "workload")]
        p if is_workload(p) => workload_spec::profile::serialize(p, bytes, limits, cancel),
        #[cfg(feature = "requirements")]
        profile if has_document_view(profile) => {
            requirements::serialize(profile, bytes, context, limits, cancel)
        }

        _ => Err(source::unsupported(
            "format_feature",
            "format is not installed",
            0,
        )),
    }?;
    finish_lines(output, final_newline, bytes.len(), limits, cancel)
}
fn finish_lines(
    mut output: Vec<u8>,
    final_newline: bool,
    input_bytes: usize,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let mut budget = source::Budget::new(limits, cancel, input_bytes as u64)?;
    budget.charge_named(output.capacity(), "retained conversion output")?;
    if !final_newline {
        while output.last() == Some(&b'\n') {
            output.pop();
        }
    }
    let add = final_newline && !output.ends_with(b"\n");
    let length = output.len().saturating_add(usize::from(add));
    source::Ceiling {
        limit: "output_bytes",
        allowed: limits.output_bytes,
        quantity: source::Quantity::Bytes,
    }
    .admit(length as u64, "serialized output bytes")?;
    if add {
        budget.reserve_buffer(
            &mut output,
            length,
            "retained conversion output",
            "serialized output allocation",
        )?;
        output.push(b'\n');
    }
    Ok(output)
}
#[test]
fn terminal_newline_growth_fits_beside_input_and_old_output() -> Result<()> {
    let finish = |memory_bytes| {
        finish_lines(
            vec![b'x'; 16],
            true,
            8,
            &Limits {
                memory_bytes,
                ..Limits::bounded()
            },
            &regen_core::NeverCancel,
        )
    };
    let error = finish(40)
        .err()
        .ok_or_else(|| Error::missing("newline memory refusal"))?;
    assert_eq!(
        source::Refusal::of(&error).map(|r| (r.limit, r.allowed)),
        Some(("memory_bytes", 40))
    );
    assert_eq!(finish(41)?.last(), Some(&b'\n'));
    Ok(())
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
        return markdown::render_html(bytes, profile.frontmatter(), limits, cancel);
    }
    let _ = (bytes, limits, cancel);
    Err(source::unsupported(
        "render_profile",
        "render requires an explicitly selected CommonMark profile",
        0,
    ))
}

#[cfg(all(test, feature = "reqif"))]
#[test]
fn check_packed_profile_boundary() -> Result<()> {
    // The same XML passes the frozen document profile only after removing its exchange container.
    use std::io::Cursor;
    let limits = Limits::bounded();
    let xml: &[u8] = br#"<REQ-IF xmlns="http://www.omg.org/spec/ReqIF/20110401/reqif.xsd"><THE-HEADER><REQ-IF-HEADER IDENTIFIER="h"><CREATION-TIME>2026-01-01T00:00:00Z</CREATION-TIME><REQ-IF-TOOL-ID>t</REQ-IF-TOOL-ID><REQ-IF-VERSION>1.0</REQ-IF-VERSION><SOURCE-TOOL-ID>s</SOURCE-TOOL-ID><TITLE>T</TITLE></REQ-IF-HEADER></THE-HEADER><CORE-CONTENT><REQ-IF-CONTENT/></CORE-CONTENT></REQ-IF>"#;
    let cancel = &regen_core::NeverCancel;
    let (packed, _) =
        reqifz::pack::<_, Cursor<&[u8]>>(Vec::new(), None, "minimal.reqif", xml, cancel)?;
    assert!(
        check(
            Profile::Reqif,
            &packed,
            &Context::default(),
            &limits,
            cancel
        )
        .is_err()
    );
    let document = reqifz::Reqifz::open(Cursor::new(packed), &limits, cancel)?
        .read_document(&limits, cancel)?;
    check(
        Profile::Reqif,
        &document,
        &Context::default(),
        &limits,
        cancel,
    )
}

#[cfg(all(test, not(feature = "csv")))]
#[test]
fn csv_routes_in_a_build_without_the_reader_refuse_the_preview() {
    for &(mode, source, target) in CSV_CONVERSIONS {
        assert_eq!(conversion_mode(source, target), Some(mode));
        let missing = if matches!(source, Profile::Csv | Profile::Tsv) {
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

#[cfg(test)]
mod conversion_contract_tests {
    /// A route without a dump binds the common contract, unchanged by the dump formats; the
    /// dump contract names every dump conversion, in every build.
    #[test]
    fn only_dump_routes_bind_the_dump_contract() {
        use super::Profile;
        assert_eq!(
            super::conversion_contract(Profile::Json, Profile::Toml),
            (
                "urn:regen:formats:conversion:1",
                super::CONVERSION_SCHEMA_BYTES
            )
        );
        assert!(super::sql_conversion_named("sql-to-json-rows"));
        assert!(!super::sql_conversion_named("same-profile"));
        assert!(!super::sql_conversion_named("json-to-toml-checked"));
        assert!(
            !super::CONVERSION_SCHEMA_BYTES
                .windows(b"sql-".len())
                .any(|w| w == b"sql-")
        );
        assert!(super::SQL_CONVERSION_SCHEMA_BYTES.starts_with(b"{"));
    }
}

#[test]
fn shared_and_flat_moves_agree_without_losing_distinct_endpoints()
-> std::result::Result<(), &'static str> {
    let sink = Exclusions::default();
    let prefix = std::sync::Arc::new("/links/type".to_owned());
    let item = std::sync::Arc::new("source".to_owned());
    for (tail, rule) in [("one", 3), ("two", 3), ("one", 4)] {
        let target = Destination {
            prefix: prefix.clone(),
            item: Some(item.clone()),
            tail: Some(tail.to_owned()),
        };
        sink.moved
            .borrow_mut()
            .push(("/cell".to_owned(), target, rule));
    }
    let flat = Destination::from("/links/type/source/one".to_owned());
    sink.moved.borrow_mut().push(("/cell".to_owned(), flat, 3));
    let moves = sink.take_moved();
    let entries = moves.get("/cell").ok_or("lost cell")?;
    assert_eq!(
        entries
            .iter()
            .map(|(path, rule)| (path.pointer().into_owned(), *rule))
            .collect::<Vec<_>>(),
        [
            ("/links/type/source/one".to_owned(), 3),
            ("/links/type/source/two".to_owned(), 3),
            ("/links/type/source/one".to_owned(), 4)
        ]
    );
    Ok(())
}

#[cfg(all(test, feature = "json"))]
#[test]
fn direct_json_normalization_rejects_duplicate_members() {
    let result = convert_plain(
        "same-profile",
        Profile::Json,
        Profile::Json,
        br#"{"x":0,"x":1}"#,
        &Context::default(),
        &Limits::bounded(),
        &regen_core::NeverCancel,
        true,
    );
    assert!(matches!(result, Err(error) if error.code == "duplicate_key"));
}

#[cfg(all(test, feature = "jsonl"))]
mod streaming_tests {
    use super::*;
    use regen_core::NeverCancel;

    #[test]
    fn streams_past_total_byte_and_unit_ceilings() -> Result<()> {
        let route =
            StreamingConversion::select("jsonl-to-json-checked", Profile::Jsonl, Profile::Json)
                .ok_or_else(|| Error::missing("JSON Lines to JSON route"))?;
        let limits = Limits {
            stream_bytes: 1,
            input_resource_bytes: 1,
            output_bytes: 1,
            spool_bytes: 1,
            units: 1,
            ..Limits::bounded()
        };
        let mut output = Vec::new();
        route.convert(
            b"0\n1\n2\n".as_slice(),
            &mut output,
            true,
            &limits,
            &NeverCancel,
        )?;
        assert_eq!(output, b"[0,1,2]\n");
        Ok(())
    }

    #[test]
    fn json_array_admits_each_record_at_its_output_depth() -> Result<()> {
        let route =
            StreamingConversion::select("jsonl-to-json-checked", Profile::Jsonl, Profile::Json)
                .ok_or_else(|| Error::missing("JSON Lines to JSON route"))?;
        let limits = Limits {
            depth: 1,
            ..Limits::bounded()
        };
        let mut output = Vec::new();
        route.convert(
            b"[]\n\"[{}]\"\n".as_slice(),
            &mut output,
            false,
            &limits,
            &NeverCancel,
        )?;
        assert_eq!(output, b"[[],\"[{}]\"]");
        let Err(error) = route.convert(
            b"[0]\n".as_slice(),
            std::io::sink(),
            false,
            &limits,
            &NeverCancel,
        ) else {
            return Err(Error::missing("a JSON array output depth refusal"));
        };
        assert_eq!(error.phase, DiagnosticPhase::Output);
        let refusal =
            source::Refusal::of(&error).ok_or_else(|| Error::missing("output depth limit"))?;
        assert_eq!(
            (refusal.limit, refusal.observed, refusal.allowed),
            ("depth", 2, 1)
        );
        let Err(error) = route.convert(
            b"[0]\n{\n".as_slice(),
            std::io::sink(),
            false,
            &limits,
            &NeverCancel,
        ) else {
            return Err(Error::missing("a malformed last record refusal"));
        };
        assert_eq!(error.disposition, Disposition::InvalidInput);
        Ok(())
    }
}
