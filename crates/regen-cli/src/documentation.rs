// SPDX-License-Identifier: Apache-2.0
//! Turn selected Markdown pages and their local dependencies into a guide
//! through the native site renderer and installer.
use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, html};
use regen_build::{
    DeclarationStorage, StagingSink,
    host::{HostRoot, InstallOutcome, RecoveryAction},
};
use regen_core::{
    ArtifactStorage, BindingStorage, Error, NeverCancel, Result, contracts::Limits, sha256,
};
use regen_render::site::{self, Resource, ResourceKind};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
#[path = "documentation_capture.rs"]
mod documentation_capture;
use documentation_capture::{InputRoot, Inputs};
use regen_core::Cancellation;
use regen_dev::{
    editor::{CatalogRequest, SourceLocator},
    service::{self, Inventory},
};
#[path = "documentation_dev.rs"]
pub mod dev;
#[path = "documentation_disclosures.rs"]
mod disclosures;
#[path = "documentation_ids.rs"]
mod ids;
use regen_render::terms::Identifiers;
#[path = "documentation_landing.rs"]
mod documentation_landing;
#[path = "documentation_memo.rs"]
mod documentation_memo;
#[path = "documentation_showcase.rs"]
mod documentation_showcase;
#[path = "documentation_matrix.rs"]
mod matrix;
#[path = "documentation_pictures.rs"]
mod pictures;
#[path = "documentation_search.rs"]
mod search;
#[path = "documentation_skill.rs"]
mod skill;
#[path = "documentation_spans.rs"]
mod spans;
#[path = "documentation_svg.rs"]
mod svg;

const ADAPTER: &str = "regen-docs-markdown/1";
/// The builder bounds each Markdown source and attachment at 1/32 of the
/// product budget and each normalized body and its JSON record at 1/16.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ceilings {
    markdown: u64,
    attachment: u64,
    normalized: u64,
}
/// The bounded capacity's ceilings, also the bound of the builder's own small
/// control records: 1 MiB, 1 MiB and 2 MiB.
const BOUNDED: Ceilings = Ceilings {
    markdown: 1_048_576,
    attachment: 1_048_576,
    normalized: 2_097_152,
};
impl Ceilings {
    fn of(limits: &Limits) -> Self {
        let products = regen_core::capacity::product_bytes(limits);
        Self {
            markdown: products / 32,
            attachment: products / 32,
            normalized: products / 16,
        }
    }
    /// A refusal of `what` above the selected `ceiling` that names that ceiling
    /// and the capacity that would admit the input: from its size when known,
    /// otherwise the next capacity's larger ceiling.
    fn refusal(
        self,
        limits: &Limits,
        what: &str,
        bytes: Option<u64>,
        ceiling: fn(&Ceilings) -> u64,
    ) -> Error {
        use regen_core::capacity::SiteCapacity;
        let selected = ceiling(&self);
        let key = match ceiling(&Self {
            markdown: 1,
            attachment: 2,
            normalized: 3,
        }) {
            1 => "markdown_bytes",
            2 => "attachment_bytes",
            _ => "normalized_bytes",
        };
        let hint = match bytes {
            Some(bytes) => regen_core::capacity::admitting(limits, |limits| {
                bytes <= ceiling(&Ceilings::of(limits))
            }),
            None => SiteCapacity::SELECTABLE
                .into_iter()
                .map(|capacity| (capacity, ceiling(&Ceilings::of(&capacity.limits()))))
                .find(|(_, larger)| *larger > selected)
                .map_or_else(
                    || {
                        format!(
                            "no named capacity admits more ({}, the largest, does not)",
                            SiteCapacity::LARGEST.name()
                        )
                    },
                    |(capacity, larger)| {
                        format!(
                            "the {} capacity admits up to {larger} bytes (--capacity {})",
                            capacity.name(),
                            capacity.name()
                        )
                    },
                ),
        };
        let size = bytes.map_or_else(String::new, |bytes| format!(" of {bytes} bytes"));
        Error::limit(format!(
            "{what}{size} is above this capacity's ceiling of {selected} bytes; {hint}; raise limits.{key} or use --limit {key}=VALUE"
        ))
    }
    /// Capture under `ceiling`, naming the ceiling and the capacity on refusal.
    fn capture(
        self,
        limits: &Limits,
        what: &str,
        ceiling: fn(&Ceilings) -> u64,
        capture: impl FnOnce(u64) -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        capture(ceiling(&self)).map_err(|error| {
            if error.disposition == regen_core::contracts::Disposition::LimitExceeded {
                self.refusal(limits, what, None, ceiling)
            } else {
                error
            }
        })
    }
}
#[derive(Clone, Debug, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Group {
    id: String,
    label: String,
    #[serde(default)]
    icon: String,
    #[serde(default)]
    track: String,
    pages: Vec<String>,
}

fn check_groups(groups: &[Group], pages: &[Page]) -> Result<()> {
    let mut keys = BTreeSet::new();
    let mut remaining = pages.iter().map(|p| p.id.as_str()).collect::<BTreeSet<_>>();
    for group in groups {
        if !regen_core::valid_id(&group.id)
            || !keys.insert(&group.id)
            || group.label.trim().is_empty()
            || group.label.len() > 200
            || group.label.chars().any(char::is_control)
            || group.pages.is_empty()
            || group.pages.iter().any(|id| !remaining.remove(id.as_str()))
        {
            return Err(Error::invalid(
                "docs_groups",
                "use distinct group IDs, short labels and selected page IDs, each once",
            ));
        }
    }
    Ok(())
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Page {
    #[serde(skip_serializing_if = "Option::is_none")]
    order: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    features: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    assurance: Vec<String>,
    source: String,
    title: String,
    slug: String,
    id: String,
}

fn valid_assurance_tag(tag: &str) -> bool {
    let (case, node) = tag.split_once(':').map_or(("", tag), |(c, n)| (c, n));
    let valid_case = case.is_empty()
        || (case.len() <= 32
            && case.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && case
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
    let valid_node = !node.is_empty()
        && node.len() <= 48
        && node.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && node
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    valid_case && valid_node
}

/// Retain the reading table's code spans. The template inserts this fragment
/// as HTML, so escape both kinds of text and admit no authored tags.
fn reading_outcomes(readme: &str) -> BTreeMap<String, String> {
    let section = readme
        .split_once("\n## Read the guide in order")
        .and_then(|(_, rest)| {
            rest.strip_prefix("\r\n")
                .or_else(|| rest.strip_prefix('\n'))
        })
        .and_then(|rest| rest.split("\n## ").next())
        .unwrap_or_default();
    let mut outcomes = BTreeMap::new();
    let (mut page, mut outcome) = (String::new(), String::new());
    let mut column = None;
    for event in Parser::new_ext(section, Options::ENABLE_TABLES) {
        match event {
            Event::Start(Tag::TableRow) => column = Some(0),
            Event::Start(Tag::TableCell) => column = column.map(|n| n + 1),
            Event::Text(part) | Event::Code(part) if column == Some(2) => page.push_str(&part),
            Event::Text(part) if column == Some(3) => outcome.push_str(&attribute(&part)),
            Event::Code(part) if column == Some(3) => {
                outcome.push_str("<code>");
                outcome.push_str(&attribute(&part));
                outcome.push_str("</code>");
            }
            Event::End(TagEnd::TableRow) => {
                outcomes.insert(std::mem::take(&mut page), std::mem::take(&mut outcome));
                column = None;
            }
            _ => {}
        }
    }
    outcomes
}
/// One fragment a page embeds with a `regen-include` fence naming it: a
/// Markdown file below SOURCE_ROOT (`source`), such as a page a site build
/// wrote, or a Tera template rendered as text over one data file (`template`,
/// `data`, optional `format`: json, toml or yaml, else the data's extension).
/// Only declared definition sources and embedded fragments are read.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Include {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    defines: Option<ids::Definitions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    template: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    format: Option<String>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase", try_from = "String")]
enum MissingLinks {
    #[default]
    Refuse,
    Placeholder,
}
impl TryFrom<String> for MissingLinks {
    type Error = &'static str;
    fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
        match value.as_str() {
            "refuse" => Ok(Self::Refuse),
            "placeholder" => Ok(Self::Placeholder),
            _ => Err("missing_links must be \"refuse\" or \"placeholder\""),
        }
    }
}
#[test]
fn guide_policy_refuses_non_string_spellings() {
    for input in [r#"{"placeholder":null}"#, "null", "true", "1", r#""skip""#] {
        assert!(
            serde_json::from_str::<MissingLinks>(input).is_err(),
            "{input}"
        );
    }
}
impl MissingLinks {
    fn refuses(&self) -> bool {
        *self == Self::Refuse
    }
}
const MISSING_HINT: &str = "The file is missing; set \"missing_links\": \"placeholder\" in the guide selection to build an incomplete guide that names it.";

/// The prepared control naming what a guide states beside its pages: its site
/// title and its includes. `docs-dev` prepares it from `docs/guide-pages.json`;
/// a prepared input root may carry it as `guide-settings.json`.
#[derive(Clone, Debug, Default, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GuideSettings {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    use_components: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    minify: Option<site::Minify>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asset_addresses: Option<site::AssetAddresses>,
    format: String,
    #[serde(default, skip_serializing_if = "MissingLinks::refuses")]
    missing_links: MissingLinks,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    excluded_components: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    public_url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    includes: BTreeMap<String, Include>,
}
const SETTINGS: &str = "guide-settings.json";
const SETTINGS_FORMAT: &str = "regen.guide-settings/1";
#[cfg(test)]
static NO_INCLUDES: BTreeMap<String, Include> = BTreeMap::new();
impl GuideSettings {
    pub(crate) fn new(title: Option<String>, includes: BTreeMap<String, Include>) -> Self {
        Self {
            format: SETTINGS_FORMAT.into(),
            groups: Vec::new(),
            use_components: Vec::new(),
            minify: None,
            asset_addresses: None,
            missing_links: MissingLinks::Refuse,
            excluded_components: Vec::new(),
            title,
            public_url: None,
            includes,
        }
    }
    fn validate(&self) -> Result<()> {
        let refuse = |message: String| Error::invalid("docs_settings", message);
        if self.format != SETTINGS_FORMAT {
            return Err(refuse(format!(
                "{SETTINGS} must have format {SETTINGS_FORMAT}"
            )));
        }
        if let Some(title) = &self.title
            && (title.trim().is_empty()
                || title.chars().count() > 200
                || title.chars().any(char::is_control))
        {
            return Err(refuse(
                "the guide title is one line of 1 to 200 characters".into(),
            ));
        }
        if self
            .public_url
            .as_ref()
            .is_some_and(|url| !url.ends_with('/'))
        {
            return Err(refuse("end the public site address with '/'".into()));
        }
        if self.includes.len() > 256 {
            return Err(Error::limit("documentation includes"));
        }
        for (name, include) in &self.includes {
            if !regen_core::valid_id(name) {
                return Err(refuse(format!("include name {name:?} is not a valid ID")));
            }
            let paths = [&include.source, &include.template, &include.data];
            if paths
                .iter()
                .copied()
                .flatten()
                .any(|path| !regen_core::portable_path(path))
            {
                return Err(refuse(format!(
                    "include {name}: paths are portable and relative to SOURCE_ROOT"
                )));
            }
            match (
                &include.source,
                &include.template,
                &include.data,
                &include.format,
            ) {
                (Some(_), None, None, None) | (None, Some(_), Some(_), _) => (),
                _ => {
                    return Err(refuse(format!(
                        "include {name} names either a Markdown \"source\" or a \"template\" and its \"data\" (with an optional \"format\")"
                    )));
                }
            }
            if let Some(format) = &include.format {
                site::DataFormat::from_name(format)?;
            }
        }
        Ok(())
    }
    /// The prepared control: virtual where `docs-dev` derived it, else the
    /// optional file in the prepared input root.
    fn read(inputs: &InputRoot<'_>, prepared: &Path, limits: &Limits) -> Result<Self> {
        if !inputs.has_virtual(SETTINGS)? && !prepared.join(SETTINGS).try_exists().map_err(io)? {
            return Ok(Self::new(None, BTreeMap::new()));
        }
        let bytes = inputs.capture(SETTINGS, limits.control_bytes)?;
        let settings: Self = serde_json::from_slice(&bytes)
            .map_err(|error| Error::invalid("docs_settings", format!("{SETTINGS}: {error}")))?;
        settings.validate()?;
        Ok(settings)
    }
}
/// The glossary a guide names: a `regen.glossary/1` file below SOURCE_ROOT and
/// the id of the selected page that becomes the glossary page (its Markdown
/// is the introduction; the entries follow it). `--glossary PATH
/// --glossary-page ID`, or the `glossary` member of `docs/guide-pages.json`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GlossarySelection {
    pub(crate) source: String,
    pub(crate) page: String,
}
/// What annotation needs on one page: the entries that apply there, where the
/// glossary page is from it, and, for an entry's own body, which entry it is.
#[derive(Clone, Copy)]
struct TermContext<'t> {
    page: &'t regen_render::terms::Page<'t>,
    links: regen_render::terms::Links<'t>,
    own: Option<&'t str>,
    /// An entry body: no headings and no component fences.
    body: bool,
}
struct Blob {
    name: String,
    kind: ResourceKind,
    artifact: ArtifactStorage,
    bytes: Vec<u8>,
}
struct Closure {
    blobs: Vec<Blob>,
    total: u64,
}
impl Closure {
    fn add(
        &mut self,
        name: &str,
        kind: ResourceKind,
        media: &str,
        bytes: Vec<u8>,
        limits: &Limits,
    ) -> Result<String> {
        if let Some(blob) = self.blobs.iter().find(|blob| blob.name == name) {
            if blob.kind != kind || blob.bytes != bytes {
                return Err(Error::invalid("docs_resource", "conflicting resource"));
            }
            return Ok(blob.artifact.id().to_owned());
        }
        self.total = self
            .total
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| Error::limit("docs closure"))?;
        if self.total > limits.memory_bytes / 8 || self.blobs.len() as u64 >= limits.resources {
            return Err(Error::limit("documentation captured resource closure"));
        }
        let profile = match kind {
            ResourceKind::Template => "tera-pinned-renderer",
            ResourceKind::Data | ResourceKind::GeneratedData | ResourceKind::StaticInventory => {
                "json-rfc8259-unique-utf8"
            }
            _ => "asset-inventory-and-opaque-copy",
        };
        let id = format!("docs-{}", sha256(name.as_bytes()));
        let artifact = ArtifactStorage::capture(
            &id,
            "documentation-source",
            media,
            BindingStorage::new(profile, "1.0.0", sha256(regen_core::PROFILES_BYTES))?,
            &bytes,
        )?;
        self.blobs.push(Blob {
            name: name.into(),
            kind,
            artifact,
            bytes,
        });
        Ok(id)
    }
    fn resources(&self) -> Vec<Resource<'_>> {
        self.blobs
            .iter()
            .map(|blob| Resource {
                name: &blob.name,
                kind: blob.kind,
                artifact: &blob.artifact,
                bytes: &blob.bytes,
            })
            .collect()
    }
}
fn io(error: std::io::Error) -> Error {
    Error::invalid("documentation_io", error.to_string())
}
fn encode(value: &impl serde::Serialize) -> Result<Vec<u8>> {
    encode_within(value, BOUNDED.normalized)
}
fn encode_within(value: &impl serde::Serialize, maximum: u64) -> Result<Vec<u8>> {
    let mut bytes = regen_core::BoundedBytes::new(maximum);
    serde_json::to_writer(&mut bytes, value).map_err(|error| {
        Error::limit(format!(
            "documentation JSON encoding (maximum {maximum} bytes): {error}"
        ))
    })?;
    Ok(bytes.into_bytes())
}
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io)?;
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io)?;
    file.write_all(bytes).map_err(io)
}
fn route(page: &Page) -> String {
    if page.slug.is_empty() {
        "index.html".into()
    } else {
        format!("{}/index.html", page.slug)
    }
}
fn relative(from: &str, to: &str) -> String {
    let mut left: Vec<_> = from.split('/').collect();
    left.pop();
    let right: Vec<_> = to.split('/').collect();
    let common = left.iter().zip(&right).take_while(|(a, b)| a == b).count();
    format!(
        "{}{}",
        "../".repeat(left.len() - common),
        right[common..].join("/")
    )
}
#[path = "guide_paths.rs"]
mod guide_paths;
use guide_paths::{local_url, resolve};
fn slug(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter_map(|c| {
            if c == ' ' || c == '\n' || c == '\t' {
                Some('-')
            } else if c.is_alphanumeric() || c == '-' || c == '_' {
                Some(c)
            } else {
                None
            }
        })
        .collect()
}
fn is_skill_source(path: &str) -> bool {
    path == "SKILL.md" || path.ends_with("/SKILL.md")
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM
}
fn markdown_events(
    source: &str,
    limit: u64,
    parser_options: Options,
) -> impl Iterator<Item = Result<(Event<'_>, std::ops::Range<usize>)>> {
    let parse = |text, opts| Parser::new_ext(text, opts).into_offset_iter().peekable();
    let mut parser = parse(source, parser_options);
    // pulldown can also recognize YAML between thematic breaks later in
    // the body. Enable it only for a block that starts at byte zero.
    if parser_options.contains(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS)
        && !matches!(parser.peek(), Some((Event::Start(Tag::MetadataBlock(_)), span)) if span.start == 0)
    {
        parser = parse(
            source,
            parser_options - Options::ENABLE_YAML_STYLE_METADATA_BLOCKS,
        );
    }
    let mut offset = 0;
    let parsed = std::iter::from_fn(move || {
        let (event, span) = parser.next()?;
        // Ranges are relative to the suffix the parser received, so both
        // endpoints plus its origin are bounded by source.len().
        let original = span.start + offset..span.end + offset;
        if matches!(event, Event::End(TagEnd::MetadataBlock(_))) {
            let body = source.split_at(original.end).1;
            if body.contains("---") {
                offset = original.end;
                parser = parse(
                    body,
                    parser_options - Options::ENABLE_YAML_STYLE_METADATA_BLOCKS,
                );
            }
        }
        Some(Ok((event, original)))
    });
    // Both the parser and the expanded stream obey the event ceiling. Index
    // definitions and render them with the same event ordinals.
    let bounded = move |(n, item): (usize, _)| {
        if n as u64 >= limit {
            Err(Error::limit("documentation Markdown event count"))
        } else {
            item
        }
    };
    pictures::normalize(source, parsed.enumerate().map(bounded))
        .enumerate()
        .map(bounded)
}

/// GFM splits cells before inline parsing and discards excess cells. Give its
/// parser a native `\|` for each `[[id|` in a table, including code examples.
/// Only the opener matters here: the glossary still checks placement, closing
/// brackets, display text and entry ownership after Markdown parsing.
fn table_markdown(
    source: &str,
    limit: u64,
    parser_options: Options,
) -> Result<(Cow<'_, str>, Vec<usize>)> {
    let mut probe = Cow::Borrowed(source);
    let mut pipes = Vec::new();
    // Find math before GFM can discard part of a cell. Keep a same-width
    // probe and restore the original expression after the table pass.
    if source.contains('$') && source.contains('|') {
        for item in markdown_events(source, limit, parser_options - Options::ENABLE_TABLES) {
            let (Event::InlineMath(_) | Event::DisplayMath(_), span) = item? else {
                continue;
            };
            let raw = source
                .get(span.clone())
                .ok_or_else(|| Error::missing("math source span"))?;
            for (at, _) in raw.match_indices('|') {
                if raw
                    .split_at(at)
                    .0
                    .bytes()
                    .rev()
                    .take_while(|&b| b == b'\\')
                    .count()
                    .is_multiple_of(2)
                {
                    let pipe = span.start + at;
                    probe.to_mut().replace_range(pipe..=pipe, ":");
                    pipes.push(pipe);
                }
            }
        }
    }
    let mut start = 0;
    for (pipe, _) in source.match_indices('|') {
        let preceding = source.split_at(pipe).0.split_at(start).1;
        start = pipe + 1;
        if let Some((before, id)) = preceding.rsplit_once('[')
            && (before.ends_with('[') || before.ends_with("[\\"))
            && regen_render::terms::valid_id(id)
        {
            // A same-width probe lets the parser recognize even a table whose
            // header contains a reference. Never render this text.
            probe.to_mut().replace_range(pipe..=pipe, ":");
            pipes.push(pipe);
        }
    }
    if pipes.is_empty() {
        return Ok((Cow::Borrowed(source), pipes));
    }
    // The parser reports disjoint tables in source order. Copy a span only
    // when it contains a reference, never editing an unrelated prose run.
    pipes.sort_unstable();
    pipes.dedup();
    let mut candidates = pipes.into_iter().peekable();
    let mut copied = 0;
    let mut text = String::new();
    let mut escapes = Vec::new();
    for item in markdown_events(&probe, limit, parser_options) {
        let (Event::Start(Tag::Table(_)), span) = item? else {
            continue;
        };
        while let Some(pipe) = candidates.next_if(|p| *p < span.end) {
            if pipe >= span.start {
                text.push_str(source.split_at(pipe).0.split_at(copied).1);
                escapes.push(text.len());
                text.push('\\');
                copied = pipe;
            }
        }
        if candidates.peek().is_none() {
            break;
        }
    }
    if escapes.is_empty() {
        return Ok((Cow::Borrowed(source), escapes));
    }
    text.push_str(source.split_at(copied).1);
    Ok((Cow::Owned(text), escapes))
}
fn external(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")
}
fn email_reference(target: &str) -> bool {
    let Some((local, domain)) = target.split_once('@') else {
        return false;
    };
    // Keep path, query and fragment delimiters in the local-link syntax.
    !local.is_empty()
        && local
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".!$%&'*+=^_`{|}~-".contains(&byte))
        && domain.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}
/// Closed selection by exact lowercase extension, never content sniffing.
/// Listed passive media keep their name and type; every other regular file,
/// including HTML, is retained as `.txt` source text.
fn media(path: &str) -> &'static str {
    match path.rsplit_once('.').map_or("", |(_, extension)| extension) {
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "webm" => "video/webm",
        "mp4" => "video/mp4",
        "vtt" => "text/vtt",
        "json" => "application/json",
        "pdf" => "application/pdf",
        _ => "text/plain",
    }
}
/// Render one partial with an explicit data context and no ambient resources.
fn render_partial(
    template: &str,
    template_bytes: &[u8],
    context: &[u8],
    limits: &Limits,
) -> Result<Vec<u8>> {
    regen_render::template::render_product(
        &[regen_render::template::Resource {
            name: template,
            artifact: "partial-template",
            bytes: template_bytes,
        }],
        template,
        regen_render::template::ContextInput {
            bytes: context,
            artifact: "partial-context",
        },
        &regen_render::template::Policy {
            context: regen_render::template::OutputContext::PlainText,
            trusted_safe: false,
            environment: BTreeMap::new(),
            attributes: regen_render::template::AttributePolicy::Deny,
        },
        limits,
        &NeverCancel,
    )
}

fn attribute(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}
fn words(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !result.is_empty() {
            result.push(' ');
        }
        result.push_str(word);
    }
    result
}
/// First prose sentence, without Markdown, image labels or track banners.
fn page_description(
    source: &str,
    title: &str,
    has_skill_metadata: bool,
    limit: u64,
) -> Result<String> {
    let mut paragraph = None;
    let mut skip = 0usize;
    let mut parser_options = options();
    parser_options.set(
        Options::ENABLE_YAML_STYLE_METADATA_BLOCKS,
        has_skill_metadata,
    );
    for item in markdown_events(source, limit, parser_options) {
        let (event, _) = item?;
        match event {
            Event::Start(Tag::BlockQuote(_) | Tag::Image { .. }) => skip += 1,
            Event::End(TagEnd::BlockQuote(_) | TagEnd::Image) => skip -= 1,
            _ if skip != 0 => {}
            Event::Start(Tag::Paragraph) => paragraph = Some(String::new()),
            Event::End(TagEnd::Paragraph) => {
                let mut text = words(paragraph.take().as_deref().unwrap_or_default());
                if let Some(end) = text
                    .as_bytes()
                    .windows(2)
                    .position(|pair| matches!(pair, b". " | b"! " | b"? "))
                {
                    text.truncate(end + 1);
                }
                if !text.is_empty() {
                    return Ok(text);
                }
            }
            Event::Text(value)
            | Event::Code(value)
            | Event::InlineMath(value)
            | Event::DisplayMath(value) => {
                if let Some(text) = &mut paragraph {
                    text.push_str(&value);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(text) = &mut paragraph {
                    text.push(' ');
                }
            }
            _ => {}
        }
    }
    Ok(title.to_owned())
}
/// Accessible name of a task-list checkbox: the plain text of the item's first
/// inline run as rendered, else the checkbox state. Block content ends the run.
fn task_name(following: &[(Event<'_>, std::ops::Range<usize>)], checked: bool) -> String {
    let mut text = String::new();
    for (event, _) in following {
        match event {
            Event::Text(value)
            | Event::Code(value)
            | Event::InlineMath(value)
            | Event::DisplayMath(value) => text.push_str(value),
            // Raw inline HTML is shown as escaped text; comments are omitted.
            Event::InlineHtml(value) => {
                if !value.trim_start().starts_with("<!--") {
                    text.push_str(value);
                }
            }
            Event::SoftBreak | Event::HardBreak => text.push(' '),
            Event::Start(
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Link { .. }
                | Tag::Image { .. },
            )
            | Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image,
            ) => (),
            _ => break,
        }
    }
    let text = words(&text);
    if !text.is_empty() {
        text
    } else if checked {
        "Completed task".into()
    } else {
        "Open task".into()
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceRoute {
    root: String,
    source: String,
    destination: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceRouting {
    format: String,
    current_root: String,
    roots: BTreeMap<String, PathBuf>,
    guide_prefix: String,
    pages: Vec<SourceRoute>,
}
impl SourceRouting {
    fn validate(&mut self, current: &Path, captures: &Inputs) -> Result<()> {
        if self.format != "regen.documentation-source-routing/1"
            || !self.roots.contains_key(&self.current_root)
            || !regen_core::portable_path(&self.guide_prefix)
            || self.roots.len() > 16
            || self.pages.len() > 1024
        {
            return Err(Error::invalid(
                "docs_routing",
                "invalid explicit source routing configuration",
            ));
        }
        for (name, path) in &self.roots {
            if !regen_core::valid_id(name) || !path.is_absolute() || lexical(path)? != *path {
                return Err(Error::invalid(
                    "docs_routing",
                    "invalid registered source root",
                ));
            }
        }
        for path in self.roots.values_mut() {
            *path = path.canonicalize().map_err(io)?;
        }
        if self.roots[&self.current_root].as_path() != current {
            return Err(Error::invalid(
                "docs_routing",
                "invalid explicit source routing configuration",
            ));
        }
        for (name, path) in &self.roots {
            InputRoot::authorize_canonical(path, captures)?;
            if self
                .roots
                .iter()
                .any(|(other, value)| other != name && path.starts_with(value))
            {
                return Err(Error::invalid(
                    "docs_routing",
                    "registered source roots overlap",
                ));
            }
        }
        let mut selected = BTreeSet::new();
        for page in &self.pages {
            if !self.roots.contains_key(&page.root)
                || !regen_core::portable_path(&page.source)
                || !regen_core::portable_path(&page.destination)
                || !selected.insert((&page.root, &page.source))
            {
                return Err(Error::invalid(
                    "docs_routing",
                    "invalid or duplicate selected destination",
                ));
            }
        }
        Ok(())
    }
    fn locate(&self, current: &Path, source: &str, target: &str) -> Result<Option<(&str, String)>> {
        // Pure lexical classification: never stat/canonicalize an unregistered target.
        local_url(target)?;
        let mut path = current.join(source);
        if !path.pop() {
            return Err(Error::missing("source parent"));
        }
        // Joining a whole URL onto a Windows verbatim path can consume `..`
        // before we can check whether it escapes the filesystem root.
        for part in target.split('/') {
            match part {
                "" | "." => (),
                ".." if path.pop() => (),
                ".." => {
                    return Err(Error::invalid(
                        "docs_link",
                        "source URL escapes filesystem root",
                    ));
                }
                part => path.push(part),
            }
        }
        for (name, root) in &self.roots {
            if let Ok(relative) = path.strip_prefix(root) {
                let mut source = String::new();
                for component in relative.components() {
                    let std::path::Component::Normal(part) = component else {
                        return Err(Error::invalid("docs_link", "nonportable source URL"));
                    };
                    let part = part
                        .to_str()
                        .ok_or_else(|| Error::invalid("docs_link", "non-UTF8 source URL"))?;
                    if !source.is_empty() {
                        source.push('/');
                    }
                    source.push_str(part);
                }
                if !source.is_empty() && !regen_core::portable_path(&source) {
                    return Err(Error::invalid("docs_link", "nonportable source URL"));
                }
                return Ok(Some((name, source)));
            }
        }
        Ok(None)
    }
}
fn lexical(path: &Path) -> Result<PathBuf> {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => (),
            std::path::Component::ParentDir => {
                if !result.pop() {
                    return Err(Error::invalid(
                        "docs_link",
                        "source URL escapes filesystem root",
                    ));
                }
            }
            other => result.push(other.as_os_str()),
        }
    }
    Ok(result)
}

struct MarkdownPage {
    skill: Option<skill::Skill>,
    body: String,
    contents: Vec<Value>,
    stations: Option<std::ops::Range<usize>>,
}

/// Includes share their host page's heading level, DOM namespace and rendering budget.
struct MarkdownPosition<'a> {
    heading: u8,
    components: u8,
    trace: Option<&'a mut spans::Guide>,
    landing_matrix: Option<&'a mut String>,
}

impl MarkdownPosition<'_> {
    fn scope(&mut self, kind: &str) -> Result<String> {
        if self.components == 32 {
            return Err(Error::limit("documentation components per page"));
        }
        self.components += 1;
        Ok(format!("doc-{kind}-{}", self.components))
    }
}

struct Adapter<'a> {
    missing_links: MissingLinks,
    regen_brand: bool,
    root: &'a InputRoot<'a>,
    inputs: &'a InputRoot<'a>,
    path: &'a Path,
    pages: &'a [Page],
    closure: &'a mut Closure,
    assets: &'a mut BTreeMap<String, String>,
    showcases: &'a mut BTreeMap<String, documentation_showcase::Case>,
    rewrites: Vec<Value>,
    limits: &'a Limits,
    routing: Option<&'a SourceRouting>,
    diagram_palette: Option<&'a regen_render::diagram::palette::Palette>,
    /// The guide's includes, and the record of each one a page embedded.
    includes: &'a BTreeMap<String, Include>,
    identifiers: Option<&'a Identifiers<'a>>,
    pending: &'a mut ids::Pending,
    excluded_components: &'a [String],
    included: Vec<Value>,
    components: BTreeSet<&'static str>,
    // Shared across includes and the separate Markdown bodies of a glossary.
    embeds: svg::Embeds,
    /// Lay out diagram books. A discovery pass only learns which files the
    /// pages read, which a diagram's layout never changes, so it skips it.
    layout: bool,
}
/// What one pass over the guide does: build it, or only discover the files
/// its pages read (the closure), with or without laying out diagrams.
enum Pass<'a> {
    Build,
    Discover { layout: bool },
    Live(&'a mut Option<Result<spans::Catalog>>),
}
/// Prose containers whose text is annotated, and those whose text never is.
#[derive(Default)]
struct Contexts {
    /// Fenced or indented code: its text is neither annotated nor checked.
    code: usize,
    /// Headings, links, image text and table heads: not annotated, and an
    /// explicit reference there refuses rather than showing its markup.
    quiet: usize,
}
impl Contexts {
    fn enter(&mut self, tag: &Tag<'_>) {
        match tag {
            Tag::CodeBlock(_) => self.code += 1,
            Tag::Heading { .. }
            | Tag::Link { .. }
            | Tag::Image { .. }
            | Tag::TableHead
            | Tag::MetadataBlock(_) => self.quiet += 1,
            _ => (),
        }
    }
    fn leave(&mut self, tag: &TagEnd) {
        match tag {
            TagEnd::CodeBlock => self.code = self.code.saturating_sub(1),
            TagEnd::Heading(_)
            | TagEnd::Link
            | TagEnd::Image
            | TagEnd::TableHead
            | TagEnd::MetadataBlock(_) => self.quiet = self.quiet.saturating_sub(1),
            _ => (),
        }
    }
}
/// Mark the terms of one page's events: each run of prose text (text and soft
/// breaks between inline markup) becomes escaped HTML with inert term marks and
/// explicit references; a link of `term_links` becomes a term reference. Raw
/// text (`raw`: authored HTML shown as text, builder notes) stays as it is.
fn annotate_events<'e>(
    events: Vec<Event<'e>>,
    raw: &BTreeSet<usize>,
    term_links: &BTreeMap<usize, String>,
    terms: Option<&TermContext<'_>>,
    identifiers: Option<&Identifiers<'_>>,
    record: &mut regen_render::terms::Record,
    marks: &mut spans::Marks,
) -> Result<Vec<Event<'e>>> {
    fn flush<'e>(
        run: &mut Vec<Event<'e>>,
        text: &mut String,
        out: &mut Vec<Event<'e>>,
        terms: Option<&TermContext<'_>>,
        identifiers: Option<&Identifiers<'_>>,
        record: &mut regen_render::terms::Record,
    ) -> Result<()> {
        if run.is_empty() {
            return Ok(());
        }
        let annotated = if let Some(terms) = terms {
            match terms.own {
                Some(own) => terms.page.annotate_own(text, &terms.links, record, own)?,
                None => terms.page.annotate(text, &terms.links, record)?,
            }
        } else if let Some(ids) = identifiers {
            ids.annotate(text, false)?
        } else {
            None
        };
        match annotated {
            Some(html) => {
                out.push(Event::InlineHtml(CowStr::from(html)));
                run.clear();
            }
            None => out.append(run),
        }
        text.clear();
        Ok(())
    }
    let mut out = Vec::with_capacity(events.len());
    let mut contexts = Contexts::default();
    let mut run = Vec::new();
    let mut text = String::new();
    // Text of a heading, link, image or table head, merged as the parser split it.
    let mut quiet = String::new();
    let mut marked = std::mem::take(marks).into_iter().peekable();
    for (index, event) in events.into_iter().enumerate() {
        let prose = contexts.code == 0 && contexts.quiet == 0 && !raw.contains(&index);
        match &event {
            Event::Text(value) if prose => {
                text.push_str(value);
                run.push(event);
                continue;
            }
            Event::SoftBreak if prose && !run.is_empty() => {
                text.push('\n');
                run.push(event);
                continue;
            }
            Event::Text(value)
                if terms.is_some() && contexts.code == 0 && !raw.contains(&index) =>
            {
                quiet.push_str(value)
            }
            _ => {
                // Brackets that start no reference are text there too.
                if quiet.contains("[[")
                    && regen_render::terms::references(&quiet).map_or(true, |pieces| {
                        pieces.iter().any(|piece| {
                            matches!(piece, regen_render::terms::Piece::Reference { .. })
                        })
                    })
                {
                    return Err(Error::invalid(
                        "docs_terms",
                        format!(
                            "an explicit term reference is not admitted in a heading, link, image text or table head: \"{quiet}\"; write the term plainly"
                        ),
                    ));
                }
                quiet.clear();
            }
        }
        flush(&mut run, &mut text, &mut out, terms, identifiers, record)?;
        let mark = marked.next_if(|(at, _)| *at == index);
        if prose
            && let Event::Code(code) = &event
            && let Some(ids) = identifiers
            && let Some(link) = ids.annotate(code, true)?
        {
            out.push(Event::InlineHtml(CowStr::from(link)));
            continue;
        }
        // Prose runs can shrink. Move only surviving constructs, never marks
        // inside generated glossary or identifier markup.
        if let Some((_, span)) = mark {
            marks.push((out.len(), span));
        }
        match event {
            Event::Start(Tag::Link {
                dest_url, title, ..
            }) if term_links.contains_key(&index) => {
                contexts.quiet += 1;
                let id = &term_links[&index];
                record.references += 1;
                record.entries.insert(id.clone());
                let mut html = String::from("<a class=\"regen-term-ref\" data-term=\"");
                html.push_str(id);
                html.push_str("\" href=\"");
                regen_render::terms::escape_attribute(&mut html, &dest_url);
                if !title.is_empty() {
                    html.push_str("\" title=\"");
                    regen_render::terms::escape_attribute(&mut html, &title);
                }
                html.push_str("\">");
                out.push(Event::InlineHtml(CowStr::from(html)));
            }
            Event::Start(tag) => {
                contexts.enter(&tag);
                out.push(Event::Start(tag));
            }
            Event::End(tag) => {
                contexts.leave(&tag);
                out.push(Event::End(tag));
            }
            other => out.push(other),
        }
    }
    flush(&mut run, &mut text, &mut out, terms, identifiers, record)?;
    Ok(out)
}
#[derive(serde::Serialize)]
pub(super) struct GuideReport {
    missing_links: MissingLinks,
    unresolved_references: usize,
    unresolved_targets: usize,
    warnings: Vec<Value>,
}
impl GuideReport {
    pub(super) fn incomplete_message(&self) -> Option<String> {
        (!self.warnings.is_empty()).then(|| {
            format!(
                "Installed incomplete guide: {} unresolved reference{} to {} target{}.",
                self.unresolved_references,
                if self.unresolved_references == 1 {
                    ""
                } else {
                    "s"
                },
                self.unresolved_targets,
                if self.unresolved_targets == 1 {
                    ""
                } else {
                    "s"
                }
            )
        })
    }
}

