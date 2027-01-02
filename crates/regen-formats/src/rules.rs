// SPDX-License-Identifier: Apache-2.0
//! The general rules of each checked adapter, as data: what every kind of
//! source unit becomes in the target format, whatever the input. Each table
//! describes a native writer and is held to that conversion by
//! the tests below: every type mapping and refusal the code produces on the
//! example corpus is in its table, and every rule in a table is produced by
//! the code. A table is a description for readers and tools, never a second
//! implementation; conversions do not consult it.
use crate::Profile;
#[cfg(any(feature = "yaml", feature = "toml", feature = "jsonl"))]
mod data;

/// What an adapter does with one kind of source unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Carried to a target unit with this type path, its value as it is.
    Mapped { target: &'static [&'static str] },
    /// Carried to a target unit with this type path, its value rewritten on purpose (a ReqIF `div` written as
    /// a paragraph's `p`, a type name mapped to another): a mapped rule whose row states `"value": "rewritten"`.
    /// A value that differs at its paired address is then recorded as mapped, where under [`Effect::Mapped`] it
    /// is failed. Every question of whether a rule carries goes through [`Effect::target`] or [`Effect::is_mapped`].
    Rewritten { target: &'static [&'static str] },
    /// No counterpart in the target. The unit stays in the denominator and is
    /// excluded only under a loss policy that the run selects and records.
    Excluded,
    /// The conversion stops with this code and writes no output.
    Refused { code: &'static str },
}
impl Effect {
    /// The type path a carrying rule writes, whether it keeps the value or rewrites it; none for any other rule.
    pub const fn target(&self) -> Option<&'static [&'static str]> {
        match self {
            Self::Mapped { target } | Self::Rewritten { target } => Some(target),
            Self::Excluded | Self::Refused { .. } => None,
        }
    }
    /// Whether the rule carries the unit to the target, as it is or rewritten.
    pub const fn is_mapped(&self) -> bool {
        self.target().is_some()
    }
    /// Whether the rule rewrites the value it carries.
    pub const fn rewrites(&self) -> bool {
        matches!(self, Self::Rewritten { .. })
    }
}
/// The serialization of a table row's effect: a rewriting rule is a mapped one with `"value": "rewritten"`.
impl serde::Serialize for Effect {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::Mapped { target } | Self::Rewritten { target } => {
                map.serialize_entry("kind", "mapped")?;
                map.serialize_entry("target", target)?;
            }
            Self::Excluded => map.serialize_entry("kind", "excluded")?,
            Self::Refused { code } => {
                map.serialize_entry("kind", "refused")?;
                map.serialize_entry("code", code)?;
            }
        }
        if self.rewrites() {
            map.serialize_entry("value", &RuleValue::Rewritten)?;
        }
        map.end()
    }
}
/// What a mapped rule does to the value it carries, where it does not carry it as it is (`"value"` of a mapped effect).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleValue {
    /// The rule writes another value on purpose; a difference at the paired address is the rule's, not a failure.
    Rewritten,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Rule {
    /// `typed_values`, `syntax`, `lexical_trivia` or `source_bytes`.
    pub universe: &'static str,
    /// Exact type path of the source unit; `None` covers every unit of the universe.
    pub source: Option<&'static [&'static str]>,
    /// Which occurrences the rule covers where the type path does not say, in at most
    /// 32 characters so a figure can print it beside the type; empty otherwise.
    pub when: &'static str,
    pub effect: Effect,
}
/// The relation a conversion and its inverse can hold between input and reconstruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct RoundTrip {
    /// Identity of the inverse adapter.
    pub inverse: &'static str,
    /// Holds when the input already has its format's native spelling.
    pub preformatted: &'static str,
    /// Holds for every other input the adapter accepts.
    pub otherwise: &'static str,
    /// The accepted input for which neither relation holds, and what returns instead; empty when none.
    pub except: &'static str,
}
/// A test that holds a table to the conversion's behaviour. A reference to
/// source: whether it ran and passed is a release receipt, never a table member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct HeldBy {
    pub test: &'static str,
    pub file: &'static str,
    pub corpus: &'static str,
}
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Adapter {
    /// The conversion mode this table describes, as the provider names it.
    pub id: &'static str,
    #[serde(serialize_with = "profile")]
    pub source: Profile,
    #[serde(serialize_with = "profile")]
    pub target: Profile,
    pub rules: &'static [Rule],
    pub round_trip: Option<RoundTrip>,
    pub held_by: &'static [HeldBy],
}
fn profile<S: serde::Serializer>(profile: &Profile, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(profile.id())
}
impl Adapter {
    /// The rule that covers one observed disposition: a unit of `universe` with
    /// type `path` that was mapped to `target`, or left without a counterpart.
    pub fn observed(
        &self,
        universe: &str,
        path: &[&str],
        target: Option<&[&str]>,
    ) -> Option<&'static Rule> {
        self.observed_at(universe, path, target)
            .map(|index| &self.rules[index])
    }
    /// [`Adapter::observed`] by the rule's position in the table.
    pub fn observed_at(
        &self,
        universe: &str,
        path: &[&str],
        target: Option<&[&str]>,
    ) -> Option<usize> {
        let path = crate::model::type_path(path);
        let target = target.map(crate::model::type_path);
        self.rules.iter().position(|rule| {
            rule.universe == universe
                && rule.source.is_none_or(|source| source == path)
                && match (rule.effect.target(), target) {
                    (Some(declared), Some(target)) => declared == target,
                    (None, None) => rule.effect == Effect::Excluded,
                    _ => false,
                }
        })
    }
    /// The rule that declares one refusal code.
    pub fn refusal(&self, code: &str) -> Option<&'static Rule> {
        // The code's own row where it has one (a refusal of one kind), else the family that covers it.
        self.rules.iter().find(|rule| matches!(rule.effect, Effect::Refused { code: declared } if declared == code))
            .or_else(|| self.rules.iter().find(|rule| matches!(rule.effect, Effect::Refused { code: declared } if declares(declared, code))))
    }
}

