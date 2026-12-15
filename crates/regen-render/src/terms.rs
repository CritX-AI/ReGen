// SPDX-License-Identifier: Apache-2.0
//! Glossaries (`regen.glossary/1`) and the terms they define in prose.
//!
//! A glossary is closed JSON: domains, protected phrases and entries. Each
//! entry states every surface form it is written in (term, plurals,
//! abbreviations, aliases); no inflection rule is applied, so what is
//! recognised is exactly what the file says. [`Glossary::decode`] admits and
//! validates one under the selected limits and refuses a form that two `auto`
//! entries claim on some page where both apply. [`Glossary::page`] selects the
//! entries that apply on one page; [`Page::annotate`] turns one run of prose
//! into escaped HTML with inert term marks and explicit references;
//! [`Glossary::render_page`] writes the glossary page; [`Glossary::data_script`]
//! is the data the browser component ([`COMPONENT_JS`]) reads. Recognition is
//! deterministic: leftmost, then longest, whole words, and never guessed
//! between two entries.
mod glob;
mod identifiers;
mod matcher;
mod page;
#[cfg(test)]
mod tests;

pub use identifiers::Identifiers;
use matcher::{Claim, Owner, Trie};
pub use matcher::{Found, Inline, Links, Piece, Record, inlines, references};
pub use page::{Heading, PageParts, RenderedPage};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use regen_formats::json::{Kind as JsonKind, Node as JsonNode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The glossary format.
pub const FORMAT: &str = "regen.glossary/1";
/// The browser data derived from a glossary ([`Glossary::data`]).
pub const DATA_FORMAT: &str = "regen.glossary-data/1";
/// JSON Schema of [`FORMAT`]; the decoder's rules beyond it are in `docs/agents/glossary.md`.
pub const SCHEMA: &[u8] = include_bytes!("../contracts/glossary.schema.json");
/// The term component's stylesheet.
pub const COMPONENT_CSS: &str = include_str!("terms/component.css");
/// The term component: modes, filters, tooltip and `window.RegenTerms`.
pub const COMPONENT_JS: &str = include_str!("terms/component.js");
/// States the context-overlap analysis of two entries explores before it
/// leaves the pair to the page-time check.
const OVERLAP_BUDGET: usize = 4096;
/// The anchor of the group of entries that name no domain, where domains exist.
pub const OTHER_TERMS: &str = "other-terms";

fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("glossary", message)
}

/// The ceilings of one glossary under the selected limits. Each is a fixed
/// share of the capacity's product bytes (`memory_bytes / 8`): the file 1/32
/// of it, as one Markdown source, and the others fixed fractions of the file.
/// Under `bounded`: 1 MiB, 2048 entries, 32 forms of 256 bytes per entry,
/// 1 KiB definitions, 16 KiB bodies, 64 domains, 512 protected phrases, 16
/// contexts and 64 related entries per entry; four times as much under `large`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct GlossaryLimits {
    pub bytes: u64,
    pub entries: u64,
    pub forms: u64,
    pub form_bytes: u64,
    pub definition_bytes: u64,
    pub body_bytes: u64,
    pub domains: u64,
    pub protected: u64,
    pub contexts: u64,
    pub related: u64,
}
impl GlossaryLimits {
    pub fn of(limits: &Limits) -> Self {
        let bytes = regen_core::capacity::product_bytes(limits) / 32;
        Self {
            bytes,
            entries: bytes / 512,
            forms: bytes / 32_768,
            form_bytes: bytes / 4_096,
            definition_bytes: bytes / 1_024,
            body_bytes: bytes / 64,
            domains: bytes / 16_384,
            protected: bytes / 2_048,
            contexts: bytes / 65_536,
            related: bytes / 16_384,
        }
    }
    /// Refuse `value` above the ceiling `field` selects under `limits`, naming
    /// the ceiling and the capacity that would admit the value.
    pub fn check(
        limits: &Limits,
        what: &str,
        value: u64,
        unit: &str,
        field: fn(&Self) -> u64,
    ) -> Result<()> {
        let ceiling = field(&Self::of(limits));
        if value <= ceiling {
            return Ok(());
        }
        let hint =
            regen_core::capacity::admitting(limits, |other| value <= field(&Self::of(other)));
        Err(Error::limit(format!(
            "glossary {what}: {value}{unit} is above this capacity's ceiling of {ceiling}{unit}; {hint}"
        )))
    }
}