enum Link {
    Url(String),
    Svg { url: String, asset: String },
    Outside,
    Missing,
}

// Match the guide selection's Unicode lowercase rule, not the host filesystem's.
// Prefer an exact name when a case-sensitive directory contains both spellings.
fn check_link_spelling(base: &Path, source: &str) -> Result<()> {
    let mut directory = base.to_owned();
    let mut remaining = 100_000usize;
    for wanted in source.split('/').filter(|part| !part.is_empty()) {
        let folded = wanted.to_ascii_lowercase(); // portable_path admits only ASCII.
        let mut alternative = None;
        let mut directory_found = false;
        for entry in fs::read_dir(&directory).map_err(io)? {
            remaining = remaining
                .checked_sub(1)
                .ok_or_else(|| Error::limit("guide link directory entries"))?;
            let entry = entry.map_err(io)?;
            let name = entry.file_name();
            if name == wanted {
                alternative = None;
                directory_found = entry.file_type().map_err(io)?.is_dir();
                break;
            }
            if let Some(name) = name.to_str()
                && (name.eq_ignore_ascii_case(wanted)
                    || (!name.is_ascii() && name.to_lowercase() == folded))
                && alternative.as_deref().is_none_or(|old| name < old)
            {
                alternative = Some(name.to_owned());
            }
        }
        if let Some(actual) = alternative {
            return Err(Error::invalid(
                "docs_link",
                format!(
                    "`{source}`: `{wanted}` exists as `{actual}`; local links match letter case exactly"
                ),
            ));
        }
        if !directory_found {
            break; // Absent, a file or a link: leave classification to the host lookup.
        }
        directory.push(wanted);
    }
    Ok(())
}

impl Adapter<'_> {
    fn link(&mut self, page: &Page, target: &str, image: bool) -> Result<Option<String>> {
        Ok(
            match self.link_at(page, target, (!image).then_some(LinkType::Inline), None)? {
                Link::Url(url) | Link::Svg { url, .. } => Some(url),
                Link::Outside | Link::Missing => None,
            },
        )
    }
    fn link_at(
        &mut self,
        page: &Page,
        target: &str,
        link_type: Option<LinkType>, // None for images.
        position: Option<&dyn Fn() -> Option<usize>>,
    ) -> Result<Link> {
        if external(target) {
            if link_type.is_none() {
                return Err(Error::invalid(
                    "docs_image",
                    "external image is not an offline resource",
                ));
            }
            if self.regen_brand {
                let (url, fragment) = target.split_at(target.find('#').unwrap_or(target.len()));
                if url == "https://regen.critx.ai/" {
                    return Ok(Link::Url(format!(
                        "{}{fragment}",
                        relative(&route(page), "index.html")
                    )));
                }
                if let Some(slug) =
                    url.strip_prefix("https://regen.critx.ai/guide/")
                        .and_then(|path| {
                            if path.is_empty() {
                                Some(path)
                            } else {
                                path.strip_suffix('/')
                            }
                        })
                    && let Some(local) = self.pages.iter().find(|entry| entry.slug == slug)
                {
                    return Ok(Link::Url(format!(
                        "{}{fragment}",
                        relative(&route(page), &route(local))
                    )));
                }
            }
            return Ok(Link::Url(target.into()));
        }
        if target.starts_with('#') {
            return Ok(Link::Url(target.into()));
        }
        let mail_fallback = matches!(
            link_type,
            Some(LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut)
        ) && email_reference(target)
            && media(target) == "text/plain"
            && !target.ends_with(".md")
            && !target.ends_with(".txt");
        if mail_fallback && !regen_core::portable_path(target) {
            return Ok(Link::Url(format!("mailto:{target}")));
        }
        let (path, fragment) = target
            .split_once('#')
            .map_or((target, None), |(a, b)| (a, Some(b)));
        let (source, base, root_name) = if let Some(routing) = self.routing {
            let Some((root, source)) = routing.locate(self.path, &page.source, path)? else {
                self.rewrites.push(json!({"source":page.source,"url":target,"relation":"outside_registered_roots_unavailable",
                    "availability":"unavailable","fetch":"not_attempted","exact_field_mapping":"unknown"}));
                return Ok(Link::Outside);
            };
            let directory_readme = if source.is_empty() {
                "README.md".into()
            } else {
                format!("{source}/README.md")
            };
            if let Some(destination) = routing
                .pages
                .iter()
                .find(|p| p.root == root && (p.source == source || p.source == directory_readme))
            {
                let mut result = relative(
                    &format!("{}/{}", routing.guide_prefix, route(page)),
                    &destination.destination,
                );
                if let Some(fragment) = fragment {
                    result.push('#');
                    result.push_str(fragment);
                }
                self.rewrites.push(json!({"source":page.source,"url":target,"relation":"registered_selected_generated_destination",
                    "target_root":root,"target_source":destination.source,"destination":destination.destination,"required":true,"exact_field_mapping":"unknown"}));
                return Ok(Link::Url(result));
            }
            (
                source,
                routing
                    .roots
                    .get(root)
                    .ok_or_else(|| Error::missing("registered source root"))?
                    .as_path(),
                Some(root),
            )
        } else {
            let source = resolve(&page.source, path)?;
            let directory_readme = format!("{source}/README.md");
            if let Some(target_page) = self
                .pages
                .iter()
                .find(|p| p.source == source || p.source == directory_readme)
            {
                let mut result = relative(&route(page), &route(target_page));
                if let Some(fragment) = fragment {
                    result.push('#');
                    result.push_str(fragment);
                }
                return Ok(Link::Url(result));
            }
            (source, self.path, None)
        };
        check_link_spelling(base, &source)?;
        let source_path = base.join(&source);
        let staged = base == self.path && self.root.has_virtual(&source)?;
        let metadata = match fs::symlink_metadata(&source_path) {
            Ok(metadata) => Some(metadata),
            Err(error) if staged && error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let root = InputRoot::authorize_canonical(base, self.root.inputs())?;
                let checked = root.checked_path(&source);
                let absent = checked.is_ok();
                if self.missing_links == MissingLinks::Placeholder {
                    checked?;
                }
                if mail_fallback {
                    return Ok(Link::Url(format!("mailto:{target}")));
                }
                let line = position.and_then(|line| line());
                if self.missing_links == MissingLinks::Placeholder
                    && let Some(line) = line
                {
                    root.remember_absent(&source)?;
                    self.rewrites.push(json!({"relation":"missing_local_target","source":page.source,"line":line,"url":target,
                        "kind":if link_type.is_none() {"image"} else {"attachment"}, "target_source":source,"target_root":root_name}));
                    return Ok(Link::Missing);
                }
                let location = line.map_or_else(String::new, |n| format!(":{n}"));
                let mut error = Error::invalid(
                    "docs_link",
                    format!(
                        "{}{location}: unresolved link `{target}`; link to the source file, not the generated page",
                        page.source
                    ),
                );
                if absent && position.is_some() {
                    error.hint = Some(MISSING_HINT);
                }
                return Err(error);
            }
            Err(error) => return Err(io(error)),
        };
        let (name, destination, media_type, bytes) = if metadata
            .as_ref()
            .is_some_and(fs::Metadata::is_dir)
        {
            if self.missing_links == MissingLinks::Placeholder && !source.is_empty() {
                InputRoot::authorize_canonical(base, self.root.inputs())?.checked_path(&source)?;
            }
            self.rewrites.push(json!({"source":page.source,"url":target,"relation":"directory_to_retained_source_listing","exact_field_mapping":"unknown"}));
            (
                "directory-listing.txt".to_owned(),
                "assets/source-directory.txt".to_owned(),
                "text/plain",
                self.root.inputs().ceilings(self.limits).capture(
                    self.limits,
                    "documentation directory listing",
                    |c| c.attachment,
                    |maximum| self.inputs.capture("source-directory.txt", maximum),
                )?,
            )
        } else {
            if metadata.is_some_and(|file| !file.is_file() || file.file_type().is_symlink()) {
                return Err(Error::invalid(
                    "docs_link",
                    "link target must be a regular file",
                ));
            }
            if fragment.is_some() {
                self.rewrites.push(json!({"source":page.source,"url":target,"relation":"raw_source_attachment_without_fragment","exact_field_mapping":"unknown"}));
            }
            // Capture is byte-exact, so listed binary media need no text reading.
            let media_type = media(&source);
            let suffix = if media_type == "text/plain" {
                ".txt"
            } else {
                ""
            };
            let what = format!("documentation attachment {source}");
            let bytes = if source_path.starts_with(self.path) {
                self.root.inputs().ceilings(self.limits).capture(
                    self.limits,
                    &what,
                    |c| c.attachment,
                    |maximum| self.root.capture(&source, maximum),
                )?
            } else {
                let routing = self
                    .routing
                    .ok_or_else(|| Error::missing("registered source root"))?;
                let (name, root) = routing
                    .roots
                    .iter()
                    .find(|(_, root)| source_path.starts_with(root))
                    .ok_or_else(|| Error::missing("registered source root"))?;
                self.rewrites.push(json!({"source":page.source,"url":target,"relation":"registered_required_source_attachment",
                        "target_root":name,"target_source":source,"required":true,"exact_field_mapping":"unknown"}));
                let root = InputRoot::authorize(root, self.root.inputs())?;
                self.root.inputs().ceilings(self.limits).capture(
                    self.limits,
                    &what,
                    |c| c.attachment,
                    |maximum| root.capture(&source, maximum),
                )?
            };
            let root = self.routing.and_then(|r| {
                r.roots
                    .iter()
                    .find(|(_, root)| source_path.starts_with(root))
                    .map(|(name, _)| name.as_str())
            });
            let qualified = root.map_or_else(|| source.clone(), |name| format!("{name}/{source}"));
            (
                format!("original/{qualified}"),
                format!("assets/source/{qualified}{suffix}"),
                media_type,
                bytes,
            )
        };
        self.closure
            .add(&name, ResourceKind::Asset, media_type, bytes, self.limits)?;
        let url = relative(&route(page), &destination);
        let link = if link_type.is_none() && media_type == "image/svg+xml" {
            Link::Svg {
                url,
                asset: name.clone(),
            }
        } else {
            Link::Url(url)
        };
        self.assets.insert(name, destination);
        Ok(link)
    }
    fn exploration_fragment(&mut self, page: &Page, source: &[u8], scope: &str) -> Result<Vec<u8>> {
        // Admit original duplicate-free bytes before derived URL normalization.
        regen_render::exploration::decode(source, self.limits, &NeverCancel)?;
        let mut value: Value = serde_json::from_slice(source)
            .map_err(|error| Error::invalid("docs_exploration", error.to_string()))?;
        fn rewrite(adapter: &mut Adapter<'_>, page: &Page, value: &mut Value) -> Result<()> {
            match value {
                Value::Object(fields) => {
                    if let Some(href) = fields
                        .get_mut("technical")
                        .and_then(|link| link.get_mut("href"))
                    {
                        let original = href.as_str().ok_or_else(|| {
                            Error::invalid("docs_exploration", "technical href requires text")
                        })?;
                        let mapped = adapter.link(page, original, false)?.ok_or_else(|| Error::missing(
                            format!("exploration technical departure is outside registered source routes: {original}")))?;
                        *href = Value::String(mapped);
                    }
                    for child in fields.values_mut() {
                        rewrite(adapter, page, child)?;
                    }
                }
                Value::Array(values) => {
                    for child in values {
                        rewrite(adapter, page, child)?;
                    }
                }
                _ => (),
            }
            Ok(())
        }
        rewrite(self, page, &mut value)?;
        let mut derived = regen_core::BoundedBytes::new(self.limits.control_bytes);
        serde_json::to_writer(&mut derived, &value)
            .map_err(|error| Error::limit(error.to_string()))?;
        regen_render::exploration::render_fragment(
            &derived.into_bytes(),
            scope,
            self.limits,
            &NeverCancel,
        )
    }
    #[cfg(test)]
    fn markdown(&mut self, page: &Page, source: &str) -> Result<(String, Vec<Value>)> {
        self.markdown_with(page, source, None, &mut Default::default(), None, None)
            .map(|page| (page.body, page.contents))
    }
    /// With `terms`, prose is annotated and explicit references resolve
    /// (`record` counts both); without, `term:` links refuse and `[[…]]` stays text.
    fn markdown_with(
        &mut self,
        page: &Page,
        source: &str,
        terms: Option<&TermContext<'_>>,
        record: &mut regen_render::terms::Record,
        trace: Option<&mut spans::Guide>,
        landing_matrix: Option<&mut String>,
    ) -> Result<MarkdownPage> {
        let mut position = MarkdownPosition {
            heading: 1,
            components: 0,
            trace,
            landing_matrix,
        };
        self.markdown_inner(page, source, terms, record, None, &mut position)
    }
    /// The fragment a `regen-include` fence names, as Markdown: the named file,
    /// or its template rendered as text over its data. Records what was read.
    fn include_source(
        root: &InputRoot<'_>,
        limits: &Limits,
        name: &str,
        include: &Include,
    ) -> Result<(String, Value)> {
        let refuse = |message: String| {
            Error::invalid("docs_include", format!("regen-include {name}: {message}"))
        };
        let ceilings = root.inputs().ceilings(limits);
        let read = |path: &str, ceiling: fn(&Ceilings) -> u64| {
            ceilings.capture(
                limits,
                &format!("documentation include {path}"),
                ceiling,
                |maximum| root.capture(path, maximum),
            )
        };
        let (markdown, mut entry) = match (&include.source, &include.template, &include.data) {
            (Some(source), None, None) => {
                let bytes = read(source, |c| c.markdown)?;
                let entry = json!({"name":name,"source":source,"sha256":sha256(&bytes),"bytes":bytes.len()});
                (bytes, entry)
            }
            (None, Some(template), Some(data)) => {
                let template_bytes = read(template, |c| c.attachment)?;
                let data_bytes = read(data, |c| c.attachment)?;
                let format = match &include.format {
                    Some(format) => site::DataFormat::from_name(format)?,
                    None => site::DataFormat::of_extension(data).unwrap_or(site::DataFormat::Json),
                };
                let json = site::data_json(format, data, &data_bytes, limits, &NeverCancel)?;
                let mut context = Vec::with_capacity(json.len() + 9);
                context.extend_from_slice(b"{\"data\":");
                context.extend_from_slice(&json);
                context.push(b'}');
                // Text, not HTML: the template chooses its own escaping; the
                // Markdown it writes is read like the page's own.
                let rendered = render_partial(template, &template_bytes, &context, limits)
                    .map_err(|error| refuse(format!("template {template}: {}", error.message)))?;
                let entry = json!({"name":name,"template":template,"template_sha256":sha256(&template_bytes),
                    "data":data,"format":format.name(),"data_sha256":sha256(&data_bytes),"data_bytes":data_bytes.len()});
                (rendered, entry)
            }
            _ => {
                return Err(refuse(
                    "names neither a Markdown source nor a template and its data".into(),
                ));
            }
        };
        if markdown.len() as u64 > ceilings.markdown {
            return Err(ceilings.refusal(
                limits,
                &format!("documentation include {name}"),
                Some(markdown.len() as u64),
                |c| c.markdown,
            ));
        }
        entry["output_sha256"] = json!(sha256(&markdown));
        entry["output_bytes"] = json!(markdown.len());
        let text = String::from_utf8(markdown).map_err(|error| {
            refuse(format!("the fragment is not UTF-8: {}", error.utf8_error()))
        })?;
        Ok((text, entry))
    }
    fn markdown_inner(
        &mut self,
        page: &Page,
        source: &str,
        terms: Option<&TermContext<'_>>,
        record: &mut regen_render::terms::Record,
        // An included fragment: existing page anchors and definition events.
        included: Option<(&BTreeSet<String>, &ids::Marks)>,
        position: &mut MarkdownPosition<'_>,
    ) -> Result<MarkdownPage> {
        let nested = included.is_some();
        let page_source = !nested && !terms.is_some_and(|t| t.body);
        let mut parser_options = options();
        if page_source && is_skill_source(&page.source) && source.starts_with("---") {
            parser_options.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
        }
        let (markdown, escapes) = table_markdown(source, self.limits.units, parser_options)?;
        let mut skill = None;
        let mut metadata = false;
        let before = |at| escapes.partition_point(|&escape| escape < at);
        let mut events = Vec::new();
        let mut autolink = None;
        for item in ids::events(
            &markdown,
            self.limits.units,
            parser_options,
            included.is_some_and(|(_, marks)| !marks.is_empty()),
        ) {
            let (mut event, span) = item?;
            let (start, end) = (before(span.start), before(span.end));
            let original = span.start - start..span.end - end;
            match &event {
                Event::Start(Tag::MetadataBlock(pulldown_cmark::MetadataBlockKind::YamlStyle)) => {
                    let block = source
                        .get(original)
                        .ok_or_else(|| Error::missing("skill metadata span"))?;
                    skill = Some(skill::parse(block)?);
                    metadata = true;
                    continue;
                }
                Event::End(TagEnd::MetadataBlock(_)) => {
                    metadata = false;
                    continue;
                }
                _ if metadata => continue,
                _ => {}
            }
            // Inline HTML and autolinks retain Markdown escapes. Restore only
            // spans containing an inserted byte, not unrelated authored escapes.
            if start != end {
                let raw = || {
                    source
                        .get(original.clone())
                        .ok_or_else(|| Error::missing("Markdown source span"))
                };
                match &mut event {
                    Event::InlineHtml(value) => *value = CowStr::Borrowed(raw()?),
                    Event::InlineMath(value) | Event::DisplayMath(value) => {
                        *value = CowStr::Borrowed(raw()?.trim_matches('$'));
                    }
                    Event::Start(Tag::Link {
                        link_type: LinkType::Autolink,
                        dest_url,
                        ..
                    }) => {
                        let url = raw()?
                            .strip_prefix('<')
                            .and_then(|s| s.strip_suffix('>'))
                            .ok_or_else(|| Error::missing("Markdown autolink span"))?;
                        *dest_url = CowStr::Borrowed(url);
                        autolink = Some(url);
                    }
                    _ => {}
                }
            }
            if let Event::Text(value) = &mut event
                && let Some(url) = autolink.take()
            {
                *value = CowStr::Borrowed(url);
            }
            // The ReGen README links to live release badges. Retain the link
            // and its accessible label offline, never the network dependency.
            if self.regen_brand
                && matches!(event, Event::End(TagEnd::Image))
                && let [
                    ..,
                    (Event::Start(Tag::Link { .. }), _),
                    (image, _),
                    (Event::Text(label), _),
                ] = events.as_mut_slice()
                && !label.trim().is_empty()
                && matches!(image, Event::Start(Tag::Image { dest_url, .. }) if dest_url.starts_with("https://img.shields.io/"))
            {
                *image = Event::Start(Tag::Strong);
                event = Event::End(TagEnd::Strong);
            }
            events.push((event, original));
        }
        let mut headings = Vec::new();
        let mut used = included.map(|(taken, _)| taken.clone()).unwrap_or_default();
        let mut task_names = BTreeMap::new();
        for index in 0..events.len() {
            if let Event::TaskListMarker(checked) = events[index].0 {
                task_names.insert(index, task_name(&events[index + 1..], checked));
            }
            if let Event::Start(Tag::Heading { level, .. }) = events[index].0 {
                let mut text = String::new();
                for (event, _) in &events[index + 1..] {
                    match event {
                        Event::End(TagEnd::Heading(_)) => break,
                        Event::Text(value)
                        | Event::Code(value)
                        | Event::InlineMath(value)
                        | Event::DisplayMath(value) => text.push_str(value),
                        Event::SoftBreak | Event::HardBreak => text.push(' '),
                        _ => (),
                    }
                }
                let base = slug(&text);
                let base = if base.is_empty() {
                    "section".to_owned()
                } else {
                    base
                };
                let mut id = base.clone();
                let mut ordinal = 0;
                while !used.insert(id.clone()) {
                    ordinal += 1;
                    id = format!("{base}-{ordinal}");
                }
                if let Event::Start(Tag::Heading { id: target, .. }) = &mut events[index].0 {
                    *target = Some(CowStr::from(id.clone()));
                }
                headings.push(json!({"title":text,"id":id,"level":level as u8,"source_start":events[index].1.start,"source_end":events[index].1.end}));
            }
        }
        let map =
            page_source && self.regen_brand && page.id == "map" && spans::has_stations(&events);
        if terms.is_some_and(|terms| terms.body) && !headings.is_empty() {
            return Err(Error::invalid(
                "docs_terms",
                "a glossary entry body holds no heading; the entry is its heading",
            ));
        }
        // Output indices of raw text (authored HTML shown as text, builder notes)
        // and of links that are term references, for annotation.
        let mut raw = BTreeSet::new();
        let mut term_links = BTreeMap::new();
        let mut output = Vec::with_capacity(events.len());
        // Includes share the position but never the host's byte coordinates.
        let mut trace = position.trace.take();
        let mut marks = Vec::new();
        let mut mark = |at, span| {
            if let Some(guide) = &mut trace {
                guide.mark(&mut marks, at, span);
            }
        };
        let mut unavailable = Vec::new();
        let mut nobr_links = Vec::new();
        let last_line = std::cell::Cell::new((0, 1));
        let mut component_source: Option<(&str, String)> = None;
        let mut include_count = 0u8;
        // A fenced block in a known language is held and classified whole: its
        // language, the parser's class word and its events.
        let mut code: Option<(regen_render::syntax::Language, String, Vec<Event<'_>>)> = None;
        // Each table region is named by the nearest preceding heading, else by
        // its ordinal; a repeated name gains a counter so names stay unique.
        let mut section = String::new();
        let mut section_ordinal = 0usize;
        let mut table_ordinal = 0usize;
        let mut table_names = BTreeSet::new();
        // Headings of included fragments, each after the page heading it follows.
        let mut inserted: Vec<(usize, Value)> = Vec::new();
        let mut drawings = svg::plan(&events);
        let mut disclosures = disclosures::balanced(source, &events, self.limits.depth);
        // A stand-alone display supplies its own block spacing.
        let display_wrappers: BTreeSet<_> = events
            .windows(3)
            .enumerate()
            .filter_map(|(i, window)| {
                matches!(
                    window,
                    [
                        (Event::Start(Tag::Paragraph), _),
                        (Event::DisplayMath(_), _),
                        (Event::End(TagEnd::Paragraph), _)
                    ]
                )
                .then_some([i, i + 2])
            })
            .flatten()
            .collect();
        let mut math_bytes = 0u64;
        let mut through = None;
        for (index, (event, range)) in events.into_iter().enumerate() {
            if display_wrappers.contains(&index) || through.is_some_and(|end| index <= end) {
                continue;
            }
            let drawing = drawings.remove(&index);
            if matches!(drawing, Some(svg::Action::Skip)) {
                continue;
            }
            if let Some(block) = disclosures.remove(&index) {
                through = Some(block.through);
                mark(output.len(), block.span);
                output.push(Event::Html(block.html.into()));
                continue;
            }
            if let Event::Start(Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Fenced(language))) =
                &event
            {
                let kind = match language.as_ref() {
                    "regen-diagram" => Some("diagram"),
                    "regen-mermaid" => Some("mermaid"),
                    "regen-plantuml" => Some("plantuml"),
                    "regen-exploration" => Some("exploration"),
                    "regen-showcase" => Some("showcase"),
                    "regen-matrix" => Some("matrix"),
                    "regen-include" => Some("include"),
                    _ => None,
                };
                if let Some(kind) = kind {
                    if terms.is_some_and(|terms| terms.body) {
                        return Err(Error::invalid(
                            "docs_terms",
                            "a glossary entry body holds no component fence",
                        ));
                    }
                    match kind {
                        "include" => {}
                        "mermaid" | "plantuml" => {
                            self.components.insert("diagram");
                        }
                        _ => {
                            self.components.insert(kind);
                        }
                    }
                    component_source = Some((kind, String::new()));
                    continue;
                }
                if let Some(selected) = regen_render::syntax::Language::from_info(language) {
                    let word = language.split(' ').next().unwrap_or("").to_owned();
                    mark(output.len(), range);
                    code = Some((selected, word, vec![event]));
                    continue;
                }
            }
            if code.is_some() && !matches!(event, Event::End(TagEnd::CodeBlock)) {
                if let Some((_, _, block)) = code.as_mut() {
                    block.push(event);
                }
                continue;
            }
            if let Some((selected, word, mut block)) = code.take() {
                // Classes wrap the exact text. A block above the highlighter's
                // bounds, or with anything but text, keeps the parser's rendering.
                let text: String = block[1..]
                    .iter()
                    .map(|part| match part {
                        Event::Text(text) => text.as_ref(),
                        _ => "",
                    })
                    .collect();
                let whole = block[1..].iter().all(|part| matches!(part, Event::Text(_)));
                match regen_render::syntax::highlight(selected, &text).filter(|_| whole) {
                    Some(html) => {
                        // Only the opening pair belongs to the fence. The
                        // highlighter's spans have no authored start tags.
                        output.push(Event::Html(CowStr::from(format!(
                            "<pre><code class=\"language-{}\" data-syntax=\"{}\">",
                            attribute(&word),
                            selected.name()
                        ))));
                        output.push(Event::Html(CowStr::from(html)));
                        output.push(Event::Html("</code></pre>\n".into()));
                    }
                    None => {
                        output.append(&mut block);
                        output.push(event);
                    }
                }
                continue;
            }
            if let Some((kind, bytes)) = component_source.as_mut() {
                match &event {
                    Event::Text(text) => {
                        let total = bytes.len().saturating_add(text.len()) as u64;
                        if total > self.root.inputs().ceilings(self.limits).attachment {
                            return Err(self.root.inputs().ceilings(self.limits).refusal(
                                self.limits,
                                "inline component source",
                                Some(total),
                                |c| c.attachment,
                            ));
                        }
                        if *kind == "matrix" {
                            matrix::check_size(total)?;
                        }
                        bytes.push_str(text);
                    }
                    Event::End(TagEnd::CodeBlock) => {
                        let mut end_host = None;
                        let fragment = if *kind == "include" {
                            if nested {
                                return Err(Error::invalid(
                                    "docs_include",
                                    "an included fragment holds no regen-include fence",
                                ));
                            }
                            include_count += 1;
                            if include_count > 32 {
                                return Err(Error::limit("documentation includes per page"));
                            }
                            let name = bytes.trim().to_owned();
                            let include = guide_paths::include(self.includes, &name)?;
                            let (fragment, entry, marks) = if let Some(def) = &include.defines {
                                let saved = ids::take(&name, def, page, self.pending)?;
                                (saved.markdown, saved.record, saved.marks)
                            } else {
                                let (text, entry) =
                                    Self::include_source(self.root, self.limits, &name, include)?;
                                (text, entry, ids::Marks::new())
                            };
                            self.included.push(entry);
                            let before = self.rewrites.len();
                            let MarkdownPage {
                                body: html,
                                contents: included,
                                ..
                            } = self
                                .markdown_inner(
                                    page,
                                    &fragment,
                                    terms,
                                    record,
                                    Some((&used, &marks)),
                                    position,
                                )
                                .map_err(|mut error| {
                                    error.message = format!(
                                        "regen-include {name} ({}): {}",
                                        include
                                            .source
                                            .as_deref()
                                            .or(include.template.as_deref())
                                            .unwrap_or(&name),
                                        error.message
                                    );
                                    error
                                })?;
                            for rewrite in &mut self.rewrites[before..] {
                                rewrite["included"] = json!(name);
                                if rewrite["relation"] == "missing_local_target"
                                    && let Some(include) = self.includes.get(&name)
                                {
                                    rewrite["source"] = json!(
                                        include.source.as_ref().or(include.template.as_ref())
                                    );
                                    if include.template.is_some() {
                                        rewrite["line_basis"] = json!("rendered include");
                                    }
                                }
                            }
                            for mut heading in included {
                                let id = heading["id"].as_str().unwrap_or_default().to_owned();
                                if !used.insert(id.clone()) {
                                    return Err(Error::invalid(
                                        "docs_include",
                                        format!(
                                            "regen-include {name}: its heading anchor {id} is taken on {}; rename one of the headings",
                                            page.source
                                        ),
                                    ));
                                }
                                if let Some(object) = heading.as_object_mut() {
                                    object.remove("source_start");
                                    object.remove("source_end");
                                }
                                heading["generated"] = json!(true);
                                heading["included"] = json!(name);
                                inserted.push((section_ordinal, heading));
                            }
                            html.into_bytes()
                        } else if matches!(*kind, "diagram" | "mermaid" | "plantuml") {
                            use regen_render::diagram::{
                                self,
                                exchange::{self, Notation},
                            };
                            let scope = position.scope("diagram")?;
                            let mut book = if *kind == "diagram" {
                                diagram::decode(bytes.as_bytes(), self.limits, &NeverCancel)?
                            } else {
                                let notation = if *kind == "mermaid" {
                                    Notation::Mermaid
                                } else {
                                    Notation::PlantUml
                                };
                                exchange::read(
                                    notation,
                                    bytes.as_bytes(),
                                    self.limits,
                                    &NeverCancel,
                                )
                                .map_err(|mut error| {
                                    error.message =
                                        format!("regen-{kind} {scope}: {}", error.message);
                                    error
                                })?
                                .book
                            };
                            if book.palette.is_none() {
                                book.palette = self.diagram_palette.cloned();
                            }
                            // The book is decoded and checked in every pass; only a pass
                            // whose pages are kept lays it out.
                            if self.layout {
                                diagram::render_book_fragment_at(
                                    &book,
                                    &scope,
                                    None,
                                    &Default::default(),
                                    position.heading,
                                    self.limits,
                                    &NeverCancel,
                                )?
                            } else {
                                Vec::new()
                            }
                        } else if *kind == "matrix" {
                            let scope = position.scope(kind)?;
                            if self.layout
                                && let Some(target) = position.landing_matrix.take()
                            {
                                *target = String::from_utf8(matrix::fragment(
                                    bytes,
                                    "landing-matrix",
                                    self.limits,
                                    true,
                                )?)
                                .map_err(|error| {
                                    Error::invalid("docs_matrix", error.to_string())
                                })?;
                            }
                            matrix::fragment(bytes, &scope, self.limits, self.layout).map_err(
                                |mut error| {
                                    error.message =
                                        format!("regen-matrix {scope}: {}", error.message);
                                    error
                                },
                            )?
                        } else if *kind == "showcase" {
                            let request = documentation_showcase::Request::parse(
                                bytes.as_bytes(),
                                self.limits,
                            )?;
                            if matches!(request.layout, documentation_showcase::Layout::Stack) {
                                output.push(Event::Html("<div data-rgs-layout=\"stack\">".into()));
                                end_host = Some(Event::Html("</div>".into()));
                            }
                            self.showcase_fragment(page, &request, &position.scope(kind)?)?
                        } else {
                            self.exploration_fragment(
                                page,
                                bytes.as_bytes(),
                                &position.scope(kind)?,
                            )?
                        };
                        let html = String::from_utf8(fragment)
                            .map_err(|error| Error::invalid("docs_component", error.to_string()))?;
                        output.push(Event::Html(CowStr::from(html)));
                        output.extend(end_host);
                        component_source = None;
                    }
                    _ => {
                        return Err(Error::invalid(
                            "docs_component",
                            "unexpected event in component fence",
                        ));
                    }
                }
                continue;
            }
            if let Some(length) = included.and_then(|(_, marks)| marks.get(&index)) {
                let code = matches!(event, Event::Code(_));
                let (Event::Text(value) | Event::Code(value)) = &event else {
                    return Err(Error::missing("identifier definition event"));
                };
                let (id, suffix) = value
                    .split_at_checked(*length)
                    .ok_or_else(|| Error::missing("identifier span"))?;
                let (open, close) = if code {
                    ("<code>", "</code>")
                } else {
                    ("", "")
                };
                output.push(Event::InlineHtml(CowStr::from(format!(
                    "<a id=\"ID-{id}\" href=\"#ID-{id}\">{open}{id}{close}</a>"
                ))));
                if !suffix.is_empty() {
                    output.push(Event::Text(CowStr::from(suffix.to_owned())));
                }
                continue;
            }
            if self.identifiers.is_some()
                && unavailable.last().is_some_and(Option::is_some)
                && matches!(event, Event::Text(_) | Event::Code(_))
            {
                raw.insert(output.len());
            }
            match event {
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) if self.identifiers.is_some() && dest_url.starts_with("id:") => {
                    let ids = self
                        .identifiers
                        .ok_or_else(|| Error::missing("identifier index"))?;
                    let target = ids.href(dest_url.strip_prefix("id:").unwrap_or_default())?;
                    unavailable.push(None);
                    mark(output.len(), range);
                    output.push(Event::Start(Tag::Link {
                        link_type,
                        dest_url: target.into(),
                        title,
                        id,
                    }));
                    nobr_links.push(false);
                }
                Event::Start(Tag::Link { dest_url, .. })
                    if matches!(dest_url.as_ref(), "nobr" | "nobr:") =>
                {
                    // Explicit non-breakable sequence: `[C++](nobr)` -> `<span class="cx-nobr">C++</span>`.
                    unavailable.push(None);
                    nobr_links.push(true);
                    mark(output.len(), range);
                    output.push(Event::InlineHtml(CowStr::Borrowed(
                        "<span class=\"cx-nobr\">",
                    )));
                }
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) if dest_url.starts_with("term:") => {
                    // An explicit reference: `[text](term:ID)` links the entry.
                    let entry = &dest_url["term:".len()..];
                    let Some(terms) = terms else {
                        return Err(Error::invalid(
                            "docs_terms",
                            format!("{dest_url}: this guide names no glossary (--glossary)"),
                        ));
                    };
                    if terms.page.glossary().entry(entry).is_none() {
                        return Err(Error::invalid(
                            "docs_terms",
                            format!("{dest_url} names no glossary entry"),
                        ));
                    }
                    term_links.insert(output.len(), entry.to_owned());
                    unavailable.push(None);
                    mark(output.len(), range);
                    output.push(Event::Start(Tag::Link {
                        link_type,
                        dest_url: CowStr::from(terms.links.entry(entry)),
                        title,
                        id,
                    }));
                    nobr_links.push(false);
                }
                event @ Event::Start(Tag::Link {
                    link_type: LinkType::Email,
                    ..
                }) => {
                    // The HTML writer supplies the scheme for CommonMark email autolinks.
                    unavailable.push(None);
                    nobr_links.push(false);
                    mark(output.len(), range);
                    output.push(event);
                }
                Event::Start(mut tag @ (Tag::Link { .. } | Tag::Image { .. })) => {
                    let (url, link_type) = match &mut tag {
                        Tag::Link {
                            dest_url,
                            link_type,
                            ..
                        } => (dest_url, Some(*link_type)),
                        Tag::Image { dest_url, .. } => (dest_url, None),
                        _ => unreachable!(),
                    };
                    let located = page_source || self.missing_links == MissingLinks::Placeholder;
                    let line = || {
                        let (start, number) = last_line.get();
                        let number = number
                            + source
                                .get(start..range.start)
                                .unwrap_or_default()
                                .bytes()
                                .filter(|&b| b == b'\n')
                                .count();
                        last_line.set((range.start, number));
                        located.then_some(number)
                    };
                    let target = match self.link_at(page, url, link_type, Some(&line))? {
                        Link::Svg { url: target, asset } => {
                            if let Some(svg::Action::Figure { alt, end }) = drawing {
                                let original = self
                                    .closure
                                    .blobs
                                    .iter()
                                    .find(|blob| blob.name == asset)
                                    .ok_or_else(|| Error::missing("captured guide SVG"))?;
                                let html = self.embeds.render(
                                    &original.bytes,
                                    url,
                                    &alt,
                                    self.root.inputs().ceilings(self.limits).normalized,
                                    self.limits,
                                )?;
                                mark(output.len(), range);
                                output.push(Event::Html(html.into()));
                                through = Some(end);
                                continue;
                            }
                            Link::Url(target)
                        }
                        other => other,
                    };
                    if let Link::Url(target) = target {
                        if let Some(terms) = terms
                            && link_type.is_some()
                            && let Some((path, fragment)) = target.split_once('#')
                            && path == terms.links.glossary
                            && terms.page.glossary().entry(fragment).is_some()
                        {
                            term_links.insert(output.len(), fragment.to_owned());
                        }
                        *url = CowStr::from(target);
                        unavailable.push(None);
                        if link_type.is_some() {
                            nobr_links.push(false);
                        }
                        mark(output.len(), range);
                        output.push(Event::Start(tag));
                    } else {
                        if let Some(record) = self.rewrites.last_mut() {
                            record["source_start"] = json!(range.start);
                            record["source_end"] = json!(range.end);
                            if terms.is_some_and(|t| t.body) && matches!(target, Link::Missing) {
                                record["line_basis"] = json!("glossary entry body");
                                record["entry"] = json!(terms.and_then(|t| t.own));
                            }
                        }
                        let note = if matches!(target, Link::Missing) {
                            let kind = if link_type.is_some() {
                                "attachment"
                            } else {
                                "image"
                            };
                            let escaped = attribute(url);
                            Event::InlineHtml(CowStr::from(format!(
                                " <span data-regen-missing=\"{escaped}\">[Missing {kind}: {escaped}]</span>"
                            )))
                        } else {
                            Event::Text(CowStr::Borrowed(
                                " (unavailable source reference: outside selected roots)",
                            ))
                        };
                        unavailable.push(Some(note));
                        if link_type.is_some() {
                            nobr_links.push(false);
                        }
                        output.push(Event::Start(Tag::Emphasis));
                    }
                }
                Event::End(end @ (TagEnd::Link | TagEnd::Image)) => {
                    let is_nobr = matches!(end, TagEnd::Link) && nobr_links.pop() == Some(true);
                    if is_nobr {
                        let _ = unavailable.pop();
                        output.push(Event::InlineHtml(CowStr::Borrowed("</span>")));
                    } else if let Some(Some(note)) = unavailable.pop() {
                        output.push(Event::End(TagEnd::Emphasis));
                        raw.insert(output.len());
                        output.push(note);
                    } else {
                        output.push(Event::End(end));
                    }
                }
                Event::Start(heading @ Tag::Heading { level, .. }) => {
                    position.heading = level as u8;
                    section = headings
                        .get(section_ordinal)
                        .and_then(|entry| entry["title"].as_str())
                        .map(words)
                        .unwrap_or_default();
                    section_ordinal += 1;
                    mark(output.len(), range);
                    output.push(Event::Start(heading));
                }
                Event::Start(Tag::BlockQuote(Some(kind))) => {
                    use pulldown_cmark::BlockQuoteKind;
                    let label = match kind {
                        BlockQuoteKind::Note => "Note",
                        BlockQuoteKind::Tip => "Tip",
                        BlockQuoteKind::Important => "Important",
                        BlockQuoteKind::Warning => "Warning",
                        BlockQuoteKind::Caution => "Caution",
                    };
                    output.push(Event::Html(CowStr::from(format!(
                        "<div class=\"guide-alert\" data-alert-kind=\"{}\" role=\"note\"><strong>{label}</strong>", label.to_ascii_lowercase()
                    ))));
                }
                Event::End(TagEnd::BlockQuote(Some(_))) => {
                    output.push(Event::Html(CowStr::Borrowed("</div>\n")));
                }
                Event::Start(Tag::Table(alignments)) => {
                    table_ordinal += 1;
                    let base = if section.is_empty() {
                        format!("Reference table {table_ordinal}")
                    } else {
                        format!("Reference table: {section}")
                    };
                    let mut name = base.clone();
                    let mut repeat = 1usize;
                    while !table_names.insert(name.clone()) {
                        repeat += 1;
                        name = format!("{base} ({repeat})");
                    }
                    output.push(Event::Html(CowStr::from(format!(
                        "<div class=\"table-scroll\" role=\"region\" aria-label=\"{}\" tabindex=\"0\">",
                        attribute(&name)
                    ))));
                    mark(output.len(), range);
                    output.push(Event::Start(Tag::Table(alignments)));
                }
                Event::TaskListMarker(checked) => {
                    // The disabled control stays non-interactive; its state is native.
                    let name = task_names
                        .get(&index)
                        .ok_or_else(|| Error::missing("task-list checkbox name"))?;
                    mark(output.len(), range);
                    output.push(Event::InlineHtml(CowStr::from(format!(
                        "<input disabled=\"\" type=\"checkbox\"{} aria-label=\"{}\"/>\n",
                        if checked { " checked=\"\"" } else { "" },
                        attribute(name)
                    ))));
                }
                Event::End(TagEnd::Table) => {
                    output.push(Event::End(TagEnd::Table));
                    output.push(Event::Html(CowStr::Borrowed("</div>")));
                }
                // A Markdown-escaped opening bracket is literal, even when
                // annotation joins adjacent text events into one prose run.
                Event::Text(value)
                    if terms.is_some()
                        && value.starts_with('[')
                        && source
                            .split_at(range.start)
                            .0
                            .bytes()
                            .rev()
                            .take_while(|&b| b == b'\\')
                            .count()
                            % 2
                            == 1 =>
                {
                    raw.insert(output.len());
                    output.push(Event::Text(value));
                }
                Event::InlineMath(ref tex) | Event::DisplayMath(ref tex) => {
                    let display = matches!(event, Event::DisplayMath(_));
                    let html = if display {
                        regen_render::mathml::render_display(tex)
                    } else {
                        regen_render::mathml::render_inline(tex)
                    }
                    .map_err(|error| {
                        Error::invalid(
                            "docs_math",
                            format!(
                                "{} bytes {}..{}: {error}",
                                page.source, range.start, range.end
                            ),
                        )
                        .at(range.start + if display { 2 } else { 1 } + error.offset)
                    })?;
                    // Preserve grouping and scripts in the plain-text search index.
                    let html = html.replacen(
                        "<math",
                        &format!(r#"<math data-guide-tex="{}""#, attribute(tex)),
                        1,
                    );
                    math_bytes = math_bytes.saturating_add(html.len() as u64);
                    if math_bytes > self.root.inputs().ceilings(self.limits).normalized {
                        return Err(Error::limit(
                            "normalized documentation math; split the page",
                        ));
                    }
                    mark(output.len(), range);
                    output.push(if display {
                        Event::Html(html.into())
                    } else {
                        Event::InlineHtml(html.into())
                    });
                }
                Event::Html(value) | Event::InlineHtml(value) => {
                    // Source-owned comments have no visible content. Other raw HTML
                    // is escaped rather than silently acquiring template/value trust.
                    if !value.trim_start().starts_with("<!--") {
                        raw.insert(output.len());
                        output.push(Event::Text(value));
                    }
                }
                other => {
                    if matches!(
                        other,
                        Event::Start(_) | Event::Code(_) | Event::HardBreak | Event::Rule
                    ) {
                        mark(output.len(), range);
                    }
                    output.push(other);
                }
            }
        }
        if let Some((_, _, mut block)) = code {
            output.append(&mut block);
        }
        if terms.is_some() || self.identifiers.is_some() {
            output = annotate_events(
                output,
                &raw,
                &term_links,
                terms,
                self.identifiers,
                record,
                &mut marks,
            )?;
        }
        let mut body = String::new();
        let stations = spans::Guide::render(trace, &mut body, source, output, marks, map)?;
        if body.len() as u64 > self.root.inputs().ceilings(self.limits).normalized {
            return Err(self.root.inputs().ceilings(self.limits).refusal(
                self.limits,
                "normalized documentation body",
                Some(body.len() as u64),
                |c| c.normalized,
            ));
        }
        for (position, heading) in inserted.into_iter().rev() {
            headings.insert(position.min(headings.len()), heading);
        }
        Ok(MarkdownPage {
            skill,
            body,
            contents: headings,
            stations,
        })
    }
}
/// What a guide's documentation or development build keeps beside the guide:
/// nothing, or the guide's complete records (its index, page reports, offline
/// packet, adapter record and native inputs) for source inspection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Records {
    None,
    Complete,
}
impl Records {
    /// `--evidence`, then `REGEN_EVIDENCE`, then `none`, as for site builds.
    /// These builds keep complete records or none: `summary` is refused with
    /// both choices, so that no selection is silently changed.
    pub(crate) fn select(explicit: Option<&str>) -> Result<Self> {
        let environment = std::env::var_os(regen_core::evidence::ENVIRONMENT);
        Self::resolve(explicit, environment.as_deref())
    }
    pub(crate) fn resolve(
        explicit: Option<&str>,
        environment: Option<&std::ffi::OsStr>,
    ) -> Result<Self> {
        let (value, place) = match (explicit, environment) {
            (Some(value), _) => (value, "--evidence"),
            (None, Some(value)) => (
                value.to_str().ok_or_else(|| {
                    Error::invalid(
                        "evidence_level",
                        format!(
                            "{} is not UTF-8; unset it, or choose none or complete",
                            regen_core::evidence::ENVIRONMENT
                        ),
                    )
                })?,
                regen_core::evidence::ENVIRONMENT,
            ),
            (None, None) => return Ok(Self::None),
        };
        match value {
            "none" => Ok(Self::None),
            "complete" => Ok(Self::Complete),
            "summary" => Err(Error::invalid(
                "evidence_level",
                format!(
                    "{place} summary: a guide's documentation and development builds keep complete records or none; choose --evidence complete for source inspection or --evidence none"
                ),
            )),
            _ => Err(Error::invalid(
                "evidence_level",
                format!("{place} {value:?} is not a level; choose none or complete"),
            )),
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Complete => "complete",
        }
    }
}
/// The refusal of a removed `--mode` on `documentation` and `docs-dev`, with
/// the selection that replaces it.
pub(crate) fn removed_mode(value: &str) -> Error {
    let replacement = if value == "quick" {
        "--evidence none"
    } else {
        "--evidence complete"
    };
    Error::invalid(
        "removed_option",
        format!("--mode {value} was removed; use {replacement}"),
    )
}
/// Named capacity and record selection of one documentation build. `large`,
/// the limits documentation always ran under, is the default capacity.
pub(crate) fn generation(capacity: Option<&str>, records: Records) -> Result<site::Generation> {
    Ok(site::Generation::site(
        &capacity
            .map_or(
                Ok(site::SiteCapacity::DOCUMENTATION),
                site::SiteCapacity::from_name,
            )?
            .limits(),
        records == Records::Complete,
    ))
}
/// The glossary of `--glossary PATH` and `--glossary-page ID`: both or neither.
pub(crate) fn glossary_selection(
    source: Option<&str>,
    page: Option<&str>,
) -> Result<Option<GlossarySelection>> {
    match (source, page) {
        (None, None) => Ok(None),
        (Some(source), Some(page)) => Ok(Some(GlossarySelection {
            source: source.into(),
            page: page.into(),
        })),
        _ => Err(Error::invalid(
            "usage",
            "--glossary PATH and --glossary-page ID are given together",
        )),
    }
}
pub fn run(args: &[std::ffi::OsString]) -> Result<()> {
    if args.first().and_then(|arg| arg.to_str()) == Some("--record-showcase") {
        return record_showcase(args);
    }
    // Leading `--capacity NAME`, `--evidence LEVEL`, `--font-base-url URL`, `--memo-cache DIR`,
    // `--glossary PATH` and `--glossary-page ID`, each at most once; `--mode` is refused.
    let (mut capacity, mut evidence, mut font_base, mut memo, mut at) = (None, None, None, None, 0);
    let (mut glossary, mut glossary_page, mut mode) = (None, None, None);
    while let Some(name) = args
        .get(at)
        .and_then(|arg| arg.to_str())
        .filter(|arg| arg.starts_with("--"))
    {
        let slot = match name {
            "--capacity" => &mut capacity,
            "--evidence" => &mut evidence,
            "--mode" => &mut mode,
            "--font-base-url" => &mut font_base,
            "--memo-cache" => &mut memo,
            "--glossary" => &mut glossary,
            "--glossary-page" => &mut glossary_page,
            _ => return Err(Error::invalid("usage", format!("unknown argument {name}"))),
        };
        let value = args
            .get(at + 1)
            .and_then(|value| value.to_str())
            .ok_or_else(|| Error::invalid("usage", format!("missing value for {name}")))?;
        if slot.replace(value).is_some() {
            return Err(Error::invalid("usage", format!("duplicate {name}")));
        }
        at += 2;
    }
    if let Some(mode) = mode {
        return Err(removed_mode(mode));
    }
    let records = Records::select(evidence)?;
    let generation = generation(capacity, records)?;
    let glossary = glossary_selection(glossary, glossary_page)?;
    let mut selection = documentation_memo::Selection {
        directory: memo.map(PathBuf::from),
        outcome: None,
    };
    let (_, report) = run_memoised(
        &args[at..],
        &generation,
        records,
        font_base,
        glossary.as_ref(),
        &Inputs::default(),
        Pass::Build,
        &NeverCancel,
        &mut selection,
        None,
    )?;
    if selection.outcome.is_none()
        && let Some(message) = report.and_then(|r| r.incomplete_message())
    {
        crate::print_line(message)?;
    }
    if let Some(outcome) = selection.outcome {
        // The build record of the explicit memo; the assembly never contains it.
        crate::print_line(outcome)?;
    }
    Ok(())
}
/// Measure both cases before replacing either record. Guide builds only read them.
fn record_showcase(args: &[std::ffi::OsString]) -> Result<()> {
    let [_, root] = args else {
        return Err(Error::invalid(
            "usage",
            "documentation --record-showcase SOURCE_ROOT",
        ));
    };
    let root = fs::canonicalize(root).map_err(io)?;
    let inputs = Inputs::default();
    let source = InputRoot::authorize(&root, &inputs)?;
    let limits = generation(None, Records::None)?.limits;
    let document = documentation_showcase::DOCUMENT.record(&source, &limits)?;
    let deployment = documentation_showcase::DEPLOYMENT.record(&source, &limits)?;
    let mut receipt = keep_showcase(&root, &documentation_showcase::DOCUMENT, document)?;
    receipt["format"] = json!("regen.documentation-showcase-recorded/1");
    receipt["deployment"] = keep_showcase(&root, &documentation_showcase::DEPLOYMENT, deployment)?;
    crate::output(&receipt)
}