/// Whether a declared refusal covers a code: the code itself, or, for a declaration that ends in `*`, every code
/// that begins with what precedes it. A family row declares the refusals of one shared writer or selection
/// (`req_sysml_*`: whatever the SysML writer refuses) in one rule, where a conversion into that target would
/// otherwise repeat each of them; the writer's own table (`json-to-sysml-checked`) names them one by one. A
/// table holds 64 rules, as the metrics and trace contracts bound them, so a family is how a table stays
/// within it. A code of the family keeps a row of its own only where that row names the kind it refuses; the
/// code's own row is then the rule of that refusal. A family beside one of its codes that names no kind is a conflict.
pub fn declares(declared: &str, code: &str) -> bool {
    declared == code
        || declared.strip_suffix('*').is_some_and(|family| {
            family.len() >= 8 && family.ends_with('_') && code.starts_with(family)
        })
}
pub(crate) const fn value(
    source: &'static [&'static str],
    target: &'static [&'static str],
) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(source),
        when: "",
        effect: Effect::Mapped { target },
    }
}
/// Units that describe spelling have no counterpart in any target.
pub(crate) const SPELLING: [Rule; 3] = [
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
];
/// Formatting JSON as JSON (`crate::serialize`, the JSON format's own writer):
/// every value keeps its type and address; only the spelling is rewritten.
pub const JSON_FORMAT: Adapter = Adapter {
    id: "same-profile",
    source: Profile::Json,
    target: Profile::Json,
    rules: &[
        value(&[], &[]),
        value(&["json", "object"], &["json", "object"]),
        value(&["json", "array"], &["json", "array"]),
        value(&["json", "string-key"], &["json", "string-key"]),
        value(&["json", "string"], &["json", "string"]),
        value(&["json", "number"], &["json", "number"]),
        value(&["json", "boolean"], &["json", "boolean"]),
        value(&["json", "null"], &["json", "null"]),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
    round_trip: None,
    held_by: &[HeldBy {
        test: CORPUS_TEST,
        file: "crates/regen-formats/src/rules.rs",
        corpus: "examples/transformations/inputs/*.json",
    }],
};
pub(crate) const CORPUS_TEST: &str =
    "rules::tests::tables_agree_with_the_conversions_on_the_example_corpus";
#[cfg(feature = "toml")]
pub(crate) const ROUND_TRIP_TEST: &str = "rules::tests::round_trip_relations_hold_as_declared";
#[cfg(feature = "foundation")]
fn foundation_tables(base: &[&'static Adapter]) -> &'static [Adapter] {
    static TABLES: std::sync::OnceLock<Vec<Adapter>> = std::sync::OnceLock::new();
    TABLES.get_or_init(||{
        let proxy=|p|if crate::is_foundation(p){Profile::Json}else{p};
        crate::FOUNDATION_PROFILES.iter().map(|&p|("same-profile",p,p)).chain(crate::FOUNDATION_CONVERSIONS.iter().copied())
            .filter(|&(_,a,b)|a.available()&&b.available()).map(|(id,source,target)|{
                let rules=base.iter().find(|table|table.source==proxy(source)&&table.target==proxy(target))
                    .map_or(JSON_FORMAT.rules,|t|t.rules);
                let rules=crate::foundation::projection::rules(source,target).unwrap_or(rules);
                let round_trip=crate::conversion_mode(target,source).map(|inverse|RoundTrip{
                    inverse,preformatted:"bytes",otherwise:crate::measure::laws::value_relation(source),
                    except:"only canonical bindings survive packet and row projections; narrowing checks the format"
                });
                Adapter{id,source,target,rules,round_trip,held_by:&[HeldBy{test:"foundation_records",file:"crates/regen-formats/tests/foundation.rs",corpus:"Foundation 0.4.0 and historical records and projections"}]}
            }).collect()
    })
}
#[cfg(feature = "foundation")]
fn cert_tables(base: &[&'static Adapter]) -> &'static [Adapter] {
    static TABLES: std::sync::OnceLock<Vec<Adapter>> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| {
        let proxy = |p| {
            if crate::is_foundation(p) || crate::is_cert(p) {
                Profile::Json
            } else {
                p
            }
        };
        crate::CERT_PROFILES
            .iter()
            .map(|&p| ("same-profile", p, p))
            .chain(crate::CERT_CONVERSIONS.iter().copied())
            .filter(|&(_, a, b)| a.available() && b.available())
            .map(|(id, source, target)| {
                let rules = base
                    .iter()
                    .find(|table| table.source == proxy(source) && table.target == proxy(target))
                    .map_or(JSON_FORMAT.rules, |t| t.rules);
                let rules = crate::cert::projection::rules(source, target).unwrap_or(rules);
                let round_trip = crate::conversion_mode(target, source).map(|inverse| RoundTrip {
                    inverse,
                    preformatted: "bytes",
                    otherwise: crate::measure::laws::value_relation(source),
                    except: "Tables keep flat non-metric criteria and canonical obligations; narrowing checks the format.",
                });
                Adapter {
                    id,
                    source,
                    target,
                    rules,
                    round_trip,
                    held_by: &[HeldBy {
                        test: "cert_records",
                        file: "crates/regen-formats/tests/cert.rs",
                        corpus: "CritX CERT profiles, tabular bridges, and deterministic policy generators",
                    }],
                }
            })
            .collect()
    })
}
/// Every rule table this build holds, in a fixed order.
pub fn all() -> &'static [&'static Adapter] {
    static ALL: std::sync::OnceLock<Vec<&'static Adapter>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<&'static Adapter> = Vec::new();
        all.push(&JSON_FORMAT);
        #[cfg(feature = "toml")]
        all.extend([&crate::toml::JSON_TO_TOML, &crate::toml::TOML_TO_JSON]);
        #[cfg(any(feature = "yaml", feature = "toml", feature = "jsonl"))]
        data::register(&mut all);
        #[cfg(all(feature = "toml", feature = "jsonl"))]
        all.extend(crate::toml_records::tables());
        #[cfg(feature = "csv")]
        {
            use crate::csv::tables::{CSV, EXCHANGE, TSV};
            all.extend(CSV.iter().chain(&TSV).chain(&EXCHANGE));
        }
        #[cfg(feature = "markdown")]
        all.extend(crate::asciidoc::tables());
        #[cfg(all(feature = "rst", feature = "markdown"))]
        all.extend(crate::asciidoc::rst_markup::tables());
        #[cfg(feature = "markdown")]
        all.extend(crate::frontmatter::tables());
        #[cfg(feature = "html-convert")]
        all.extend([
            &crate::html_conversion::tables::FORWARD,
            &crate::html_conversion::tables::REVERSE,
            &crate::html_conversion::tables::NORMAL,
        ]);
        #[cfg(all(feature = "csv", feature = "html-convert"))]
        all.extend([
            &crate::html_conversion::tables::CSV_TO_HTML,
            &crate::html_conversion::tables::HTML_TO_CSV,
        ]);
        #[cfg(all(feature = "html-convert", feature = "xhtml"))]
        all.extend([&crate::xml::body::FROM_HTML, &crate::xml::body::TO_HTML]);
        #[cfg(feature = "xml")]
        all.extend([
            &crate::xml::rules::NORMAL,
            &crate::xml::rules::TO_JSON,
            &crate::xml::rules::FROM_JSON,
        ]);
        #[cfg(feature = "xhtml")]
        all.extend([
            &crate::xml::rules::XHTML_NORMAL,
            &crate::xml::rules::TO_XML,
            &crate::xml::rules::TO_XHTML,
        ]);
        #[cfg(feature = "sql")]
        all.extend(crate::sql::TABLES);
        #[cfg(feature = "workload")]
        all.extend(crate::workload_spec::profile::tables().iter().copied());
        // The requirements formats register a table beside each conversion they implement.
        #[cfg(feature = "requirements")]
        all.extend(crate::requirements::tables());
        #[cfg(all(feature = "rst", feature = "csv"))]
        all.extend([
            &crate::rst_csv::RST_NEEDS_TO_CSV,
            &crate::rst_csv::CSV_TO_RST_NEEDS,
        ]);
        #[cfg(feature = "foundation")]
        all.extend(foundation_tables(&all));
        #[cfg(feature = "foundation")]
        all.extend(cert_tables(&all));
        all
    })
}
/// The table for one conversion mode between two profiles, where one exists.
pub fn adapter(id: &str, source: Profile, target: Profile) -> Option<&'static Adapter> {
    #[cfg(all(debug_assertions, feature = "json"))]
    if let Some(supplied) = crate::supplied_table(id, source, target) {
        return Some(supplied);
    }
    all()
        .iter()
        .copied()
        .find(|adapter| adapter.id == id && adapter.source == source && adapter.target == target)
}

pub const FORMAT: &str = "regen.adapter-rules/2";
pub const SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/adapter-rules.schema.json");
/// A rule table as closed data (`regen.adapter-rules/2`): the serialization of
/// an [`Adapter`] with a format tag, and the shape a candidate table is supplied in.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub format: String,
    pub id: String,
    pub source: String,
    pub target: String,
    pub rules: Vec<TableRule>,
    #[serde(default)]
    pub round_trip: Option<TableRoundTrip>,
    #[serde(default)]
    pub held_by: Vec<TableHeldBy>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "RuleForm", into = "RuleForm")]