/// How specialised a term is; the reader's experience selects which levels are marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Basic,
    Intermediate,
    Specialist,
}
impl Level {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Basic => "basic",
            Self::Intermediate => "intermediate",
            Self::Specialist => "specialist",
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Basic => "Basic",
            Self::Intermediate => "Intermediate",
            Self::Specialist => "Specialist",
        }
    }
}
/// `auto`: recognised in prose; `explicit`: only through an explicit reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Matching {
    Auto,
    Explicit,
}
/// The case rule of an entry's term, plurals and aliases. Abbreviations and
/// their plurals always match exactly as written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Case {
    /// Equal after the per-character Unicode lowercase mapping.
    #[default]
    Insensitive,
    /// Exactly as written: identifiers such as `AoU-6`, `DD-33` or `W5`.
    Sensitive,
}
/// Which of an entry's forms a recognition matched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FormKind {
    Term,
    Plural,
    Abbreviation,
    AbbreviationPlural,
    Alias,
}
impl FormKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Term => "term",
            Self::Plural => "plural",
            Self::Abbreviation => "abbreviation",
            Self::AbbreviationPlural => "abbreviation_plural",
            Self::Alias => "alias",
        }
    }
    /// Abbreviations match exactly whatever the entry's case rule.
    pub const fn exact(self) -> bool {
        matches!(self, Self::Abbreviation | Self::AbbreviationPlural)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Domain {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Forms {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plural: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub abbreviations: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub abbreviation_plurals: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
}
impl Forms {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}
/// Where a term is defined normatively.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub label: String,
    pub href: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub term: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualifier: Option<String>,
    #[serde(default, skip_serializing_if = "Forms::is_empty")]
    pub forms: Forms,
    #[serde(rename = "match")]
    pub matching: Matching,
    #[serde(default)]
    pub case: Case,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contexts: Vec<String>,
    pub definition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<String>,
    pub level: Level,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_of: Option<String>,
}
impl Entry {
    /// Every surface form with its kind, the term first.
    pub fn surface_forms(&self) -> impl Iterator<Item = (FormKind, &str)> {
        std::iter::once((FormKind::Term, self.term.as_str()))
            .chain(
                self.forms
                    .plural
                    .iter()
                    .map(|value| (FormKind::Plural, value.as_str())),
            )
            .chain(
                self.forms
                    .abbreviations
                    .iter()
                    .map(|value| (FormKind::Abbreviation, value.as_str())),
            )
            .chain(
                self.forms
                    .abbreviation_plurals
                    .iter()
                    .map(|value| (FormKind::AbbreviationPlural, value.as_str())),
            )
            .chain(
                self.forms
                    .aliases
                    .iter()
                    .map(|value| (FormKind::Alias, value.as_str())),
            )
    }
    /// Whether `kind` of this entry matches exactly as written.
    pub fn exact(&self, kind: FormKind) -> bool {
        kind.exact() || self.case == Case::Sensitive
    }
    /// The term with its qualifier: "element (of an argument)".
    pub fn display(&self) -> String {
        match &self.qualifier {
            Some(qualifier) => format!("{} ({qualifier})", self.term),
            None => self.term.clone(),
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    format: String,
    id: String,
    title: String,
    language: String,
    #[serde(default)]
    domains: Vec<Domain>,
    #[serde(default)]
    protected: Vec<String>,
    entries: Vec<Entry>,
}

/// A decoded and validated glossary.
#[derive(Debug)]
pub struct Glossary {
    id: String,
    title: String,
    language: String,
    domains: Vec<Domain>,
    protected: Vec<String>,
    entries: Vec<Entry>,
    sha256: String,
    bytes: u64,
    index: BTreeMap<String, usize>,
    contexts: Vec<glob::Contexts>,
    trie: Trie,
    undecided: Vec<[String; 3]>,
}
impl Glossary {
    /// Admit duplicate-free closed JSON under `limits`, then validate every
    /// member, reference, form and context before anything is recognised.
    pub fn decode(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        Self::decode_within(bytes, limits, cancel, OVERLAP_BUDGET)
    }
    fn decode_within(
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
        budget: usize,
    ) -> Result<Self> {
        crate::check(cancel)?;
        GlossaryLimits::check(limits, "file", bytes.len() as u64, " bytes", |c| c.bytes)?;
        {
            let document = regen_formats::json::Document::parse_with_cancel(bytes, limits, cancel)?;
            closed(document.root(), cancel)?;
        }
        let model: Model =
            serde_json::from_slice(bytes).map_err(|error| invalid(error.to_string()))?;
        Self::validate(model, bytes, limits, cancel, budget)
    }
    fn validate(
        model: Model,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
        budget: usize,
    ) -> Result<Self> {
        if model.format != FORMAT {
            return Err(invalid(format!("format must be {FORMAT}")));
        }
        identifier("glossary id", &model.id)?;
        text(limits, "glossary title", &model.title, |c| c.form_bytes)?;
        language(&model.language)?;
        if model.entries.is_empty() {
            return Err(invalid("a glossary needs at least one entry"));
        }
        GlossaryLimits::check(limits, "entries", model.entries.len() as u64, "", |c| {
            c.entries
        })?;
        GlossaryLimits::check(limits, "domains", model.domains.len() as u64, "", |c| {
            c.domains
        })?;
        GlossaryLimits::check(
            limits,
            "protected phrases",
            model.protected.len() as u64,
            "",
            |c| c.protected,
        )?;
        let mut domains = BTreeSet::new();
        for domain in &model.domains {
            identifier("domain id", &domain.id)?;
            if !domains.insert(domain.id.as_str()) {
                return Err(invalid(format!("domain id {} is used twice", domain.id)));
            }
            text(
                limits,
                &format!("domain {} label", domain.id),
                &domain.label,
                |c| c.form_bytes,
            )?;
            if let Some(description) = &domain.description {
                text(
                    limits,
                    &format!("domain {} description", domain.id),
                    description,
                    |c| c.definition_bytes,
                )?;
            }
        }
        let mut index = BTreeMap::new();
        for (position, entry) in model.entries.iter().enumerate() {
            identifier("entry id", &entry.id)?;
            if domains.contains(entry.id.as_str()) {
                return Err(invalid(format!(
                    "entry {} has the id of a domain; entries and domains share one namespace of page anchors",
                    entry.id
                )));
            }
            if index.insert(entry.id.clone(), position).is_some() {
                return Err(invalid(format!("entry id {} is used twice", entry.id)));
            }
        }
        let mut contexts = Vec::with_capacity(model.entries.len());
        for entry in &model.entries {
            crate::check(cancel)?;
            let id = entry.id.as_str();
            let total = entry.surface_forms().count() as u64;
            GlossaryLimits::check(limits, &format!("entry {id} forms"), total, "", |c| c.forms)?;
            for (kind, value) in entry.surface_forms() {
                form(
                    limits,
                    &format!("entry {id} {}", kind.name().replace('_', " ")),
                    value,
                )?;
            }
            if let Some(qualifier) = &entry.qualifier {
                text(limits, &format!("entry {id} qualifier"), qualifier, |c| {
                    c.form_bytes
                })?;
            }
            text(
                limits,
                &format!("entry {id} definition"),
                &entry.definition,
                |c| c.definition_bytes,
            )?;
            for piece in inlines(&entry.definition)
                .map_err(|error| invalid(format!("entry {id} definition: {}", error.message)))?
            {
                if let Inline::Reference { id: target, .. } = piece
                    && !index.contains_key(target)
                {
                    return Err(invalid(format!(
                        "entry {id} definition: the explicit reference [[{target}|…]] names no entry"
                    )));
                }
            }
            if let Some(body) = &entry.body {
                GlossaryLimits::check(
                    limits,
                    &format!("entry {id} body"),
                    body.len() as u64,
                    " bytes",
                    |c| c.body_bytes,
                )?;
                if body.trim().is_empty()
                    || body
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
                {
                    return Err(invalid(format!(
                        "entry {id} body: Markdown text without control characters other than line feed and tab is required"
                    )));
                }
            }
            let mut seen = BTreeSet::new();
            for domain in &entry.domains {
                if !domains.contains(domain.as_str()) {
                    return Err(invalid(format!(
                        "entry {id} names the undeclared domain {domain}"
                    )));
                }
                if !seen.insert(domain.as_str()) {
                    return Err(invalid(format!(
                        "entry {id} names the domain {domain} twice"
                    )));
                }
            }
            GlossaryLimits::check(
                limits,
                &format!("entry {id} related entries"),
                entry.related.len() as u64,
                "",
                |c| c.related,
            )?;
            let mut seen = BTreeSet::new();
            for related in &entry.related {
                if !index.contains_key(related) {
                    return Err(invalid(format!(
                        "entry {id} relates to {related}, which is not an entry"
                    )));
                }
                if related == id || !seen.insert(related.as_str()) {
                    return Err(invalid(format!(
                        "entry {id} relates to {related} twice or to itself"
                    )));
                }
            }
            GlossaryLimits::check(
                limits,
                &format!("entry {id} contexts"),
                entry.contexts.len() as u64,
                "",
                |c| c.contexts,
            )?;
            if entry.matching == Matching::Explicit && !entry.contexts.is_empty() {
                return Err(invalid(format!(
                    "entry {id}: contexts select the pages where an auto entry is recognised; an explicit entry has none"
                )));
            }
            contexts.push(
                glob::Contexts::parse(&entry.contexts)
                    .map_err(|error| invalid(format!("entry {id}: {}", error.message)))?,
            );
            if let Some(source) = &entry.source {
                text(
                    limits,
                    &format!("entry {id} source label"),
                    &source.label,
                    |c| c.form_bytes,
                )?;
                href(&source.href)
                    .map_err(|error| invalid(format!("entry {id} source: {}", error.message)))?;
            }
            if let Some(concept) = &entry.instance_of {
                let Some(&target) = index.get(concept) else {
                    return Err(invalid(format!(
                        "entry {id} is an instance of {concept}, which is not an entry"
                    )));
                };
                if concept == id || model.entries[target].instance_of.is_some() {
                    return Err(invalid(format!(
                        "entry {id} is an instance of {concept}; a concept is an entry that is not itself an instance"
                    )));
                }
            }
        }
        // Forms: one trie of folded keys. Protected phrases first; then every
        // auto form, refusing a form two entries claim where both apply.
        let mut trie = Trie::default();
        let mut protected = BTreeMap::new();
        for (position, phrase) in model.protected.iter().enumerate() {
            form(limits, "protected phrase", phrase)?;
            let key = fold(phrase);
            if protected.insert(key.clone(), phrase.as_str()).is_some() {
                return Err(invalid(format!(
                    "protected phrase \"{phrase}\" is listed twice"
                )));
            }
            trie.insert(
                &key,
                Claim {
                    owner: Owner::Protected(position as u32),
                    kind: FormKind::Term,
                    exact: None,
                },
            );
        }
        struct Candidate<'a> {
            entry: usize,
            kind: FormKind,
            text: &'a str,
            exact: Option<Box<[char]>>,
        }
        let mut keys: BTreeMap<Vec<char>, Vec<Candidate<'_>>> = BTreeMap::new();
        for (position, entry) in model.entries.iter().enumerate() {
            crate::check(cancel)?;
            // This entry's forms so far: case-insensitive key, written form where exact, kind.
            let mut own: Vec<(Vec<char>, Written, FormKind)> = Vec::new();
            for (kind, value) in entry.surface_forms() {
                let key = fold(value);
                let exact: Written = entry.exact(kind).then(|| value.chars().collect());
                if let Some((_, _, other)) = own.iter().find(|(known, written, _)| {
                    *known == key && collide(written.as_deref(), exact.as_deref())
                }) {
                    return Err(invalid(format!(
                        "entry {} lists the form \"{value}\" twice (as {} and as {})",
                        entry.id,
                        other.name().replace('_', " "),
                        kind.name().replace('_', " ")
                    )));
                }
                own.push((key.clone(), exact.clone(), kind));
                if entry.matching == Matching::Auto {
                    if let Some(phrase) = protected.get(&key) {
                        return Err(invalid(format!(
                            "the protected phrase \"{phrase}\" is also a form of the auto entry {}; a protected phrase is never annotated, so drop one of them",
                            entry.id
                        )));
                    }
                    keys.entry(key).or_default().push(Candidate {
                        entry: position,
                        kind,
                        text: value,
                        exact,
                    });
                }
            }
        }
        let mut undecided = Vec::new();
        for (key, claimed) in &keys {
            for (first, earlier) in claimed.iter().enumerate() {
                for later in &claimed[first + 1..] {
                    if earlier.entry == later.entry
                        || !collide(earlier.exact.as_deref(), later.exact.as_deref())
                    {
                        continue;
                    }
                    crate::check(cancel)?;
                    let (one, other) = (&model.entries[earlier.entry], &model.entries[later.entry]);
                    match glob::overlap(&contexts[earlier.entry], &contexts[later.entry], budget) {
                        Some(false) => (),
                        Some(true) => {
                            return Err(invalid(format!(
                                "the form \"{}\" is claimed by the auto entries {} and {} on pages where both apply; give them contexts that do not overlap, make one of them explicit, or drop the form from one",
                                later.text, one.id, other.id
                            )));
                        }
                        None => {
                            undecided.push([one.id.clone(), other.id.clone(), key.iter().collect()])
                        }
                    }
                }
            }
            for candidate in claimed {
                trie.insert(
                    key,
                    Claim {
                        owner: Owner::Entry(candidate.entry as u32),
                        kind: candidate.kind,
                        exact: candidate.exact.clone(),
                    },
                );
            }
        }
        Ok(Self {
            id: model.id,
            title: model.title,
            language: model.language,
            domains: model.domains,
            protected: model.protected,
            entries: model.entries,
            sha256: regen_core::sha256(bytes),
            bytes: bytes.len() as u64,
            index,
            contexts,
            trie,
            undecided,
        })
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn language(&self) -> &str {
        &self.language
    }
    pub fn domains(&self) -> &[Domain] {
        &self.domains
    }
    pub fn protected(&self) -> &[String] {
        &self.protected
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.index.get(id).map(|&position| &self.entries[position])
    }
    /// SHA-256 of the decoded bytes.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    /// The concept an instance belongs to.
    pub fn concept(&self, entry: &Entry) -> Option<&Entry> {
        entry.instance_of.as_deref().and_then(|id| self.entry(id))
    }
    /// The instances of a concept, in the order of the file.
    pub fn instances<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Entry> + 'a {
        self.entries
            .iter()
            .filter(move |entry| entry.instance_of.as_deref() == Some(id))
    }
    /// Pairs of auto entries sharing a form whose context overlap the decoder
    /// could not decide within its budget: `[first, second, folded form]`. Each
    /// is left to the page-time check, which never annotates a form two
    /// applicable entries claim.
    pub fn undecided(&self) -> &[[String; 3]] {
        &self.undecided
    }
    /// Whether the auto entry `id` is recognised on the page at `path`, relative
    /// to the directory of the glossary file.
    pub fn applies(&self, id: &str, path: &str) -> bool {
        self.index.get(id).is_some_and(|&position| {
            self.entries[position].matching == Matching::Auto
                && self.contexts[position].applies(path)
        })
    }
    /// The entries that apply on the page whose source path, relative to the
    /// directory of the glossary file, is `path` (`case/argument.md`; `../`
    /// for a page outside it): what contexts match.
    pub fn page(&self, path: &str) -> Page<'_> {
        let applicable = self
            .entries
            .iter()
            .zip(&self.contexts)
            .map(|(entry, contexts)| entry.matching == Matching::Auto && contexts.applies(path))
            .collect();
        Page {
            glossary: self,
            path: path.to_owned(),
            applicable,
            identifiers: None,
        }
    }
    /// The browser data: what the component needs to match, filter and explain
    /// terms. Bodies, related entries, sources and contexts stay on the
    /// glossary page; a page states which auto entries do not apply on it.
    pub fn data(&self) -> Value {
        let entries: Vec<Value> = self
            .entries
            .iter()
            .map(|entry| {
                let mut value = json!({"id":entry.id,"term":entry.term,"definition":entry.definition,
                    "match":entry.matching,"case":entry.case,"level":entry.level,"domains":entry.domains});
                if let Some(qualifier) = &entry.qualifier {
                    value["qualifier"] = json!(qualifier);
                }
                if entry.forms != Forms::default() {
                    value["forms"] = json!(entry.forms);
                }
                if let Some(concept) = &entry.instance_of {
                    value["instance_of"] = json!(concept);
                }
                value
            })
            .collect();
        json!({"format":DATA_FORMAT,
            "glossary":{"id":self.id,"title":self.title,"language":self.language,"sha256":self.sha256},
            "domains":self.domains.iter().map(|domain| json!({"id":domain.id,"label":domain.label})).collect::<Vec<_>>(),
            "protected":self.protected,"entries":entries})
    }
    /// [`Glossary::data`] as a static script that assigns `window.RegenTermsData`.
    /// It loads from `file://` and from a server alike; markup-significant
    /// characters are JSON escapes, so the text is never read as HTML.
    pub fn data_script(&self) -> Result<String> {
        let data =
            serde_json::to_string(&self.data()).map_err(|error| invalid(error.to_string()))?;
        let mut script = String::with_capacity(data.len() + 160);
        script.push_str(&format!(
            "// {DATA_FORMAT} of the glossary {} (sha256 {}); data only.\nwindow.RegenTermsData = ",
            self.id, self.sha256
        ));
        for character in data.chars() {
            match character {
                '<' => script.push_str("\\u003c"),
                '>' => script.push_str("\\u003e"),
                '&' => script.push_str("\\u0026"),
                '\u{2028}' => script.push_str("\\u2028"),
                '\u{2029}' => script.push_str("\\u2029"),
                other => script.push(other),
            }
        }
        script.push_str(";\n");
        Ok(script)
    }
    /// Counts for a build record.
    pub fn summary(&self) -> Value {
        let instances = self
            .entries
            .iter()
            .filter(|entry| entry.instance_of.is_some())
            .count();
        let auto = self
            .entries
            .iter()
            .filter(|entry| entry.matching == Matching::Auto)
            .count();
        json!({"format":FORMAT,"id":self.id,"title":self.title,"language":self.language,
            "sha256":self.sha256,"bytes":self.bytes,"entries":self.entries.len(),
            "concepts":self.entries.len() - instances,"instances":instances,
            "auto":auto,"explicit":self.entries.len() - auto,
            "forms":self.entries.iter().map(|entry| entry.surface_forms().count()).sum::<usize>(),
            "domains":self.domains.len(),"protected":self.protected.len(),
            "undecided_overlaps":self.undecided.iter().map(|[first, second, form]| json!({"entries":[first, second],"form":form})).collect::<Vec<_>>()})
    }
}

/// The entries of one glossary that apply on one page.
#[derive(Debug)]
pub struct Page<'g> {
    glossary: &'g Glossary,
    path: String,
    applicable: Vec<bool>,
    identifiers: Option<&'g Identifiers<'g>>,
}
impl<'g> Page<'g> {
    /// Resolve local identifiers in prose and definitions, outside explicit term links.
    pub fn set_identifiers(&mut self, identifiers: &'g Identifiers<'g>) {
        self.identifiers = Some(identifiers);
    }
    pub fn glossary(&self) -> &'g Glossary {
        self.glossary
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    /// The auto entries that are not recognised on this page, in file order:
    /// what a page tells the browser component.
    pub fn excluded(&self) -> Vec<&'g str> {
        self.glossary
            .entries
            .iter()
            .zip(&self.applicable)
            .filter(|(entry, applies)| entry.matching == Matching::Auto && !**applies)
            .map(|(entry, _)| entry.id.as_str())
            .collect()
    }
    /// Every recognition in `text`, leftmost first; byte ranges into `text`.
    /// Explicit references are not parsed here; see [`Page::annotate`].
    pub fn scan(&self, text: &str) -> Vec<Found<'g>> {
        matcher::scan(self.glossary, &self.applicable, text, None)
    }
    /// [`Page::scan`] for text that defines `own`: its forms are [`Found::Own`].
    pub fn scan_own(&self, text: &str, own: &str) -> Vec<Found<'g>> {
        matcher::scan(
            self.glossary,
            &self.applicable,
            text,
            self.glossary.index.get(own).copied(),
        )
    }
    /// One run of prose as escaped HTML: each recognised form becomes
    /// `<span class="regen-term" data-term="ID">`, each explicit reference
    /// `[[ID|text]]` a link to the glossary entry. `None` when nothing changes,
    /// so the caller keeps its own rendering. An unknown or malformed
    /// reference refuses.
    pub fn annotate(
        &self,
        text: &str,
        links: &Links<'_>,
        record: &mut Record,
    ) -> Result<Option<String>> {
        matcher::annotate(self, text, links, record, None)
    }
    /// [`Page::annotate`] for text that defines `own`: its own forms are not marked.
    pub fn annotate_own(
        &self,
        text: &str,
        links: &Links<'_>,
        record: &mut Record,
        own: &str,
    ) -> Result<Option<String>> {
        matcher::annotate(
            self,
            text,
            links,
            record,
            self.glossary.index.get(own).copied(),
        )
    }
}