fn keep_showcase(
    root: &Path,
    case: &documentation_showcase::Native,
    (bytes, files): documentation_showcase::Kept,
) -> Result<Value> {
    // The captures first, each replaced by rename; the case that binds them last.
    let directory = root.join(case.captures);
    fs::create_dir_all(&directory).map_err(io)?;
    let kept: BTreeSet<_> = files.iter().map(|(path, _)| root.join(path)).collect();
    for (path, content) in files
        .iter()
        .map(|(p, b)| (root.join(p), b))
        .chain(std::iter::once((root.join(case.path), &bytes)))
    {
        let pending = path.with_extension("pending");
        write_new(&pending, content)?;
        fs::rename(&pending, &path).map_err(io)?;
    }
    for entry in fs::read_dir(&directory).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if !kept.contains(&path) && path.extension().is_some_and(|e| e == "txt") {
            fs::remove_file(&path).map_err(io)?;
        }
    }
    Ok(json!({"record":case.path,"bytes":bytes.len(),"sha256":sha256(&bytes)}))
}
/// A test build with the guide's complete records, which most tests read.
#[cfg(test)]
fn run_with(
    args: &[std::ffi::OsString],
    captures: &Inputs,
    capture_only: bool,
    cancellation: &dyn Cancellation,
) -> Result<Option<service::Product>> {
    run_selected(
        args,
        &generation(None, Records::Complete)?,
        Records::Complete,
        None,
        None,
        captures,
        if capture_only {
            Pass::Discover { layout: false }
        } else {
            Pass::Build
        },
        cancellation,
    )
}
fn reference_project(root: &InputRoot<'_>, limits: &Limits) -> Result<Value> {
    let bytes = root.capture("regen.project.json", limits.control_bytes)?;
    regen_formats::json::Document::parse(&bytes, limits)?;
    let project: Value = serde_json::from_slice(&bytes)
        .map_err(|e| Error::invalid("docs_project", e.to_string()))?;
    if project.get("format").and_then(Value::as_str) != Some("regen.project/2")
        || project.get("kind").and_then(Value::as_str) != Some("guide")
        || project.get("shell").and_then(Value::as_str) != Some("regen-docs")
    {
        return Err(Error::invalid(
            "docs_project",
            "select the regen-docs guide shell",
        ));
    }
    Ok(project)
}

struct GuideShell {
    sources: Vec<String>,
    font_license: Option<String>,
    skill_template: Option<String>,
}

struct ReferenceShellOptions<'a> {
    glossary: bool,
    font_base: Option<&'a str>,
    regen_brand: bool,
    has_skills: bool,
}

/// Assets of the explicitly source-backed reference shell.
fn reference_shell(
    closure: &mut Closure,
    assets: &mut BTreeMap<String, String>,
    resource_root: &InputRoot<'_>,
    limits: &Limits,
    options: ReferenceShellOptions<'_>,
) -> Result<GuideShell> {
    let ReferenceShellOptions {
        glossary,
        font_base,
        regen_brand,
        has_skills,
    } = options;
    // Live and assembled guides use flat URLs. Read the same exports through
    // InputRoot so edits participate in discovery, snapshots and memo keys.
    let project = reference_project(resource_root, limits)?;
    let base = project
        .pointer("/libraries/regen-docs")
        .and_then(Value::as_str)
        .filter(|p| regen_core::portable_path(p))
        .ok_or_else(|| Error::missing("tracked regen-docs library"))?;
    let manifest = format!("{base}/library.json");
    let library = site::components::Library::decode(
        &resource_root.capture(&manifest, limits.control_bytes)?,
        limits,
    )?;
    let shell = library
        .shell
        .ok_or_else(|| Error::missing("documentation shell"))?;
    let (owner, page) = shell
        .page_template
        .split_once('/')
        .ok_or_else(|| Error::missing("page template"))?;
    let reader = library
        .components
        .get(owner)
        .ok_or_else(|| Error::missing("reader component"))?;
    let mut shell_sources = vec!["regen.project.json".into(), manifest];
    let mut capture = |path: &str| -> Result<Vec<u8>> {
        let path = format!("{base}/{path}");
        let bytes = Ceilings::of(limits).capture(
            limits,
            &path,
            |c| c.attachment,
            |maximum| resource_root.capture(&path, maximum),
        )?;
        shell_sources.push(path);
        Ok(bytes)
    };
    for (name, path) in reader
        .assets
        .iter()
        .map(|file| (&file.destination, &file.source))
        .chain(reader.stylesheets.iter().map(|path| (path, path)))
        .chain(reader.scripts.iter().map(|file| (&file.path, &file.path)))
    {
        // The assembly can serve its machine font from a shared content address.
        if name.starts_with("fonts/") || name == "regen-fonts.css" {
            continue;
        }
        closure.add(
            name,
            ResourceKind::Asset,
            crate::site_cli::enabled::asset_media(name),
            capture(path)?,
            limits,
        )?;
        assets.insert(name.clone(), format!("assets/{name}"));
    }
    let skill = (has_skills && reader.templates.contains_key("skill.html")).then_some("skill.html");
    // Keep the same include name as the exported library in flat reader builds.
    let map = reader
        .templates
        .contains_key("guide-map.html")
        .then_some(("guide-map.html", "regen-docs/guide-map.html"));
    for (key, logical) in std::iter::once((page, "page.html"))
        .chain(map)
        .chain(regen_brand.then_some(("landing.html", "landing.html")))
        .chain(skill.map(|name| (name, name)))
    {
        let path = reader
            .templates
            .get(key)
            .ok_or_else(|| Error::missing(logical))?;
        closure.add(
            logical,
            ResourceKind::Template,
            "text/x-tera",
            capture(path)?,
            limits,
        )?;
    }
    if glossary {
        shell_sources.extend([
            "crates/regen-render/src/terms/component.css".into(),
            "crates/regen-render/src/terms/component.js".into(),
        ]);
    }
    // Machine text: the Terminess subset in one content-addressed directory, and the
    // shared token palette of the highlighter.
    let font_css = match font_base {
        None => regen_render::fonts::font_face_css(regen_render::fonts::LOCAL_BASE),
        Some(base) if base.starts_with("https://") && base.ends_with('/') => {
            regen_render::fonts::font_face_css(base)
        }
        Some(_) => None,
    }
    .ok_or_else(|| {
        Error::invalid(
            "docs_font_base",
            "--font-base-url must be an absolute https URL of a directory, ending in /",
        )
    })?;
    closure.add(
        "regen-fonts.css",
        ResourceKind::Asset,
        "text/css",
        font_css.into_bytes(),
        limits,
    )?;
    assets.insert(
        "regen-fonts.css".to_owned(),
        "assets/regen-fonts.css".to_owned(),
    );
    let font_license = match font_base {
        None => {
            let directory = regen_render::fonts::directory(regen_render::fonts::LOCAL_BASE);
            for (name, bytes) in regen_render::fonts::files() {
                let media = if name.ends_with(".woff2") {
                    "font/woff2"
                } else if name.ends_with(".json") {
                    "application/json"
                } else {
                    "text/plain"
                };
                let resource = format!("fonts/{name}");
                closure.add(
                    &resource,
                    ResourceKind::Asset,
                    media,
                    bytes.to_vec(),
                    limits,
                )?;
                assets.insert(resource, format!("assets/{directory}{name}"));
                shell_sources.push(format!("crates/regen-render/src/fonts/{name}"));
            }
            None
        }
        Some(base) => Some(format!(
            "{}{}",
            regen_render::fonts::directory(base),
            regen_render::fonts::LICENSE_FILE
        )),
    };
    if !regen_brand && font_license.is_some() {
        // Retain the compiled license as a source without installing a shared font directory.
        let (name, bytes) = regen_render::fonts::files()
            .into_iter()
            .find(|(name, _)| *name == regen_render::fonts::LICENSE_FILE)
            .ok_or_else(|| Error::missing("Terminess license"))?;
        closure.add(
            &format!("fonts/{name}"),
            ResourceKind::Asset,
            "text/plain",
            bytes.to_vec(),
            limits,
        )?;
        shell_sources.push(format!("crates/regen-render/src/fonts/{name}"));
    }
    Ok(GuideShell {
        sources: shell_sources,
        font_license,
        skill_template: skill.map(str::to_owned),
    })
}

struct FooterNotice {
    id: String,
    slug: String,
    title: String,
    source: String,
    resource: String,
}

fn custom_footer_notices(
    alias: &str,
    exports: &site::components::Exports,
    closure: &Closure,
) -> Result<Vec<FooterNotice>> {
    let mut notices = Vec::new();
    let prefix = format!("libraries/{alias}/notices/");
    for resource in &exports.notices {
        let path = resource
            .strip_prefix(&prefix)
            .ok_or_else(|| Error::missing("library notice path"))?;
        let blob = closure
            .blobs
            .iter()
            .find(|b| b.name == *resource)
            .ok_or_else(|| Error::missing(resource))?;
        if std::str::from_utf8(&blob.bytes).is_err() {
            continue;
        }
        let number = notices.len() + 1;
        notices.push(FooterNotice {
            id: format!("footer-notice-{number}"),
            slug: format!("footer-notices/notice-{number}"),
            title: Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(path)
                .to_owned(),
            source: format!("{alias}/{path}"),
            resource: resource.clone(),
        });
    }
    if let [notice] = notices.as_mut_slice() {
        notice.id = "footer-notice-notices".into();
        notice.slug = "footer-notices/notices".into();
        notice.title = "Notices".into();
    }
    Ok(notices)
}

fn footer_notices(
    libraries: Option<&site::components::Context>,
    template: &str,
    closure: &Closure,
    assets: &BTreeMap<String, String>,
    font_license: Option<&str>,
) -> Result<Vec<FooterNotice>> {
    let reader = if let Some(head) = libraries {
        let Some((alias, _)) = template.split_once('/') else {
            return Ok(Vec::new());
        };
        let exports = head
            .libraries
            .get(alias)
            .ok_or_else(|| Error::missing("guide shell library"))?;
        if alias != "regen-docs" {
            return custom_footer_notices(alias, exports, closure);
        }
        Some(exports)
    } else {
        None
    };
    let mut notices = Vec::new();
    for (name, title, path) in [
        ("notices", "Notices", "newbrand/NOTICE.txt"),
        (
            "ibm-plex-sans-license",
            "IBM Plex Sans license",
            "newbrand/fonts/ibm-plex-sans-OFL.txt",
        ),
        (
            "terminess-license",
            "Terminess license",
            "fonts/terminess-OFL.txt",
        ),
        ("font-notices", "Font notices", "font-notices.txt"),
    ] {
        let resource = match reader {
            Some(exports) => exports
                .assets
                .get(path)
                .or_else(|| {
                    let key = format!("libraries/regen-docs/notices/{path}");
                    exports.notices.iter().find(|notice| **notice == key)
                })
                .map(String::as_str),
            None => Some(path),
        };
        let local = resource.filter(|key| assets.get(*key).is_some_and(|dest| !dest.is_empty()));
        let machine = path == "fonts/terminess-OFL.txt";
        let resource = match local {
            Some(key) => key,
            None if machine && font_license.is_some() => path,
            None => continue,
        };
        let root = if machine && reader.is_none() {
            "crates/regen-render/src"
        } else {
            "libraries/regen-docs"
        };
        notices.push(FooterNotice {
            id: format!("footer-notice-{name}"),
            slug: format!("footer-notices/{name}"),
            title: title.into(),
            source: format!("{root}/{path}"),
            resource: resource.into(),
        });
    }
    Ok(notices)
}