pub struct TableRule {
    pub universe: String,
    pub source: Option<Vec<String>>,
    pub when: String,
    pub effect: TableEffect,
    /// What a mapped rule does to the value it carries, where it rewrites it: written as the member `value` of
    /// the mapped effect (`{"kind":"mapped","target":[...],"value":"rewritten"}`), absent where the value is carried
    /// as it is. Only a mapped rule states it; [`TableEffect::Mapped`] covers both.
    pub value: Option<RuleValue>,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum TableEffect {
    Mapped { target: Vec<String> },
    Excluded,
    Refused { code: String },
}
/// An optional declaration may be absent, but if present must have its declared type, not null.
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}
/// A rule row as its bytes state it: the value member inside the mapped effect.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleForm {
    universe: String,
    // Only an explicit null means every unit. An omitted source must not become a wildcard.
    #[serde(deserialize_with = "serde::Deserialize::deserialize")]
    source: Option<Vec<String>>,
    #[serde(default)]
    when: String,
    effect: EffectForm,
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
enum EffectForm {
    Mapped {
        target: Vec<String>,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        value: Option<RuleValue>,
    },
    // A struct variant, so that a member beside `kind` is refused as for the others (a unit variant of an internally
    // tagged enum ignores one); its bytes are the same, `{"kind":"excluded"}`.
    Excluded {},
    Refused {
        code: String,
    },
}
impl From<RuleForm> for TableRule {
    fn from(form: RuleForm) -> Self {
        let (effect, value) = match form.effect {
            EffectForm::Mapped { target, value } => (TableEffect::Mapped { target }, value),
            EffectForm::Excluded {} => (TableEffect::Excluded, None),
            EffectForm::Refused { code } => (TableEffect::Refused { code }, None),
        };
        Self {
            universe: form.universe,
            source: form.source,
            when: form.when,
            effect,
            value,
        }
    }
}
impl From<TableRule> for RuleForm {
    fn from(rule: TableRule) -> Self {
        let effect = match rule.effect {
            TableEffect::Mapped { target } => EffectForm::Mapped {
                target,
                value: rule.value,
            },
            TableEffect::Excluded => EffectForm::Excluded {},
            TableEffect::Refused { code } => EffectForm::Refused { code },
        };
        Self {
            universe: rule.universe,
            source: rule.source,
            when: rule.when,
            effect,
        }
    }
}
impl TableRule {
    /// Whether the rule rewrites the value it carries.
    pub fn rewrites(&self) -> bool {
        matches!(self.effect, TableEffect::Mapped { .. })
            && self.value == Some(RuleValue::Rewritten)
    }
}
impl TableEffect {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Mapped { .. } => "mapped",
            Self::Excluded => "excluded",
            Self::Refused { .. } => "refused",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableRoundTrip {
    pub inverse: String,
    pub preformatted: String,
    pub otherwise: String,
    pub except: String,
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableHeldBy {
    pub test: String,
    pub file: String,
    #[serde(default)]
    pub corpus: String,
}
/// Two rules of one table that cannot both be read as written.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Conflict {
    pub code: &'static str,
    pub rules: Vec<usize>,
    pub message: String,
}
const UNIVERSES: [&str; 4] = ["typed_values", "syntax", "lexical_trivia", "source_bytes"];
impl Table {
    pub fn of(adapter: &Adapter) -> Self {
        let path = |path: &[&str]| {
            path.iter()
                .map(|part| (*part).to_owned())
                .collect::<Vec<_>>()
        };
        Self {
            format: FORMAT.to_owned(),
            id: adapter.id.to_owned(),
            source: adapter.source.id().to_owned(),
            target: adapter.target.id().to_owned(),
            rules: adapter
                .rules
                .iter()
                .map(|rule| TableRule {
                    universe: rule.universe.to_owned(),
                    source: rule.source.map(path),
                    when: rule.when.to_owned(),
                    effect: match rule.effect {
                        Effect::Mapped { target } | Effect::Rewritten { target } => {
                            TableEffect::Mapped {
                                target: path(target),
                            }
                        }
                        Effect::Excluded => TableEffect::Excluded,
                        Effect::Refused { code } => TableEffect::Refused {
                            code: code.to_owned(),
                        },
                    },
                    value: rule.effect.rewrites().then_some(RuleValue::Rewritten),
                })
                .collect(),
            round_trip: adapter.round_trip.map(|trip| TableRoundTrip {
                inverse: trip.inverse.to_owned(),
                preformatted: trip.preformatted.to_owned(),
                otherwise: trip.otherwise.to_owned(),
                except: trip.except.to_owned(),
            }),
            held_by: adapter
                .held_by
                .iter()
                .map(|held| TableHeldBy {
                    test: held.test.to_owned(),
                    file: held.file.to_owned(),
                    corpus: held.corpus.to_owned(),
                })
                .collect(),
        }
    }
    /// Read a supplied table: closed data of the declared shape. Conflicts between
    /// its rules are a separate question, answered by [`Table::conflicts`].
    pub fn parse(bytes: &[u8]) -> regen_core::Result<Self> {
        let bad = |message: String| regen_core::Error::invalid("rule_table", message);
        let table: Self = serde_json::from_slice(bytes)
            .map_err(|error| bad(format!("not a closed {FORMAT} document: {error}")))?;
        let short =
            |text: &str, maximum: usize| !text.is_empty() && text.chars().count() <= maximum;
        if !matches!(table.format.as_str(), FORMAT | "regen.adapter-rules/1") {
            return Err(bad(format!("format must be {FORMAT}")));
        }
        if !short(&table.id, 64)
            || !short(&table.source, 64)
            || !short(&table.target, 64)
            || table.rules.is_empty()
            || table.rules.len() > 64
            || table.held_by.len() > 4
        {
            return Err(bad(
                "a table names its id, source and target and holds 1 to 64 rules".to_owned(),
            ));
        }
        if let Some(trip) = &table.round_trip
            && (trip.inverse.chars().count() > 64
                || trip.preformatted.chars().count() > 32
                || trip.otherwise.chars().count() > 32
                || trip.except.chars().count() > 96)
        {
            return Err(bad(
                "round_trip limits: inverse 64, preformatted and otherwise 32, except 96 characters".into(),
            ));
        }
        for (index, held) in table.held_by.iter().enumerate() {
            if !short(&held.test, 96)
                || !short(&held.file, 128)
                || held.corpus.chars().count() > 128
            {
                return Err(bad(format!(
                    "held_by {index} limits: test 1 to 96, file 1 to 128, corpus up to 128 characters"
                )));
            }
        }
        for (index, rule) in table.rules.iter().enumerate() {
            // Paths must name the same kind for table coverage and for exact trace matching.
            let path = |path: &[String]| {
                path.len() <= 8
                    && path.iter().all(|part| short(part, 32))
                    && (rule.universe != "typed_values"
                        || (!matches!(path, [part] if part == "document")
                            && path.iter().all(|part| !part.contains('/'))
                            && crate::model::type_path(path).len() == path.len()))
            };
            let effect = match &rule.effect {
                TableEffect::Mapped { target } => path(target),
                TableEffect::Excluded => true,
                TableEffect::Refused { code } => short(code, 64),
            };
            if !UNIVERSES.contains(&rule.universe.as_str())
                || rule.when.chars().count() > 32
                || !rule.source.as_deref().is_none_or(path)
                || !effect
            {
                return Err(bad(format!(
                    "rule {index} needs a known universe, paths of at most 8 parts of 1 to 32 characters ([] for document, separate parts at /, omit YAML ordinals), a condition of at most 32 characters and a named refusal code"
                )));
            }
        }
        Ok(table)
    }
    /// What makes the table ambiguous as data: two carried rules with the same
    /// source and target, rules that share a source without saying when each
    /// applies, and a refusal code declared twice.
    pub fn conflicts(&self) -> Vec<Conflict> {
        let mut found = Vec::new();
        let conditions: Vec<_> = self
            .rules
            .iter()
            .map(|rule| rule.when.trim().to_lowercase())
            .collect();
        for (index, (rule, when)) in self.rules.iter().zip(&conditions).enumerate() {
            for (other, (same, again)) in self
                .rules
                .iter()
                .zip(&conditions)
                .enumerate()
                .skip(index + 1)
            {
                if rule.universe != same.universe {
                    continue;
                }
                let overlap = when.is_empty() || again.is_empty() || when == again;
                match (&rule.effect, &same.effect) {
                    (TableEffect::Mapped { target }, TableEffect::Mapped { target: again }) if rule.source == same.source && target == again =>
                        found.push(Conflict { code: "duplicate_carried", rules: vec![index, other], message: format!("rules {index} and {other} carry the same source to the same target") }),
                    // A code declared twice; or a family beside one of its codes that names no kind, which the family already covers.
                    (TableEffect::Refused { code }, TableEffect::Refused { code: again }) if code == again || (declares(code, again) && same.source.is_none()) || (declares(again, code) && rule.source.is_none()) =>
                        found.push(Conflict { code: "duplicate_refusal", rules: vec![index, other], message: format!("rules {index} and {other} declare the refusal {code}") }),
                    (TableEffect::Excluded, TableEffect::Excluded) if rule.source == same.source && overlap =>
                        found.push(Conflict { code: "duplicate_excluded", rules: vec![index, other], message: format!("rules {index} and {other} exclude the same units") }),
                    _ if rule.source.is_some() && rule.source == same.source && overlap =>
                        found.push(Conflict { code: "condition_missing", rules: vec![index, other], message: format!("rules {index} and {other} share a source; each needs its own condition") }),
                    _ => {}
                }
            }
        }
        found
    }
    /// Refuse a table with conflicting rules.
    pub fn check(&self) -> regen_core::Result<()> {
        match self.conflicts().first() {
            Some(conflict) => Err(regen_core::Error::invalid(
                "rule_conflict",
                format!("{}: {}", conflict.code, conflict.message),
            )),
            None => Ok(()),
        }
    }
    /// The rule that covers one observed disposition, by its position; see [`Adapter::observed`].
    pub fn observed<S: AsRef<str>>(
        &self,
        universe: &str,
        path: &[S],
        target: Option<&[S]>,
    ) -> Option<usize> {
        let equal = |declared: &[String], seen: &[S]| {
            let seen = crate::model::type_path(seen);
            declared.len() == seen.len() && declared.iter().zip(seen).all(|(a, b)| a == b.as_ref())
        };
        self.rules.iter().position(|rule| {
            rule.universe == universe
                && rule
                    .source
                    .as_deref()
                    .is_none_or(|source| equal(source, path))
                && match (&rule.effect, target) {
                    (TableEffect::Mapped { target: declared }, Some(target)) => {
                        equal(declared, target)
                    }
                    (TableEffect::Excluded, None) => true,
                    _ => false,
                }
        })
    }
    /// The rule that declares one refusal code, by its position.
    pub fn refusal(&self, code: &str) -> Option<usize> {
        self.rules.iter().position(|rule| matches!(&rule.effect, TableEffect::Refused { code: declared } if declared == code))
            .or_else(|| self.rules.iter().position(|rule| matches!(&rule.effect, TableEffect::Refused { code: declared } if declares(declared, code))))
    }
    /// The canonical bytes of the table: its compact serialization in member order.
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a rule table serializes")
    }
    pub fn sha256(&self) -> String {
        regen_core::sha256(&self.to_bytes())
    }
}