/// A word character for the whole-word rule: a letter or number (Unicode
/// `Alphabetic` or `N*`), `_`, a combining mark of the five combining blocks,
/// or a zero-width joiner or non-joiner. The browser component uses the same set.
pub fn word(character: char) -> bool {
    character.is_alphanumeric()
        || matches!(character,
            '_' | '\u{200C}' | '\u{200D}' | '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}
/// Unicode `White_Space`; a run of it in prose matches one space of a form.
pub fn space(character: char) -> bool {
    matches!(character,
        '\t'..='\r' | ' ' | '\u{85}' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}'
        | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}')
}
/// The case-insensitive key: each character's Unicode lowercase mapping.
pub fn fold(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).collect()
}
/// A form as written, kept where it matches exactly.
type Written = Option<Box<[char]>>;
/// Two claims of one folded key collide unless both are exact and differ.
fn collide(first: Option<&[char]>, second: Option<&[char]>) -> bool {
    match (first, second) {
        (Some(first), Some(second)) => first == second,
        _ => true,
    }
}
fn closed(node: &JsonNode<'_>, cancel: &dyn Cancellation) -> Result<()> {
    crate::check(cancel)?;
    match &node.kind {
        JsonKind::Null => Err(invalid(
            "null is outside the closed glossary format; omit an optional member instead",
        )
        .at(node.span.start)),
        JsonKind::Number(_) => {
            Err(invalid("numbers are outside the glossary format").at(node.span.start))
        }
        JsonKind::Bool(_) => {
            Err(invalid("booleans are outside the glossary format").at(node.span.start))
        }
        JsonKind::Array(values) => values.iter().try_for_each(|value| closed(value, cancel)),
        JsonKind::Object(members) => members
            .iter()
            .try_for_each(|member| closed(&member.value, cancel)),
        JsonKind::String(_) => Ok(()),
    }
}
/// An entry, domain or glossary id: a page anchor of lowercase ASCII letters,
/// digits and hyphens, starting with a letter or digit, at most 64 bytes.
pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first.is_ascii_digit())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}
fn identifier(what: &str, value: &str) -> Result<()> {
    if valid_id(value) {
        Ok(())
    } else {
        Err(invalid(format!(
            "{what} \"{value}\" must be 1 to 64 lowercase letters, digits and hyphens, starting with a letter or digit"
        )))
    }
}
fn language(value: &str) -> Result<()> {
    let mut parts = value.split('-');
    let primary = parts.next().unwrap_or("");
    let valid = (2..=3).contains(&primary.len())
        && primary.bytes().all(|byte| byte.is_ascii_lowercase())
        && parts.all(|part| {
            (1..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        });
    if valid {
        Ok(())
    } else {
        Err(invalid(format!(
            "language \"{value}\" must be a language tag such as en or en-GB"
        )))
    }
}
fn text(limits: &Limits, what: &str, value: &str, field: fn(&GlossaryLimits) -> u64) -> Result<()> {
    GlossaryLimits::check(limits, what, value.len() as u64, " bytes", field)?;
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(invalid(format!(
            "{what}: one line of text without control characters is required"
        )));
    }
    Ok(())
}
/// A surface form or protected phrase: words separated by single spaces, at
/// least one letter or digit, no control character and no bracket.
fn form(limits: &Limits, what: &str, value: &str) -> Result<()> {
    GlossaryLimits::check(limits, what, value.len() as u64, " bytes", |c| c.form_bytes)?;
    if value.is_empty()
        || value.starts_with(' ')
        || value.ends_with(' ')
        || value.contains("  ")
        || value
            .chars()
            .any(|c| c.is_control() || (space(c) && c != ' '))
    {
        return Err(invalid(format!(
            "{what} \"{value}\": a form is words separated by single spaces, without control characters"
        )));
    }
    if value.contains(['[', ']']) {
        return Err(invalid(format!(
            "{what} \"{value}\" holds a bracket, which marks explicit references"
        )));
    }
    if !value.chars().any(word) {
        return Err(invalid(format!(
            "{what} \"{value}\" holds no letter or digit"
        )));
    }
    Ok(())
}
/// An https link with a host, or a relative link without a scheme.
fn href(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 2048
        || value
            .chars()
            .any(|c| c.is_control() || space(c) || c == '\\')
        || value.starts_with('/')
    {
        return Err(invalid(format!(
            "link \"{value}\" must be https or relative, without spaces"
        )));
    }
    if let Some(rest) = value.strip_prefix("https://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        if host.is_empty() || host.contains('@') {
            return Err(invalid(format!(
                "link \"{value}\" must name a host and no user"
            )));
        }
        return Ok(());
    }
    if value
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .contains(':')
    {
        return Err(invalid(format!(
            "link \"{value}\": only https and relative links are admitted"
        )));
    }
    Ok(())
}
/// Body text escaped as an HTML renderer escapes it: `&`, `<` and `>`.
pub fn escape_text(out: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
}
/// A quoted attribute value: also `"` and `'`.
pub fn escape_attribute(out: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
}