impl FooterNotice {
    fn normalize(
        &self,
        closure: &mut Closure,
        assets: &BTreeMap<String, String>,
        font_license: Option<&str>,
        limits: &Limits,
        ceilings: Ceilings,
        trace: Option<&mut spans::Guide>,
    ) -> Result<Value> {
        let blob = closure
            .blobs
            .iter()
            .find(|b| b.name == self.resource)
            .ok_or_else(|| Error::missing(&self.resource))?;
        let bytes = &blob.bytes;
        let length = bytes.len() as u64;
        if length > ceilings.normalized {
            return Err(ceilings.refusal(limits, &self.source, Some(length), |c| c.normalized));
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|error| Error::invalid("docs_utf8", format!("{}: {error}", self.source)))?;
        let planned_route = format!("{}/index.html", self.slug);
        let source_url = match assets.get(&self.resource).filter(|path| !path.is_empty()) {
            Some(dest) => relative(&planned_route, dest),
            None => font_license
                .ok_or_else(|| Error::missing("notice destination"))?
                .to_owned(),
        };
        let mut body = format!(
            r#"<h1 id="verbatim-notice">{}</h1>
<p class="verbatim-file-hint" data-icon="document"><span>Verbatim rendering of text file <code>{}</code> (<a href="{}">raw text</a>).</span></p>
<pre class="verbatim-file-box"><code>"#,
            attribute(&self.title),
            attribute(&self.source),
            attribute(&source_url)
        );
        regen_render::terms::escape_text(&mut body, text);
        body.push_str("</code></pre>");
        let source_id = blob.artifact.id().to_owned();
        let name = format!("pages/{}.json", self.id);
        let page = json!({"title":self.title,"description":format!("Verbatim rendering of {}.", self.source),
            "data":{"features":[],"assurance":[],"body":body,"contents":[{"id":"verbatim-notice","level":1,"title":self.title,
                "source_start":0,"source_end":bytes.len()}],"source":self.source,"source_url":source_url,
                "source_sha256":sha256(bytes),"source_bytes":bytes.len(),"source_artifact":source_id,
                "planned_route":planned_route,"normalized_resource":name,"verbatim_file":true}});
        let normalized_id = closure.add(
            &name,
            ResourceKind::Data,
            "application/json",
            ceilings.capture(
                limits,
                &self.source,
                |c| c.normalized,
                |maximum| encode_within(&page, maximum),
            )?,
            limits,
        )?;
        // Live inspection binds every native route. Plain text has no Markdown event ranges.
        if let Some(guide) = trace {
            guide.page(
                planned_route,
                source_id.clone(),
                normalized_id.clone(),
                0,
                0,
            )?;
        }
        Ok(
            json!({"source":self.source,"original_artifact_id":source_id,"normalized_artifact_id":normalized_id,
            "relation":"documentation_verbatim_to_html","heading_ranges":[],"rewrites":[]}),
        )
    }
}