#[cfg(all(test, feature = "toml"))]
mod tests {
    use super::*;
    use crate::semantic::Model;
    use regen_core::{
        NeverCancel,
        contracts::{Limits, Universe},
    };
    use std::collections::BTreeSet;

    type Pair = (Vec<String>, Vec<String>);
    fn kind(unit: &regen_core::contracts::UnitRef<'_>) -> Vec<String> {
        let path: Vec<_> = unit.path.iter().map(|part| part.0).collect();
        crate::model::type_path(&path)
            .iter()
            .map(|part| (*part).to_owned())
            .collect()
    }
    /// Every (source type, target type) pair of one executed conversion, read
    /// from the native semantic index: each typed value of the source and the
    /// unit at the same address in the output.
    fn pairs(
        source_profile: Profile,
        source: &[u8],
        target_profile: Profile,
        output: &[u8],
    ) -> BTreeSet<Pair> {
        let (limits, cancel) = (Limits::bounded(), NeverCancel);
        let a = Model::parse(source_profile, source, &limits, &cancel)
            .unwrap()
            .unwrap();
        let b = Model::parse(target_profile, output, &limits, &cancel)
            .unwrap()
            .unwrap();
        let ai = a
            .index(source_profile, source, "source", &limits, &cancel, |_| {
                Ok(())
            })
            .unwrap();
        let bi = b
            .index(target_profile, output, "output", &limits, &cancel, |_| {
                Ok(())
            })
            .unwrap();
        let mut seen = BTreeSet::new();
        let visited = a.visit(source_profile, source, "source", &limits, &cancel, |unit| {
            if *unit.universe != Universe::TypedValues || ai.is_reference(unit) {
                return Ok(());
            }
            let node = ai
                .unit(unit)
                .expect("a source unit resolves to its native node");
            let target = ai
                .corresponding(node, &bi)
                .expect("a carried value keeps its address");
            bi.with_unit(target, |target| {
                seen.insert((kind(unit), kind(target)));
                Ok(())
            })
        });
        assert!(visited.is_ok(), "{visited:?}");
        seen
    }
    /// The universes a source declares units in.
    fn universes(profile: Profile, source: &[u8]) -> BTreeSet<&'static str> {
        let mut seen = BTreeSet::new();
        crate::source_units(
            profile,
            source,
            "source",
            &Limits::bounded(),
            &NeverCancel,
            |unit| {
                seen.insert(match unit.universe {
                    Universe::TypedValues => "typed_values",
                    Universe::Syntax => "syntax",
                    Universe::LexicalTrivia => "lexical_trivia",
                    Universe::SourceBytes => "source_bytes",
                    _ => "other",
                });
                Ok(())
            },
        )
        .unwrap();
        seen
    }
    fn corpus(extension: &str) -> Vec<(String, Vec<u8>)> {
        let directory = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/transformations/inputs"
        );
        let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|found| found == extension))
            .map(|path| {
                (
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    std::fs::read(&path).unwrap(),
                )
            })
            .collect();
        files.sort();
        assert!(
            !files.is_empty(),
            "the example corpus holds .{extension} inputs"
        );
        files
    }
    /// What one adapter did across a set of inputs.
    #[derive(Default)]
    struct Seen {
        pairs: BTreeSet<Pair>,
        refusals: BTreeSet<&'static str>,
        universes: BTreeSet<&'static str>,
        converted: usize,
    }
    fn run(
        adapter: &Adapter,
        inputs: &[(String, Vec<u8>)],
        convert: impl Fn(&[u8]) -> regen_core::Result<Vec<u8>>,
        seen: &mut Seen,
        outputs: &mut Vec<(String, Vec<u8>)>,
    ) {
        for (name, input) in inputs {
            match convert(input) {
                Ok(output) => {
                    for (from, to) in pairs(adapter.source, input, adapter.target, &output) {
                        let (source, target): (Vec<&str>, Vec<&str>) = (
                            from.iter().map(String::as_str).collect(),
                            to.iter().map(String::as_str).collect(),
                        );
                        assert!(
                            adapter
                                .observed("typed_values", &source, Some(&target))
                                .is_some(),
                            "{}: {name} maps {from:?} to {to:?}, which the table does not declare",
                            adapter.id
                        );
                        seen.pairs.insert((from, to));
                    }
                    seen.universes.extend(universes(adapter.source, input));
                    seen.converted += 1;
                    outputs.push((name.clone(), output));
                }
                Err(error)
                    if error.disposition == regen_core::contracts::Disposition::Unsupported =>
                {
                    assert!(
                        adapter.refusal(error.code).is_some(),
                        "{}: {name} is refused with {}, which the table does not declare",
                        adapter.id,
                        error.code
                    );
                    seen.refusals.insert(error.code);
                }
                // Input the source format itself rejects never reaches an adapter.
                Err(_) => {}
            }
        }
    }
    /// The table claims nothing the code did not do: every rule was produced.
    fn exhausted(adapter: &Adapter, seen: &Seen) {
        assert!(seen.converted > 0, "{}", adapter.id);
        for rule in adapter.rules {
            match rule.effect {
                Effect::Mapped { target } | Effect::Rewritten { target } => assert!(
                    seen.pairs.iter().any(|(from, to)| rule.source.is_some_and(
                        |source| source == from.iter().map(String::as_str).collect::<Vec<_>>()
                    ) && target
                        == to.iter().map(String::as_str).collect::<Vec<_>>()),
                    "{}: no input maps {:?} to {target:?}",
                    adapter.id,
                    rule.source
                ),
                Effect::Refused { code } => assert!(
                    seen.refusals.contains(code),
                    "{}: no input is refused with {code}",
                    adapter.id
                ),
                // The exclusion itself is a recorded disposition of a run; here the universe must exist.
                Effect::Excluded => assert!(
                    seen.universes.contains(rule.universe),
                    "{}: no input declares {} units",
                    adapter.id,
                    rule.universe
                ),
            }
        }
        // One type path may be carried or refused, depending on the occurrence; the table says when.
        for (index, rule) in adapter.rules.iter().enumerate() {
            let shared = adapter.rules.iter().enumerate().any(|(other, same)| {
                other != index && same.universe == rule.universe && same.source == rule.source
            });
            assert!(
                rule.when.chars().count() <= 32,
                "{}: {:?}",
                adapter.id,
                rule.when
            );
            assert!(
                !shared || !rule.when.is_empty(),
                "{}: {:?} needs a condition because another rule shares its source",
                adapter.id,
                rule.source
            );
        }
    }
    fn toml_to_json(input: &[u8]) -> regen_core::Result<Vec<u8>> {
        crate::toml::Document::parse(input, &Limits::bounded())?
            .to_json_checked(&Limits::bounded(), &NeverCancel)
    }
    fn json_to_toml(input: &[u8]) -> regen_core::Result<Vec<u8>> {
        crate::toml::from_json_checked(
            &crate::json::Document::parse(input, &Limits::bounded())?,
            &Limits::bounded(),
            &NeverCancel,
        )
    }
    fn format(input: &[u8]) -> regen_core::Result<Vec<u8>> {
        crate::serialize(Profile::Json, input, &Limits::bounded(), &NeverCancel, true)
    }
    fn named(inputs: &[&[u8]]) -> Vec<(String, Vec<u8>)> {
        inputs
            .iter()
            .enumerate()
            .map(|(index, input)| (format!("witness {index}"), input.to_vec()))
            .collect()
    }

    #[test]
    fn tables_agree_with_the_conversions_on_the_example_corpus() {
        let json = corpus("json");
        // JSON to TOML: the corpus, then one witness per rule the corpus leaves out.
        let (mut forward, mut toml) = (Seen::default(), Vec::new());
        run(
            &crate::toml::JSON_TO_TOML,
            &json,
            json_to_toml,
            &mut forward,
            &mut toml,
        );
        run(
            &crate::toml::JSON_TO_TOML,
            &named(&[
                br#"{"ratio":1.5e3,"deep":{"list":[true,{}]}}"#,
                br#"{"huge":1e999}"#,
                b"[1]",
            ]),
            json_to_toml,
            &mut forward,
            &mut toml,
        );
        exhausted(&crate::toml::JSON_TO_TOML, &forward);
        assert!(
            forward.refusals.contains("json_toml_null"),
            "the corpus holds the null example"
        );
        // TOML to JSON: the corpus, every TOML document the forward conversion wrote, then witnesses.
        let (mut inverse, mut back) = (Seen::default(), Vec::new());
        run(
            &crate::toml::TOML_TO_JSON,
            &corpus("toml"),
            toml_to_json,
            &mut inverse,
            &mut back,
        );
        run(
            &crate::toml::TOML_TO_JSON,
            &toml,
            toml_to_json,
            &mut inverse,
            &mut back,
        );
        run(
            &crate::toml::TOML_TO_JSON,
            &named(&[
                b"a.b = [0x10, 2.5]\nflag = true\npoint = {x = 1}\n[[items]]\nname = \"n\"\n",
                b"when = 1979-05-27\n",
                b"limit = inf\n",
            ]),
            toml_to_json,
            &mut inverse,
            &mut back,
        );
        exhausted(&crate::toml::TOML_TO_JSON, &inverse);
        // Formatting: every JSON input the corpus holds.
        let (mut same, mut formatted) = (Seen::default(), Vec::new());
        run(&JSON_FORMAT, &json, format, &mut same, &mut formatted);
        exhausted(&JSON_FORMAT, &same);
        assert!(same.refusals.is_empty());
        data_tables();
        #[cfg(feature = "sysml-json")]
        assert_eq!(sysml_json_refusals(), Ok(()));
        #[cfg(feature = "xml")]
        xml_refusals();
    }
    #[cfg(feature = "sysml-json")]
    fn sysml_json_refusals() -> Result<(), &'static str> {
        const NEGATED: &[u8] = include_bytes!(
            "../../../examples/transformations/inputs/requirements/sysml-json/negated-satisfaction.json"
        );
        const NULL: &[u8] = include_bytes!(
            "../../../examples/transformations/inputs/requirements/sysml-json/null-attribute.view.json"
        );
        const STALE: &[u8] = include_bytes!(
            "../../../examples/transformations/inputs/requirements/sysml-json/stale-view.json"
        );
        for (from, to, inputs) in [
            (Profile::SysmlJson, Profile::Json, &[NEGATED][..]),
            (Profile::Json, Profile::SysmlJson, &[NULL, STALE][..]),
        ] {
            let mode = crate::conversion_mode(from, to).ok_or("missing conversion")?;
            let table = adapter(mode, from, to).ok_or("missing table")?;
            let declared: BTreeSet<_> = table
                .rules
                .iter()
                .filter_map(|rule| match rule.effect {
                    Effect::Refused { code } => Some(Some(code)),
                    _ => None,
                })
                .collect();
            let seen: BTreeSet<_> = inputs
                .iter()
                .map(|input| {
                    crate::provider::conversion_bytes(
                        mode,
                        to,
                        from,
                        input,
                        &crate::Context::default(),
                        &Limits::bounded(),
                        &NeverCancel,
                        true,
                    )
                    .err()
                    .map(|error| error.code)
                })
                .collect();
            assert_eq!(seen, declared, "{mode}");
        }
        Ok(())
    }
    #[cfg(feature = "xml")]
    fn xml_refusals() {
        let oversized = format!("<r{} />", "x".repeat(257));
        let deep = "[".repeat(65);
        let document: &[&[u8]] = &[
            b"\xff",
            b"<?xml version='1.1'?><r/>",
            b"<?xml version='1.0' encoding='latin1'?><r/>",
            b"<r></s>",
            b"<r>&#0;</r>",
            b"<p:r/>",
            b"<r>&absent;</r>",
            b"<!DOCTYPE r []><r/>",
            oversized.as_bytes(),
            b"<r/>",
        ];
        let tree: &[&[u8]] = &[
            b"{}",
            b"\xff",
            b"\xef\xbb\xbf{}",
            b"[",
            br#"{"x":1,"x":2}"#,
            deep.as_bytes(),
        ];
        for table in all().iter().filter(|a| {
            a.id == "same-profile" && matches!(a.source, Profile::Xml | Profile::Xhtml)
                || crate::XML_CONVERSIONS.contains(&(a.id, a.source, a.target))
        }) {
            let inputs = if table.source == Profile::Json {
                tree
            } else {
                document
            };
            let seen: BTreeSet<_> = inputs
                .iter()
                .filter_map(|input| {
                    crate::provider::conversion_bytes(
                        table.id,
                        table.target,
                        table.source,
                        input,
                        &crate::Context::default(),
                        &Limits::bounded(),
                        &NeverCancel,
                        true,
                    )
                    .err()
                    .map(|error| error.code)
                })
                .collect();
            let declared: BTreeSet<_> = table
                .rules
                .iter()
                .filter_map(|row| match row.effect {
                    Effect::Refused { code } => Some(code),
                    _ => None,
                })
                .collect();
            assert_eq!(
                seen,
                declared,
                "{}: {} to {}",
                table.id,
                table.source.id(),
                table.target.id()
            );
        }
    }
    fn data_tables() {
        let mut adapters = Vec::new();
        data::register(&mut adapters);
        let limits = Limits::bounded();
        for adapter in adapters {
            let inputs: &[&[u8]] = match adapter.source {
                Profile::Json => &[br#"[{"true":[null,true,"x",1,1.2],"[]":{}},[],[1]]"#, b"0"],
                Profile::Jsonl => &[b" {\"a\":[null,true,\"s\",2,1.5]}\r\n[]\n", b""],
                Profile::Yaml => &[
                    b"a: &x [1.5, true, 2, 'yes', {}]\nb: *x\n",
                    b"n: null",
                    b"n: [.inf,-.inf,.nan]",
                    b"n: 1e999",
                    b"n: 99999999999999999999",
                    b"42",
                ],
                Profile::Toml => &[
                    b"a = [1.2,true,'s',1,{}]\n[[t]]\na = 'name'",
                    b"a=[inf,-inf,nan]",
                    b"a=-nan",
                    b"d=2000-01-01",
                    b"a=[2000-01-01T00:00:00, 01:02:03, 2000-01-01T00:00:00Z]",
                ],
                _ => unreachable!(),
            };
            let mut seen = Seen::default();
            run(
                adapter,
                &named(inputs),
                |bytes| {
                    crate::provider::conversion_bytes(
                        adapter.id,
                        adapter.target,
                        adapter.source,
                        bytes,
                        &crate::Context::default(),
                        &limits,
                        &NeverCancel,
                        true,
                    )
                },
                &mut seen,
                &mut Vec::new(),
            );
            exhausted(adapter, &seen);
        }
    }
    #[test]
    fn round_trip_relations_hold_as_declared() -> Result<(), Box<dyn std::error::Error>> {
        let (limits, cancel) = (Limits::bounded(), NeverCancel);
        checked_data_trips()?;
        #[cfg(feature = "sysml-json")]
        sysml_json_trips()?;
        #[cfg(feature = "xml")]
        xml_trips()?;
        let trip = crate::toml::JSON_TO_TOML.round_trip.unwrap();
        assert_eq!(
            (trip.inverse, trip.preformatted, trip.otherwise, trip.except),
            (
                crate::toml::TOML_TO_JSON.id,
                "bytes",
                "json-values",
                "an integer written -0 returns as 0"
            )
        );
        // The exception, found by walking each input: an integer lexeme that is negative zero.
        fn negative_zero(node: &crate::json::Node<'_>) -> bool {
            match &node.kind {
                crate::json::Kind::Number(raw) => *raw == "-0",
                crate::json::Kind::Array(items) => items.iter().any(negative_zero),
                crate::json::Kind::Object(members) => {
                    members.iter().any(|member| negative_zero(&member.value))
                }
                _ => false,
            }
        }
        let values =
            |bytes: &[u8]| crate::serialize(Profile::Json, bytes, &limits, &cancel, false).unwrap();
        let (mut held, mut respelled, mut excepted) = (0, 0, 0);
        for (name, input) in corpus("json") {
            let Ok(toml) = json_to_toml(&input) else {
                continue;
            };
            let back = toml_to_json(&toml).unwrap();
            if negative_zero(
                crate::json::Document::parse(&input, &limits)
                    .unwrap()
                    .root(),
            ) {
                // TOML integers return as their decimal value, so the sign of an integer zero is not kept.
                assert_ne!(values(&input), values(&back), "{name}");
                excepted += 1;
                continue;
            }
            // Every other accepted input returns with equal values: exact number lexemes, member order, string content.
            assert_eq!(values(&input), values(&back), "{name}");
            // An input in the JSON writer's own spelling returns byte for byte.
            let formatted = format(&input).unwrap();
            let mut again = toml_to_json(&json_to_toml(&formatted).unwrap()).unwrap();
            again.push(b'\n');
            assert_eq!(formatted, again, "{name}");
            held += 1;
            respelled += usize::from(back != input);
        }
        assert!(
            held > 0 && respelled > 0 && excepted > 0,
            "the corpus holds inputs for each declared relation and for the exception"
        );
        Ok(())
    }
    #[cfg(feature = "sysml-json")]
    fn sysml_json_trips() -> Result<(), Box<dyn std::error::Error>> {
        let limits = Limits::bounded();
        let context = crate::Context::default();
        let convert = |mode, from, to, input: &[u8]| {
            crate::provider::conversion_bytes(
                mode,
                to,
                from,
                input,
                &context,
                &limits,
                &NeverCancel,
                true,
            )
        };
        let elements = include_bytes!(
            "../../../examples/transformations/inputs/requirements/sysml-json/elements.json"
        );
        let view = convert(
            "sysml-json-to-json-checked",
            Profile::SysmlJson,
            Profile::Json,
            elements,
        )?;
        for &(mode, from, to) in crate::REQUIREMENTS_CONVERSIONS
            .iter()
            .filter(|(_, from, to)| {
                (*from == Profile::SysmlJson || *to == Profile::SysmlJson)
                    && from.available()
                    && to.available()
            })
        {
            let table = adapter(mode, from, to).ok_or(mode)?;
            let sample: &[u8] = match (from, to) {
                (Profile::SysmlJson, Profile::Json) => elements,
                (Profile::Json, Profile::SysmlJson) => &view,
                (Profile::Sysml, Profile::SysmlJson) => b"requirement <R> Pump;",
                _ => {
                    assert!(table.round_trip.is_none(), "{mode}");
                    continue;
                }
            };
            let trip = table.round_trip.ok_or(mode)?;
            assert_eq!(Some(trip.inverse), crate::conversion_mode(to, from));
            assert_eq!(trip.otherwise, crate::measure::laws::value_relation(from));
            assert_eq!(trip.preformatted, "bytes");
            let formatted = crate::serialize(from, sample, &limits, &NeverCancel, true)?;
            let forward = convert(mode, from, to, &formatted)?;
            let back = convert(trip.inverse, to, from, &forward)?;
            assert_eq!(back, formatted, "{mode}");
            assert!(
                crate::measure::laws::values_equal(from, sample, &back, &limits, &NeverCancel)?,
                "{mode}"
            );
        }
        Ok(())
    }
    #[cfg(feature = "xml")]
    fn xml_trips() -> regen_core::Result<()> {
        let (limits, cancel) = (Limits::bounded(), NeverCancel);
        let normal = br#"<html xmlns="http://www.w3.org/1999/xhtml" a="v">text</html>"#;
        let tree = crate::xml::tree::to_json(normal, &limits, &cancel)?;
        let exceptional =
            include_bytes!("../../../examples/transformations/expected/note-tree.json");
        for &(mode, source, target) in crate::XML_CONVERSIONS {
            let Some(trip) = adapter(mode, source, target).and_then(|a| a.round_trip) else {
                assert!(!source.available() || !target.available());
                continue;
            };
            assert_eq!(Some(trip.inverse), crate::conversion_mode(target, source));
            assert_eq!(trip.otherwise, crate::measure::laws::value_relation(source));
            assert_eq!(trip.preformatted, "bytes");
            let back = |input: &[u8]| {
                let context = crate::Context::default();
                let output = crate::provider::conversion_bytes(
                    mode, target, source, input, &context, &limits, &cancel, true,
                )?;
                crate::provider::conversion_bytes(
                    trip.inverse,
                    source,
                    target,
                    &output,
                    &context,
                    &limits,
                    &cancel,
                    true,
                )
            };
            let input = if source == Profile::Json {
                tree.as_slice()
            } else {
                normal.as_slice()
            };
            let formatted = crate::serialize(source, input, &limits, &cancel, true)?;
            assert_eq!(back(&formatted)?, formatted, "{mode}");
            let (sample, values, spelling): (&[u8], bool, bool) = match source {
                Profile::Json => (exceptional, false, false),
                Profile::Xhtml => (
                    br#"<html xmlns="http://www.w3.org/1999/xhtml">&nbsp;</html>"#,
                    true,
                    false,
                ),
                _ => (
                    b"<!--note--><html xmlns='http://www.w3.org/1999/xhtml'></html>",
                    true,
                    true,
                ),
            };
            let result = back(sample)?;
            assert_eq!(
                crate::measure::laws::values_equal(source, sample, &result, &limits, &cancel)?,
                values,
                "{mode}"
            );
            assert_eq!(
                result == crate::serialize(source, sample, &limits, &cancel, true)?,
                spelling,
                "{mode}"
            );
            assert_eq!(trip.except.is_empty(), spelling, "{mode}");
        }
        Ok(())
    }
    fn exception_spellings(source: Profile, target: Profile) -> &'static [&'static str] {
        match (source, target) {
            (Profile::Yaml, Profile::Json) => {
                &["0x10", "0o10", "+2", "02", ".5", "1.", "!!float 1"]
            }
            (Profile::Yaml, Profile::Toml) => &[
                "0x10",
                "0o10",
                "+2",
                "02",
                ".5",
                "1.",
                "!!float 1",
                "-0",
                ".Inf",
                ".INF",
                "+.inf",
                "-.Inf",
                ".NaN",
                ".NAN",
            ],
            (Profile::Toml, Profile::Yaml) => &[
                "0x10", "0o10", "0b10", "1_0", "+2", "-0", "+0", "1_0.0", "+1.0", "+inf", "+nan",
            ],
            _ => &[],
        }
    }
    fn trip_inputs(source: Profile, target: Profile) -> Vec<(String, Vec<u8>)> {
        let extension = match source {
            Profile::Json => "json",
            Profile::Jsonl => "jsonl",
            Profile::Yaml => "yaml",
            Profile::Toml => "toml",
            Profile::Csv => "csv",
            Profile::Tsv => "tsv",
            _ => unreachable!(),
        };
        let mut inputs = corpus(extension);
        let witness: &[u8] = match source {
            Profile::Json if matches!(target, Profile::Csv | Profile::Tsv) => br#" [{"id":"007"}]"#,
            Profile::Json => br#" [{"a":-0},null,[],[]]"#,
            Profile::Jsonl if matches!(target, Profile::Csv | Profile::Tsv) => br#"{"id":"007"}"#,
            Profile::Jsonl => b" -0\r\n[1]",
            Profile::Yaml => b"a: 1",
            Profile::Toml => b"a = 1",
            Profile::Csv | Profile::Tsv => b"id\r\n007",
            _ => unreachable!(),
        };
        inputs.push(("accepted witness".to_owned(), witness.to_vec()));
        inputs
    }
    fn checked_data_trips() -> regen_core::Result<()> {
        let (limits, cancel) = (Limits::bounded(), NeverCancel);
        for &(mode, source, target) in crate::DATA_CONVERSIONS.iter().chain(crate::CSV_CONVERSIONS)
        {
            let Some(trip) = adapter(mode, source, target).and_then(|a| a.round_trip) else {
                continue;
            };
            if mode == "json-to-toml-checked" {
                continue;
            } // The lexeme walk above covers this table.
            assert_eq!(Some(trip.inverse), crate::conversion_mode(target, source));
            let relation = crate::measure::laws::value_relation(source);
            assert_eq!(trip.otherwise, relation);
            assert_eq!(
                trip.preformatted,
                if matches!(source, Profile::Yaml | Profile::Toml) {
                    relation
                } else {
                    "bytes"
                }
            );
            let convert = |mode, from, to, input: &[u8]| {
                crate::provider::conversion_bytes(
                    mode,
                    to,
                    from,
                    input,
                    &crate::Context::default(),
                    &limits,
                    &cancel,
                    true,
                )
            };
            let check =
                |input: &[u8], name: &str, expect: bool, native: bool| -> regen_core::Result<()> {
                    let output = convert(mode, source, target, input)?;
                    let back = convert(trip.inverse, target, source, &output)?;
                    let holds = if native && trip.preformatted == "bytes" {
                        input == back
                    } else {
                        crate::measure::laws::values_equal(source, input, &back, &limits, &cancel)?
                    };
                    assert_eq!(
                        holds,
                        expect,
                        "{mode}, {name}, native={native}: {}",
                        String::from_utf8_lossy(&back)
                    );
                    Ok(())
                };
            let mut checked = 0;
            for (name, input) in trip_inputs(source, target) {
                if let Err(error) = convert(mode, source, target, &input) {
                    assert_ne!(name, "accepted witness", "{mode}: {error}");
                    assert!(
                        matches!(
                            error.disposition,
                            regen_core::contracts::Disposition::InvalidInput
                                | regen_core::contracts::Disposition::Unsupported
                        ),
                        "{mode}: {error}"
                    );
                    continue;
                }
                let expect = !(source == Profile::Yaml && name == "radix.yaml");
                check(&input, &name, expect, false)?;
                let formatted = crate::serialize(source, &input, &limits, &cancel, true)?;
                check(&formatted, &name, expect, true)?;
                checked += 1;
            }
            assert!(checked > 0);
            let spellings = exception_spellings(source, target);
            assert_eq!(trip.except.is_empty(), spellings.is_empty());
            for value in spellings {
                let input = format!(
                    "n{} {value}",
                    if source == Profile::Yaml { ":" } else { " =" }
                );
                check(input.as_bytes(), value, false, false)?;
                let formatted = crate::serialize(source, input.as_bytes(), &limits, &cancel, true)?;
                // Native formatting itself can remove an exceptional spelling. Compare to that input, not the original.
                let retained = crate::measure::laws::values_equal(
                    source,
                    input.as_bytes(),
                    &formatted,
                    &limits,
                    &cancel,
                )?;
                check(&formatted, value, !retained, true)?;
            }
        }
        Ok(())
    }
    fn base_table_count() -> usize {
        #[cfg(feature = "markdown")]
        let extra_md = 1 + crate::frontmatter::tables().len();
        #[cfg(not(feature = "markdown"))]
        let extra_md = 0;
        #[cfg(feature = "workload")]
        let extra_wl = crate::workload_spec::profile::tables().len();
        #[cfg(not(feature = "workload"))]
        let extra_wl = 0;
        4 + 5 * usize::from(cfg!(feature = "yaml"))
            + 3 * usize::from(cfg!(feature = "jsonl"))
            + (crate::CSV_CONVERSIONS.len() + 2) * usize::from(cfg!(feature = "csv"))
            + 23 * usize::from(cfg!(feature = "sql"))
            + usize::from(cfg!(feature = "html-convert"))
            + crate::TOML_RECORD_CONVERSIONS
                .iter()
                .filter(|(_, a, b)| a.available() && b.available())
                .count()
            + crate::MARKUP_CONVERSIONS
                .iter()
                .filter(|(mode, from, to)| {
                    from.available()
                        && to.available()
                        && (!matches!(
                            *mode,
                            "asciidoc-to-html-checked" | "html-to-asciidoc-checked"
                        ) || cfg!(feature = "html-convert"))
                })
                .count()
            + extra_md
            + extra_wl
            + 2 * usize::from(cfg!(all(feature = "rst", feature = "csv")))
            + all()
                .iter()
                .filter(|t| {
                    crate::is_foundation(t.source)
                        || crate::is_foundation(t.target)
                        || crate::is_cert(t.source)
                        || crate::is_cert(t.target)
                })
                .count()
            + 3 * (usize::from(cfg!(feature = "xml")) + usize::from(cfg!(feature = "xhtml")))
    }
    #[test]
    fn lookup_is_by_mode_and_profiles() {
        assert_eq!(
            adapter("json-to-toml-checked", Profile::Json, Profile::Toml).map(|found| found.id),
            Some("json-to-toml-checked")
        );
        assert_eq!(
            adapter("same-profile", Profile::Json, Profile::Json).map(|found| found.rules.len()),
            Some(11)
        );
        #[cfg(feature = "requirements")]
        assert_eq!(
            all().len(),
            base_table_count() + crate::requirements::tables().len()
        );
        #[cfg(not(feature = "requirements"))]
        assert_eq!(all().len(), base_table_count());
        assert!(
            adapter("same-profile", Profile::Json, Profile::Toml).is_none()
                && adapter("json-to-toml-checked", Profile::Toml, Profile::Json).is_none()
        );
        assert!(
            serde_json::to_string(&crate::toml::TOML_TO_JSON)
                .unwrap()
                .contains(r#""effect":{"kind":"refused","code":"toml_json_datetime"}"#)
        );
    }
    #[test]
    fn tables_are_closed_data_and_conflicting_rules_are_refused() {
        // Every compiled table reads back from its own serialization, agrees with the static lookup and has no conflict.
        for adapter in all() {
            let table = Table::of(adapter);
            assert_eq!(Table::parse(&table.to_bytes()).unwrap(), table);
            assert_eq!(table.conflicts(), Vec::new(), "{}", adapter.id);
            assert!(
                !table.held_by.is_empty()
                    && table.held_by.iter().all(|held| held
                        .file
                        .starts_with("crates/regen-formats/")
                        || held.file.starts_with("crates/regen-render/tests/")
                        || held.file.starts_with("crates/regen-cli/tests/")),
                "{}: a table names the tests that hold it",
                adapter.id
            );
            for (index, rule) in adapter.rules.iter().enumerate() {
                let found = match rule.effect {
                    Effect::Mapped { target } | Effect::Rewritten { target } => {
                        table.observed(rule.universe, rule.source.unwrap_or(&[]), Some(target))
                    }
                    Effect::Excluded => {
                        let source = rule.source.unwrap_or(&[]);
                        let first = table.observed(rule.universe, source, None);
                        assert_eq!(first, adapter.observed_at(rule.universe, source, None));
                        #[cfg(feature = "requirements")]
                        let first = if first == Some(index) {
                            first
                        } else {
                            let kind = match rule.source {
                                Some(["json", "object"]) => Some("json/object"),
                                Some(["json", "array"]) => Some("json/array"),
                                _ => None,
                            };
                            kind.and_then(|kind| {
                                crate::requirements::convert::excluding_rule(
                                    adapter.id,
                                    adapter.source,
                                    adapter.target,
                                    (kind, rule.when),
                                )
                            })
                        };
                        first
                    }
                    Effect::Refused { code } => table.refusal(code),
                };
                assert_eq!(found, Some(index), "{}: rule {index}", adapter.id);
            }
        }
        assert_eq!(Table::of(&crate::toml::JSON_TO_TOML).held_by.len(), 2);
        // Two carried rules that share source and target: the table is refused.
        let mut twice = Table::of(&crate::toml::JSON_TO_TOML);
        twice.rules.push(twice.rules[5].clone());
        assert_eq!(
            twice
                .conflicts()
                .iter()
                .map(|conflict| (conflict.code, conflict.rules.clone()))
                .collect::<Vec<_>>(),
            [("duplicate_carried", vec![5, 16])]
        );
        assert_eq!(twice.check().unwrap_err().code, "rule_conflict");
        // The same holds under different conditions: the pair is still one source and one target.
        twice.rules[16].when = "again".into();
        assert_eq!(twice.check().unwrap_err().code, "rule_conflict");
        // A shared source needs a condition on each rule; a refusal code is declared once.
        let mut unconditional = Table::of(&crate::toml::JSON_TO_TOML);
        unconditional.rules[6].when.clear();
        assert!(
            unconditional
                .conflicts()
                .iter()
                .all(|conflict| conflict.code == "condition_missing")
                && !unconditional.conflicts().is_empty()
        );
        let mut refused = Table::of(&crate::toml::TOML_TO_JSON);
        refused.rules.push(refused.rules[9].clone());
        assert_eq!(refused.conflicts()[0].code, "duplicate_refusal");
        // Supplied tables are closed data.
        for broken in [
            r#"{"format":"regen.adapter-rules/2","id":"x","source":"a","target":"b","rules":[],"extra":1}"#,
            r#"{"format":"regen.adapter-rules/2","id":"x","source":"a","target":"b","rules":[]}"#,
            r#"{"format":"regen.adapter-rules/2","id":"x","source":"a","target":"b","rules":[{"universe":"values","source":null,"when":"","effect":{"kind":"excluded"}}]}"#,
            r#"{"format":"regen.adapter-rules/2","id":"x","source":"a","target":"b","rules":[{"universe":"syntax","source":null,"when":"","effect":{"kind":"dropped"}}]}"#,
            r#"{"format":"regen.adapter-rules/3","id":"x","source":"a","target":"b","rules":[{"universe":"syntax","source":null,"when":"","effect":{"kind":"excluded"}}]}"#,
        ] {
            assert_eq!(
                Table::parse(broken.as_bytes()).unwrap_err().code,
                "rule_table",
                "{broken}"
            );
        }
    }

    #[test]
    fn exclusion_conditions_ignore_case_and_edge_space() {
        let mut exclusions = Table::of(&crate::toml::JSON_TO_TOML);
        exclusions.rules = ["excluded column", " Excluded Column ", "   ", "container"]
            .into_iter()
            .map(|when| TableRule {
                universe: "typed_values".into(),
                source: Some(vec!["json".into(), "string".into()]),
                when: when.into(),
                effect: TableEffect::Excluded,
                value: None,
            })
            .collect();
        assert_eq!(
            exclusions
                .conflicts()
                .into_iter()
                .map(|c| (c.code, c.rules))
                .collect::<Vec<_>>(),
            [
                ("duplicate_excluded", vec![0, 1]),
                ("duplicate_excluded", vec![0, 2]),
                ("duplicate_excluded", vec![1, 2]),
                ("duplicate_excluded", vec![2, 3]),
            ]
        );
    }
}