/// Resolve the project's original records once for the chapter includes and the text edition.
pub(super) fn build_project(
    args: &super::Args,
    limits: &Limits,
    level: regen_core::evidence::Level,
    project: &super::project_cli::ProjectBinding,
) -> Result<(Option<GuideReport>, Value, u8)> {
    let root = Path::new(args.get("--root")?);
    let mut captures = if level.recording.is_some() {
        Inputs::discovery()
    } else {
        Inputs::default()
    };
    let base = super::site_cli::capacity_limits(args, site::SiteCapacity::DOCUMENTATION)?;
    let defaults = Ceilings::of(&base);
    let ceilings = Ceilings {
        markdown: args.rendering.limit("markdown_bytes", defaults.markdown),
        attachment: args
            .rendering
            .limit("attachment_bytes", defaults.attachment),
        normalized: args
            .rendering
            .limit("normalized_bytes", defaults.normalized),
    };
    captures.ceilings = Some(ceilings);
    captures.stream_maximum = Some(
        limits
            .stream_bytes
            .min(limits.input_resource_bytes)
            .min(limits.memory_bytes / 8),
    );
    captures.max_pages = Some(args.rendering.limit("max_pages", limits.outputs));
    let source = InputRoot::authorize(root, &captures)?;
    let selection = site::Generation::site(limits, true);
    let topology = dev::select(root, &captures, limits, args.get("--config")?)?;
    let staged = &args.rendering.staged;
    for (path, bytes) in &staged.files {
        if source.has_virtual(path)? {
            return Err(Error::invalid(
                "guide_record",
                "step output conflicts with a guide control",
            ));
        }
        source.virtual_file(path, bytes.clone())?;
    }
    let mut records = BTreeSet::new();
    let mut context = regen_core::BoundedBytes::new(ceilings.normalized);
    let context_limit = || {
        crate::project_cli::hint(
            Error::limit("guide shared records exceed the selected capacity"),
            "normalized_bytes",
        )
    };
    context
        .write_all(b"{\"shared\":{")
        .map_err(|_| context_limit())?;
    for (n, (key, path)) in args.sources.iter().enumerate() {
        if !records.insert(path) || (source.has_virtual(path)? && !staged.files.contains_key(path))
        {
            return Err(Error::invalid(
                "guide_record",
                "each record names a distinct original file",
            ));
        }
        let bytes = source
            .capture(path, ceilings.attachment)
            .map_err(|e| crate::project_cli::hint(e, "attachment_bytes"))?;
        regen_formats::json::Document::parse(&bytes, limits)?;
        if n != 0 {
            context.write_all(b",").map_err(|_| context_limit())?;
        }
        serde_json::to_writer(&mut context, key).map_err(|e| Error::limit(e.to_string()))?;
        context
            .write_all(b":")
            .and_then(|()| context.write_all(&bytes))
            .map_err(|_| context_limit())?;
        source.virtual_file(path, bytes)?;
    }
    context.write_all(b"}}").map_err(|_| context_limit())?;
    let name = args.get("--template")?;
    let template = source
        .capture(name, ceilings.attachment)
        .map_err(|e| crate::project_cli::hint(e, "attachment_bytes"))?;
    let agent = regen_render::template::render_product(
        &[regen_render::template::Resource {
            name,
            artifact: "agent-template",
            bytes: &template,
        }],
        name,
        regen_render::template::ContextInput {
            bytes: &context.into_bytes(),
            artifact: "project-records",
        },
        &regen_render::template::Policy {
            context: regen_render::template::OutputContext::PlainText,
            trusted_safe: false,
            environment: BTreeMap::new(),
            attributes: regen_render::template::AttributePolicy::Deny,
        },
        limits,
        &NeverCancel,
    )?;
    let root = root.as_os_str().to_owned();
    let mut result = (Value::Null, 0);
    let (_, report) = run_memoised(
        &[root.clone(), root.clone(), root],
        &selection,
        Records::Complete,
        None,
        topology.glossary.as_ref(),
        &captures,
        Pass::Build,
        &NeverCancel,
        &mut Default::default(),
        Some(super::site_cli::enabled::delivery::guide::ProjectGuide {
            args,
            project,
            level,
            text: &agent,
            result: &mut result,
        }),
    )?;
    Ok((report, result.0, result.1))
}
/// `font_base`: where pages load the machine-text face. `None` ships it inside the guide
/// below `assets/fonts/<sha256>/`; an absolute `https:` base (the deployed sites' shared
/// path) loads it from `<base><sha256>/` and ships no font file. `glossary`: the
/// glossary the guide names, if any.
#[expect(
    clippy::too_many_arguments,
    reason = "the independent selections of one documentation build"
)]
fn run_selected(
    args: &[std::ffi::OsString],
    selection: &site::Generation,
    records: Records,
    font_base: Option<&str>,
    glossary: Option<&GlossarySelection>,
    captures: &Inputs,
    pass: Pass<'_>,
    cancellation: &dyn Cancellation,
) -> Result<Option<service::Product>> {
    run_memoised(
        args,
        selection,
        records,
        font_base,
        glossary,
        captures,
        pass,
        cancellation,
        &mut Default::default(),
        None,
    )
    .map(|(product, _)| product)
}
#[expect(
    clippy::too_many_arguments,
    reason = "The memo boundary takes each independent guide input explicitly"
)]
fn run_memoised(
    args: &[std::ffi::OsString],
    selection: &site::Generation,
    evidence: Records,
    font_base: Option<&str>,
    glossary_selection: Option<&GlossarySelection>,
    captures: &Inputs,
    pass: Pass<'_>,
    cancellation: &dyn Cancellation,
    memo: &mut documentation_memo::Selection,
    project: Option<super::site_cli::enabled::delivery::guide::ProjectGuide<'_>>,
) -> Result<(Option<service::Product>, Option<GuideReport>)> {
    let capture_only = matches!(pass, Pass::Discover { .. });
    let live = matches!(pass, Pass::Live(_));
    let mut trace = live.then(spans::Guide::default);
    if !(3..=5).contains(&args.len()) {
        return Err(Error::invalid(
            "usage",
            "documentation [--capacity large|bounded] [--evidence none|complete] [--font-base-url https://HOST/PATH/] [--memo-cache DIR] [--glossary PATH --glossary-page ID] SOURCE_ROOT PREPARED_INPUT_ROOT NEW_ASSEMBLY_STAGE [RENDERER_RESOURCE_ROOT [SOURCE_ROUTING_JSON]]",
        ));
    }
    let source_path = fs::canonicalize(PathBuf::from(&args[0])).map_err(io)?;
    let source_root = InputRoot::authorize(&source_path, captures)?;
    let inputs = InputRoot::authorize(Path::new(&args[1]), captures)?;
    // A separate shell root is a generic reference consumer, not a ReGen subject.
    // Originals stay in SOURCE_ROOT unless explicit companion routing is supplied.
    let resource_path = if args.len() >= 4 {
        fs::canonicalize(PathBuf::from(&args[3])).map_err(io)?
    } else {
        source_path.clone()
    };
    let resource_root = InputRoot::authorize(&resource_path, captures)?;
    let regen_brand = project.as_ref().map_or(source_path == resource_path, |p| {
        p.args.rendering.shell.as_deref() == Some("regen-docs")
            && p.args.sources.contains_key("navigation")
    });
    let stage_path = PathBuf::from(&args[2]);
    if !capture_only {
        // Name the stage before any capture; the installer needs it to exist.
        let unusable = match fs::metadata(&stage_path) {
            Ok(metadata) if metadata.is_dir() => None,
            Ok(_) => Some("not a directory".to_owned()),
            Err(error) => Some(error.to_string()),
        };
        if let Some(reason) = unusable {
            return Err(Error::invalid(
                "docs_output",
                format!(
                    "assembly stage {} is unusable ({reason}): the stage must be an existing directory, and guide/ inside it must be new",
                    stage_path.display()
                ),
            ));
        }
        if project.is_none() && stage_path.join("guide").try_exists().map_err(io)? {
            return Err(Error::invalid("docs_output", "guide output must be new"));
        }
    }
    let limits = selection.limits;
    let page_bytes = inputs.capture("pages.json", limits.control_bytes)?;
    let pages: Vec<Page> = serde_json::from_slice(&page_bytes)
        .map_err(|error| Error::invalid("docs_pages", error.to_string()))?;
    let ceilings = captures.ceilings(&limits);
    if pages.is_empty() || pages.len() as u64 > captures.max_pages.unwrap_or(limits.outputs) {
        return Err(crate::project_cli::hint(
            Error::limit("documentation page population"),
            "max_pages",
        ));
    }
    let settings = GuideSettings::read(&inputs, Path::new(&args[1]), &limits)?;
    let site_title = settings.title.as_deref().unwrap_or(if regen_brand {
        "ReGen"
    } else {
        "Source documentation"
    });
    let mut sources = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    for page in &pages {
        let mut features = BTreeSet::new();
        if page.features.len() > 16
            || page.features.iter().any(|name| {
                name.len() > 32
                    || !name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                    || !name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    || !features.insert(name)
                    || (regen_brand
                        && !matches!(
                            name.as_str(),
                            "reqif"
                                | "rst"
                                | "sysml"
                                | "sysml-json"
                                | "csv"
                                | "tsv"
                                | "html-convert"
                                | "frontmatter"
                                | "xml"
                                | "xhtml"
                                | "sql"
                                | "diagram-png"
                                | "executable"
                                | "workload"
                                | "graph"
                                | "watch"
                        ))
            })
        {
            return Err(Error::invalid(
                "docs_pages",
                format!(
                    "{}: use up to 16 distinct lowercase feature names with destinations in the selected shell",
                    page.source
                ),
            ));
        }
        if !regen_core::portable_path(&page.source)
            || !regen_core::valid_id(&page.id)
            || !sources.insert(&page.source)
            || !ids.insert(&page.id)
            || !slugs.insert(&page.slug)
        {
            return Err(Error::invalid(
                "docs_pages",
                "unsafe or duplicate page identity",
            ));
        }
        let mut assurance = BTreeSet::new();
        if page.assurance.len() > 16
            || page
                .assurance
                .iter()
                .any(|tag| !valid_assurance_tag(tag) || !assurance.insert(tag.as_str()))
        {
            return Err(Error::invalid(
                "docs_pages",
                format!(
                    "{}: use up to 16 distinct assurance claim references ([case:]ID)",
                    page.source
                ),
            ));
        }
    }
    if !capture_only {
        let page_paths: Vec<_> = pages
            .iter()
            .map(|page| source_path.join(&page.source))
            .collect();
        memo.check_disjoint(
            &stage_path,
            Path::new(&args[1]),
            &[&source_path, &resource_path],
            &page_paths.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
        )?;
    }
    let mut routing_record = Value::Null;
    let routing: Option<SourceRouting> = if args.len() == 5 {
        let name = args[4]
            .to_str()
            .ok_or_else(|| Error::invalid("docs_routing", "routing filename must be UTF-8"))?;
        if !regen_core::portable_path(name) {
            return Err(Error::invalid("docs_routing", "invalid routing filename"));
        }
        let bytes = inputs.capture(name, limits.control_bytes)?;
        let mut value: SourceRouting = serde_json::from_slice(&bytes)
            .map_err(|e| Error::invalid("docs_routing", e.to_string()))?;
        value.validate(&source_path, captures)?;
        for page in &pages {
            let destination = format!("{}/{}", value.guide_prefix, route(page));
            if !value.pages.iter().any(|p| {
                p.root == value.current_root
                    && p.source == page.source
                    && p.destination == destination
            }) {
                return Err(Error::invalid(
                    "docs_routing",
                    "selected page lacks its exact generated destination",
                ));
            }
        }
        routing_record = json!({"format":value.format,"sha256":sha256(&bytes),"bytes":bytes.len(),
            "authority":"explicit prepared control data; never Markdown","current_root":value.current_root,
            "registered_roots":value.roots.keys().collect::<Vec<_>>(),"guide_prefix":value.guide_prefix,
            "pages":value.pages.iter().map(|p|json!({"root":p.root,"source":p.source,"destination":p.destination})).collect::<Vec<_>>()});
        Some(value)
    } else {
        None
    };
    // The glossary the guide names, decoded and validated before any page.
    let glossary = match glossary_selection {
        None => None,
        Some(chosen) => {
            if !regen_core::portable_path(&chosen.source) {
                return Err(Error::invalid(
                    "docs_terms",
                    format!(
                        "glossary {}: a portable path below SOURCE_ROOT is required",
                        chosen.source
                    ),
                ));
            }
            let Some(position) = pages.iter().position(|page| page.id == chosen.page) else {
                return Err(Error::invalid(
                    "docs_terms",
                    format!(
                        "the glossary page {} is not a selected page (pages.json)",
                        chosen.page
                    ),
                ));
            };
            // The glossary file's ceiling is the Markdown source ceiling (1/32 of the products).
            let bytes = ceilings.capture(
                &limits,
                &format!("documentation glossary {}", chosen.source),
                |c| c.markdown,
                |maximum| source_root.capture(&chosen.source, maximum),
            )?;
            let decoded = regen_render::terms::Glossary::decode(&bytes, &limits, cancellation)
                .map_err(|mut error| {
                    error.message = format!("glossary {}: {}", chosen.source, error.message);
                    error
                })?;
            Some((chosen, position, decoded, bytes))
        }
    };
    let mut closure = Closure {
        blobs: Vec::new(),
        total: 0,
    };
    let mut components = BTreeSet::new();
    let mut assets = BTreeMap::new();
    if let Some((chosen, _, decoded, bytes)) = &glossary {
        // The term component and the glossary's browser data travel only with a glossary.
        for (name, path, media) in [
            (
                "regen-terms.css",
                "crates/regen-render/src/terms/component.css",
                "text/css",
            ),
            (
                "regen-terms.js",
                "crates/regen-render/src/terms/component.js",
                "application/javascript",
            ),
        ] {
            closure.add(
                name,
                ResourceKind::Asset,
                media,
                if project.is_some() {
                    if name.ends_with(".js") {
                        regen_render::terms::COMPONENT_JS
                    } else {
                        regen_render::terms::COMPONENT_CSS
                    }
                    .as_bytes()
                    .to_vec()
                } else {
                    ceilings.capture(
                        &limits,
                        &format!("documentation renderer resource {path}"),
                        |c| c.attachment,
                        |maximum| resource_root.capture(path, maximum),
                    )?
                },
                &limits,
            )?;
            assets.insert(name.to_owned(), format!("assets/{name}"));
        }
        closure.add(
            "regen-terms-data.js",
            ResourceKind::Asset,
            "application/javascript",
            decoded.data_script()?.into_bytes(),
            &limits,
        )?;
        assets.insert(
            "regen-terms-data.js".to_owned(),
            "assets/regen-terms-data.js".to_owned(),
        );
        // The exact glossary, beside the other retained sources.
        let original = format!("original/{}", chosen.source);
        closure.add(
            &original,
            ResourceKind::Asset,
            media(&chosen.source),
            bytes.clone(),
            &limits,
        )?;
        let suffix = if media(&chosen.source) == "text/plain" {
            ".txt"
        } else {
            ""
        };
        assets.insert(original, format!("assets/source/{}{suffix}", chosen.source));
    }
    let has_skills = pages.iter().any(|page| is_skill_source(&page.source));
    let mut library = if let Some(project) = &project {
        crate::components::Plan::guide(
            project.args,
            &settings.use_components,
            has_skills,
            &limits,
            project.level.recording.is_some(),
        )?
    } else {
        crate::components::Plan::default()
    };
    library.derive_guide(
        settings.minify.unwrap_or_default(),
        settings.asset_addresses.unwrap_or_default(),
        &limits,
    )?;
    let page_template = library.shell.as_deref().unwrap_or("page.html");
    for (name, bytes) in std::mem::take(&mut library.templates) {
        closure.add(&name, ResourceKind::Template, "text/x-tera", bytes, &limits)?;
    }
    for asset in library.entries {
        let bytes = library
            .assets
            .remove(&asset.resource)
            .ok_or_else(|| Error::missing("guide library asset"))?;
        let media = crate::site_cli::enabled::asset_media(&asset.destination);
        closure.add(&asset.resource, ResourceKind::Asset, media, bytes, &limits)?;
        assets.insert(asset.resource, asset.destination);
    }
    // Discovery establishes the source set only. The built-in project shell
    // has no guide search field; the reference reader owns the index.
    let mut search = ((project.is_none() || library.shell.is_some()) && !capture_only)
        .then(|| search::Index::new(&limits));
    let GuideShell {
        sources: mut shell_sources,
        font_license,
        skill_template,
    } = if let Some(project) = &project {
        if library.shell.is_none() {
            closure.add(
                "guide.css",
                ResourceKind::Asset,
                "text/css",
                site::GUIDE_CSS.to_vec(),
                &limits,
            )?;
            assets.insert("guide.css".into(), "assets/guide.css".into());
        }
        let text = std::str::from_utf8(project.text)
            .map_err(|_| Error::invalid("guide_agent", "text edition is not UTF-8"))?;
        let data =
            json!({"title":"Agent text", "description":"Plain-text edition", "data":{"text":text}});
        closure.add(
            "agent.json",
            ResourceKind::Data,
            "application/json",
            encode_within(&data, ceilings.normalized)?,
            &limits,
        )?;
        closure.add(
            "agent.txt",
            ResourceKind::Template,
            "text/x-tera",
            if settings.missing_links == MissingLinks::Placeholder {
                b"{% if shared.incomplete is defined and shared.incomplete %}Incomplete guide: local files are missing.\n\n{% endif %}{{ page.data.text }}".to_vec()
            } else {
                b"{{ page.data.text }}".to_vec()
            },
            &limits,
        )?;
        if let Some(name) = &library.shell {
            GuideShell {
                sources: std::iter::once(name.clone())
                    .chain(library.skill_template.clone())
                    .collect(),
                font_license: None,
                skill_template: library.skill_template,
            }
        } else {
            closure.add(
                "page.html",
                ResourceKind::Template,
                "text/x-tera",
                site::GUIDE_TEMPLATE.to_vec(),
                &limits,
            )?;
            GuideShell {
                sources: vec![
                    "regen-render:site/guide.html".into(),
                    "regen-render:site/guide.css".into(),
                ],
                font_license: None,
                skill_template: None,
            }
        }
    } else {
        reference_shell(
            &mut closure,
            &mut assets,
            &resource_root,
            &limits,
            ReferenceShellOptions {
                glossary: glossary.is_some(),
                font_base,
                regen_brand,
                has_skills,
            },
        )?
    };
    closure.add(
        "language.json",
        ResourceKind::Data,
        "application/json",
        encode(&json!({}))?,
        &limits,
    )?;
    let capture_markdown = |source: &str| {
        let bytes = ceilings.capture(
            &limits,
            &format!("documentation Markdown {source}"),
            |c| c.markdown,
            |maximum| source_root.capture(source, maximum),
        )?;
        String::from_utf8(bytes).map_err(|error| Error::invalid("docs_utf8", error.to_string()))
    };
    // A placeholder build renders the entry last. The map needs its reading
    // table before then, from the same capture that will produce the entry.
    let mut readme = (regen_brand && pages.iter().any(|page| page.source == "README.md"))
        .then(|| capture_markdown("README.md"))
        .transpose()?;
    let outcomes = readme.as_deref().map(reading_outcomes);
    let mut landing_matrix = String::new();
    let mut records = Vec::new();
    let mut routes = vec![Value::Null; pages.len()];
    let mut showcases = BTreeMap::new();
    let mut annotations = Vec::new();
    let mut diagnostics = Vec::new();
    check_groups(&settings.groups, &pages)?;
    let mut groups = settings.groups.clone();
    let diagram_palette = if regen_brand {
        let reference;
        let sources = if let Some(p) = &project {
            &p.args.sources
        } else {
            let config = reference_project(&resource_root, &limits)?;
            reference = serde_json::from_value(
                config
                    .get("resources")
                    .ok_or_else(|| Error::missing("guide resources"))?
                    .clone(),
            )
            .map_err(|e| Error::invalid("docs_resources", e.to_string()))?;
            &reference
        };
        if groups.is_empty() {
            let path = sources
                .get("navigation")
                .ok_or_else(|| Error::missing("navigation"))?;
            let bytes = resource_root.capture(path, limits.control_bytes)?;
            groups = serde_json::from_slice(&bytes)
                .map_err(|e| Error::invalid("docs_groups", e.to_string()))?;
            // A live preview can select a subset of the reference guide.
            if project.is_some() {
                check_groups(&groups, &pages)?;
            }
            shell_sources.push(path.clone());
        }
        let path = sources
            .get("palette")
            .ok_or_else(|| Error::missing("palette"))?;
        let bytes = resource_root.capture(path, limits.control_bytes)?;
        shell_sources.push(path.to_owned());
        Some(
            serde_json::from_slice(&bytes)
                .map_err(|error| Error::invalid("docs_palette", error.to_string()))?,
        )
    } else {
        None
    };
    // The entry can announce gaps on later pages without parsing any page twice.
    let entry_last =
        |page: &Page| settings.missing_links == MissingLinks::Placeholder && page.slug.is_empty();
    let (identifiers, mut pending) =
        ids::Index::prepare(&settings.includes, &pages, &source_root, &limits)?;
    let mut incomplete = false;
    let authored = pages.iter().enumerate();
    for (index, page) in authored
        .clone()
        .filter(|(_, p)| !entry_last(p))
        .chain(authored.filter(|(_, p)| entry_last(p)))
    {
        let original = if regen_brand && page.source == "README.md" {
            readme.take().ok_or_else(|| Error::missing("README.md"))?
        } else {
            capture_markdown(&page.source)?
        };
        let text = original.as_str();
        let links = identifiers.links(page, ceilings.normalized)?;
        let mut adapter = Adapter {
            identifiers: links.as_ref(),
            pending: &mut pending,
            regen_brand,
            missing_links: settings.missing_links,
            root: &source_root,
            inputs: &inputs,
            path: &source_path,
            pages: &pages,
            routing: routing.as_ref(),
            closure: &mut closure,
            assets: &mut assets,
            showcases: &mut showcases,
            rewrites: Vec::new(),
            diagram_palette: diagram_palette.as_ref(),
            includes: &settings.includes,
            excluded_components: &settings.excluded_components,
            included: Vec::new(),
            components: BTreeSet::new(),
            embeds: Default::default(),
            layout: !matches!(pass, Pass::Discover { layout: false }),
            limits: &limits,
        };
        // Terms: the entries that apply on this page (contexts match its path
        // relative to the glossary file's directory), and its way to the glossary page.
        let mut terms_page = glossary
            .as_ref()
            .map(|(chosen, _, decoded, _)| decoded.page(&relative(&chosen.source, &page.source)));
        if let (Some(terms), Some(ids)) = (&mut terms_page, &links) {
            terms.set_identifiers(ids);
        }
        let glossary_href = glossary.as_ref().map(|(_, position, _, _)| {
            let target = route(&pages[*position]);
            if target == route(page) {
                String::new()
            } else {
                relative(&route(page), &target)
            }
        });
        let context =
            terms_page
                .as_ref()
                .zip(glossary_href.as_deref())
                .map(|(terms_page, href)| TermContext {
                    page: terms_page,
                    links: regen_render::terms::Links { glossary: href },
                    own: None,
                    body: false,
                });
        let mut term_record = regen_render::terms::Record::default();
        let MarkdownPage {
            skill,
            mut body,
            mut contents,
            stations,
        } = adapter
            .markdown_with(
                page,
                text,
                context.as_ref(),
                &mut term_record,
                trace.as_mut(),
                (regen_brand && page.id == "convert").then_some(&mut landing_matrix),
            )
            .map_err(|mut error| {
                error.message =
                    format!("documentation Markdown {}: {}", page.source, error.message);
                error
            })?;
        let description = if let Some(description) = page
            .description
            .as_ref()
            .or_else(|| skill.as_ref()?.description.as_ref())
        {
            description.clone()
        } else if regen_brand {
            page_description(text, &page.title, skill.is_some(), limits.units)?
        } else {
            format!(
                "{}: {}",
                settings.title.as_deref().unwrap_or("Source documentation"),
                page.title
            )
        };
        let mut glossary_data = Value::Null;
        if let (Some((chosen, position, decoded, bytes)), Some(context), Some(terms_page)) =
            (&glossary, &context, &terms_page)
        {
            if pages[*position].id == page.id {
                // The glossary page: the authored introduction, then the entries.
                // Bodies and sources resolve beside the glossary file, on this route.
                let beside = Page {
                    order: None,
                    description: None,
                    features: Vec::new(),
                    assurance: Vec::new(),
                    source: chosen.source.clone(),
                    title: page.title.clone(),
                    slug: page.slug.clone(),
                    id: page.id.clone(),
                };
                let mut bodies = BTreeMap::new();
                let mut sources = BTreeMap::new();
                for entry in decoded.entries() {
                    let named = |mut error: Error| {
                        error.message = format!(
                            "glossary {} entry {}: {}",
                            chosen.source, entry.id, error.message
                        );
                        error
                    };
                    if let Some(markdown) = &entry.body {
                        let own = TermContext {
                            own: Some(entry.id.as_str()),
                            body: true,
                            ..*context
                        };
                        let rendered = adapter
                            .markdown_with(
                                &beside,
                                markdown,
                                Some(&own),
                                &mut term_record,
                                None,
                                None,
                            )
                            .map_err(named)?;
                        bodies.insert(entry.id.clone(), rendered.body);
                    }
                    if let Some(source) = &entry.source {
                        let href = adapter
                            .link(&beside, &source.href, false)
                            .map_err(named)?
                            .ok_or_else(|| {
                                named(Error::invalid(
                                    "docs_terms",
                                    format!("source {} is outside the selected roots", source.href),
                                ))
                            })?;
                        sources.insert(entry.id.clone(), href);
                    }
                }
                let mut body_of = |entry: &regen_render::terms::Entry, _: &str| -> Result<String> {
                    Ok(bodies.get(&entry.id).cloned().unwrap_or_default())
                };
                let mut source_of = |entry: &regen_render::terms::Entry,
                                     _: &regen_render::terms::Source|
                 -> Result<String> {
                    Ok(sources.get(&entry.id).cloned().unwrap_or_default())
                };
                let rendered = decoded
                    .render_page(
                        terms_page,
                        regen_render::terms::PageParts {
                            body: &mut body_of,
                            source: &mut source_of,
                        },
                    )
                    .map_err(|mut error| {
                        error.message = format!("glossary {}: {}", chosen.source, error.message);
                        error
                    })?;
                if let Some(taken) = contents
                    .iter()
                    .filter_map(|heading| heading["id"].as_str())
                    .find(|id| rendered.anchors.contains(*id))
                {
                    return Err(Error::invalid(
                        "docs_terms",
                        format!(
                            "the glossary page {} has a heading with the anchor {taken}, which a glossary entry or domain also names; drop the authored entry or rename the heading",
                            page.source
                        ),
                    ));
                }
                body.push_str(&rendered.html);
                term_record.add(&rendered.record);
                contents.extend(rendered.headings.iter().map(
                    |heading| json!({"title":heading.title,"id":heading.id,"level":2,"generated":true}),
                ));
                glossary_data = json!({"source":chosen.source,"sha256":sha256(bytes),"bytes":bytes.len(),
                    "source_url":relative(&route(page),&format!("assets/source/{}{}",chosen.source,if media(&chosen.source)=="text/plain" {".txt"} else {""}))});
            }
            for ((text, ids), count) in &term_record.ambiguous {
                diagnostics.push(json!({"kind":"ambiguous_form","page":page.source,"text":text,"entries":ids,"occurrences":count}));
            }
            annotations.push(json!({"page":page.source,"terms":term_record.terms,"references":term_record.references,
                "protected":term_record.protected,"entries":term_record.entries.len()}));
        }
        let terms_data = match (&terms_page, &glossary_href) {
            (Some(terms_page), Some(href)) => {
                json!({"glossary":href,"exclude":terms_page.excluded().join(" "),"glossary_page":glossary_data})
            }
            _ => Value::Null,
        };
        components.extend(adapter.components);
        let rewrites = adapter.rewrites;
        let mut prefix = 0;
        if settings.missing_links == MissingLinks::Placeholder {
            let affected = rewrites
                .iter()
                .any(|r| r["relation"] == "missing_local_target");
            incomplete |= affected;
            if affected || (page.slug.is_empty() && incomplete) {
                let notice = "<p><strong>Incomplete guide:</strong> Local files are missing.</p>\n";
                body.insert_str(0, notice);
                prefix = notice.len();
            }
        }
        let included = adapter.included;
        let original_name = format!("original/{}", page.source);
        let original_destination = format!("assets/source/{}.txt", page.source);
        let source_sha256 = sha256(original.as_bytes());
        let source_bytes = original.len();
        let source_id = closure.add(
            &original_name,
            ResourceKind::Asset,
            "text/plain",
            original.into_bytes(),
            &limits,
        )?;
        assets.insert(original_name, original_destination.clone());
        let mut opening = None;
        let full_length = body.len();
        let mut body = body.as_str();
        if page.id == "map" && outcomes.as_ref().is_some_and(|table| !table.is_empty()) {
            let stations = stations.ok_or_else(|| {
                Error::invalid(
                    "docs_map",
                    "Map: bracket the station lists with one '## Guide stations' and one '## Before you start', in that order.",
                )
            })?;
            // Preserve both article slices around the generated task map.
            let (before, _) = body.split_at(prefix + stations.start);
            let (_, after) = body.split_at(prefix + stations.end);
            opening = Some(before);
            body = after;
        }
        if let Some(index) = &mut search {
            // Search exactly the article slices the shell inserts, not the
            // Markdown lists replaced by the interactive navigation map.
            index.add(page, opening, body, &limits, cancellation)?;
        }
        let planned_route = route(page);
        let mut normalized = json!({"title":page.title,"description":description,
            "data":{"features":page.features,"assurance":page.assurance,"body":body,"map_opening":opening,"contents":contents,"source":page.source,"source_url":relative(&planned_route,&original_destination),
                "source_sha256":source_sha256,"source_bytes":source_bytes,"source_artifact":source_id,
                "planned_route":planned_route,"normalized_resource":format!("pages/{}.json",page.id)}});
        let data = normalized
            .get_mut("data")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| Error::missing("normalized page data"))?;
        if page.id == "map" && !regen_brand && !groups.is_empty() {
            let descriptions: BTreeMap<_, _> = pages
                .iter()
                .filter_map(|item| {
                    item.description
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(|text| (item.id.as_str(), text))
                })
                .collect();
            data.insert("map_descriptions".into(), json!(descriptions));
        }
        let template = if let Some(skill) = skill {
            data.insert("skill".into(), json!(skill));
            skill_template.as_deref().unwrap_or(page_template)
        } else {
            page_template
        };
        if !terms_data.is_null() {
            data.insert("terms".into(), terms_data);
        }
        let normalized = encode_within(&normalized, ceilings.normalized).map_err(|error| {
            if error.disposition != regen_core::contracts::Disposition::LimitExceeded {
                return error;
            }
            ceilings.refusal(
                &limits,
                &format!("normalized documentation page {} as JSON", page.source),
                None,
                |c| c.normalized,
            )
        })?;
        let name = format!("pages/{}.json", page.id);
        let normalized_id = closure.add(
            &name,
            ResourceKind::Data,
            "application/json",
            normalized,
            &limits,
        )?;
        let mut record = json!({"source":page.source,"original_artifact_id":source_id,"normalized_artifact_id":normalized_id,
            "relation":"documentation_markdown_to_html","field_mapping":"unknown_on_original; native origins stay on normalized JSON",
            "heading_ranges":contents,"rewrites":rewrites});
        if !included.is_empty() {
            record["includes"] = json!(included);
        }
        if glossary.is_some() {
            record["terms"] = term_record.to_value();
        }
        records.push(record);
        if let Some(guide) = &mut trace {
            guide.page(
                planned_route,
                source_id,
                normalized_id,
                prefix,
                full_length - body.len(),
            )?;
        }
        let mut route = json!({"translation_id":page.id,"language":"en","slug":page.slug,"template":template,"data":name});
        if let Some(order) = page.order
            && let Some(row) = route.as_object_mut()
        {
            row.insert("order".into(), json!(order));
        }
        *routes
            .get_mut(index)
            .ok_or_else(|| Error::missing("guide route"))? = route;
    }
    if let Some(name) = pending.keys().next() {
        return Err(Error::invalid(
            "docs_identifier",
            format!("embed regen-include {name} on its declared definition page"),
        ));
    }
    // ReGen opts into stations by explicitly selecting its map chapter.
    let enable_route_map = regen_brand && pages.iter().any(|page| page.id == "map");
    let mut shared = json!({"enable_route_map":enable_route_map,"public_url":settings.public_url,"regen_brand":regen_brand,"reading_outcomes":outcomes,"groups":groups,"font_license":font_license,"crates":pages.iter().filter(|p|p.id.starts_with("crate-")).map(|p|&p.id).collect::<Vec<_>>()});
    if !regen_brand {
        let notices = footer_notices(
            project.as_ref().map(|_| &library.head),
            page_template,
            &closure,
            &assets,
            font_license.as_deref(),
        )?;
        let mut links = Vec::new();
        for notice in notices {
            if pages
                .iter()
                .any(|page| page.id == notice.id || page.slug == notice.slug)
            {
                return Err(Error::invalid(
                    "docs_pages",
                    format!(
                        "guide page conflicts with footer notice {} at {}",
                        notice.id, notice.slug
                    ),
                ));
            }
            records.push(notice.normalize(
                &mut closure,
                &assets,
                font_license.as_deref(),
                &limits,
                ceilings,
                trace.as_mut(),
            )?);
            routes.push(
                json!({"translation_id":notice.id,"language":"en","slug":notice.slug,
                "template":page_template,"data":format!("pages/{}.json", notice.id)}),
            );
            links.push(json!({"id":notice.id,"title":notice.title,"source":notice.source}));
        }
        if let Some(shared) = shared.as_object_mut() {
            shared.insert("footer_notices".into(), Value::Array(links));
        }
    }
    if incomplete && let Some(shared) = shared.as_object_mut() {
        shared.insert("incomplete".into(), Value::Bool(true));
    }
    let report = if settings.missing_links == MissingLinks::Placeholder {
        let warnings: Vec<_> = records
            .iter()
            .filter_map(|r| r["rewrites"].as_array())
            .flatten()
            .filter(|r| r["relation"] == "missing_local_target")
            .cloned()
            .collect();
        let targets = warnings
            .iter()
            .map(|r| (r["target_root"].as_str(), r["target_source"].as_str()))
            .collect::<BTreeSet<_>>()
            .len();
        Some(GuideReport {
            missing_links: settings.missing_links,
            unresolved_targets: targets,
            unresolved_references: warnings.len(),
            warnings,
        })
    } else {
        None
    };
    if let Some((_, position, _, _)) = &glossary {
        shared["terms"] = json!({"glossary":route(&pages[*position])});
    }
    closure.add(
        "shared.json",
        ResourceKind::Data,
        "application/json",
        encode(&shared)?,
        &limits,
    )?;
    if let Some(search) = search {
        let data = search.finish()?;
        let name = "regen-search-data.js";
        let destination = format!("assets/regen-search-{}.js", sha256(&data));
        closure.add(
            name,
            ResourceKind::Asset,
            "application/javascript",
            data,
            &limits,
        )?;
        assets.insert(name.into(), destination);
        let name = "regen-search.js";
        closure.add(
            name,
            ResourceKind::Asset,
            "application/javascript",
            include_bytes!("documentation_search.js").to_vec(),
            &limits,
        )?;
        shell_sources.push("regen-cli:documentation_search.js".into());
        assets.insert(name.into(), format!("assets/{name}"));
    }
    if components.contains("matrix") {
        for (ext, media, embedded) in [
            (
                "css",
                "text/css",
                include_bytes!("documentation_matrix.css").as_slice(),
            ),
            (
                "js",
                "application/javascript",
                include_bytes!("documentation_matrix.js").as_slice(),
            ),
        ] {
            let name = format!("regen-matrix.{ext}");
            let source = format!("documentation_matrix.{ext}");
            let bytes = if project.is_some() {
                shell_sources.push(format!("regen-cli:{source}"));
                embedded.to_vec()
            } else {
                let path = format!("crates/regen-cli/src/{source}");
                let bytes = ceilings.capture(
                    &limits,
                    &format!("documentation renderer resource {path}"),
                    |c| c.attachment,
                    |maximum| resource_root.capture(&path, maximum),
                )?;
                shell_sources.push(path);
                bytes
            };
            closure.add(&name, ResourceKind::Asset, media, bytes, &limits)?;
            assets.insert(name.clone(), format!("assets/{name}"));
        }
    }
    if project.is_some() {
        routes.push(json!({"translation_id":"agent-text", "language":"en", "slug":"agents", "file":"all.txt", "template":"agent.txt", "data":"agent.json"}));
    }
    {
        let has = |kind: &str| project.is_none() || components.contains(kind);
        for (selected, stem, css, js) in [
            (
                has("diagram") || has("exploration"),
                "viewport",
                regen_render::viewport::COMPONENT_CSS,
                regen_render::viewport::COMPONENT_JS,
            ),
            (
                has("diagram"),
                "diagram",
                regen_render::diagram::COMPONENT_CSS,
                regen_render::diagram::COMPONENT_JS,
            ),
            (
                has("exploration"),
                "exploration",
                regen_render::exploration::COMPONENT_CSS,
                regen_render::exploration::COMPONENT_JS,
            ),
            (
                has("showcase"),
                "showcase",
                regen_render::showcase::COMPONENT_CSS,
                regen_render::showcase::COMPONENT_JS,
            ),
            (
                has("showcase"),
                "explorer",
                regen_render::explorer::COMPONENT_CSS,
                regen_render::explorer::COMPONENT_JS,
            ),
        ] {
            if selected {
                for (ext, media, text) in [
                    ("css", "text/css", css),
                    ("js", "application/javascript", js),
                ] {
                    let name = format!("regen-{stem}.{ext}");
                    closure.add(
                        &name,
                        ResourceKind::Asset,
                        media,
                        text.as_bytes().to_vec(),
                        &limits,
                    )?;
                    assets.insert(name.clone(), format!("assets/{name}"));
                }
            }
        }
    }
    let landing_template = if project.is_none()
        && regen_brand
        && showcases.contains_key(documentation_showcase::DEPLOYMENT.name)
    {
        if capture_only && evidence == Records::Complete {
            for path in dev::SHOWCASE_CODE {
                if source_root.checked_path(path)?.try_exists().map_err(io)? {
                    source_root.capture(path, ceilings.attachment)?;
                } else {
                    source_root.remember_absent(path)?;
                }
            }
        }
        let bytes = closure
            .blobs
            .iter()
            .find(|b| b.name == "landing.html")
            .ok_or_else(|| Error::missing("landing template"))?
            .bytes
            .clone();
        Some(bytes)
    } else {
        None
    };
    closure.add(
        "documentation-capacity.json",
        ResourceKind::Asset,
        "application/json",
        encode(&json!({"format":"regen.documentation-capacity/1","limits":limits}))?,
        &limits,
    )?;
    let guide_url = settings.public_url.as_ref().map(|base| {
        if project.is_some() && !regen_brand {
            base.clone()
        } else {
            format!("{base}guide/")
        }
    });
    let mut config = json!({"format":"regen.site-config/1","site_id":"regen-documentation","site":{"title":site_title,"base_url":guide_url.as_deref().unwrap_or("https://example.invalid/regen-documentation/"),"default_language":"en"},
        "languages":[{"code":"en","name":"English","direction":"ltr","data":"language.json"}],"pages":routes,"shared":"shared.json",
        "assets":assets.iter().map(|(resource,destination)|json!({"resource":resource,"destination":destination})).collect::<Vec<_>>(),
        "mode":"offline","adapted_origins":[],"trusted_safe_inputs":[]});
    if let Some(minify) = settings.minify
        && let Some(row) = config.as_object_mut()
    {
        row.insert("minify".into(), json!({"html":minify.html}));
    }
    if !library.head.libraries.is_empty()
        && let Some(row) = config.as_object_mut()
    {
        row.insert("library_context".into(), json!(library.head));
    }
    if let Some(routing) = &routing {
        // The explicit parent assembly owns cross-component navigation closure.
        // Local resources remain inventory-bound; this is not an offline packet.
        config["mode"] = json!("deployed");
        config["serving_base_url"] =
            json!(format!("https://example.invalid/{}/", routing.guide_prefix));
    }
    let config_id = "documentation-configuration";
    let trusted: Vec<_> = std::iter::once(config_id)
        .chain(
            closure
                .blobs
                .iter()
                .filter(|b| {
                    matches!(
                        b.kind,
                        ResourceKind::Template | ResourceKind::Data | ResourceKind::GeneratedData
                    )
                })
                .map(|b| b.artifact.id()),
        )
        .collect();
    config["trusted_safe_inputs"] = json!(trusted);
    let config_bytes = encode(&config)?;
    if config_bytes.len() as u64 > limits.control_bytes {
        return Err(Error::limit("documentation site configuration"));
    }
    let config_artifact = ArtifactStorage::capture(
        config_id,
        "configuration",
        "application/json",
        BindingStorage::new(site::CONFIG_ID, "1.0.0", sha256(site::CONFIG_SCHEMA))?,
        &config_bytes,
    )?;
    if capture_only {
        return Ok((None, report));
    }
    if cancellation.is_cancelled() {
        return Err(Error::new(
            regen_core::contracts::Disposition::Cancelled,
            "docs_cancelled",
            "cancelled",
        ));
    }
    let stage = HostRoot::authorize(&stage_path)?;
    let config = site::Config::decode(&config_bytes, &limits, cancellation)?;
    let resources = closure.resources();
    let planned = if project.is_some() {
        site::plan_outputs(&config, &resources, &limits)?
    } else {
        site::plan_outputs_with(&config, &resources, selection)?
    };
    let mut members = Vec::new();
    let declared = documentation_memo::Declared {
        config: &config_bytes,
        blobs: &closure.blobs,
        generation: selection,
        records: evidence,
        regen_brand,
        pages: &page_bytes,
        font_base,
        // Computed only for a selected memo; a build without one never reads it.
        landing: landing_template
            .as_ref()
            .filter(|_| memo.directory.is_some())
            .map(|_| -> Result<_> {
                Ok((
                    documentation_landing::assembly_links(&stage_path)?
                        .into_iter()
                        .map(|(path, _)| path)
                        .collect(),
                    encode(
                        &showcases[documentation_showcase::DEPLOYMENT.name]
                            .presentation("index.html", documentation_landing::ASSETS)?,
                    )?,
                ))
            })
            .transpose()?,
    };
    let (guide_products, landing) = memo.render(&declared, &limits, cancellation, || {
        if let Some(project) = &project {
            let delivery = site::render_with(
                Resource {
                    name: "site.json",
                    kind: ResourceKind::Data,
                    artifact: &config_artifact,
                    bytes: &config_bytes,
                },
                &resources,
                &site::Generation::site(&limits, project.level.name == "complete"),
                cancellation,
            )?;
            members = delivery.members;
            return Ok((delivery.products, None));
        }
        let configuration = Resource {
            name: "site.json",
            kind: ResourceKind::Data,
            artifact: &config_artifact,
            bytes: &config_bytes,
        };
        // Without records the guide is rendered as a site build renders it: the
        // same checks, no index, page reports, maps or offline packet.
        let products = match evidence {
            Records::Complete => {
                let inspection = site::inspect(configuration, &resources, selection, cancellation)?;
                if let (Pass::Live(catalog), Some(guide)) = (pass, trace) {
                    *catalog =
                        Some(guide.bind(inspection.report, &inspection.products, cancellation));
                }
                inspection.products
            }
            Records::None => {
                site::render_with(configuration, &resources, selection, cancellation)?.products
            }
        };
        let landing = landing_template
            .as_ref()
            .map(|template| {
                documentation_landing::render(
                    template,
                    &showcases[documentation_showcase::DEPLOYMENT.name],
                    &landing_matrix,
                    &pages,
                    &products,
                    evidence,
                    &stage_path,
                    settings.public_url.as_deref(),
                    selection,
                    live,
                    cancellation,
                )
            })
            .transpose()?;
        Ok((
            products,
            landing.map(|landing| (landing.products, landing.inputs)),
        ))
    })?;
    if planned.len() != guide_products.len() {
        return Err(Error::invalid(
            "docs_inventory",
            "native planned/actual count mismatch",
        ));
    }
    let declarations: Vec<_> = planned.iter().map(|p| {
        DeclarationStorage::from_json(&encode(&json!({"id":p.id,"role":p.id,"media_type":p.media_type,
            "profile":p.profile,"kind":if p.report {"report"} else {"primary_required"},"maximum_bytes":limits.stream_bytes}))?)
    }).collect::<Result<_>>()?;
    let destinations: Vec<_> = planned
        .iter()
        .map(|p| (p.id.clone(), p.destination.clone()))
        .collect();
    // Use the existing file-backed sink and installer, not a second install path.
    let destination = project
        .as_ref()
        .map(|p| p.args.get("--output"))
        .transpose()?
        .unwrap_or("guide");
    if project.is_some() {
        let captured = captures.sources()?;
        if captured.bindings.iter().any(|b| {
            b.path
                .split('/')
                .next()
                .is_some_and(|p| p.eq_ignore_ascii_case(".regen"))
        }) {
            return Err(Error::invalid(
                "guide_resource",
                "private .regen state is not a guide resource",
            ));
        }
        super::simple::protect_sources(
            Some(&stage_path),
            destination,
            captured.bindings.iter().map(|binding| &binding.path),
        )?;
    }
    let store = stage.payload_store("native-spool", &limits)?;
    let mut sink = StagingSink::with_store(&declarations, &limits, store)?;
    for product in &guide_products {
        let plan = planned
            .iter()
            .find(|p| p.destination == product.destination)
            .ok_or_else(|| Error::missing("planned documentation product"))?;
        if product.artifact.id() != plan.id
            || product.artifact.profile() != &plan.profile
            || product.artifact.media_type() != plan.media_type
        {
            return Err(Error::invalid(
                "docs_inventory",
                "native product binding mismatch",
            ));
        }
        product.artifact.verify(&product.bytes)?;
        let declaration = declarations
            .iter()
            .find(|d| d.id() == plan.id)
            .ok_or_else(|| Error::missing("documentation declaration"))?;
        if let Err(rejection) =
            super::project_cli::stage_output(&mut sink, declaration, product.bytes.chunks(65_536))
        {
            return Err(super::project_cli::stage_error(
                &product.destination,
                rejection,
                sink.finish("regen-documentation").err(),
            ));
        }
    }
    let generation = sink.finish("regen-documentation")?;
    if cancellation.is_cancelled() {
        return Err(Error::new(
            regen_core::contracts::Disposition::Cancelled,
            "docs_cancelled",
            "cancelled",
        ));
    }
    if let Some(mut project) = project {
        let level = project.level;
        let binding = project.project;
        let step_inputs = &project.args.rendering.staged.inputs;
        let base = project
            .args
            .values
            .get("--capacity")
            .map_or(Ok(site::SiteCapacity::DOCUMENTATION), |c| {
                site::SiteCapacity::from_name(c)
            })?;
        project.install(&stage, (&generation, &destinations), &config, &guide_products, &limits, |recording, token, dir| {
            let adapter = if matches!(recording,regen_core::evidence::Recording::Complete(_)) {
                json!({"format":ADAPTER,"configuration":config_artifact,"pages":records,"resources":resources.iter().map(|r|json!({"name":r.name,"artifact":r.artifact})).collect::<Vec<_>>(),"guide":report})
            } else { Value::Null };
            let mut inputs=captures.file_bindings()?;
            inputs.extend(step_inputs.iter().map(|(path,(size,digest))|(format!("step-input/{path}"),*size,digest.clone())));
            inputs.extend(library.bindings.into_iter().map(|(key,(size,digest))|(key,size,digest)));
            super::site_cli::enabled::delivery::guide::GuideRecord {base,level, project:binding, output:destination, inputs, products:&guide_products, members:&members, resources:&resources, configuration:&config_bytes, adapter:&adapter}.stage(dir,recording,token,&limits)
        })?;
        return Ok((None, report));
    }
    let installation = stage
        .install(&generation, &destinations, destination, &limits)
        .map_err(|error| Error::invalid("docs_installation", error.to_string()))?;
    if installation.outcome != InstallOutcome::New
        || !installation.synchronized
        || installation.cleanup_pending
        || installation.error.is_some()
    {
        return Err(Error::invalid(
            "docs_installation",
            format!(
                "installation requires explicit recovery: {}",
                serde_json::to_string(&installation)
                    .map_err(|e| Error::invalid("docs_report", e.to_string()))?
            ),
        ));
    }
    let completion = stage
        .recover_shared(
            destination,
            RecoveryAction::Cleanup,
            &limits,
            generation.custody(),
        )
        .map_err(|error| Error::invalid("docs_installation", error.to_string()))?;
    if completion.outcome != InstallOutcome::New
        || !completion.synchronized
        || completion.cleanup_pending
        || completion.error.is_some()
    {
        return Err(Error::invalid(
            "docs_installation",
            "native completion requires explicit recovery",
        ));
    }
    // The guide's own records and exact native inputs, only when requested.
    let mut retained_paths = BTreeMap::new();
    if evidence == Records::Complete {
        write_new(&stage_path.join("native-inputs/site.json"), &config_bytes)?;
        for blob in &closure.blobs {
            if matches!(
                blob.kind,
                ResourceKind::GeneratedData | ResourceKind::Data | ResourceKind::Template
            ) {
                let path = if matches!(blob.kind, ResourceKind::Template) {
                    format!("native-inputs/{}.txt", blob.name)
                } else {
                    format!("native-inputs/{}", blob.name)
                };
                write_new(&stage_path.join(&path), &blob.bytes)?;
                retained_paths.insert(blob.name.as_str(), path);
            }
        }
        let mut build_record = json!({"format":ADAPTER,"implementation":{"source":"crates/regen-cli/src/documentation.rs","sha256":sha256(include_bytes!("documentation.rs"))},
            "markdown":{"parser":"pulldown-cmark 0.13.6","extensions":["tables","strikethrough","tasklists","math"],"raw_html":"comments omitted; balanced attribute-free details with plain summaries admitted; other raw HTML escaped",
                "task_lists":"disabled checkbox named by its item text, else by its state",
                "tables":"scroll region named by the nearest preceding heading, else by ordinal; unique per page",
                "attachments":"svg, png, jpg, jpeg, gif, webp, webm, mp4, vtt, json and pdf keep name and media type; other regular files are retained as .txt source text",
                "generic_commonmark_qualification":"not_claimed"},
            "source_retention":"exact original bytes in native guide assets; any source archive belongs to the outer assembly scope","native_field_mapping":"normalized JSON only; adapted_origins empty",
            "source_routing":routing_record,
            "resource_roots":{"originals":if routing.is_some() {"explicit SOURCE_ROOT and registered companion roots"} else {"explicit SOURCE_ROOT"},"renderer_shell":if args.len()>=4 {"explicit RENDERER_RESOURCE_ROOT"} else {"SOURCE_ROOT"}},
            "renderer_shell_sources":shell_sources,"subject_brand":if regen_brand {"ReGen"} else {"source-neutral"},
            "resources":closure.blobs.iter().map(|b|json!({"name":b.name,"artifact":b.artifact,"retained_path":retained_paths.get(b.name.as_str())})).collect::<Vec<_>>(),"configuration":config_artifact,"configuration_path":"native-inputs/site.json","pages":records,
            "installation_initial":installation,"installation_completion":completion,"generation":selection.record(),"qualification":"not_claimed"});
        if report.is_some()
            || settings.title.is_some()
            || settings.public_url.is_some()
            || !settings.includes.is_empty()
        {
            // The prepared guide settings: the title and every declared include.
            build_record["settings"] = json!(settings);
        }
        if let Some((chosen, position, decoded, _)) = &glossary {
            // The glossary: its identity and counts, the page it fills, what annotation
            // did on each page and every form it left unmarked rather than guess.
            let mut record = decoded.summary();
            record["selection"] = json!(chosen);
            record["page"] = json!({"id":pages[*position].id,"source":pages[*position].source,"route":route(&pages[*position])});
            record["data"] = json!({"resource":"regen-terms-data.js","destination":"assets/regen-terms-data.js","format":regen_render::terms::DATA_FORMAT});
            record["matching"] = json!(
                "leftmost, then longest; whole words; abbreviations and case-exact entries as written, other forms by per-character Unicode lowercase; never inside code, links, headings, image text or table heads"
            );
            record["annotations"] = json!(annotations);
            record["diagnostics"] = json!(diagnostics);
            build_record["glossary"] = record;
        }
        write_new(&stage_path.join("adapter.json"), &encode(&build_record)?)?;
    }
    drop(generation);
    // PayloadStore owns and removes its exact spool files and empty directory.
    let mut files = guide_products
        .iter()
        .map(|p| service::File {
            path: format!("guide/{}", p.destination),
            bytes: p.bytes.len() as u64,
            sha256: sha256(&p.bytes),
            media_type: p.artifact.media_type().into(),
        })
        .collect::<Vec<_>>();
    let kept = if evidence == Records::Complete {
        vec![
            "adapter.json".to_owned(),
            "native-inputs/site.json".to_owned(),
        ]
    } else {
        Vec::new()
    };
    for path in kept.into_iter().chain(retained_paths.values().cloned()) {
        let bytes = stage.capture(&path, limits.stream_bytes)?;
        files.push(service::File {
            media_type: if path.ends_with(".json") {
                "application/json"
            } else {
                "text/plain"
            }
            .into(),
            path,
            bytes: bytes.len() as u64,
            sha256: sha256(&bytes),
        });
    }
    let mut entrypoints = vec!["guide/index.html".to_owned()];
    if let Some((landing_products, landing_inputs)) = landing {
        for product in landing_products {
            product.artifact.verify(&product.bytes)?;
            if !regen_core::portable_path(&product.destination) {
                return Err(Error::invalid(
                    "docs_landing",
                    "landing destination is not a portable relative path",
                ));
            }
            write_new(&stage_path.join(&product.destination), &product.bytes)?;
            files.push(service::File {
                path: product.destination,
                bytes: product.bytes.len() as u64,
                sha256: sha256(&product.bytes),
                media_type: product.artifact.media_type().into(),
            });
        }
        for (path, bytes) in landing_inputs {
            if !regen_core::portable_path(&path)
                || !path.starts_with(documentation_landing::INPUT_PREFIX)
            {
                return Err(Error::invalid(
                    "docs_landing",
                    "landing input path leaves its prefix",
                ));
            }
            write_new(&stage_path.join(&path), &bytes)?;
            files.push(service::File {
                media_type: if path.ends_with(".json") {
                    "application/json"
                } else {
                    "text/plain"
                }
                .into(),
                path,
                bytes: bytes.len() as u64,
                sha256: sha256(&bytes),
            });
        }
        entrypoints.insert(0, "index.html".into());
    }
    Ok((
        Some(service::Product {
            inventory: Inventory { files, entrypoints },
            editor_catalog: None,
        }),
        report,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// The command with the guide's records, which these tests read.
    fn run(args: &[std::ffi::OsString]) -> Result<()> {
        let mut selected = vec!["--evidence".into(), "complete".into()];
        selected.extend_from_slice(args);
        super::run(&selected)
    }

    static NEXT: AtomicU64 = AtomicU64::new(0);
    pub(super) struct Directory(pub(super) PathBuf);
    impl Directory {
        pub(super) fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "regen-reference-cli-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(fs::canonicalize(path).unwrap())
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn markdown_preserves_reading_constructs_and_exact_heading_ranges() {
        let inputs = Inputs::default();
        let root = InputRoot::authorize(Path::new(env!("CARGO_MANIFEST_DIR")), &inputs).unwrap();
        let pages = vec![
            Page {
                order: None,
                description: None,
                features: Vec::new(),
                assurance: Vec::new(),
                source: "docs/a.md".into(),
                title: "A".into(),
                slug: "a".into(),
                id: "a".into(),
            },
            Page {
                order: None,
                description: None,
                features: Vec::new(),
                assurance: Vec::new(),
                source: "docs/b.md".into(),
                title: "B".into(),
                slug: "b".into(),
                id: "b".into(),
            },
        ];
        let mut closure = Closure {
            blobs: Vec::new(),
            total: 0,
        };
        let mut assets = BTreeMap::new();
        let limits = Limits::bounded();
        let mut adapter = Adapter {
            regen_brand: false,
            root: &root,
            inputs: &root,
            path: Path::new(env!("CARGO_MANIFEST_DIR")),
            pages: &pages,
            routing: None,
            closure: &mut closure,
            assets: &mut assets,
            showcases: &mut BTreeMap::new(),
            rewrites: Vec::new(),
            diagram_palette: None,
            includes: &NO_INCLUDES,
            identifiers: None,
            pending: &mut Default::default(),
            excluded_components: &[],
            missing_links: MissingLinks::Refuse,
            included: Vec::new(),
            components: BTreeSet::new(),
            embeds: Default::default(),
            layout: true,
            limits: &limits,
        };
        let source = "# One\n\n# One\n\n| Key | Value |\n| --- | --- |\n| false | 0 |\n\n```rust\nlet x = false;\n```\n\n[Next](b.md#two)\n";
        let page = pages.first().ok_or_else(|| Error::missing("test page"));
        let error = page
            .and_then(|page| adapter.markdown(page, "Use $x+\\bad$."))
            .err();
        assert!(error.is_some_and(|e| e.code == "docs_math"
            && e.offset == Some(7)
            && e.message.contains("docs/a.md bytes 4..12")));
        let (body, headings) = adapter.markdown(&pages[0], source).unwrap();
        let error = adapter
            .markdown(&pages[0], "# Guide\r\n\r\n[Next](b/index.html#two)\r\n")
            .unwrap_err();
        assert_eq!(error.code, "docs_link");
        assert!(
            error
                .message
                .contains("docs/a.md:3: unresolved link `b/index.html#two`")
        );
        assert!(error.message.contains("link to the source file"));
        for fragment in ["\n[link](missing.md)", "\n![image](missing.png)"] {
            let result = adapter.markdown_inner(
                &pages[0],
                fragment,
                None,
                &mut Default::default(),
                Some((&BTreeSet::new(), &ids::Marks::new())),
                &mut MarkdownPosition {
                    heading: 1,
                    components: 0,
                    trace: None,
                    landing_matrix: None,
                },
            );
            assert!(matches!(result, Err(error) if error.code == "docs_link"
                && error.message.contains("docs/a.md: unresolved link")));
        }
        assert!(body.contains("<table>"));
        assert!(body.contains("<pre><code class=\"language-rust\" data-syntax=\"rust\"><span class=\"tk-kw\">let</span> x <span class=\"tk-op\">=</span> <span class=\"tk-lit\">false</span>;\n</code></pre>"));
        assert!(body.contains("href=\"../b/index.html#two\""));
        assert!(body.contains("id=\"one\"") && body.contains("id=\"one-1\""));
        assert_eq!(headings[0]["source_start"], 0);
        assert_eq!(
            &source[headings[0]["source_start"].as_u64().unwrap() as usize
                ..headings[0]["source_end"].as_u64().unwrap() as usize],
            "# One\n"
        );
        assert_eq!(slug("A `token` & B — Übersicht"), "a-token--b--übersicht");
    }

    #[test]
    fn markdown_email_links_keep_one_scheme_and_leave_urls_and_paths_alone() -> Result<()> {
        let directory = Directory::new();
        let inputs = Inputs::default();
        let root = InputRoot::authorize(&directory.0, &inputs)?;
        let page = Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: "README.md".into(),
            title: "Guide".into(),
            slug: "".into(),
            id: "guide".into(),
        };
        let mut adapter = Adapter {
            regen_brand: false,
            root: &root,
            inputs: &root,
            path: &directory.0,
            pages: std::slice::from_ref(&page),
            routing: None,
            closure: &mut Closure {
                blobs: Vec::new(),
                total: 0,
            },
            assets: &mut BTreeMap::new(),
            showcases: &mut BTreeMap::new(),
            rewrites: Vec::new(),
            diagram_palette: None,
            includes: &NO_INCLUDES,
            identifiers: None,
            pending: &mut Default::default(),
            excluded_components: &[],
            missing_links: MissingLinks::Refuse,
            included: Vec::new(),
            components: BTreeSet::new(),
            embeds: Default::default(),
            layout: true,
            limits: &Limits::bounded(),
        };
        let (body, _) = adapter
            .markdown(
                &page,
                "<name@example.com> <https://example.com> <mailto:direct@example.com>\n\n\
                 [Write](mailto:guide@example.com) [Team][contact] [contact][] [contact] [Help][help]\n\n\
                 [contact]: <team+docs@example.com> \"Team address\"\n\
                 [help]: mailto:help@example.com",
            )?;
        for anchor in [
            r#"<a href="mailto:name@example.com">name@example.com</a>"#,
            r#"<a href="https://example.com">https://example.com</a>"#,
            r#"<a href="mailto:direct@example.com">mailto:direct@example.com</a>"#,
            r#"<a href="mailto:guide@example.com">Write</a>"#,
            r#"<a href="mailto:team+docs@example.com" title="Team address">Team</a>"#,
            r#"<a href="mailto:help@example.com">Help</a>"#,
        ] {
            assert_eq!(body.matches(anchor).count(), 1, "{anchor}");
        }
        assert_eq!(
            body.matches(
                r#"<a href="mailto:team+docs@example.com" title="Team address">contact</a>"#
            )
            .count(),
            2
        );
        for (name, target, attachment) in [
            ("diagram@2x.png", "diagram@2x.png", "diagram@2x.png"),
            (
                "name@example.com",
                "name@example.com",
                "name@example.com.txt",
            ),
            (
                "name@example.com",
                "./name@example.com",
                "name@example.com.txt",
            ),
        ] {
            fs::write(directory.0.join(name), b"attachment").map_err(io)?;
            let (body, _) =
                adapter.markdown(&page, &format!("[Full size][hi]\n\n[hi]: {target}"))?;
            assert!(body.contains(&format!(r#"href="assets/source/{attachment}""#)));
        }
        let Err(error) = adapter.markdown(&page, "[Full size][hi]\n\n[hi]: missing@2x.png") else {
            return Err(Error::invalid("test", "missing image was treated as mail"));
        };
        assert_eq!(error.code, "docs_link");
        assert!(
            error
                .message
                .contains("README.md:1: unresolved link `missing@2x.png`")
        );
        let Err(error) = adapter.markdown(&page, "[Local][ref]\n\n[ref]: team/missing@example.com")
        else {
            return Err(Error::invalid("test", "missing local link was accepted"));
        };
        assert_eq!(error.code, "docs_link");
        assert_eq!(
            error.message,
            "README.md:1: unresolved link `team/missing@example.com`; link to the source file, not the generated page"
        );
        let table = "A | B\n--- | ---\n<https://example.org/[[packet|a]]> | B\n";
        let (markdown, _) = table_markdown(table, u64::MAX, options())?;
        let mut limits = Limits::bounded();
        limits.units = Parser::new_ext(&markdown, options()).count() as u64;
        let mut below = limits;
        below.units -= 1;
        adapter.limits = &limits;
        let (html, _) = adapter.markdown(&page, table)?;
        let (plain, _) = adapter.markdown(&page, "<https://example.org/[[packet|a]]>")?;
        let anchor = plain
            .trim()
            .trim_start_matches("<p>")
            .trim_end_matches("</p>");
        assert!(anchor.contains(">https://example.org/[[packet|a]]</a>"));
        assert!(html.contains(&format!("<td>{anchor}</td><td>B</td>")));
        adapter.limits = &below;
        assert!(matches!(adapter.markdown(&page, table), Err(error)
            if error.code == "limit_exceeded" && error.message == "documentation Markdown event count"));
        Ok(())
    }
    #[test]
    fn diagram_fences_render_scoped_components_without_trusting_other_fences() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"));
        let inputs = Inputs::default();
        let root = InputRoot::authorize(path, &inputs).unwrap();
        let pages = vec![Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: "README.md".into(),
            title: "Diagram".into(),
            slug: "".into(),
            id: "diagram".into(),
        }];
        let mut closure = Closure {
            blobs: Vec::new(),
            total: 0,
        };
        let mut assets = BTreeMap::new();
        let limits = Limits::bounded();
        let mut adapter = Adapter {
            regen_brand: false,
            root: &root,
            inputs: &root,
            path,
            pages: &pages,
            closure: &mut closure,
            assets: &mut assets,
            showcases: &mut BTreeMap::new(),
            rewrites: Vec::new(),
            diagram_palette: None,
            includes: &NO_INCLUDES,
            identifiers: None,
            pending: &mut Default::default(),
            excluded_components: &[],
            missing_links: MissingLinks::Refuse,
            included: Vec::new(),
            components: BTreeSet::new(),
            embeds: Default::default(),
            layout: true,
            limits: &limits,
            routing: None,
        };
        let data = r#"{"format":"regen.diagram/1","id":"sample","title":"A system","description":"A supplied description.","root":"overview","views":[{"id":"overview","title":"A system","description":"One authored component.","layout":{"kind":"architecture"},"nodes":[{"id":"service","label":"Service","description":"<script>unexpected()</script>"}]}]}"#;
        let source = format!(
            "```regen-diagram\n{data}\n```\n\n```json\n{data}\n```\n\n```regen-diagram\n{data}\n```\n"
        );
        let (body, _) = adapter.markdown(&pages[0], &source).unwrap();
        assert!(body.contains("id=\"doc-diagram-1-view-overview-node-service\""));
        assert!(body.contains("id=\"doc-diagram-2-view-overview-node-service\""));
        assert!(body.contains("<code class=\"language-json\" data-syntax=\"json\">"));
        assert!(body.contains("&lt;script&gt;unexpected()&lt;/script&gt;"));
        assert!(!body.contains("<script>unexpected()"));
        let invalid = source.replace("\"root\":\"overview\"", "\"root\":\"missing\"");
        assert!(adapter.markdown(&pages[0], &invalid).is_err());
    }
    #[test]
    fn assurance_case_fences_render_gsn_elements_shared_solutions_and_inspector_records() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"));
        let inputs = Inputs::default();
        let root = InputRoot::authorize(path, &inputs).unwrap();
        let pages = vec![Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: "README.md".into(),
            title: "Case".into(),
            slug: "".into(),
            id: "case".into(),
        }];
        let mut closure = Closure {
            blobs: Vec::new(),
            total: 0,
        };
        let mut assets = BTreeMap::new();
        let limits = Limits::bounded();
        let mut adapter = Adapter {
            regen_brand: false,
            root: &root,
            inputs: &root,
            path,
            pages: &pages,
            closure: &mut closure,
            assets: &mut assets,
            showcases: &mut BTreeMap::new(),
            rewrites: Vec::new(),
            diagram_palette: None,
            includes: &NO_INCLUDES,
            identifiers: None,
            pending: &mut Default::default(),
            excluded_components: &[],
            missing_links: MissingLinks::Refuse,
            included: Vec::new(),
            components: BTreeSet::new(),
            embeds: Default::default(),
            layout: true,
            limits: &limits,
            routing: None,
        };
        let data = include_str!("../../../examples/diagrams/graph/assurance-case-complete.json");
        let source = format!("# Case\n\n```regen-diagram\n{data}\n```\n");
        let (body, _) = adapter.markdown(&pages[0], &source).unwrap();
        // The fence becomes a scoped component with the GSN drawing and its records.
        assert!(body.contains("data-diagram=\"assurance_case\""));
        assert!(body.contains("id=\"doc-diagram-1-view-case-node-Sn1\""));
        // The shared Solution is drawn with both supported-by relations, each as often as the other.
        let drawn = |id: &str| body.matches(&format!("data-edge=\"{id}\"")).count();
        assert!(
            drawn("g2-sn1") >= 1,
            "the first supported-by relation is not drawn"
        );
        assert_eq!(drawn("g2-sn1"), drawn("g3-sn1"));
        assert!(body.contains(
            "<p data-rgd-statement>Record of the guarded regen-render layout test run.</p>"
        ));
        assert!(body.contains("<dt>SHA-256</dt><dd><code>0f8b0f8a2c6b3a3f0c1d7e0e5b9a1c2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f7a8b</code></dd>"));
        assert!(body.contains("data-rgd-type=\"Away Goal\""));
        // A structural defect in the fenced case refuses the page instead of drawing it.
        let cyclic = source.replace("{\"id\": \"g1-c1\", \"from\": \"G1\", \"to\": \"C1\", \"relation\": \"in_context_of\"},",
            "{\"id\": \"g1-c1\", \"from\": \"G1\", \"to\": \"C1\", \"relation\": \"in_context_of\"}, {\"id\": \"back\", \"from\": \"G2\", \"to\": \"G1\", \"relation\": \"supported_by\"},");
        assert_ne!(cyclic, source);
        let refusal = adapter
            .markdown(&pages[0], &cyclic)
            .unwrap_err()
            .to_string();
        assert!(refusal.contains("form a cycle"), "{refusal}");
        // Control: the same adapter renders the unchanged fence again, byte for byte.
        let (again, _) = adapter.markdown(&pages[0], &source).unwrap();
        assert_eq!(again, body);
    }
    #[test]
    fn exploration_fences_preserve_scopes_and_refuse_invalid_or_excess_components() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"));
        let inputs = Inputs::default();
        let root = InputRoot::authorize(path, &inputs).unwrap();
        let pages = vec![
            Page {
                order: None,
                description: None,
                features: Vec::new(),
                assurance: Vec::new(),
                source: "README.md".into(),
                title: "Reading".into(),
                slug: "".into(),
                id: "reading".into(),
            },
            Page {
                order: None,
                description: None,
                features: Vec::new(),
                assurance: Vec::new(),
                source: "guide.md".into(),
                title: "Guide".into(),
                slug: "guide".into(),
                id: "guide".into(),
            },
        ];
        let mut closure = Closure {
            blobs: Vec::new(),
            total: 0,
        };
        let mut assets = BTreeMap::new();
        let limits = Limits::bounded();
        let mut adapter = Adapter {
            regen_brand: false,
            root: &root,
            inputs: &root,
            path,
            pages: &pages,
            closure: &mut closure,
            assets: &mut assets,
            showcases: &mut BTreeMap::new(),
            rewrites: Vec::new(),
            diagram_palette: None,
            includes: &NO_INCLUDES,
            identifiers: None,
            pending: &mut Default::default(),
            excluded_components: &[],
            missing_links: MissingLinks::Refuse,
            included: Vec::new(),
            components: BTreeSet::new(),
            embeds: Default::default(),
            layout: true,
            limits: &limits,
            routing: None,
        };
        let data = include_str!("../../../examples/exploration/reading.json");
        let fence = format!("```regen-exploration\n{data}\n```\n");
        let source = format!("{fence}\n```json\n{data}\n```\n{fence}");
        let (body, _) = adapter.markdown(&pages[0], &source).unwrap();
        assert!(body.contains("id=\"doc-exploration-1-moment-observe\""));
        assert!(body.contains("id=\"doc-exploration-2-moment-observe\""));
        assert!(body.contains("<code class=\"language-json\" data-syntax=\"json\">"));
        let mut invalid: Value = serde_json::from_str(data).unwrap();
        invalid["moments"][0]["exercise"] = json!("not-declared");
        assert!(
            adapter
                .markdown(
                    &pages[0],
                    &format!("```regen-exploration\n{invalid}\n```\n")
                )
                .is_err()
        );
        assert!(adapter.markdown(&pages[0], &fence.repeat(33)).is_err());
        let mut linked: Value = serde_json::from_str(data).unwrap();
        linked["moments"][0]["technical"] = json!({"label":"Read the guide","href":"guide.md"});
        let (body, _) = adapter
            .markdown(&pages[0], &format!("```regen-exploration\n{linked}\n```\n"))
            .unwrap();
        assert!(body.contains("href=\"guide/index.html\""));
        linked["moments"][0]["technical"]["href"] = json!("/guide/index.html");
        assert!(
            adapter
                .markdown(&pages[0], &format!("```regen-exploration\n{linked}\n```\n"))
                .is_err()
        );
    }
    #[test]
    fn outside_root_references_are_nonfetching_explicit_normalizations() {
        let path = &fs::canonicalize(env!("CARGO_MANIFEST_DIR")).unwrap();
        let inputs = Inputs::default();
        let root = InputRoot::authorize(path, &inputs).unwrap();
        let pages = vec![Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: "README.md".into(),
            title: "A".into(),
            slug: "a".into(),
            id: "a".into(),
        }];
        let mut routing = SourceRouting {
            format: "regen.documentation-source-routing/1".into(),
            current_root: "core".into(),
            roots: BTreeMap::from([("core".into(), path.to_owned())]),
            guide_prefix: "references-core/guide".into(),
            pages: Vec::new(),
        };
        routing.validate(path, &inputs).unwrap();
        let mut closure = Closure {
            blobs: Vec::new(),
            total: 0,
        };
        let mut assets = BTreeMap::new();
        let limits = Limits::bounded();
        let mut adapter = Adapter {
            regen_brand: false,
            root: &root,
            inputs: &root,
            path,
            pages: &pages,
            routing: Some(&routing),
            closure: &mut closure,
            assets: &mut assets,
            showcases: &mut BTreeMap::new(),
            rewrites: Vec::new(),
            diagram_palette: None,
            includes: &NO_INCLUDES,
            identifiers: None,
            pending: &mut Default::default(),
            excluded_components: &[],
            missing_links: MissingLinks::Refuse,
            included: Vec::new(),
            components: BTreeSet::new(),
            embeds: Default::default(),
            layout: true,
            limits: &limits,
        };
        let source = "[Deployment](../../../../../outside/example-site/preview-deployment.md)\n";
        let (body, _) = adapter.markdown(&pages[0], source).unwrap();
        assert!(body.contains("Deployment") && body.contains("unavailable source reference"));
        assert!(!body.contains("href="));
        assert_eq!(
            adapter.rewrites[0]["relation"],
            "outside_registered_roots_unavailable"
        );
        assert_eq!(adapter.rewrites[0]["fetch"], "not_attempted");
        assert_eq!(adapter.rewrites[0]["source_start"], 0);
        assert_eq!(
            adapter.rewrites[0]["url"],
            "../../../../../outside/example-site/preview-deployment.md"
        );
        assert!(adapter.closure.blobs.is_empty() && adapter.assets.is_empty());
        assert!(adapter.link(&pages[0], "%2e%2e/private", false).is_err());
    }
    #[test]
    fn registered_companion_destinations_are_required_generated_links() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"));
        let inputs = Inputs::default();
        let root = InputRoot::authorize(path, &inputs).unwrap();
        let companion = path.parent().unwrap().join("registered-companion");
        let pages = vec![Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: "README.md".into(),
            title: "A".into(),
            slug: "a".into(),
            id: "a".into(),
        }];
        let routing = SourceRouting {
            format: "regen.documentation-source-routing/1".into(),
            current_root: "core".into(),
            roots: BTreeMap::from([
                ("core".into(), path.to_owned()),
                ("workflow".into(), companion),
            ]),
            guide_prefix: "references-core/guide".into(),
            pages: vec![SourceRoute {
                root: "workflow".into(),
                source: "README.md".into(),
                destination: "references-workflow/guide/index.html".into(),
            }],
        };
        let mut closure = Closure {
            blobs: Vec::new(),
            total: 0,
        };
        let mut assets = BTreeMap::new();
        let limits = Limits::bounded();
        let mut adapter = Adapter {
            regen_brand: false,
            root: &root,
            inputs: &root,
            path,
            pages: &pages,
            routing: Some(&routing),
            closure: &mut closure,
            assets: &mut assets,
            showcases: &mut BTreeMap::new(),
            rewrites: Vec::new(),
            diagram_palette: None,
            includes: &NO_INCLUDES,
            identifiers: None,
            pending: &mut Default::default(),
            excluded_components: &[],
            missing_links: MissingLinks::Refuse,
            included: Vec::new(),
            components: BTreeSet::new(),
            embeds: Default::default(),
            layout: true,
            limits: &limits,
        };
        assert_eq!(
            adapter
                .link(&pages[0], "../registered-companion/README.md#usage", false)
                .unwrap(),
            Some("../../../references-workflow/guide/index.html#usage".into())
        );
        assert_eq!(
            adapter.rewrites[0]["relation"],
            "registered_selected_generated_destination"
        );
        assert_eq!(adapter.rewrites[0]["required"], true);
        assert_eq!(adapter.rewrites[0]["target_root"], "workflow");
        // Missing in-scope files are errors, never outside-root unavailability.
        assert!(
            adapter
                .link(
                    &pages[0],
                    "../registered-companion/never-selected-missing.md",
                    false
                )
                .is_err()
        );
        assert_eq!(adapter.rewrites.len(), 1);
    }
    #[test]
    fn composed_reference_installation_allows_navigation_not_resources()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        for (markdown, accepted) in [
            ("[Other](../other/README.md#target)", true),
            ("![Other](../other/README.md)", false),
        ] {
            let directory = Directory::new();
            let source = directory.0.join("core");
            let other = directory.0.join("other");
            let inputs = directory.0.join("inputs");
            let stage = directory.0.join("stage");
            for path in [&source, &other, &inputs, &stage] {
                fs::create_dir(path).unwrap();
            }
            fs::write(source.join("README.md"), markdown).unwrap();
            fs::write(other.join("README.md"), "# Target\n").unwrap();
            fs::write(
                inputs.join("pages.json"),
                encode(&json!([
                    {"source":"README.md","title":"Reference","slug":"","id":"reference","features":["parser-b","parser-a"]}
                ]))?,
            )?;
            fs::write(inputs.join("routing.json"), encode(&json!({
                "format":"regen.documentation-source-routing/1","current_root":"core",
                "roots":{"core":source,"other":other},"guide_prefix":"references-core/guide",
                "pages":[
                    {"root":"core","source":"README.md","destination":"references-core/guide/index.html"},
                    {"root":"other","source":"README.md","destination":"references-other/guide/index.html"}
                ]
            })).unwrap()).unwrap();
            let args = [
                source.into_os_string(),
                inputs.into_os_string(),
                stage.clone().into_os_string(),
                renderer.as_os_str().to_owned(),
                "routing.json".into(),
            ];
            let result = run(&args);
            if accepted {
                result.unwrap();
                let html = fs::read_to_string(stage.join("guide/index.html")).unwrap();
                assert!(html.contains("href=\"../../references-other/guide/index.html#target\""));
                assert!(!stage.join("guide/offline-packet.json").exists());
                let original = fs::read(stage.join("guide/assets/source/README.md.txt")).unwrap();
                assert_eq!(original, markdown.as_bytes());
                let page: Value = serde_json::from_slice(
                    &fs::read(stage.join("native-inputs/pages/reference.json")).unwrap(),
                )
                .unwrap();
                assert_eq!(page["data"]["source_sha256"], sha256(&original));
                assert_eq!(page["data"]["source_bytes"], original.len());
                assert_eq!(
                    page.pointer("/data/features"),
                    Some(&json!(["parser-b", "parser-a"]))
                );
                assert_eq!(page["data"]["planned_route"], "index.html");
                assert_eq!(page["data"]["normalized_resource"], "pages/reference.json");
                let report: Value =
                    serde_json::from_slice(&fs::read(stage.join("adapter.json")).unwrap()).unwrap();
                let original_artifact = &report["pages"][0]["original_artifact_id"];
                assert_eq!(&page["data"]["source_artifact"], original_artifact);
                for path in [
                    "adapter.json",
                    "native-inputs/site.json",
                    "native-inputs/pages/reference.json",
                ] {
                    let bytes = fs::read_to_string(stage.join(path)).unwrap();
                    assert!(!bytes.contains(directory.0.to_str().unwrap()));
                    assert!(!bytes.contains(renderer.to_str().unwrap()));
                }
            } else {
                assert!(result.is_err());
                assert!(!stage.join("guide").exists());
            }
        }
        Ok(())
    }
    fn rendered(source: &str) -> String {
        rendered_at("README.md", source)
    }

    fn rendered_at(filename: &str, source: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"));
        let inputs = Inputs::default();
        let root = InputRoot::authorize(path, &inputs).unwrap();
        let pages = vec![Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: filename.into(),
            title: "A".into(),
            slug: "".into(),
            id: "a".into(),
        }];
        let mut closure = Closure {
            blobs: Vec::new(),
            total: 0,
        };
        let mut assets = BTreeMap::new();
        let limits = Limits::bounded();
        let mut adapter = Adapter {
            regen_brand: false,
            root: &root,
            inputs: &root,
            path,
            pages: &pages,
            closure: &mut closure,
            assets: &mut assets,
            showcases: &mut BTreeMap::new(),
            rewrites: Vec::new(),
            diagram_palette: None,
            includes: &NO_INCLUDES,
            identifiers: None,
            pending: &mut Default::default(),
            excluded_components: &[],
            missing_links: MissingLinks::Refuse,
            included: Vec::new(),
            components: BTreeSet::new(),
            embeds: Default::default(),
            layout: true,
            limits: &limits,
            routing: None,
        };
        adapter.markdown(&pages[0], source).unwrap().0
    }
    #[test]
    fn only_a_leading_skill_block_is_metadata() {
        let header = "---\nname: build\ndescription: Hello\n---\n\n";
        let prose = "# Build\n\n---\n## Keep this\n\n---\n";
        let markdown = format!("{header}{prose}");
        for name in ["SKILL.md", "docs/SKILL.md"] {
            assert_eq!(rendered_at(name, &markdown), rendered(prose));
            assert_eq!(rendered_at(name, prose), rendered(prose));
        }
        for name in ["docs/skill.md", "NOTSKILL.md"] {
            assert!(rendered_at(name, &markdown).contains("name: build"));
        }
    }

    #[test]
    fn skill_table_math_preserves_pipes_with_and_without_frontmatter() {
        let table = "| Condition | Result |\n| --- | --- |\n| $|x| = 1$ | Keep |\n";
        for header in ["---\nname: build\ndescription: Hello\n---\n\n", ""] {
            let body = rendered_at("docs/SKILL.md", &format!("{header}{table}"));
            assert!(
                body.contains("<mo>|</mo><mi>x</mi><mo>|</mo><mo>=</mo><mn>1</mn>"),
                "{body}"
            );
            assert!(body.contains("<td>Keep</td>"), "{body}");
            assert!(!body.contains("name: build"));
        }
    }

    #[test]
    fn skill_description_falls_back_to_prose_after_the_leading_metadata() -> Result<()> {
        for end in ["---", "..."] {
            let source = format!(
                "---\nname: build\n\nlicense: MIT\n{end}\n\n# Build\n\nBuild from source. More.\n"
            );
            assert_eq!(
                page_description(&source, "Build", true, Limits::bounded().units)?,
                "Build from source."
            );
        }
        Ok(())
    }

    #[test]
    fn guide_math_in_prose_tables_disclosures_and_search() -> Result<()> {
        let source = concat!(
            "Use $x_i < y$ here.\n\n",
            "<details>\n<summary>Properties</summary>\n\n",
            "| Condition | Result |\n| --- | --- |\n| $|x| = 1$ | $x^2$ |\n\n",
            "$$\\frac{a}{b}$$\n\n</details>\n",
        );
        let body = rendered(source);
        assert!(
            body.contains("<msub><mi>x</mi><mi>i</mi></msub><mo>&lt;</mo>"),
            "{body}"
        );
        assert!(body.contains("<mo>|</mo><mi>x</mi><mo>|</mo>"), "{body}");
        assert!(body.contains("<msup><mi>x</mi><mn>2</mn></msup>"));
        assert!(body.contains(r#"<span class="guide-math-block"><math"#));
        assert!(body.contains("<mfrac><mi>a</mi><mi>b</mi></mfrac>"));
        assert!(!body.contains(r#"<p><span class="guide-math-block">"#));
        assert_eq!(
            page_description(source, "", false, 1000)?,
            "Use x_i < y here."
        );
        let mut index = search::Index::new(&Limits::bounded());
        let page = Page {
            id: "p".into(),
            title: "Properties".into(),
            source: "p.md".into(),
            slug: "p".into(),
            order: None,
            description: None,
            features: vec![],
            assurance: vec![],
        };
        index.add(&page, None, &body, &Limits::bounded(), &NeverCancel)?;
        let text = String::from_utf8_lossy(&index.finish()?).into_owned();
        assert!(
            text.contains(r"x_i \u003c y") && text.contains(r"\\frac{a}{b}"),
            "{text}"
        );
        assert!(!text.contains("mfrac"));
        Ok(())
    }

    #[test]
    fn display_math_sharing_a_paragraph_survives_strict_html_compaction() -> Result<()> {
        use regen_render::html::{ParsePolicy, Recovery, compact, page_parse, validate_page};
        let limits = Limits::bounded();
        let mut policy = ParsePolicy::document_recovery();
        policy.recovery = Recovery::Strict;
        for (markdown, count) in [("The mean is:\n$$x = 1$$", 1), ("$$a$$\n$$b$$", 2)] {
            let body = rendered(markdown);
            assert!(
                body.starts_with("<p>") && body.trim_end().ends_with("</p>"),
                "{body}"
            );
            assert_eq!(
                body.matches(r#" display="block">"#).count(),
                count,
                "{body}"
            );
            let page = format!("<!doctype html><title>Math</title><body>  {body}</body>");
            let parsed = page_parse(page.as_bytes(), "math", &limits, &NeverCancel)?;
            let compact::Compaction::Compacted(page) =
                compact::compact(&parsed, compact::Options::default(), &limits)
            else {
                return Err(Error::invalid("math", "expected a compacted page"));
            };
            validate_page(&page.bytes, "math", &policy, &limits, &NeverCancel)?;
        }
        Ok(())
    }

    #[test]
    fn disclosures_require_plain_summaries_and_matched_boundaries() {
        let body = rendered(concat!(
            "<details>\n<summary>Build A & B when x < 5</summary>\n\n",
            "```sh\necho ok\n```\n\n",
            "<details><summary>More</summary>Help & examples</details>\n\n",
            "</details>\n\nAfter.\n",
        ));
        assert!(body.starts_with(r#"<details class="guide-disclosure"><summary>Build A &amp; B when x &lt; 5</summary>"#), "{body}");
        assert!(body.contains("<pre><code"));
        assert!(body.contains("<summary>More</summary>Help &amp; examples</details>"));
        assert_eq!(body.matches("</details>").count(), 2);
        assert!(body.contains("</details>\n<p>After.</p>"));
        let split = rendered("<details>\n\n<summary>Two blocks</summary>\n\nBody\n\n</details>");
        assert!(
            split.starts_with(r#"<details class="guide-disclosure"><summary>Two blocks</summary>"#),
            "{split}"
        );

        for malformed in [
            "<details onclick=alert(1)><summary>Try</summary></details>",
            "<details><summary open>Try</summary></details>",
            "<details><summary><script>alert(1)</script></summary></details>",
            "<details>\n<summary>Unclosed</summary>\n\nKeep reading.",
            "<details>\n\nNo summary\n\n</details>",
            "<summary>Outside</summary>",
            "</details>",
            "<picture><img src=x onerror=alert(1)></picture>",
            "<script>bad()</script>",
            "<details><summary>Open</summary>\n\n```\n</details>\n```",
            "> <details><summary>Block quote</summary>\n\n</details>",
        ] {
            let body = rendered(malformed);
            assert!(body.contains("&lt;"), "{body}");
            for tag in [
                "<details",
                "<summary",
                "</details",
                "<script",
                "<picture",
                "<img",
            ] {
                assert!(!body.contains(tag), "{body}");
            }
        }
    }

    fn labels<'a>(body: &'a str, opening: &str) -> Vec<&'a str> {
        body.split(opening)
            .skip(1)
            .map(|tail| {
                let tail = tail.split_once('>').unwrap().0;
                tail.split_once("aria-label=\"")
                    .unwrap()
                    .1
                    .split_once('"')
                    .unwrap()
                    .0
            })
            .collect()
    }
    #[test]
    fn alerts_keep_their_label_and_links_out_of_the_page_summary() -> Result<()> {
        for label in ["Note", "Tip", "Important", "Warning", "Caution"] {
            let source = format!(
                "# Library\n\n> [!{}]\n> [Install](https://regen.critx.ai/) `regen-cli`.\n\nFirst sentence. More.\n\n> Ordinary quote\n",
                label.to_ascii_uppercase()
            );
            let body = rendered(&source);
            assert!(body.contains(&format!(
                "data-alert-kind=\"{}\" role=\"note\"><strong>{label}</strong>",
                label.to_ascii_lowercase()
            )));
            assert!(body.contains("<a href=\"https://regen.critx.ai/\">Install</a>"));
            assert!(body.contains("<blockquote>"));
            assert_eq!(
                page_description(&source, "Library", false, Limits::bounded().units)?,
                "First sentence."
            );
        }
        Ok(())
    }

    #[test]
    fn task_checkboxes_are_named_by_item_text_or_state_and_stay_disabled() {
        let body = rendered(concat!(
            "- [ ] Review the **plan** and `code`\n",
            "- [x] Ship \"it\" & <b>go</b>\n",
            "- [x] <!-- hidden -->\n",
            "- [ ] <!-- hidden -->\n",
            "- [ ] Parent\n",
            "  - [x] Child\n\n",
            "Loose:\n\n",
            "- [ ] First loose item\n  continues here\n\n",
            "- [x] Second\n",
        ));
        assert_eq!(
            labels(&body, "<input "),
            [
                "Review the plan and code",
                "Ship &quot;it&quot; &amp; &lt;b&gt;go&lt;/b&gt;",
                "Completed task",
                "Open task",
                "Parent",
                "Child",
                "First loose item continues here",
                "Second",
            ]
        );
        assert!(body.contains(
            "<input disabled=\"\" type=\"checkbox\" aria-label=\"Review the plan and code\"/>"
        ));
        assert!(body.contains(
            "<input disabled=\"\" type=\"checkbox\" checked=\"\" aria-label=\"Child\"/>"
        ));
        // Named, native state, never focusable or wrapped in an activating label.
        assert_eq!(
            body.matches("<input ").count(),
            body.matches("<input disabled=\"\" type=\"checkbox\"")
                .count()
        );
        assert_eq!(body.matches(" checked=\"\"").count(), 4);
        assert!(!body.contains("<label") && !body.contains("aria-label=\"\""));
    }
    #[test]
    fn table_regions_have_unique_heading_or_ordinal_names() {
        let table = "| Key | Value |\n| --- | --- |\n| a | 1 |\n\n";
        let body = rendered(&format!(
            "{table}## Credentials & \"keys\"\n\n{table}{table}## Credentials & \"keys\"\n\n{table}## `Limits`\n\n{table}"
        ));
        let names = labels(&body, "<div class=\"table-scroll\" role=\"region\" ");
        assert_eq!(
            names,
            [
                "Reference table 1",
                "Reference table: Credentials &amp; &quot;keys&quot;",
                "Reference table: Credentials &amp; &quot;keys&quot; (2)",
                "Reference table: Credentials &amp; &quot;keys&quot; (3)",
                "Reference table: Limits",
            ]
        );
        assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len());
        assert_eq!(body.matches("tabindex=\"0\"").count(), 5);
        // A page without headings numbers every table.
        let body = rendered(&table.repeat(2));
        assert_eq!(
            labels(&body, "<div class=\"table-scroll\" "),
            ["Reference table 1", "Reference table 2"]
        );
    }
    pub(super) fn generic_consumer(
        markdown: &str,
        files: &[(&str, &[u8])],
    ) -> (Directory, [std::ffi::OsString; 4]) {
        let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let directory = Directory::new();
        let [source, inputs, stage] =
            ["source", "inputs", "stage"].map(|name| directory.0.join(name));
        for path in [&source, &inputs, &stage] {
            fs::create_dir(path).unwrap();
        }
        fs::write(source.join("README.md"), markdown).unwrap();
        for (path, bytes) in files {
            fs::create_dir_all(source.join(path).parent().unwrap()).unwrap();
            fs::write(source.join(path), bytes).unwrap();
        }
        fs::write(
            inputs.join("pages.json"),
            encode(&json!([{"source":"README.md","title":"Guide","slug":"","id":"guide"}]))
                .unwrap(),
        )
        .unwrap();
        let args = [
            source.into_os_string(),
            inputs.into_os_string(),
            stage.into_os_string(),
            renderer.as_os_str().to_owned(),
        ];
        (directory, args)
    }
    #[test]
    fn picture_svg_pairs_keep_source_order_and_selectable_text_with_or_without_links()
    -> Result<(), Box<dyn std::error::Error>> {
        let markdown = r#"# Guide

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="night.svg">
  <img src="day.svg" alt="Day & night" width="100" height="50">
</picture>

<a href="day.svg"><picture><source srcset="day.svg" media="(prefers-color-scheme: light)"/><source media="(prefers-color-scheme: dark)" srcset="night.svg"/><img alt="Linked" src="night.svg"/></picture></a>
"#;
        let (dir, args) = generic_consumer(
            markdown,
            &[
                ("day.svg", b"<svg><text>Day</text></svg>"),
                ("night.svg", b"<svg><text>Night</text></svg>"),
            ],
        );
        run(&args)?;
        let page = fs::read_to_string(dir.0.join("stage/guide/index.html"))?;
        let figures: Vec<_> = page
            .split(r#"<figure class="guide-svg-embed" "#)
            .skip(1)
            .filter_map(|s| s.split_once("</figure>").map(|(figure, _)| figure))
            .collect();
        assert_eq!(figures.len(), 4);
        for (figure, (theme, label, text)) in figures.iter().zip([
            ("dark", "Day &amp; night", "Night"),
            ("light", "Day &amp; night", "Day"),
            ("light", "Linked", "Day"),
            ("dark", "Linked", "Night"),
        ]) {
            assert!(
                figure.starts_with(&format!(r#"data-theme-variant="{theme}">"#)),
                "{figure}"
            );
            assert!(
                figure.contains(&format!(r#"aria-label="{label}""#)),
                "{figure}"
            );
            assert!(figure.contains(&format!("<text>{text}</text>")), "{figure}");
        }
        assert!(!page.contains("day.svg\"") && !page.contains("night.svg\""));
        Ok(())
    }

    #[test]
    fn picture_brand_and_screenshot_emit_plain_image_pairs()
    -> Result<(), Box<dyn std::error::Error>> {
        let markdown = r#"# Guide

<picture><source media="(prefers-color-scheme: dark)" srcset="assets/brand/regen-v3-rendezvous.svg"><source media="(prefers-color-scheme: light)" srcset="assets/brand/regen-v3-rendezvous-light.svg"><img alt="ReGen" src="assets/brand/regen-v3-rendezvous-light.svg"></picture>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/view-dark.png"><img alt="View" src="assets/screenshots/view-light.png"></picture></p>
"#;
        let (dir, args) = generic_consumer(
            markdown,
            &[
                ("assets/brand/regen-v3-rendezvous.svg", b"<svg/>"),
                ("assets/brand/regen-v3-rendezvous-light.svg", b"<svg/>"),
                ("assets/screenshots/view-dark.png", b"dark"),
                ("assets/screenshots/view-light.png", b"light"),
            ],
        );
        run(&args)?;
        let page = fs::read_to_string(dir.0.join("stage/guide/index.html"))?;
        assert!(page.contains(
            r#"<p><img src="assets/source/assets/brand/regen-v3-rendezvous.svg" alt="ReGen" />
<img src="assets/source/assets/brand/regen-v3-rendezvous-light.svg" alt="ReGen" /></p>"#
        ));
        assert!(page.contains(
            r#"<p><img src="assets/source/assets/screenshots/view-dark.png" alt="View" />
<img src="assets/source/assets/screenshots/view-light.png" alt="View" /></p>"#
        ));
        Ok(())
    }

    #[test]
    fn picture_rejects_malformed_or_active_blocks_as_a_whole() {
        let pair = r#"<picture><source media="(prefers-color-scheme: dark)" srcset="d.svg"><img alt="View" src="l.svg"></picture>"#;
        let light = r#"<source media="(prefers-color-scheme: light)" srcset="light.svg">"#;
        for malformed in [
            pair.replace("dark", "light"),
            pair.replace("dark", "no-preference"),
            pair.replace("<source ", "<source onload=\"bad()\" "),
            pair.replace("<img ", "<img onerror=\"bad()\" "),
            pair.replace("<img ", "<img width=\"10px\" "),
            pair.replace("<img ", "<img height=\"１２\" "),
            pair.replace("<img ", "<img src=\"l.svg\" "),
            pair.replace("alt=\"View\" ", ""),
            pair.replace("View", &"a".repeat(2049)),
            pair.replace("d.svg", "l.svg"),
            pair.replace(
                "<img",
                r#"<source media="(prefers-color-scheme: dark)" srcset="other.svg"><img"#,
            ),
            pair.replace("<img", &format!("{light}<img")),
            pair.replace("<img", "<script>bad()</script><img"),
            pair.replace("</picture>", "<br></picture>"),
            format!("<a href=\"other.svg\">{pair}</a>"),
            format!("<a href=\"d.svg\" onclick=\"bad()\">{pair}</a>"),
            format!("<p align=\"right\">{pair}</p>"),
            format!("Before {pair}"),
            format!("{pair} after"),
        ]
        .into_iter()
        .chain(
            [
                "https://example.org/a",
                "//example.org/a",
                "/a",
                "data:image/svg+xml,x",
                "javascript:bad()",
                "d.svg#x",
                "d.svg 2x",
                "a,b",
                "a\\b",
                "a%20b",
                "",
            ]
            .into_iter()
            .flat_map(|url| [pair.replace("d.svg", url), pair.replace("l.svg", url)]),
        ) {
            let body = rendered(&malformed);
            assert!(body.contains("&lt;picture&gt;"), "{body}");
            assert!(
                !body.contains("<img") && !body.contains("<script") && !body.contains("<figure"),
                "{body}"
            );
        }
    }

    #[test]
    fn picture_expansion_obeys_the_markdown_event_budget() -> Result<()> {
        let pair = format!(
            r#"<picture><source media="(prefers-color-scheme: dark)" srcset="../../night.svg"><img alt="{}" src="../../day.svg"></picture>"#,
            "é".repeat(1024)
        );
        let events = markdown_events(&pair, 9, options()).collect::<Result<Vec<_>>>()?;
        assert_eq!(events.len(), 9);
        assert!(
            events
                .iter()
                .any(|(event, _)| matches!(event, Event::Text(alt) if alt.len() == 2048))
        );
        assert!(
            matches!(markdown_events(&pair, 8, options()).collect::<Result<Vec<_>>>(), Err(e) if e.code == "limit_exceeded")
        );
        Ok(())
    }

    #[test]
    fn picture_links_each_image_to_its_own_original() -> Result<()> {
        let pair = r#"<a href="d.png"><picture><source media="(prefers-color-scheme: dark)" srcset="d.png"><img alt="View" src="l.png"></picture></a>"#;
        let images =
            "[![View](d.png#gh-dark-mode-only)](d.png)\n[![View](l.png#gh-light-mode-only)](l.png)";
        let events = markdown_events(pair, 13, options())
            .map(|item| item.map(|(event, _)| event))
            .collect::<Result<Vec<_>>>()?;
        assert!(events.into_iter().eq(Parser::new(images)));
        Ok(())
    }

    #[test]
    fn local_svg_figures_keep_text_and_scope_references_without_active_content()
    -> Result<(), Box<dyn std::error::Error>> {
        let image = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 901 80" onload="bad()">
            <defs><path id="line" d="M1 1L2 2"/><marker id="arrow"/></defs>
            <use href="#line" marker-end="url(#arrow)"/><text>Cost &amp; count</text>
            <style>body{display:none}</style><script>bad()</script>
            <foreignObject><p>hidden payload</p></foreignObject><use href="https://invalid.example/a"/>
            </svg>"##;
        let (dir, args) = generic_consumer(
            "# Guide\n\n[![Light](view.svg#gh-light-mode-only)](view.svg)\n![Dark](view.svg#gh-dark-mode-only)\n",
            &[("view.svg", image)],
        );
        run(&args)?;
        let guide = dir.0.join("stage/guide");
        let page = fs::read_to_string(guide.join("index.html"))?;
        assert_eq!(
            fs::read(guide.join("assets/source/view.svg"))?,
            image.as_slice()
        );
        assert_eq!(
            page.matches(r#"<figure class="guide-svg-embed""#).count(),
            2
        );
        for (index, variant) in [(1, "light"), (2, "dark")] {
            assert!(page.contains(&format!(r#"data-theme-variant="{variant}""#)));
            assert!(page.contains(&format!(r#"id="guide-svg-{index}-line""#)));
            assert!(page.contains(&format!(r##"href="#guide-svg-{index}-line""##)));
            assert!(page.contains(&format!("url(#guide-svg-{index}-arrow)")));
        }
        assert_eq!(page.matches("<text>Cost &amp; count</text>").count(), 2);
        for unsafe_part in [
            "bad()",
            "body{display:none}",
            "hidden payload",
            "invalid.example",
            "view.svg\"",
        ] {
            assert!(!page.contains(unsafe_part), "{unsafe_part}");
        }
        Ok(())
    }

    #[test]
    fn exchanged_diagrams_share_native_scopes_but_plain_code_stays_literal()
    -> Result<(), Box<dyn std::error::Error>> {
        let input = "# View\n\n```regen-mermaid\nflowchart LR\nA --> B\n```\n\n\
            ```regen-plantuml\n@startuml\nrectangle \"Read\" as A\nrectangle \"Write\" as B\nA --> B\n@enduml\n```\n\n\
            ```mermaid\nnot a diagram\n```\n\n```plantuml\nalso literal\n```\n";
        let (dir, args) = generic_consumer(input, &[]);
        run(&args)?;
        let guide = dir.0.join("stage/guide");
        let page = fs::read_to_string(guide.join("index.html"))?;
        assert!(guide.join("assets/regen-diagram.js").is_file());
        assert_eq!(page.matches("regen-diagram.js").count(), 1);
        for id in [
            "doc-diagram-1",
            "doc-diagram-2",
            "not a diagram",
            "also literal",
        ] {
            assert!(page.contains(id), "missing {id}");
        }
        let (dir, args) = generic_consumer(
            &input.replace("A --> B\n@enduml", "!include file\n@enduml"),
            &[],
        );
        assert!(matches!(run(&args), Err(e) if e.message.contains("regen-plantuml doc-diagram-2")));
        assert!(!dir.0.join("stage/guide").exists());
        Ok(())
    }

    #[test]
    fn guide_outcomes_keep_code_but_not_authored_html() {
        let table = "\n## Read the guide in order\n\n| Group | Task | Outcome |\n|---|---|---|\n| A | B | `<script>` & <b>names</b> |\n";
        let outcomes = reading_outcomes(table);
        assert_eq!(outcomes, reading_outcomes(&table.replace('\n', "\r\n")));
        assert_eq!(
            outcomes.get("B").map(String::as_str),
            Some("<code>&lt;script&gt;</code> &amp; names")
        );
    }

    #[test]
    fn matrix_fences_keep_the_axes_legend_and_text_offline()
    -> Result<(), Box<dyn std::error::Error>> {
        let example = include_str!("../../../docs/agents/documentation.md")
            .split_once("````markdown\n```regen-matrix\n")
            .and_then(|(_, tail)| tail.split_once("\n```"))
            .ok_or("missing matrix example")?
            .0;
        let fence = format!("```regen-matrix\n{example}\n```\n");
        let (dir, args) = generic_consumer(&format!("# Editions\n\n{fence}\n{fence}"), &[]);
        run(&args)?;
        let guide = dir.0.join("stage/guide");
        let html = fs::read_to_string(guide.join("index.html"))?;
        for asset in ["regen-matrix.css", "regen-matrix.js"] {
            assert!(guide.join("assets").join(asset).is_file());
            assert_eq!(html.matches(asset).count(), 1);
        }
        for n in 1..=2 {
            assert!(html.contains(&format!(
                "tabindex=\"0\" role=\"region\" aria-labelledby=\"doc-matrix-{n}-title\""
            )));
            assert!(html.contains(&format!(
                "aria-labelledby=\"doc-matrix-{n}-r0 doc-matrix-{n}-c0 doc-matrix-{n}-key-Y\""
            )));
        }
        assert!(html.contains("scope=\"col\"><span>Source files</span>"));
        assert!(html.contains("scope=\"row\">Brief</th>"));
        assert!(html.contains(
            "<dt>Brief</dt><dd>Included: Summary</dd><dd>Omitted: Source files [1]</dd>"
        ));
        assert!(
            html.contains("<dt>Archive</dt><dd>Included: Summary [2], Source files [2, 3]</dd>")
        );
        assert!(html.contains("<li id=\"doc-matrix-2-n1\">The brief links to the archive.</li>"));
        let escaped = rendered(&fence.replace("Summary", "<script>&"));
        assert!(escaped.contains("&lt;script&gt;&amp;") && !escaped.contains("<script>"));
        let padded = |size| {
            format!(
                "```regen-matrix\n{example}{}\n```\n",
                " ".repeat(size - example.len() - 1)
            )
        };
        assert!(rendered(&padded(49_152)).contains("<dt>Archive</dt>"));
        let (dir, args) = generic_consumer(&padded(49_153), &[]);
        assert!(
            matches!(run(&args), Err(e) if e.code == "limit_exceeded" && e.message.contains("49152"))
        );
        assert!(!dir.0.join("stage/guide").exists());
        let (dir, args) = generic_consumer(&fence.repeat(33), &[]);
        assert!(matches!(run(&args), Err(e) if e.message.contains("components per page")));
        assert!(!dir.0.join("stage/guide").exists());
        Ok(())
    }

    #[test]
    fn linked_media_keep_name_type_and_exact_bytes_in_the_offline_closure() {
        // Not UTF-8: capture, inventory and copy must stay byte-exact.
        let binary = |seed: u8| vec![seed, 0xff, 0xfe, 0x00, 0x80, 0xc3, 0x28, seed];
        let media: [(&str, &str, Vec<u8>); 7] = [
            ("media/first-run.webm", "video/webm", binary(1)),
            ("media/first-run.mp4", "video/mp4", binary(2)),
            (
                "media/first-run.vtt",
                "text/vtt",
                b"WEBVTT\n\n00:00.000 --> 00:01.000\nStart\n".to_vec(),
            ),
            (
                "media/steps.json",
                "application/json",
                b"{\"steps\":[1,2]}\n".to_vec(),
            ),
            ("media/manual.pdf", "application/pdf", binary(3)),
            ("media/photo.webp", "image/webp", binary(4)),
            ("media/turn.gif", "image/gif", binary(5)),
        ];
        let mut files: Vec<(&str, &[u8])> = media
            .iter()
            .map(|(path, _, bytes)| (*path, bytes.as_slice()))
            .collect();
        files.push((
            "media/product.html",
            b"<script>unexpected()</script>\n".as_slice(),
        ));
        let markdown = concat!(
            "# Guide\n\n",
            "- [ ] Watch the [first run](media/first-run.webm)\n",
            "- [x] Read the [manual](media/manual.pdf)\n\n",
            "[MP4](media/first-run.mp4) [Captions](media/first-run.vtt) [Steps](media/steps.json) [Product](media/product.html)\n\n",
            "![Photo](media/photo.webp) ![Turn](media/turn.gif)\n\n",
            "| Key | Value |\n| --- | --- |\n| a | 1 |\n\n",
            "| Key | Value |\n| --- | --- |\n| b | 2 |\n",
        );
        let (directory, args) = generic_consumer(markdown, &files);
        let stage = directory.0.join("stage");
        let product = run_with(&args, &Inputs::default(), false, &NeverCancel)
            .unwrap()
            .unwrap();
        let html = fs::read_to_string(stage.join("guide/index.html")).unwrap();
        let read = |path: &str| -> Value {
            serde_json::from_slice(&fs::read(stage.join(path)).unwrap()).unwrap()
        };
        let (report, packet, adapter) = (
            read("guide/regen-site.json"),
            read("guide/offline-packet.json"),
            read("adapter.json"),
        );
        let payload = |inventory: &Value, destination: &str| -> Value {
            inventory["payloads"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["destination"] == destination)
                .unwrap()["artifact"]
                .clone()
        };
        for (path, media_type, bytes) in &media {
            let destination = format!("assets/source/{path}");
            let digest = sha256(bytes);
            assert_eq!(
                &fs::read(stage.join("guide").join(&destination)).unwrap(),
                bytes
            );
            assert!(
                !stage
                    .join("guide")
                    .join(format!("{destination}.txt"))
                    .exists()
            );
            assert!(html.contains(&format!("=\"{destination}\"")));
            for inventory in [&report, &packet] {
                let artifact = payload(inventory, &destination);
                assert_eq!(artifact["media_type"], *media_type);
                assert_eq!(artifact["sha256"], digest);
                assert_eq!(artifact["bytes"], bytes.len());
            }
            let original = format!("original/{path}");
            let resource = adapter["resources"]
                .as_array()
                .unwrap()
                .iter()
                .find(|resource| resource["name"] == original.as_str())
                .unwrap();
            assert_eq!(resource["artifact"]["media_type"], *media_type);
            assert_eq!(resource["artifact"]["sha256"], digest);
            let file = product
                .inventory
                .files
                .iter()
                .find(|file| file.path == format!("guide/{destination}"))
                .unwrap();
            assert_eq!(
                (file.media_type.as_str(), file.sha256.as_str(), file.bytes),
                (*media_type, digest.as_str(), bytes.len() as u64)
            );
        }
        // Linked HTML stays inert source text beside its original name.
        assert!(html.contains("href=\"assets/source/media/product.html.txt\""));
        assert!(
            !stage
                .join("guide/assets/source/media/product.html")
                .exists()
        );
        assert_eq!(
            payload(&packet, "assets/source/media/product.html.txt")["media_type"],
            "text/plain"
        );
        // Accessible names survive native site rendering unchanged.
        assert!(html.contains(
            "<input disabled=\"\" type=\"checkbox\" aria-label=\"Watch the first run\"/>"
        ));
        assert!(html.contains(
            "<input disabled=\"\" type=\"checkbox\" checked=\"\" aria-label=\"Read the manual\"/>"
        ));
        assert!(
            html.contains("aria-label=\"Reference table: Guide\"")
                && html.contains("aria-label=\"Reference table: Guide (2)\"")
        );
        // The development service admits the complete inventory under its
        // closed media selection and binds the same bytes.
        product
            .inventory
            .verify(
                &HostRoot::authorize(&stage).unwrap(),
                &service::Limits::documentation(),
                &NeverCancel,
            )
            .unwrap();
    }
    fn bounded(args: &[std::ffi::OsString]) -> Vec<std::ffi::OsString> {
        ["--capacity", "bounded"]
            .into_iter()
            .map(Into::into)
            .chain(args.iter().cloned())
            .collect()
    }
    #[test]
    fn ceilings_keep_the_bounded_values_and_scale_with_the_capacity() {
        use regen_core::capacity::SiteCapacity;
        assert_eq!(Ceilings::of(&Limits::bounded()), BOUNDED);
        assert_eq!(
            BOUNDED,
            Ceilings {
                markdown: 1_048_576,
                attachment: 1_048_576,
                normalized: 2_097_152
            }
        );
        assert_eq!(
            Ceilings::of(&SiteCapacity::LargeV1.limits()),
            Ceilings {
                markdown: 4_194_304,
                attachment: 4_194_304,
                normalized: 8_388_608
            }
        );
        assert_eq!(
            Ceilings::of(&SiteCapacity::LargeV2.limits()),
            Ceilings {
                markdown: 16_777_216,
                attachment: 16_777_216,
                normalized: 33_554_432
            }
        );
    }
    #[test]
    fn footer_notice_limit_applies_before_and_after_escaping()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = Directory::new();
        let root = &directory.0;
        fs::create_dir(root.join("kit"))?;
        fs::write(root.join("regen.project.json"), json!({
            "format":"regen.project/2","kind":"guide","config":"guide.json","resources":{},
            "input":null,"template":"text.tera","libraries":{"kit":"kit"},"shell":"kit","output":"out"
        }).to_string())?;
        fs::write(root.join("guide.json"), json!({
            "format":"regen.guide-selection/1","supplementary_roots":[],"excluded_components":[],
            "pages":[{"source":"one.md","title":"Guide","slug":"","id":"guide"}]
        }).to_string())?;
        fs::write(root.join("one.md"), "# Guide\n")?;
        fs::write(root.join("text.tera"), "Plain edition")?;
        fs::write(
            root.join("kit/library.json"),
            json!({
                "format":"regen.component-library/1","id":"kit","version":"1.0.0","license":"MIT",
                "notices":["NOTICE.txt"],"shell":{"page_template":"reader/page.html"},
                "components":{"reader":{"templates":{"page.html":"page.html"}}}
            })
            .to_string(),
        )?;
        fs::write(
            root.join("kit/page.html"),
            r#"<!doctype html><html><head><title>{{ page.title }}</title></head><body>{{ page.data.body | safe }}</body></html>"#,
        )?;
        let args = crate::Args::parse(vec![
            "run".into(),
            "--root".into(),
            root.display().to_string(),
            "--limit".into(),
            "normalized_bytes=4096".into(),
        ])?;
        let build = || crate::project_cli::run(&args, &Limits::bounded());
        let notice = root.join("kit/NOTICE.txt");
        for text in ["x".repeat(4097), "&".repeat(2048)] {
            fs::write(&notice, text)?;
            let error = build().err().ok_or("expected notice limit refusal")?;
            assert_eq!(
                error.disposition,
                regen_core::contracts::Disposition::LimitExceeded
            );
            for part in [
                "kit/NOTICE.txt",
                "ceiling of 4096 bytes",
                "limits.normalized_bytes",
                "--limit normalized_bytes=VALUE",
            ] {
                assert!(error.message.contains(part), "{part}: {}", error.message);
            }
        }
        fs::write(notice, "x".repeat(2048))?;
        assert_eq!(build()?.1, 0);
        Ok(())
    }
    #[test]
    fn linked_media_above_the_bounded_attachment_ceiling_are_refused_naming_large_which_installs_them()
     {
        let large = vec![0u8; BOUNDED.attachment as usize + 1];
        let (directory, args) =
            generic_consumer("[Large](large.webm)\n", &[("large.webm", large.as_slice())]);
        let error = run(&bounded(&args)).unwrap_err();
        assert_eq!(
            error.disposition,
            regen_core::contracts::Disposition::LimitExceeded
        );
        for part in [
            "README.md",
            "large.webm",
            "ceiling of 1048576 bytes",
            "the large capacity admits up to 16777216 bytes (--capacity large)",
        ] {
            assert!(error.message.contains(part), "{part}: {}", error.message);
        }
        assert!(!directory.0.join("stage/guide").exists());
        // The documentation commands default to the large capacity.
        run(&args).unwrap();
        assert_eq!(
            fs::read(directory.0.join("stage/guide/assets/source/large.webm")).unwrap(),
            large
        );
        // Above the large ceiling no named capacity admits it.
        let larger = vec![0u8; 16_777_216 + 1];
        let (directory, args) = generic_consumer(
            "[Larger](larger.webm)\n",
            &[("larger.webm", larger.as_slice())],
        );
        let error = run(&args).unwrap_err();
        assert!(
            error.message.contains("no named capacity admits more"),
            "{}",
            error.message
        );
        assert!(!directory.0.join("stage/guide").exists());
    }
    #[test]
    fn a_page_normalized_above_two_mebibytes_is_built_under_large_and_named_under_bounded() {
        // About 2.4 MB of Markdown, 2.7 MB of normalized body: above every
        // bounded ceiling, within the large ones.
        let markdown: String = (0..60_000)
            .map(|index| format!("Paragraph {index} of a long guide page.\n\n"))
            .collect();
        let (directory, args) = generic_consumer(&markdown, &[]);
        let error = run(&bounded(&args)).unwrap_err();
        assert!(
            error.message.contains("--capacity large"),
            "{}",
            error.message
        );
        assert!(!directory.0.join("stage/guide").exists());
        run(&args).unwrap();
        let page = fs::read_to_string(directory.0.join("stage/guide/index.html")).unwrap();
        assert!(
            page.len() > 2_097_152 && page.contains("Paragraph 59999 of a long guide page."),
            "{}",
            page.len()
        );
        // Within the bounded Markdown ceiling, a body above the bounded normalized
        // ceiling: refused by that ceiling, naming its size and the large capacity.
        let source = "& ".repeat(700_000);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"));
        let inputs = Inputs::default();
        let root = InputRoot::authorize(path, &inputs).unwrap();
        let pages = vec![Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: "README.md".into(),
            title: "A".into(),
            slug: "".into(),
            id: "a".into(),
        }];
        let mut closure = Closure {
            blobs: Vec::new(),
            total: 0,
        };
        let mut assets = BTreeMap::new();
        let limits = Limits::bounded();
        let mut adapter = Adapter {
            regen_brand: false,
            root: &root,
            inputs: &root,
            path,
            pages: &pages,
            closure: &mut closure,
            assets: &mut assets,
            showcases: &mut BTreeMap::new(),
            rewrites: Vec::new(),
            diagram_palette: None,
            includes: &NO_INCLUDES,
            identifiers: None,
            pending: &mut Default::default(),
            excluded_components: &[],
            missing_links: MissingLinks::Refuse,
            included: Vec::new(),
            components: BTreeSet::new(),
            embeds: Default::default(),
            layout: true,
            limits: &limits,
            routing: None,
        };
        let error = adapter.markdown(&pages[0], &source).unwrap_err();
        for part in [
            "normalized documentation body of ",
            "ceiling of 2097152 bytes",
            "--capacity large",
        ] {
            assert!(error.message.contains(part), "{part}: {}", error.message);
        }
    }
    #[test]
    fn missing_stage_names_the_path_and_the_requirement() {
        let (directory, mut args) = generic_consumer("# Guide\n", &[]);
        let missing = directory.0.join("absent-stage");
        args[2] = missing.clone().into_os_string();
        let error = run(&args).unwrap_err();
        assert_eq!(error.code, "docs_output");
        assert!(error.message.contains(missing.to_str().unwrap()));
        assert!(error.message.contains("must be an existing directory"));
        assert!(error.message.contains("guide/ inside it must be new"));
        assert!(!missing.exists());
        // A file is not a stage either; an existing stage with guide/ still refuses.
        fs::write(&missing, b"").unwrap();
        assert!(run(&args).unwrap_err().message.contains("not a directory"));
        let stage = directory.0.join("stage");
        args[2] = stage.clone().into_os_string();
        fs::create_dir(stage.join("guide")).unwrap();
        assert_eq!(run(&args).unwrap_err().message, "guide output must be new");
    }
    #[test]
    fn fences_in_known_languages_are_classified_and_others_keep_the_parser_rendering() {
        let body = rendered(
            "```rust,ignore\nfn main() {}\n```\n\n```cobol\nDISPLAY 1 < 2\n```\n\n```python\nprint(1 < 2)\n```\n\n```\nbare\n```\n\n    indented\n",
        );
        assert!(body.contains("<pre><code class=\"language-rust,ignore\" data-syntax=\"rust\"><span class=\"tk-kw\">fn</span> <span class=\"tk-fn\">main</span>() {}\n</code></pre>"));
        assert!(
            body.contains("<pre><code class=\"language-cobol\">DISPLAY 1 &lt; 2\n</code></pre>")
        );
        assert!(body.contains("<pre><code class=\"language-python\" data-syntax=\"python\"><span class=\"tk-fn\">print</span>(<span class=\"tk-num\">1</span> <span class=\"tk-op\">&lt;</span> <span class=\"tk-num\">2</span>)\n</code></pre>"));
        assert!(
            body.contains("<pre><code>bare\n</code></pre>")
                && body.contains("<pre><code>indented\n</code></pre>")
        );
        // Above the highlighter's size bound a block keeps the parser's plain text.
        let lines = regen_render::syntax::MAX_SOURCE_BYTES / 7 + 1;
        let body = rendered(&format!("```sh\n{}```\n", "echo a\n".repeat(lines)));
        assert!(body.starts_with("<pre><code class=\"language-sh\">echo a\n"));
        assert!(
            !body.contains("data-syntax")
                && !body.contains("<span")
                && body.matches("echo a\n").count() == lines
        );
    }
    fn check_footer_notices(
        stage: &Path,
        html: &str,
        font_base: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let footer = html
            .split_once(r#"<p class="footer-notices">"#)
            .and_then(|(_, tail)| tail.split_once("</p>"))
            .ok_or("missing footer")?
            .0
            .replace("&#x2F;", "/");
        let mut remaining = footer.as_str();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let font = format!(
            "{font_base}{}/terminess-OFL.txt",
            regen_render::fonts::sha256()
        );
        for (slug, title, source, raw) in [
            (
                "notices",
                "Notices",
                "libraries/regen-docs/newbrand/NOTICE.txt",
                "../../assets/newbrand/NOTICE.txt",
            ),
            (
                "ibm-plex-sans-license",
                "IBM Plex Sans license",
                "libraries/regen-docs/newbrand/fonts/ibm-plex-sans-OFL.txt",
                "../../assets/newbrand/fonts/ibm-plex-sans-OFL.txt",
            ),
            (
                "terminess-license",
                "Terminess license",
                "crates/regen-render/src/fonts/terminess-OFL.txt",
                font.as_str(),
            ),
            (
                "font-notices",
                "Font notices",
                "libraries/regen-docs/font-notices.txt",
                "../../assets/font-notices.txt",
            ),
        ] {
            let route = format!("footer-notices/{slug}/index.html");
            remaining = remaining
                .split_once(&format!(r#"<a href="{route}">{title}</a>"#))
                .ok_or_else(|| format!("missing {title} in {footer}"))?
                .1;
            let notice = fs::read_to_string(stage.join("guide").join(route))?;
            let nav = notice
                .split_once(r#"<nav aria-label="Documentation">"#)
                .and_then(|(_, tail)| tail.split_once("</nav>"))
                .ok_or("missing navigation")?
                .0;
            assert!(
                nav.contains(">Guide</a>")
                    && !nav.contains("aria-current")
                    && !nav.contains("footer-notices")
            );
            assert!(notice.contains(&format!(r#"aria-current="page">{title}</a>"#)));
            assert!(notice.contains(&format!(r#"<p class="verbatim-file-hint" data-icon="document"><span>Verbatim rendering of text file <code>{source}</code> (<a href="{raw}">raw text</a>).</span></p>"#)));
            let mut escaped = String::new();
            regen_render::terms::escape_text(&mut escaped, &fs::read_to_string(root.join(source))?);
            assert!(notice.contains(&format!(
                r#"<pre class="verbatim-file-box"><code>{escaped}</code></pre>"#
            )));
        }
        Ok(())
    }

    #[test]
    fn live_complete_evidence_keeps_notice_pages_in_the_served_guide()
    -> Result<(), Box<dyn std::error::Error>> {
        let (directory, args) = generic_consumer("# Guide\n", &[]);
        let mut catalog = None;
        let product = run_selected(
            &args,
            &generation(None, Records::Complete)?.for_preview(),
            Records::Complete,
            None,
            None,
            &Inputs::default(),
            Pass::Live(&mut catalog),
            &NeverCancel,
        )?
        .ok_or("guide products")?;
        catalog.ok_or("live inspection")??;
        assert_eq!(
            product
                .inventory
                .files
                .iter()
                .filter(|file| file.path.starts_with("guide/footer-notices/")
                    && file.path.ends_with("/index.html"))
                .count(),
            4
        );
        let stage = directory.0.join("stage");
        check_footer_notices(
            &stage,
            &fs::read_to_string(stage.join("guide/index.html"))?,
            "../../assets/fonts/",
        )
    }

    #[test]
    fn the_shell_carries_plex_and_the_terminess_subset_with_their_licenses()
    -> Result<(), Box<dyn std::error::Error>> {
        let (directory, args) = generic_consumer(
            "# Guide\n\n```sh\nregen documentation <SOURCE_ROOT> --flag # note\n```\n\n```text\nplain <b>\n```\n",
            &[],
        );
        run(&args).unwrap();
        let stage = directory.0.join("stage");
        let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let fonts = [
            "companion-provenance.json",
            "ibm-plex-sans-OFL.txt",
            "ibm-plex-sans-normal-variable.woff2",
        ];
        for name in fonts {
            assert_eq!(
                fs::read(stage.join("guide/assets/newbrand/fonts").join(name)).unwrap(),
                fs::read(renderer.join("crates/regen-render/src/fonts").join(name)).unwrap()
            );
        }
        // Exactly these fonts and notices travel with a generated guide; the complete
        // Terminess master never does.
        let listing = |path: &Path| {
            let mut names: Vec<_> = fs::read_dir(path)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        assert_eq!(listing(&stage.join("guide/assets/newbrand/fonts")), fonts);
        let adapter: Value =
            serde_json::from_slice(&fs::read(stage.join("adapter.json")).unwrap()).unwrap();
        let sources: Vec<_> = adapter["renderer_shell_sources"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(fonts.iter().all(|name| {
            sources.contains(&format!("libraries/regen-docs/newbrand/fonts/{name}").as_str())
        }));
        // The subset, its coverage, provenance, licence and notices sit in one
        // content-addressed directory that regen-fonts.css names.
        let subset = stage
            .join("guide/assets")
            .join(regen_render::fonts::directory(
                regen_render::fonts::LOCAL_BASE,
            ));
        let mut expected: Vec<_> = regen_render::fonts::files()
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .collect();
        expected.sort();
        assert_eq!(listing(&subset), expected);
        for (name, bytes) in regen_render::fonts::files() {
            assert_eq!(fs::read(subset.join(name)).unwrap(), bytes);
        }
        assert_eq!(
            fs::read_to_string(stage.join("guide/assets/regen-fonts.css")).unwrap(),
            regen_render::fonts::font_face_css(regen_render::fonts::LOCAL_BASE).unwrap()
        );
        assert_eq!(
            fs::read_to_string(stage.join("guide/assets/regen-syntax.css")).unwrap(),
            regen_render::syntax::STYLESHEET
        );
        assert!(
            !fs::read_to_string(stage.join("guide/assets/docs.css"))
                .unwrap()
                .contains("terminess-nerd-font-mono-regular.woff2")
        );
        assert!(!stage.join("guide/assets/fonts.css").exists());
        // Classified fences survive native site rendering; other fences are unchanged.
        let html = fs::read_to_string(stage.join("guide/index.html")).unwrap();
        // Tera escapes `/` in attribute values.
        let attribute = |value: &str| format!("href=\"{}\"", value.replace('/', "&#x2F;"));
        for icon in ["favicon.ico", "r1-tile.svg", "touch.png"] {
            let path = format!("assets/newbrand/{icon}");
            assert!(stage.join("guide").join(&path).is_file());
            assert!(html.contains(&attribute(&path)), "{path}");
        }
        assert!(
            html.contains(&attribute("assets/regen-fonts.css"))
                && html.contains(&attribute("assets/regen-syntax.css")),
            "{html}"
        );
        assert!(html.contains("<pre><code class=\"language-sh\" data-syntax=\"sh\"><span class=\"tk-fn\">regen</span> documentation <span class=\"tk-var\">&lt;SOURCE_ROOT&gt;</span> <span class=\"tk-flag\">--flag</span> <span class=\"tk-comment\"># note</span>\n</code></pre>"));
        assert!(html.contains("<pre><code class=\"language-text\">plain &lt;b&gt;\n</code></pre>"));
        check_footer_notices(&stage, &html, "../../assets/fonts/")
    }
    #[test]
    fn a_shared_font_base_loads_the_subset_from_its_content_address_and_ships_no_font()
    -> Result<(), Box<dyn std::error::Error>> {
        let (directory, args) = generic_consumer("# Guide\n", &[]);
        let shared = "https://critx.ai/shared/fonts/";
        let mut selected: Vec<std::ffi::OsString> = vec!["--font-base-url".into(), shared.into()];
        selected.extend(args.iter().cloned());
        run(&selected).unwrap();
        let stage = directory.0.join("stage");
        assert!(!stage.join("guide/assets/fonts").exists());
        let css = fs::read_to_string(stage.join("guide/assets/regen-fonts.css")).unwrap();
        assert!(css.contains(&format!(
            "url(\"{shared}{}/terminess-nerd-font-mono-regular.woff2\")",
            regen_render::fonts::sha256()
        )));
        let html = fs::read_to_string(stage.join("guide/index.html")).unwrap();
        check_footer_notices(&stage, &html, shared)?;
        for refused in [
            "http://critx.ai/shared/fonts/",
            "../shared/fonts/",
            "https://critx.ai/shared/fonts",
        ] {
            let (_directory, args) = generic_consumer("# Guide\n", &[]);
            let mut selected: Vec<std::ffi::OsString> =
                vec!["--font-base-url".into(), refused.into()];
            selected.extend(args.iter().cloned());
            assert_eq!(
                run(&selected).unwrap_err().code,
                "docs_font_base",
                "{refused}"
            );
        }
        Ok(())
    }
    #[test]
    fn relative_routes_and_escape_boundary() {
        assert_eq!(
            relative("architecture/index.html", "regen-core/index.html"),
            "../regen-core/index.html"
        );
        assert_eq!(
            resolve("docs/baseline.md", "../README.md").unwrap(),
            "README.md"
        );
        assert!(resolve("README.md", "../../private").is_err());
        assert!(resolve("README.md", "%2e%2e/private").is_err());
    }
    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), &target).unwrap();
            }
        }
    }
    /// A copy of examples/glossary with `changes` written over it, its prepared
    /// pages, and the arguments that name its glossary.
    fn glossary_guide(changes: &[(&str, &str)]) -> (Directory, Vec<std::ffi::OsString>) {
        let renderer = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let directory = Directory::new();
        let [source, inputs, stage] =
            ["source", "inputs", "stage"].map(|name| directory.0.join(name));
        copy_tree(&renderer.join("examples/glossary"), &source);
        for path in [&inputs, &stage] {
            fs::create_dir(path).unwrap();
        }
        for (path, text) in changes {
            fs::create_dir_all(source.join(path).parent().unwrap()).unwrap();
            fs::write(source.join(path), text).unwrap();
        }
        let selection: Value =
            serde_json::from_slice(&fs::read(source.join("docs/guide-pages.json")).unwrap())
                .unwrap();
        fs::write(
            inputs.join("pages.json"),
            encode(&selection["pages"]).unwrap(),
        )
        .unwrap();
        let args = [
            "--glossary",
            "docs/glossary.json",
            "--glossary-page",
            "p03-glossary",
        ]
        .into_iter()
        .map(std::ffi::OsString::from)
        .chain([source, inputs, stage, renderer.to_owned()].map(PathBuf::into_os_string))
        .collect();
        (directory, args)
    }
    #[test]
    fn a_glossary_marks_prose_resolves_references_and_fills_its_page() -> Result<(), &'static str> {
        let (directory, args) = glossary_guide(&[]);
        run(&args).unwrap();
        let stage = directory.0.join("stage");
        let read = |path: &str| fs::read_to_string(stage.join(path)).unwrap();
        let mark = |id: &str, text: &str| {
            format!("<span class=\"regen-term\" data-term=\"{id}\">{text}</span>")
        };
        let home = read("guide/index.html");
        // Prose, list items and table cells carry inert marks with their own spelling.
        for (id, text) in [
            ("packet", "packet"),
            ("packet", "Packets"),
            ("manifest", "manifest"),
            ("assumption-of-use", "assumptions of use"),
            ("assumption-of-use", "AoU"),
            ("aou-1", "AoU-1"),
            ("aou-2", "AoU-2"),
            ("element", "element"),
            ("root", "roots"),
            ("gsn", "GSN"),
            ("assurance-case", "assurance case"),
        ] {
            assert!(home.contains(&mark(id, text)), "{id} {text}");
        }
        // Never in headings, code, links, a protected phrase or the other sense of a word.
        assert!(home.contains("<h1 id=\"hand-over-a-packet\">Hand over a packet</h1>"));
        assert!(
            home.contains("<code>packet.json</code>")
                && home.contains("examine with trust roots you obtained")
        );
        assert!(!home.contains("data-term=\"element-of-an-argument\""));
        // Explicit references, written either way, link the entry.
        assert!(home.contains("The <a class=\"regen-term-ref\" data-term=\"critic\" href=\"glossary/index.html#critic\">critic</a> who reviewed"));
        assert!(home.contains("the <a class=\"regen-term-ref\" data-term=\"critic\" href=\"glossary/index.html#critic\">critic's verdict</a> covers"));
        assert!(!home.contains("[[critic"));
        // The page tells the component where the glossary is and which entries do not apply.
        assert!(home.contains("<main id=\"content\" tabindex=\"-1\" data-regen-terms-glossary=\"glossary&#x2F;index.html\" data-regen-terms-exclude=\"element-of-an-argument\">"), "{home}");
        assert!(home.contains("data-regen-terms-settings hidden"));
        for asset in ["regen-terms.css", "regen-terms.js", "regen-terms-data.js"] {
            assert!(home.contains(&format!("assets&#x2F;{asset}")), "{asset}");
            assert!(stage.join("guide/assets").join(asset).is_file(), "{asset}");
        }
        assert!(
            read("guide/assets/regen-terms-data.js")
                .contains("window.RegenTermsData = {\"format\":\"regen.glossary-data/1\"")
        );
        // Under docs/case/ the other sense applies; a link to an entry is a term reference.
        let argument = read("guide/argument/index.html");
        assert!(
            argument.contains(&mark("element-of-an-argument", "element"))
                && !argument.contains("data-term=\"element\"")
        );
        assert!(argument.contains("<a class=\"regen-term-ref\" data-term=\"assumption-of-use\" href=\"../glossary/index.html#assumption-of-use\">glossary</a>"));
        // The glossary page: the introduction, then the entries grouped by domain, each its own anchor.
        let glossary = read("guide/glossary/index.html");
        assert!(glossary.contains("data-regen-terms-glossary=\"\""));
        assert!(
            glossary.contains("<h2 id=\"handoff\">The handoff</h2>")
                && glossary.contains("<h2 id=\"other-terms\">Other terms</h2>")
        );
        for id in [
            "packet",
            "manifest",
            "root",
            "element",
            "element-of-an-argument",
            "assurance-case",
            "gsn",
            "assumption-of-use",
            "aou-1",
            "aou-2",
            "critic",
        ] {
            assert_eq!(glossary.matches(&format!("<div class=\"regen-glossary-entry\" id=\"{id}\" data-regen-term-entry=\"{id}\"")).count(), 1, "{id}");
        }
        assert!(
            glossary.find("The terms of this example").unwrap()
                < glossary.find("<section class=\"regen-glossary\"").unwrap()
        );
        // An entry's body links beside the glossary file; its own term stays unmarked there.
        assert!(
            glossary.contains(
                "See the <a href=\"../index.html\">handoff guide</a> for a worked example."
            )
        );
        assert!(glossary.contains("<p>A packet is examined as a whole"));
        assert!(glossary.contains("Defined in <a href=\"../index.html\">Handoff guide</a>"));
        let staged = read("guide/assets/source/docs/glossary.json");
        let (source, _) = glossary
            .split_once(r#"<dl id="regen-documentation-source-path">"#)
            .and_then(|(_, tail)| tail.split_once("</dl>"))
            .ok_or("missing source and route")?;
        assert!(source.contains("<dt>Glossary source</dt>"));
        assert!(source.contains(&format!(
            r#"<dd><a href="..&#x2F;assets&#x2F;source&#x2F;docs&#x2F;glossary.json">docs&#x2F;glossary.json</a> ({} bytes, SHA-256 <code>{}</code>)</dd>"#,
            staged.len(),
            sha256(staged.as_bytes())
        )));
        assert!(!home.contains("<dt>Glossary source</dt>"));
        // The build record: identity, counts, the page, annotations per page and no diagnostics.
        let adapter: Value =
            serde_json::from_slice(&fs::read(stage.join("adapter.json")).unwrap()).unwrap();
        let record = &adapter["glossary"];
        assert_eq!(
            record["sha256"],
            sha256(&fs::read(directory.0.join("source/docs/glossary.json")).unwrap())
        );
        assert_eq!(
            (record["entries"].as_u64(), record["instances"].as_u64()),
            (Some(11), Some(2))
        );
        assert_eq!(
            record["page"],
            json!({"id":"p03-glossary","source":"docs/glossary.md","route":"glossary/index.html"})
        );
        assert_eq!(
            record["selection"],
            json!({"source":"docs/glossary.json","page":"p03-glossary"})
        );
        assert_eq!(record["annotations"].as_array().unwrap().len(), 3);
        assert_eq!(record["annotations"][0]["references"], 2);
        assert_eq!(record["diagnostics"], json!([]));
        assert_eq!(adapter["pages"][0]["terms"]["references"], 2);
        let page: Value = serde_json::from_slice(
            &fs::read(stage.join("native-inputs/pages/p01-handoff.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(page["data"]["terms"]["exclude"], "element-of-an-argument");
        Ok(())
    }
    #[test]
    fn table_references_keep_cells_and_original_source_coordinates()
    -> Result<(), Box<dyn std::error::Error>> {
        let source = concat!(
            "# Guide\r\n\r\nOutside [[packet|one]] and `[[missing|code]]`.\r\n\r\n",
            "| Item | Detail |\r\n| --- | --- |\r\n",
            "| [[packet|Päck & Co]] + [[critic|two]] | end |\r\n",
            "| `[[missing|code]]` | a\\|b |\r\n",
            "| \\[[missing|literal]] | [[packet\\|three]] |\r\n",
            "| [[not-an-id]] | <i title=\"[[missing|raw]]\"> |\r\n\r\n",
            "> Before <span\r\n> title=\"a\\|b\"> after\r\n\r\n",
            "## After\r\n\r\n```regen-include\r\nrows\r\n```\r\n\r\n",
            "```\r\n[[missing|fenced]]\r\n```\r\n",
        );
        // A trailing prose reference keeps the probe running to its last event.
        let probe = "Title\n\nMore [[packet|one]]\n";
        let count = Parser::new_ext(&probe.replace('|', ":"), options()).count() as u64;
        assert_eq!(table_markdown(probe, count, options())?.0, probe);
        assert!(
            matches!(table_markdown(probe, count - 1, options()), Err(error)
            if error.code == "limit_exceeded" && error.message == "documentation Markdown event count")
        );
        let rows = "Left | Right\n--- | ---\nfirst | **[[critic|last]]**\n";
        let (dir, args) = glossary_guide(&[("docs/index.md", source), ("rows.md", rows)]);
        fs::write(
            dir.0.join("inputs").join(SETTINGS),
            br#"{"format":"regen.guide-settings/1","includes":{"rows":{"source":"rows.md"}}}"#,
        )?;
        run(&args)?;
        let stage = dir.0.join("stage");
        let body = fs::read_to_string(stage.join("guide/index.html"))?;
        assert!(body.contains("title=\"a\\|b\"&gt; after"));
        assert!(!body.contains("&gt; title=\"a\\|b\""));
        let link = |id: &str, label: &str| {
            format!(
                "<a class=\"regen-term-ref\" data-term=\"{id}\" href=\"glossary/index.html#{id}\">{label}</a>"
            )
        };
        assert!(body.contains(&format!(
            "Outside {} and <code>[[missing|code]]</code>",
            link("packet", "one")
        )));
        assert!(body.contains(&format!(
            "<td>{} + {}</td><td>end</td>",
            link("packet", "Päck &amp; Co"),
            link("critic", "two")
        )));
        assert!(body.contains("<td><code>[[missing|code]]</code></td><td>a|b</td>"));
        assert!(body.contains(&format!(
            "<td>[[missing|literal]]</td><td>{}</td>",
            link("packet", "three")
        )));
        assert!(
            body.contains("<td>[[not-an-id]]</td><td>&lt;i title=\"[[missing|raw]]\"&gt;</td>")
        );
        assert!(body.contains(&format!(
            "<td>first</td><td><strong>{}</strong></td>",
            link("critic", "last")
        )));
        assert!(body.contains("<pre><code>[[missing|fenced]]\n</code></pre>"));
        let adapter: Value = serde_json::from_slice(&fs::read(stage.join("adapter.json"))?)?;
        let page = adapter.pointer("/pages/0").ok_or("missing guide page")?;
        assert_eq!(page.pointer("/terms/references"), Some(&json!(5)));
        assert_eq!(
            page.pointer("/includes/0/output_sha256"),
            Some(&json!(sha256(rows.as_bytes())))
        );
        let heading = page
            .pointer("/heading_ranges/1")
            .ok_or("missing second heading")?;
        let start = usize::try_from(
            heading
                .get("source_start")
                .and_then(Value::as_u64)
                .ok_or("heading start")?,
        )?;
        let end = usize::try_from(
            heading
                .get("source_end")
                .and_then(Value::as_u64)
                .ok_or("heading end")?,
        )?;
        assert_eq!(source.get(start..end), Some("## After\r\n"));
        assert_eq!(
            fs::read(stage.join("guide/assets/source/docs/index.md.txt"))?,
            source.as_bytes()
        );
        Ok(())
    }
    #[test]
    fn a_form_left_ambiguous_on_a_page_is_unmarked_and_reported() {
        // Contexts whose overlap exceeds the decoder's budget: both entries are
        // admitted, and on a page where both apply "review" is not guessed.
        let glossary = r#"{"format":"regen.glossary/1","id":"g","title":"G","language":"en","entries":[
            {"id":"review-one","term":"review","forms":{},"match":"auto","contexts":["*a??????????????"],"definition":"One.","domains":[],"level":"basic","related":[]},
            {"id":"review-two","term":"review","forms":{},"match":"auto","contexts":["*a??????????????*"],"definition":"Two.","domains":[],"level":"basic","related":[]}]}"#;
        let pages = r#"{"format":"regen.guide-selection/1","pages":[
            {"source":"docs/a12345678901.md","title":"A","slug":"","id":"p01"},
            {"source":"docs/glossary.md","title":"Glossary","slug":"glossary","id":"p03-glossary"}],
            "supplementary_roots":[],"excluded_components":[]}"#;
        let (directory, args) = glossary_guide(&[
            ("docs/glossary.json", glossary),
            ("docs/guide-pages.json", pages),
            ("docs/a12345678901.md", "A review here, a review there.\n"),
        ]);
        run(&args).unwrap();
        let html = fs::read_to_string(directory.0.join("stage/guide/index.html")).unwrap();
        assert!(html.contains("<p>A review here, a review there.</p>"));
        let adapter: Value =
            serde_json::from_slice(&fs::read(directory.0.join("stage/adapter.json")).unwrap())
                .unwrap();
        assert_eq!(
            adapter["glossary"]["diagnostics"],
            json!([{"kind":"ambiguous_form","page":"docs/a12345678901.md","text":"review","entries":["review-one","review-two"],"occurrences":2}])
        );
        assert_eq!(
            adapter["glossary"]["undecided_overlaps"],
            json!([{"entries":["review-one","review-two"],"form":"review"}])
        );
    }
    #[test]
    fn unresolved_or_misplaced_references_refuse_the_build()
    -> Result<(), Box<dyn std::error::Error>> {
        for (changes, expected) in [
            (
                vec![("docs/index.md", "See [the thing](term:nothing).\n")],
                "term:nothing names no glossary entry",
            ),
            (
                vec![("docs/index.md", "See [[nothing|the thing]].\n")],
                "[[nothing|the thing]] names no glossary entry",
            ),
            (
                vec![("docs/index.md", "## The [[packet|packet]]\n")],
                "not admitted in a heading",
            ),
            (
                vec![("docs/index.md", "A [[packet|packet] here.\n")],
                "is not closed with ]]",
            ),
            (
                vec![("docs/index.md", "A | B\n--- | ---\nx | [[missing|last]]\n")],
                "[[missing|last]] names no glossary entry",
            ),
            (
                vec![("docs/index.md", "A | B\n--- | ---\n[[packet|open | b\n")],
                "is not closed with ]]",
            ),
            (
                vec![("docs/index.md", "[[packet|A]] | B\n--- | ---\nx | y\n")],
                "not admitted in a heading, link, image text or table head",
            ),
            (
                vec![(
                    "docs/index.md",
                    "A | B\n--- | ---\n<https://example.org/[[packet|a]]> | B\n",
                )],
                "not admitted in a heading, link, image text or table head",
            ),
            (
                vec![("docs/glossary.md", "# Glossary\n\n## packet\n")],
                "the anchor packet",
            ),
            (
                vec![("docs/glossary.json", "{\"format\":\"regen.glossary/1\"}")],
                "glossary docs/glossary.json: missing field",
            ),
        ] {
            let (directory, args) = glossary_guide(&changes);
            let message = run(&args).unwrap_err().to_string();
            assert!(message.contains(expected), "{expected}: {message}");
            assert!(!directory.0.join("stage/guide").exists());
        }
        // The glossary page must be a selected page, and both options go together.
        let (_directory, mut args) = glossary_guide(&[]);
        args[3] = "p99-missing".into();
        assert!(
            run(&args)
                .unwrap_err()
                .message
                .contains("glossary page p99-missing is not a selected page")
        );
        let (_directory, args) = glossary_guide(&[]);
        assert_eq!(run(&args[2..]).unwrap_err().code, "usage");
        // Without a glossary a term link refuses and [[…]] stays text.
        let (directory, args) =
            generic_consumer("A [[packet|packet]] and a [link](term:packet).\n", &[]);
        assert!(
            run(&args)
                .unwrap_err()
                .message
                .contains("term:packet: this guide names no glossary")
        );
        drop(directory);
        let (directory, args) = generic_consumer(
            "A [[packet|packet]].\n\nA | B\n--- | ---\n[[packet|literal]] | kept\n",
            &[],
        );
        run(&args)?;
        let html = fs::read_to_string(directory.0.join("stage/guide/index.html"))?;
        assert!(html.contains("<p>A [[packet|packet]].</p>"));
        assert!(html.contains("<td>[[packet|literal]]</td><td>kept</td>"));
        Ok(())
    }
    /// A guide whose settings name a title and three includes: a Markdown file,
    /// a template over TOML data and one over JSON data.
    fn included_guide(markdown: &str, settings: Value) -> (Directory, [std::ffi::OsString; 4]) {
        let files: [(&str, &[u8]); 5] = [
            ("build/rules.md", b"| Rule | Text |\n| --- | --- |\n| CX-1 | Keep it simple |\n"),
            ("templates/rules.md.tera", b"{% for rule in data.rules %}- **{{ rule.id }}** {{ rule.text }}\n{% endfor %}\n### Rule list\n"),
            ("rules.toml", b"[[rules]]\nid = \"CX-2\"\ntext = \"Bind <every> byte\"\n"),
            ("rules.json", b"{\"rules\":[{\"id\":\"CX-3\",\"text\":\"From JSON\"}]}"),
            ("other.md", b"never read\n"),
        ];
        let (directory, args) = generic_consumer(markdown, &files);
        fs::write(
            Path::new(&args[1]).join(SETTINGS),
            encode(&settings).unwrap(),
        )
        .unwrap();
        (directory, args)
    }
    #[test]
    fn definition_links_follow_selected_includes_without_changing_originals()
    -> Result<(), Box<dyn std::error::Error>> {
        let home = concat!(
            "# X1\n\nX1, X10 & `X1` and [[packet|X1]]. [X1](#x1) [rule](id:X10)\r\n\r\n",
            "X100 preX1 X1a X1_2 X1-x x1 αX1 X1β X1.2 X1@old X1/file `let X1` 1\n\n",
            "<span title=\"X1\"> &amp; X1.\n\n```text\nX1\n```\n\n",
            "```regen-include\nitems\n```\n\n```regen-include\ngroups\n```\n",
        );
        let other = "# Other\n\n```regen-include\nrows\n```\n";
        let rows = "| ID | Statement |\n| --- | --- |\n| X1 Name | X10, Z-4, `Y-2` |\n| `X10` | X1 |\n| REQ_1 | A-1_2 |\n";
        let (dir, args) = glossary_guide(&[
            ("docs/index.md", home),
            ("docs/case/argument.md", other),
            ("rows.md", rows),
            ("items.md", "- **Y-2.** See X1.\n- **A-1_2.** See REQ_1.\n"),
            (
                "groups.md",
                "Group | Use\n--- | ---\nNames (`Z-4`, `Z-5`) | `X10`\n",
            ),
        ]);
        fs::write(
            dir.0.join("inputs").join(SETTINGS),
            encode(&json!({
                "format":SETTINGS_FORMAT, "includes":{
                    "rows":{"source":"rows.md","defines":{"page":"p02-argument","kind":"first-cell"}},
                    "items":{"source":"items.md","defines":{"page":"p01-handoff","kind":"list-item"}},
                    "groups":{"source":"groups.md","defines":{"page":"p01-handoff","kind":"cell-codes"}}
                }
            }))?,
        )?;
        run(&args)?;
        let stage = dir.0.join("stage");
        let body = fs::read_to_string(stage.join("guide/index.html"))?;
        assert!(body.contains("<a href=\"argument/index.html#ID-X1\">X1</a>, <a href=\"argument/index.html#ID-X10\">X10</a> &amp; <a href=\"argument/index.html#ID-X1\"><code>X1</code></a>"));
        assert!(body.contains("glossary/index.html#packet\">X1</a>"));
        assert!(
            body.contains("<a href=\"#x1\">X1</a> <a href=\"argument/index.html#ID-X10\">rule</a>")
        );
        assert!(body.contains(
            "X100 preX1 X1a X1_2 X1-x x1 αX1 X1β X1.2 X1@old X1/file <code>let X1</code> 1"
        ));
        assert!(body.contains(
            "&lt;span title=\"X1\"&gt; &amp; <a href=\"argument/index.html#ID-X1\">X1</a>."
        ));
        assert!(body.contains("<pre><code class=\"language-text\">X1\n</code></pre>"));
        for id in ["Y-2", "Z-4", "Z-5"] {
            assert_eq!(body.matches(&format!("id=\"ID-{id}\"")).count(), 1);
        }
        let target = fs::read_to_string(stage.join("guide/argument/index.html"))?;
        assert!(target.contains("<a id=\"ID-X1\" href=\"#ID-X1\">X1</a> Name"));
        assert!(target.contains("<a id=\"ID-REQ_1\" href=\"#ID-REQ_1\">REQ_1</a>"));
        assert!(target.contains("href=\"../index.html#ID-A-1_2\">A-1_2</a>"));
        assert!(body.contains("href=\"#ID-A-1_2\">A-1_2</a>.</strong>"));
        assert!(body.contains("href=\"argument/index.html#ID-REQ_1\">REQ_1</a>"));
        assert!(target.contains("<a href=\"#ID-X10\">X10</a>, <a href=\"../index.html#ID-Z-4\">Z-4</a>, <a href=\"../index.html#ID-Y-2\"><code>Y-2</code></a>"));
        assert_eq!(
            fs::read(stage.join("guide/assets/source/docs/index.md.txt"))?,
            home.as_bytes()
        );
        let adapter: Value = serde_json::from_slice(&fs::read(stage.join("adapter.json"))?)?;
        assert_eq!(
            adapter.pointer("/pages/0/terms/references"),
            Some(&json!(1))
        );
        assert_eq!(
            adapter.pointer("/pages/1/includes/0/output_sha256"),
            Some(&json!(sha256(rows.as_bytes())))
        );
        Ok(())
    }

    #[test]
    fn definition_includes_require_unique_present_targets() -> Result<(), Box<dyn std::error::Error>>
    {
        let fence = "```regen-include\nrows\n```\n";
        for (page, source, rows, reason) in [
            ("absent", fence.to_owned(), "X1", "select definition page"),
            ("guide", "No include".into(), "X1", "embed regen-include"),
            ("guide", fence.repeat(2), "X1", "only once"),
            ("guide", fence.into(), "X1\nX1", "duplicate definition"),
            ("guide", fence.into(), "12", "invalid identifier"),
            ("guide", fence.into(), "A-1[note]", "invalid identifier"),
            (
                "guide",
                fence.into(),
                "A-1[link](#other)",
                "separate a leading identifier",
            ),
            (
                "guide",
                format!("[missing](id:X2)\n\n{fence}"),
                "X1",
                "no definition",
            ),
        ] {
            let table = format!("| ID |\n| --- |\n| {} |\n", rows.replace('\n', " |\n| "));
            let (dir, args) = generic_consumer(&source, &[("rows.md", table.as_bytes())]);
            fs::write(
                dir.0.join("inputs").join(SETTINGS),
                encode(&json!({
                    "format":SETTINGS_FORMAT, "includes":{"rows":{"source":"rows.md",
                        "defines":{"page":page,"kind":"first-cell"}}}
                }))?,
            )?;
            assert!(
                matches!(run(&args), Err(error) if error.code == "docs_identifier" && error.message.contains(reason)),
                "{reason}"
            );
        }
        Ok(())
    }

    #[test]
    fn definition_fragments_share_the_inclusive_product_budget()
    -> Result<(), Box<dyn std::error::Error>> {
        // Every fragment is at the per-source ceiling (1/32 of the product budget).
        let (dir, _) = generic_consumer("Guide", &[]);
        let source = dir.0.join("source");
        let inputs = Inputs::default();
        let mut includes = BTreeMap::new();
        for n in 0..=32 {
            let name = format!("part-{n:02}");
            let path = format!("{name}.md");
            fs::write(source.join(&path), format!("- A{n:02}\n"))?;
            includes.insert(
                name,
                serde_json::from_value(json!({
                    "source":path, "defines":{"page":"guide","kind":"list-item"}
                }))?,
            );
        }
        let root = InputRoot::authorize(&source, &inputs)?;
        let pages: Vec<Page> = serde_json::from_slice(&fs::read(dir.0.join("inputs/pages.json"))?)?;
        let limits = Limits {
            memory_bytes: 8 * 32 * 6,
            ..Limits::bounded()
        };
        assert!(
            matches!(ids::Index::prepare(&includes,&pages,&root,&limits),
            Err(e) if e.message.contains("identifier includes"))
        );
        includes.pop_last();
        let (_, fragments) = ids::Index::prepare(&includes, &pages, &root, &limits)?;
        assert_eq!(fragments.len(), 32);
        Ok(())
    }

    fn include_settings() -> Value {
        json!({"format":"regen.guide-settings/1","title":"Project guidelines","includes":{
            "rules-table":{"source":"build/rules.md"},
            "rule-list":{"template":"templates/rules.md.tera","data":"rules.toml"},
            "json-list":{"template":"templates/rules.md.tera","data":"rules.json","format":"json"}}})
    }
    #[test]
    fn includes_embed_declared_fragments_and_the_title_is_the_guides() {
        let markdown = "# Rules\n\nBefore.\n\n```regen-include\nrules-table\n```\n\n## Generated\n\n```regen-include\nrule-list\n```\n\n```regen-include\njson-list\n```\n";
        // Same sources twice, into two stages: the same bytes.
        let (first, args) = included_guide(markdown, include_settings());
        run(&args).unwrap();
        let (second, args) = included_guide(markdown, include_settings());
        run(&args).unwrap();
        let tree = |directory: &Directory| {
            let mut files = BTreeMap::new();
            let mut pending = vec![directory.0.join("stage")];
            while let Some(path) = pending.pop() {
                for entry in fs::read_dir(&path).unwrap() {
                    let entry = entry.unwrap();
                    if entry.file_type().unwrap().is_dir() {
                        pending.push(entry.path());
                    } else {
                        files.insert(
                            entry.path().strip_prefix(&directory.0).unwrap().to_owned(),
                            fs::read(entry.path()).unwrap(),
                        );
                    }
                }
            }
            files
        };
        assert_eq!(tree(&first), tree(&second));
        let home = fs::read_to_string(first.0.join("stage/guide/index.html")).unwrap();
        assert!(
            home.contains("<title>Project guidelines: Guide</title>"),
            "{home}"
        );
        assert!(
            home.contains(
                r#"<a class="site-title" href=".&#x2F;index.html">Project guidelines</a>"#
            )
        );
        assert!(!home.contains("Source documentation"));
        // The Markdown file, and both templates over their data, as Markdown of the page.
        assert!(
            home.contains("<td>CX-1</td>") && home.contains("<td>Keep it simple</td>"),
            "{home}"
        );
        assert!(
            home.contains("<li><strong>CX-2</strong> Bind &lt;every&gt; byte</li>"),
            "{home}"
        );
        assert!(
            home.contains("<li><strong>CX-3</strong> From JSON</li>"),
            "{home}"
        );
        // Included headings join the contents after the heading they follow, with distinct anchors.
        assert!(
            home.contains("<h3 id=\"rule-list\">Rule list</h3>")
                && home.contains("<h3 id=\"rule-list-1\">"),
            "{home}"
        );
        let report: Value =
            serde_json::from_slice(&fs::read(first.0.join("stage/guide/regen-site.json")).unwrap())
                .unwrap();
        assert_eq!(report["routes"][0]["media_type"], "text/html");
        let adapter: Value =
            serde_json::from_slice(&fs::read(first.0.join("stage/adapter.json")).unwrap()).unwrap();
        let includes = &adapter["pages"][0]["includes"];
        assert_eq!(includes[0]["source"], "build/rules.md");
        assert_eq!(
            includes[0]["sha256"],
            sha256(b"| Rule | Text |\n| --- | --- |\n| CX-1 | Keep it simple |\n")
        );
        assert_eq!(
            (&includes[1]["data"], &includes[1]["format"]),
            (&json!("rules.toml"), &json!("toml"))
        );
        assert_eq!(includes[2]["format"], "json");
    }
    #[test]
    fn included_diagrams_share_page_ids_and_component_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        let data = include_str!("../../../examples/diagrams/graph/architecture.json");
        let diagram = format!("```regen-diagram\n{data}\n```\n\n");
        let include = "```regen-include\nrules-table\n```\n\n";
        let markdown = format!("{include}{diagram}{include}");
        let (dir, args) = included_guide(&markdown, include_settings());
        fs::write(dir.0.join("source/build/rules.md"), &diagram)?;
        run(&args)?;
        let html = fs::read_to_string(dir.0.join("stage/guide/index.html"))?;
        for n in 1..=3 {
            assert_eq!(html.matches(&format!(" id=\"doc-diagram-{n}\"")).count(), 1);
        }

        // Each fragment is below the limit, but the page has 16 + 1 + 16 diagrams.
        let (dir, args) = included_guide(&markdown, include_settings());
        fs::write(dir.0.join("source/build/rules.md"), diagram.repeat(16))?;
        assert!(matches!(run(&args), Err(error) if error.message.contains("components per page")));
        let (_dir, args) = included_guide(&include.repeat(33), include_settings());
        assert!(matches!(run(&args), Err(error) if error.message.contains("includes per page")));
        Ok(())
    }
    #[test]
    fn includes_are_closed_named_and_not_nested() -> Result<(), Box<dyn std::error::Error>> {
        let (_directory, args) =
            included_guide("```regen-include\nabsent\n```\n", include_settings());
        assert!(
            run(&args)
                .err()
                .ok_or("invalid include accepted")?
                .message
                .contains("regen-include absent: not an include of the guide")
        );
        let mut settings = include_settings();
        settings["includes"]["nested"] = json!({"source":"nested.md"});
        let (directory, args) = included_guide("```regen-include\nnested\n```\n", settings);
        fs::write(
            directory.0.join("source/nested.md"),
            "```regen-include\nrules-table\n```\n",
        )?;
        assert!(
            run(&args)
                .err()
                .ok_or("invalid include accepted")?
                .message
                .contains("an included fragment holds no regen-include fence")
        );
        let mut settings = include_settings();
        settings["includes"]["escape"] = json!({"source":"../outside.md"});
        let (_directory, args) = included_guide("text\n", settings);
        assert_eq!(
            run(&args).err().ok_or("invalid include accepted")?.code,
            "docs_settings"
        );
        let mut settings = include_settings();
        settings["includes"]["both"] = json!({"source":"build/rules.md","data":"rules.toml"});
        let (_directory, args) = included_guide("text\n", settings);
        assert_eq!(
            run(&args).err().ok_or("invalid include accepted")?.code,
            "docs_settings"
        );
        // Without settings the guide keeps its generic title.
        let (directory, args) = generic_consumer("# Plain\n", &[]);
        run(&args)?;
        assert!(
            fs::read_to_string(directory.0.join("stage/guide/index.html"))?.contains(
                r#"<a class="site-title" href=".&#x2F;index.html">Source documentation</a>"#
            )
        );
        let (directory, args) = generic_consumer(
            "# Routes\n\nVerify [C++](nobr) and [C++20 ABI](nobr:) spans.\n",
            &[],
        );
        run(&args)?;
        let html = fs::read_to_string(directory.0.join("stage/guide/index.html"))?;
        assert!(html.contains(r#"<span class="cx-nobr">C++</span>"#));
        assert!(html.contains(r#"<span class="cx-nobr">C++20 ABI</span>"#));
        Ok(())
    }
}
