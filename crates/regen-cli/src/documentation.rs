// SPDX-License-Identifier: Apache-2.0
//! Source-owned documentation adapter over the actual native site and installer.
//! Not a generic Markdown profile, a second renderer or a release qualification.
use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, html};
use regen_build::{
    DeclarationStorage, StagingSink,
    host::{HostRoot, InstallOutcome, RecoveryAction},
};
use regen_core::{
    ArtifactStorage, BindingStorage, Error, NeverCancel, OutputSink, Result, contracts::Limits,
    sha256,
};
use regen_render::site::{self, Resource, ResourceKind};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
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
#[path = "documentation_landing.rs"]
mod documentation_landing;
#[path = "documentation_memo.rs"]
mod documentation_memo;
#[path = "documentation_showcase.rs"]
mod documentation_showcase;

const ADAPTER: &str = "regen-docs-markdown/1";
/// The builder's per-input ceilings under the selected limits. Each is a fixed
/// share of the capacity's product bytes (`memory_bytes / 8`, everything one
/// build holds): one Markdown source and one attachment 1/32, one page's
/// normalized body and its JSON record 1/16. The bounded capacity keeps the
/// values the builder always had; the large capacity, the default of the
/// documentation commands, admits four times as much.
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
        limits: &Limits,
        what: &str,
        bytes: Option<u64>,
        ceiling: fn(&Ceilings) -> u64,
    ) -> Error {
        use regen_core::capacity::SiteCapacity;
        let selected = ceiling(&Ceilings::of(limits));
        let hint = match bytes {
            Some(bytes) => regen_core::capacity::admitting(limits, |limits| {
                bytes <= ceiling(&Ceilings::of(limits))
            }),
            None => SiteCapacity::ALL
                .into_iter()
                .map(|capacity| (capacity, ceiling(&Ceilings::of(&capacity.limits()))))
                .find(|(_, larger)| *larger > selected)
                .map_or_else(
                    || {
                        format!(
                            "no named capacity admits more ({}, the largest, does not)",
                            SiteCapacity::LargeV1.name()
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
            "{what}{size} is above this capacity's ceiling of {selected} bytes; {hint}"
        ))
    }
    /// Capture under `ceiling`, naming the ceiling and the capacity on refusal.
    fn capture(
        limits: &Limits,
        what: &str,
        ceiling: fn(&Ceilings) -> u64,
        capture: impl FnOnce(u64) -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        capture(ceiling(&Ceilings::of(limits))).map_err(|error| {
            if error.disposition == regen_core::contracts::Disposition::LimitExceeded {
                Ceilings::refusal(limits, what, None, ceiling)
            } else {
                error
            }
        })
    }
}
const BRAND_FILES: [&str; 7] = [
    "regen-v3-rendezvous.svg",
    "regen-v3-rendezvous-light.svg",
    "regen-v3-logo.svg",
    "regen-v3-logo-light.svg",
    "regen-v3-compact.svg",
    "regen-v3-compact-light.svg",
    "regen-v3-mono.svg",
];

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Page {
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    features: Vec<String>,
    source: String,
    title: String,
    slug: String,
    id: String,
}

/// Plain accessible descriptions from the reading table of ReGen's own guide.
fn reading_outcomes(readme: &str) -> BTreeMap<String, String> {
    let section = readme
        .split_once("\n## Read the guide in order\n")
        .map_or("", |(_, rest)| rest.split("\n## ").next().unwrap_or(""));
    let mut outcomes = BTreeMap::new();
    let (mut page, mut outcome) = (String::new(), String::new());
    let mut column = None;
    for event in Parser::new_ext(section, Options::ENABLE_TABLES) {
        match event {
            Event::Start(Tag::TableRow) => column = Some(0),
            Event::Start(Tag::TableCell) => column = column.map(|n| n + 1),
            Event::Text(part) | Event::Code(part) => match column {
                Some(2) => page.push_str(&part),
                Some(3) => outcome.push_str(&part),
                _ => {}
            },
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
/// Only the files an include names are read, and only where a page uses it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Include {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    template: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    format: Option<String>,
}
/// The prepared control naming what a guide states beside its pages: its site
/// title and its includes. `docs-dev` prepares it from `docs/guide-pages.json`;
/// a prepared input root may carry it as `guide-settings.json`.
#[derive(Clone, Debug, Default, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GuideSettings {
    format: String,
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
fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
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
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// First prose sentence, without Markdown, image labels or track banners.
fn page_description(source: &str, title: &str) -> String {
    let mut paragraph = None;
    let mut skip = 0usize;
    for event in Parser::new_ext(source, Options::ENABLE_TABLES) {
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
                    return text;
                }
            }
            Event::Text(value) | Event::Code(value) => {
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
    title.to_owned()
}
/// Accessible name of a task-list checkbox: the plain text of the item's first
/// inline run as rendered, else the checkbox state. Block content ends the run.
fn task_name(following: &[(Event<'_>, std::ops::Range<usize>)], checked: bool) -> String {
    let mut text = String::new();
    for (event, _) in following {
        match event {
            Event::Text(value) | Event::Code(value) => text.push_str(value),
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

struct Adapter<'a> {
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
    excluded_components: &'a [String],
    included: Vec<Value>,
    components: BTreeSet<&'static str>,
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
    terms: &TermContext<'_>,
    record: &mut regen_render::terms::Record,
) -> Result<Vec<Event<'e>>> {
    fn flush<'e>(
        run: &mut Vec<Event<'e>>,
        text: &mut String,
        out: &mut Vec<Event<'e>>,
        terms: &TermContext<'_>,
        record: &mut regen_render::terms::Record,
    ) -> Result<()> {
        if run.is_empty() {
            return Ok(());
        }
        let annotated = match terms.own {
            Some(own) => terms.page.annotate_own(text, &terms.links, record, own)?,
            None => terms.page.annotate(text, &terms.links, record)?,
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
            Event::Text(value) if contexts.code == 0 && !raw.contains(&index) => {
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
        flush(&mut run, &mut text, &mut out, terms, record)?;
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
    flush(&mut run, &mut text, &mut out, terms, record)?;
    Ok(out)
}
impl Adapter<'_> {
    fn link(&mut self, page: &Page, target: &str, image: bool) -> Result<Option<String>> {
        self.link_at(page, target, (!image).then_some(LinkType::Inline), None)
    }
    fn link_at(
        &mut self,
        page: &Page,
        target: &str,
        link_type: Option<LinkType>, // None for images.
        position: Option<(&str, usize)>,
    ) -> Result<Option<String>> {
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
                    return Ok(Some(format!(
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
                    return Ok(Some(format!(
                        "{}{fragment}",
                        relative(&route(page), &route(local))
                    )));
                }
            }
            return Ok(Some(target.into()));
        }
        if target.starts_with('#') {
            return Ok(Some(target.into()));
        }
        let mail_fallback = matches!(
            link_type,
            Some(LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut)
        ) && email_reference(target)
            && media(target) == "text/plain"
            && !target.ends_with(".md")
            && !target.ends_with(".txt");
        if mail_fallback && !regen_core::portable_path(target) {
            return Ok(Some(format!("mailto:{target}")));
        }
        let (path, fragment) = target
            .split_once('#')
            .map_or((target, None), |(a, b)| (a, Some(b)));
        let (source, source_path) = if let Some(routing) = self.routing {
            let Some((root, source)) = routing.locate(self.path, &page.source, path)? else {
                self.rewrites.push(json!({"source":page.source,"url":target,"relation":"outside_registered_roots_unavailable",
                    "availability":"unavailable","fetch":"not_attempted","exact_field_mapping":"unknown"}));
                return Ok(None);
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
                return Ok(Some(result));
            }
            let destination = routing.roots[root].join(&source);
            (source, destination)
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
                return Ok(Some(result));
            }
            let destination = self.path.join(&source);
            (source, destination)
        };
        let metadata = match fs::symlink_metadata(&source_path) {
            Err(error) if mail_fallback && error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Some(format!("mailto:{target}")));
            }
            result => result,
        }.map_err(|error| {
            if error.kind() != std::io::ErrorKind::NotFound { return io(error); }
            let line = position.map_or(String::new(), |(markdown, offset)| {
                format!(":{}", 1 + markdown.as_bytes()[..offset].iter().filter(|&&b| b == b'\n').count())
            });
            Error::invalid("docs_link", format!("{}{line}: unresolved link `{target}`; link to the source file, not the generated page", page.source))
        })?;
        let (name, destination, media_type, bytes) = if metadata.is_dir() {
            self.rewrites.push(json!({"source":page.source,"url":target,"relation":"directory_to_retained_source_listing","exact_field_mapping":"unknown"}));
            (
                "directory-listing.txt".to_owned(),
                "assets/source-directory.txt".to_owned(),
                "text/plain",
                Ceilings::capture(
                    self.limits,
                    "documentation directory listing",
                    |c| c.attachment,
                    |maximum| self.inputs.capture("source-directory.txt", maximum),
                )?,
            )
        } else {
            if !metadata.is_file() || metadata.file_type().is_symlink() {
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
                Ceilings::capture(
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
                Ceilings::capture(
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
        self.assets.insert(name, destination.clone());
        Ok(Some(relative(&route(page), &destination)))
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
        self.markdown_with(page, source, None, &mut Default::default())
    }
    /// With `terms`, prose is annotated and explicit references resolve
    /// (`record` counts both); without, `term:` links refuse and `[[…]]` stays text.
    fn markdown_with(
        &mut self,
        page: &Page,
        source: &str,
        terms: Option<&TermContext<'_>>,
        record: &mut regen_render::terms::Record,
    ) -> Result<(String, Vec<Value>)> {
        self.markdown_inner(page, source, terms, record, None, &mut 1)
    }
    /// The fragment a `regen-include` fence names, as Markdown: the named file,
    /// or its template rendered as text over its data. Records what was read.
    fn include_source(&mut self, name: &str) -> Result<String> {
        let refuse = |message: String| {
            Error::invalid("docs_include", format!("regen-include {name}: {message}"))
        };
        let include = guide_paths::include(self.includes, name)?.clone();
        let limits = self.limits;
        let read = |path: &str, ceiling: fn(&Ceilings) -> u64, root: &InputRoot<'_>| {
            Ceilings::capture(
                limits,
                &format!("documentation include {path}"),
                ceiling,
                |maximum| root.capture(path, maximum),
            )
        };
        let (markdown, mut entry) = match (&include.source, &include.template, &include.data) {
            (Some(source), None, None) => {
                let bytes = read(source, |c| c.markdown, self.root)?;
                let entry = json!({"name":name,"source":source,"sha256":sha256(&bytes),"bytes":bytes.len()});
                (bytes, entry)
            }
            (None, Some(template), Some(data)) => {
                let template_bytes = read(template, |c| c.attachment, self.root)?;
                let data_bytes = read(data, |c| c.attachment, self.root)?;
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
                let rendered = regen_render::template::render(
                    &[regen_render::template::Resource {
                        name: template.as_str(),
                        artifact: "include-template",
                        bytes: &template_bytes,
                    }],
                    template,
                    regen_render::template::ContextInput {
                        bytes: &context,
                        artifact: "include-context",
                    },
                    &regen_render::template::Policy {
                        context: regen_render::template::OutputContext::PlainText,
                        trusted_safe: false,
                        environment: BTreeMap::new(),
                        attributes: regen_render::template::AttributePolicy::Deny,
                    },
                    None,
                    limits,
                    &NeverCancel,
                )
                .map_err(|error| refuse(format!("template {template}: {}", error.message)))?;
                let entry = json!({"name":name,"template":template,"template_sha256":sha256(&template_bytes),
                    "data":data,"format":format.name(),"data_sha256":sha256(&data_bytes),"data_bytes":data_bytes.len()});
                (rendered.bytes, entry)
            }
            _ => {
                return Err(refuse(
                    "names neither a Markdown source nor a template and its data".into(),
                ));
            }
        };
        if markdown.len() as u64 > Ceilings::of(limits).markdown {
            return Err(Ceilings::refusal(
                limits,
                &format!("documentation include {name}"),
                Some(markdown.len() as u64),
                |c| c.markdown,
            ));
        }
        entry["output_sha256"] = json!(sha256(&markdown));
        entry["output_bytes"] = json!(markdown.len());
        self.included.push(entry);
        String::from_utf8(markdown).map_err(|_| refuse("the fragment is not UTF-8".into()))
    }
    fn markdown_inner(
        &mut self,
        page: &Page,
        source: &str,
        terms: Option<&TermContext<'_>>,
        record: &mut regen_render::terms::Record,
        // An included fragment: the anchors its page already uses.
        taken: Option<&BTreeSet<String>>,
        host_heading: &mut u8,
    ) -> Result<(String, Vec<Value>)> {
        let nested = taken.is_some();
        let page_source = !nested && !terms.is_some_and(|t| t.body);
        // Offsets below are the actual parser event ranges into held original UTF-8.
        // They are not whole-root coordinates reassigned to normalized JSON fields.
        let mut events: Vec<_> = Parser::new_ext(source, options())
            .into_offset_iter()
            .collect();
        if events.len() as u64 > self.limits.units {
            return Err(Error::limit("documentation Markdown event count"));
        }
        let mut headings = Vec::new();
        let mut used = taken.cloned().unwrap_or_default();
        let mut task_names = BTreeMap::new();
        for index in 0..events.len() {
            if let Event::TaskListMarker(checked) = events[index].0 {
                task_names.insert(index, task_name(&events[index + 1..], checked));
            }
            if matches!(events[index].0, Event::Start(Tag::Heading { .. })) {
                let mut text = String::new();
                for (event, _) in &events[index + 1..] {
                    match event {
                        Event::End(TagEnd::Heading(_)) => break,
                        Event::Text(value) | Event::Code(value) => text.push_str(value),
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
                headings.push(json!({"title":text,"id":id,"source_start":events[index].1.start,"source_end":events[index].1.end}));
            }
        }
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
        let mut unavailable = Vec::new();
        let mut component_source: Option<(&str, String)> = None;
        let mut component_ordinal = 0usize;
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
        for (index, (event, range)) in events.into_iter().enumerate() {
            if let Event::Start(Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Fenced(language))) =
                &event
            {
                let kind = match language.as_ref() {
                    "regen-diagram" => Some("diagram"),
                    "regen-exploration" => Some("exploration"),
                    "regen-showcase" => Some("showcase"),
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
                    if kind != "include" {
                        self.components.insert(kind);
                    }
                    component_source = Some((kind, String::new()));
                    continue;
                }
                if let Some(selected) = regen_render::syntax::Language::from_info(language) {
                    let word = language.split(' ').next().unwrap_or("").to_owned();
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
                    Some(html) => output.push(Event::Html(CowStr::from(format!(
                        "<pre><code class=\"language-{}\" data-syntax=\"{}\">{html}</code></pre>\n",
                        attribute(&word),
                        selected.name()
                    )))),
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
                        if total > Ceilings::of(self.limits).attachment {
                            return Err(Ceilings::refusal(
                                self.limits,
                                "inline component source",
                                Some(total),
                                |c| c.attachment,
                            ));
                        }
                        bytes.push_str(text);
                    }
                    Event::End(TagEnd::CodeBlock) => {
                        component_ordinal += 1;
                        if component_ordinal > 16 {
                            return Err(Error::limit("documentation components per page"));
                        }
                        let scope = format!("doc-{kind}-{component_ordinal}");
                        let mut end_host = None;
                        let fragment = if *kind == "include" {
                            if nested {
                                return Err(Error::invalid(
                                    "docs_include",
                                    "an included fragment holds no regen-include fence",
                                ));
                            }
                            let name = bytes.trim().to_owned();
                            let fragment = self.include_source(&name)?;
                            let before = self.rewrites.len();
                            let (html, included) = self
                                .markdown_inner(
                                    page,
                                    &fragment,
                                    terms,
                                    record,
                                    Some(&used),
                                    host_heading,
                                )
                                .map_err(|mut error| {
                                    error.message =
                                        format!("regen-include {name}: {}", error.message);
                                    error
                                })?;
                            for rewrite in &mut self.rewrites[before..] {
                                rewrite["included"] = json!(name);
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
                        } else if *kind == "diagram" {
                            let mut book = regen_render::diagram::decode(
                                bytes.as_bytes(),
                                self.limits,
                                &NeverCancel,
                            )?;
                            if book.palette.is_none() {
                                book.palette = self.diagram_palette.cloned();
                            }
                            regen_render::diagram::render_book_fragment_at(
                                &book,
                                &scope,
                                None,
                                &Default::default(),
                                *host_heading,
                                self.limits,
                                &NeverCancel,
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
                            self.showcase_fragment(page, &request, &scope)?
                        } else {
                            self.exploration_fragment(page, bytes.as_bytes(), &scope)?
                        };
                        output.push(Event::Html(CowStr::from(
                            String::from_utf8(fragment).map_err(|_| {
                                Error::invalid("docs_component", "renderer returned non-UTF-8")
                            })?,
                        )));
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
            match event {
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
                    unavailable.push(false);
                    output.push(Event::Start(Tag::Link {
                        link_type,
                        dest_url: CowStr::from(terms.links.entry(entry)),
                        title,
                        id,
                    }));
                }
                event @ Event::Start(Tag::Link {
                    link_type: LinkType::Email,
                    ..
                }) => {
                    // The HTML writer supplies the scheme for CommonMark email autolinks.
                    unavailable.push(false);
                    output.push(event);
                }
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) => {
                    let target = self.link_at(
                        page,
                        &dest_url,
                        Some(link_type),
                        page_source.then_some((source, range.start)),
                    )?;
                    unavailable.push(target.is_none());
                    // A link to an entry of the glossary page is a term reference too.
                    if let (Some(terms), Some(target)) = (terms, target.as_deref())
                        && let Some((path, fragment)) = target.split_once('#')
                        && path == terms.links.glossary
                        && terms.page.glossary().entry(fragment).is_some()
                    {
                        term_links.insert(output.len(), fragment.to_owned());
                    }
                    if let Some(target) = target {
                        output.push(Event::Start(Tag::Link {
                            link_type,
                            dest_url: CowStr::from(target),
                            title,
                            id,
                        }));
                    } else {
                        if let Some(record) = self.rewrites.last_mut() {
                            record["source_start"] = json!(range.start);
                            record["source_end"] = json!(range.end);
                        }
                        output.push(Event::Start(Tag::Emphasis));
                    }
                }
                Event::Start(Tag::Image {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) => {
                    let target = self.link_at(
                        page,
                        &dest_url,
                        None,
                        page_source.then_some((source, range.start)),
                    )?;
                    unavailable.push(target.is_none());
                    if let Some(target) = target {
                        output.push(Event::Start(Tag::Image {
                            link_type,
                            dest_url: CowStr::from(target),
                            title,
                            id,
                        }));
                    } else {
                        if let Some(record) = self.rewrites.last_mut() {
                            record["source_start"] = json!(range.start);
                            record["source_end"] = json!(range.end);
                        }
                        output.push(Event::Start(Tag::Emphasis));
                    }
                }
                Event::End(end @ (TagEnd::Link | TagEnd::Image)) => {
                    if unavailable.pop().unwrap_or(false) {
                        output.push(Event::End(TagEnd::Emphasis));
                        raw.insert(output.len());
                        output.push(Event::Text(CowStr::Borrowed(
                            " (unavailable source reference: outside selected roots)",
                        )));
                    } else {
                        output.push(Event::End(end));
                    }
                }
                Event::Start(heading @ Tag::Heading { level, .. }) => {
                    *host_heading = level as u8;
                    section = headings
                        .get(section_ordinal)
                        .and_then(|entry| entry["title"].as_str())
                        .map(words)
                        .unwrap_or_default();
                    section_ordinal += 1;
                    output.push(Event::Start(heading));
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
                    output.push(Event::Start(Tag::Table(alignments)));
                }
                Event::TaskListMarker(checked) => {
                    // The disabled control stays non-interactive; its state is native.
                    let name = task_names
                        .get(&index)
                        .ok_or_else(|| Error::missing("task-list checkbox name"))?;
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
                Event::Html(value) | Event::InlineHtml(value) => {
                    // Source-owned comments have no visible content. Other raw HTML
                    // is escaped rather than silently acquiring template/value trust.
                    if !value.trim_start().starts_with("<!--") {
                        raw.insert(output.len());
                        output.push(Event::Text(value));
                    }
                }
                other => output.push(other),
            }
        }
        if let Some((_, _, mut block)) = code {
            output.append(&mut block);
        }
        if let Some(terms) = terms {
            output = annotate_events(output, &raw, &term_links, terms, record)?;
        }
        let mut body = String::new();
        html::push_html(&mut body, output.into_iter());
        if body.len() as u64 > Ceilings::of(self.limits).normalized {
            return Err(Ceilings::refusal(
                self.limits,
                "normalized documentation body",
                Some(body.len() as u64),
                |c| c.normalized,
            ));
        }
        for (position, heading) in inserted.into_iter().rev() {
            headings.insert(position.min(headings.len()), heading);
        }
        Ok((body, headings))
    }
}
/// Named capacity and generation mode of one documentation build. Both are
/// explicit host selections; `large`, the limits documentation always ran
/// under, and `full` are the defaults.
pub(crate) fn generation(capacity: Option<&str>, mode: Option<&str>) -> Result<site::Generation> {
    Ok(site::Generation::select(
        capacity.map_or(
            Ok(site::SiteCapacity::DOCUMENTATION),
            site::SiteCapacity::from_name,
        )?,
        mode.map_or(Ok(Default::default()), site::GenerationMode::from_name)?,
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
    // Leading `--capacity NAME`, `--mode NAME`, `--font-base-url URL`, `--memo-cache DIR`,
    // `--glossary PATH` and `--glossary-page ID`, each at most once.
    let (mut capacity, mut mode, mut font_base, mut memo, mut at) = (None, None, None, None, 0);
    let (mut glossary, mut glossary_page) = (None, None);
    while let Some(name) = args
        .get(at)
        .and_then(|arg| arg.to_str())
        .filter(|arg| arg.starts_with("--"))
    {
        let slot = match name {
            "--capacity" => &mut capacity,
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
    let generation = generation(capacity, mode)?;
    let glossary = glossary_selection(glossary, glossary_page)?;
    let mut selection = documentation_memo::Selection {
        directory: memo.map(PathBuf::from),
        outcome: None,
    };
    run_memoised(
        &args[at..],
        &generation,
        font_base,
        glossary.as_ref(),
        &Inputs::default(),
        false,
        &NeverCancel,
        &mut selection,
        None,
    )?;
    if let Some(outcome) = selection.outcome {
        // The build record of the explicit memo; the assembly never contains it.
        println!("{outcome}");
    }
    if generation.mode.tailored() {
        eprintln!(
            "regen: tailored build (--mode {}): not a complete build; do not verify, assemble or publish it (default: --mode full)",
            generation.mode.name()
        );
    }
    Ok(())
}
#[cfg(test)]
fn run_with(
    args: &[std::ffi::OsString],
    captures: &Inputs,
    capture_only: bool,
    cancellation: &dyn Cancellation,
) -> Result<Option<service::Product>> {
    run_selected(
        args,
        &generation(None, None)?,
        None,
        None,
        captures,
        capture_only,
        cancellation,
    )
}
/// Assets of the explicitly source-backed reference shell.
fn reference_shell(
    closure: &mut Closure,
    assets: &mut BTreeMap<String, String>,
    resource_root: &InputRoot<'_>,
    limits: &Limits,
    glossary: bool,
    font_base: Option<&str>,
    regen_brand: bool,
) -> Result<(Vec<String>, Option<String>)> {
    for (name, path, media) in [
        ("site.css", "examples/site/site.css", "text/css"),
        ("docs.css", "examples/documentation/docs.css", "text/css"),
        (
            "regen-viewport.css",
            "crates/regen-render/src/viewport/component.css",
            "text/css",
        ),
        (
            "regen-viewport.js",
            "crates/regen-render/src/viewport/component.js",
            "application/javascript",
        ),
        (
            "regen-showcase.css",
            "crates/regen-render/src/showcase/component.css",
            "text/css",
        ),
        (
            "regen-showcase.js",
            "crates/regen-render/src/showcase/component.js",
            "application/javascript",
        ),
        (
            "regen-static-showcase.schema.json",
            "crates/regen-render/contracts/static-showcase.schema.json",
            "application/json",
        ),
        // The coverage explorer travels beside the showcase component, which loads it where a showcase carries a scene.
        (
            "regen-explorer.css",
            "crates/regen-render/src/explorer/component.css",
            "text/css",
        ),
        (
            "regen-explorer.js",
            "crates/regen-render/src/explorer/component.js",
            "application/javascript",
        ),
        (
            "regen-coverage-scene.schema.json",
            "crates/regen-render/contracts/coverage-scene.schema.json",
            "application/json",
        ),
        (
            "regen-diagram.css",
            "crates/regen-render/src/diagram/component.css",
            "text/css",
        ),
        (
            "regen-diagram.js",
            "crates/regen-render/src/diagram/component.js",
            "application/javascript",
        ),
        (
            "regen-exploration.css",
            "crates/regen-render/src/exploration/component.css",
            "text/css",
        ),
        (
            "regen-exploration.js",
            "crates/regen-render/src/exploration/component.js",
            "application/javascript",
        ),
        (
            "font-notices.txt",
            "examples/site/font-notices.txt",
            "text/plain",
        ),
        (
            "presentation.js",
            "crates/regen-cli/starters/shared/presentation.js",
            "application/javascript",
        ),
    ] {
        closure.add(
            name,
            ResourceKind::Asset,
            media,
            Ceilings::capture(
                limits,
                &format!("documentation renderer resource {path}"),
                |c| c.attachment,
                |maximum| resource_root.capture(path, maximum),
            )?,
            limits,
        )?;
        assets.insert(name.to_owned(), format!("assets/{name}"));
    }
    let mut shell_sources = vec![
        "examples/site/site.css".to_owned(),
        "examples/site/font-notices.txt".to_owned(),
        "crates/regen-cli/starters/shared/presentation.js".to_owned(),
        "examples/documentation/docs.css".to_owned(),
        "examples/documentation/page.html".to_owned(),
        "crates/regen-render/src/diagram/component.css".to_owned(),
        "crates/regen-render/src/diagram/component.js".to_owned(),
        "crates/regen-render/src/exploration/component.css".to_owned(),
        "crates/regen-render/src/exploration/component.js".to_owned(),
        "crates/regen-render/src/viewport.rs".to_owned(),
        "crates/regen-render/src/viewport/component.css".to_owned(),
        "crates/regen-render/src/viewport/component.js".to_owned(),
        "crates/regen-render/src/showcase.rs".to_owned(),
        "crates/regen-render/src/showcase/component.css".to_owned(),
        "crates/regen-render/src/showcase/component.js".to_owned(),
        "crates/regen-render/src/explorer.rs".to_owned(),
        "crates/regen-render/src/explorer/component.css".to_owned(),
        "crates/regen-render/src/explorer/component.js".to_owned(),
    ];
    if glossary {
        shell_sources.push("crates/regen-render/src/terms/component.css".to_owned());
        shell_sources.push("crates/regen-render/src/terms/component.js".to_owned());
    }
    for name in [
        "brand-tokens.css",
        "r1.svg",
        "r1-paper.svg",
        "NOTICE.txt",
        "favicon.ico",
        "touch.png",
    ]
    .into_iter()
    .chain(regen_brand.then_some("social-preview.png"))
    {
        let path = format!("examples/documentation/newbrand/{name}");
        let resource = format!("newbrand/{name}");
        let media = if name.ends_with(".ico") {
            "image/x-icon"
        } else if name.ends_with(".css") {
            "text/css"
        } else {
            media(name)
        };
        closure.add(
            &resource,
            ResourceKind::Asset,
            media,
            Ceilings::capture(
                limits,
                &format!("documentation renderer resource {path}"),
                |c| c.attachment,
                |maximum| resource_root.capture(&path, maximum),
            )?,
            limits,
        )?;
        assets.insert(resource, format!("assets/newbrand/{name}"));
        shell_sources.push(path);
    }
    for (name, media, bytes) in [
        (
            regen_render::fonts::reading::FONT_FILE,
            "font/woff2",
            regen_render::fonts::reading::FONT,
        ),
        (
            regen_render::fonts::reading::LICENSE_FILE,
            "text/plain",
            regen_render::fonts::reading::LICENSE.as_bytes(),
        ),
        (
            "companion-provenance.json",
            "application/json",
            regen_render::fonts::reading::PROVENANCE.as_bytes(),
        ),
    ] {
        let resource = format!("newbrand/fonts/{name}");
        closure.add(
            &resource,
            ResourceKind::Asset,
            media,
            bytes.to_vec(),
            limits,
        )?;
        assets.insert(resource, format!("assets/newbrand/fonts/{name}"));
        shell_sources.push(format!("crates/regen-render/src/fonts/{name}"));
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
    closure.add(
        "regen-syntax.css",
        ResourceKind::Asset,
        "text/css",
        regen_render::syntax::STYLESHEET.as_bytes().to_vec(),
        limits,
    )?;
    assets.insert(
        "regen-syntax.css".to_owned(),
        "assets/regen-syntax.css".to_owned(),
    );
    shell_sources.push("crates/regen-render/src/syntax/tokens.css".to_owned());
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
    if regen_brand {
        for name in BRAND_FILES {
            let path = format!("assets/brand/{name}");
            let resource = format!("brand/{name}");
            closure.add(
                &resource,
                ResourceKind::Asset,
                media(name),
                Ceilings::capture(
                    limits,
                    &format!("documentation renderer resource {path}"),
                    |c| c.attachment,
                    |maximum| resource_root.capture(&path, maximum),
                )?,
                limits,
            )?;
            assets.insert(resource, format!("assets/brand/{name}"));
            shell_sources.push(path);
        }
    }
    closure.add(
        "page.html",
        ResourceKind::Template,
        "text/x-tera",
        Ceilings::capture(
            limits,
            "documentation renderer resource examples/documentation/page.html",
            |c| c.attachment,
            |maximum| resource_root.capture("examples/documentation/page.html", maximum),
        )?,
        limits,
    )?;
    Ok((shell_sources, font_license))
}

/// Resolve the project's original records once for the chapter includes and the text edition.
pub(super) fn build_project(args: &super::Args) -> Result<()> {
    let root = Path::new(args.get("--root")?);
    let captures = Inputs::default();
    let source = InputRoot::authorize(root, &captures)?;
    let selection = generation(
        args.values.get("--capacity").map(String::as_str),
        args.values.get("--mode").map(String::as_str),
    )?;
    let limits = &selection.limits;
    let topology = dev::select(root, &captures, limits, args.get("--config")?)?;
    let mut context = regen_core::BoundedBytes::new(Ceilings::of(limits).normalized);
    let context_limit = || Error::limit("guide shared records exceed the selected capacity");
    context
        .write_all(b"{\"shared\":{")
        .map_err(|_| context_limit())?;
    for (n, (key, path)) in args.sources.iter().enumerate() {
        if source.has_virtual(path)? {
            return Err(Error::invalid(
                "guide_record",
                "each record names a distinct original file",
            ));
        }
        let bytes = source.capture(path, Ceilings::of(limits).attachment)?;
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
    let template = source.capture(name, Ceilings::of(limits).attachment)?;
    let agent = regen_render::template::render(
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
        None,
        limits,
        &NeverCancel,
    )?;
    let root = root.as_os_str().to_owned();
    run_memoised(
        &[root.clone(), root.clone(), root],
        &selection,
        None,
        topology.glossary.as_ref(),
        &captures,
        false,
        &NeverCancel,
        &mut Default::default(),
        Some((args.get("--output")?, &agent.bytes)),
    )?;
    Ok(())
}
/// `font_base`: where pages load the machine-text face. `None` ships it inside the guide
/// below `assets/fonts/<sha256>/`; an absolute `https:` base (the deployed sites' shared
/// path) loads it from `<base><sha256>/` and ships no font file. `glossary`: the
/// glossary the guide names, if any.
pub(crate) fn run_selected(
    args: &[std::ffi::OsString],
    selection: &site::Generation,
    font_base: Option<&str>,
    glossary: Option<&GlossarySelection>,
    captures: &Inputs,
    capture_only: bool,
    cancellation: &dyn Cancellation,
) -> Result<Option<service::Product>> {
    run_memoised(
        args,
        selection,
        font_base,
        glossary,
        captures,
        capture_only,
        cancellation,
        &mut Default::default(),
        None,
    )
}
#[allow(clippy::too_many_arguments)]
fn run_memoised(
    args: &[std::ffi::OsString],
    selection: &site::Generation,
    font_base: Option<&str>,
    glossary_selection: Option<&GlossarySelection>,
    captures: &Inputs,
    capture_only: bool,
    cancellation: &dyn Cancellation,
    memo: &mut documentation_memo::Selection,
    project: Option<(&str, &[u8])>,
) -> Result<Option<service::Product>> {
    if !(3..=5).contains(&args.len()) {
        return Err(Error::invalid(
            "usage",
            "documentation [--capacity large|bounded] [--mode full|dev|quick] [--font-base-url https://HOST/PATH/] [--memo-cache DIR] [--glossary PATH --glossary-page ID] SOURCE_ROOT PREPARED_INPUT_ROOT NEW_ASSEMBLY_STAGE [RENDERER_RESOURCE_ROOT [SOURCE_ROUTING_JSON]]",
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
    let regen_brand = project.is_none() && source_path == resource_path;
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
    // Only the explicit outer assembly supplies this companion application.
    // Guide-only/native-dev output remains independent of a WASM toolchain.
    let diagram_studio = regen_brand
        && Path::new(&args[1])
            .join("diagram-studio-inventory.json")
            .try_exists()
            .map_err(io)?;
    let limits = selection.limits;
    let page_bytes = inputs.capture("pages.json", limits.control_bytes)?;
    let pages: Vec<Page> = serde_json::from_slice(&page_bytes)
        .map_err(|error| Error::invalid("docs_pages", error.to_string()))?;
    if pages.is_empty() || pages.len() > 96 {
        return Err(Error::limit("documentation page population"));
    }
    let settings = GuideSettings::read(&inputs, Path::new(&args[1]), &limits)?;
    let site_title = settings.title.as_deref().unwrap_or(if regen_brand {
        "ReGen 2.0"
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
                                | "html-convert"
                                | "frontmatter"
                                | "xml"
                                | "xhtml"
                                | "executable"
                                | "graph"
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
            let bytes = Ceilings::capture(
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
                    Ceilings::capture(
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
    let (mut shell_sources, font_license) = if let Some((_, agent)) = project {
        closure.add(
            "guide.css",
            ResourceKind::Asset,
            "text/css",
            site::GUIDE_CSS.to_vec(),
            &limits,
        )?;
        assets.insert("guide.css".into(), "assets/guide.css".into());
        let text = std::str::from_utf8(agent)
            .map_err(|_| Error::invalid("guide_agent", "text edition is not UTF-8"))?;
        let data =
            json!({"title":"Agent text", "description":"Plain-text edition", "data":{"text":text}});
        closure.add(
            "agent.json",
            ResourceKind::Data,
            "application/json",
            encode_within(&data, Ceilings::of(&limits).normalized)?,
            &limits,
        )?;
        closure.add(
            "agent.txt",
            ResourceKind::Template,
            "text/x-tera",
            b"{{ page.data.text }}".to_vec(),
            &limits,
        )?;
        closure.add(
            "page.html",
            ResourceKind::Template,
            "text/x-tera",
            site::GUIDE_TEMPLATE.to_vec(),
            &limits,
        )?;
        (
            vec![
                "regen-render:site/guide.html".into(),
                "regen-render:site/guide.css".into(),
            ],
            None,
        )
    } else {
        reference_shell(
            &mut closure,
            &mut assets,
            &resource_root,
            &limits,
            glossary.is_some(),
            font_base,
            regen_brand,
        )?
    };
    closure.add(
        "language.json",
        ResourceKind::Data,
        "application/json",
        encode(&json!({}))?,
        &limits,
    )?;
    let mut outcomes = None;
    let mut records = Vec::new();
    let mut routes = Vec::new();
    let mut showcases = BTreeMap::new();
    let mut annotations = Vec::new();
    let mut diagnostics = Vec::new();
    let diagram_palette = if regen_brand {
        let path = "examples/documentation/diagram-palette.json";
        let bytes = resource_root.capture(path, limits.control_bytes)?;
        shell_sources.push(path.to_owned());
        Some(
            serde_json::from_slice(&bytes)
                .map_err(|error| Error::invalid("docs_palette", error.to_string()))?,
        )
    } else {
        None
    };
    for page in &pages {
        let original = Ceilings::capture(
            &limits,
            &format!("documentation Markdown {}", page.source),
            |c| c.markdown,
            |maximum| source_root.capture(&page.source, maximum),
        )?;
        let text = std::str::from_utf8(&original)
            .map_err(|error| Error::invalid("docs_utf8", error.to_string()))?;
        let description = if let Some(description) = &page.description {
            description.clone()
        } else if regen_brand {
            page_description(text, &page.title)
        } else {
            format!(
                "{}: {}",
                settings.title.as_deref().unwrap_or("Source documentation"),
                page.title
            )
        };
        if regen_brand && page.source == "README.md" {
            outcomes = Some(reading_outcomes(text));
        }
        let mut adapter = Adapter {
            regen_brand,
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
            limits: &limits,
        };
        // Terms: the entries that apply on this page (contexts match its path
        // relative to the glossary file's directory), and its way to the glossary page.
        let terms_page = glossary
            .as_ref()
            .map(|(chosen, _, decoded, _)| decoded.page(&relative(&chosen.source, &page.source)));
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
        let (mut body, mut contents) = adapter
            .markdown_with(page, text, context.as_ref(), &mut term_record)
            .map_err(|mut error| {
                error.message =
                    format!("documentation Markdown {}: {}", page.source, error.message);
                error
            })?;
        let mut glossary_data = Value::Null;
        if let (Some((chosen, position, decoded, bytes)), Some(context), Some(terms_page)) =
            (&glossary, &context, &terms_page)
        {
            if pages[*position].id == page.id {
                // The glossary page: the authored introduction, then the entries.
                // Bodies and sources resolve beside the glossary file, on this route.
                let beside = Page {
                    description: None,
                    features: Vec::new(),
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
                        let (html, _) = adapter
                            .markdown_with(&beside, markdown, Some(&own), &mut term_record)
                            .map_err(named)?;
                        bodies.insert(entry.id.clone(), html);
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
                    |heading| json!({"title":heading.title,"id":heading.id,"generated":true}),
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
        let included = adapter.included;
        let original_name = format!("original/{}", page.source);
        let original_destination = format!("assets/source/{}.txt", page.source);
        let source_sha256 = sha256(&original);
        let source_bytes = original.len();
        let source_id = closure.add(
            &original_name,
            ResourceKind::Asset,
            "text/plain",
            original,
            &limits,
        )?;
        assets.insert(original_name, original_destination.clone());
        let mut opening = None;
        let mut body = body.as_str();
        if diagram_studio && page.id == "diagrams" {
            let end = "</code></pre>";
            if let Some(at) = body.find(end) {
                let (first, rest) = body.split_at(at + end.len());
                opening = Some(first);
                body = rest;
            }
        }
        let mut normalized = json!({"title":page.title,"description":description,
            "data":{"features":page.features,"body":body,"studio_opening":opening,"contents":contents,"source":page.source,"source_url":relative(&route(page),&original_destination),
                "source_sha256":source_sha256,"source_bytes":source_bytes,"source_artifact":source_id,
                "planned_route":route(page),"normalized_resource":format!("pages/{}.json",page.id)}});
        if !terms_data.is_null() {
            normalized["data"]["terms"] = terms_data;
        }
        let normalized =
            encode_within(&normalized, Ceilings::of(&limits).normalized).map_err(|_| {
                Ceilings::refusal(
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
        routes.push(json!({"translation_id":page.id,"language":"en","slug":page.slug,"template":"page.html","data":name}));
    }
    let mut shared = json!({"public_url":settings.public_url,"regen_brand":regen_brand,"reading_outcomes":outcomes,"diagram_studio":diagram_studio,"font_license":font_license,"crates":pages.iter().filter(|p|p.id.starts_with("crate-")).map(|p|&p.id).collect::<Vec<_>>()});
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
    if project.is_some() {
        routes.push(json!({"translation_id":"agent-text", "language":"en", "slug":"agents", "file":"all.txt", "template":"agent.txt", "data":"agent.json"}));
        let has = |kind: &str| components.contains(kind);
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
    let landing_template = if regen_brand && showcases.contains_key("document-engine") {
        let path = "examples/documentation/landing.html";
        let bytes = Ceilings::capture(
            &limits,
            &format!("documentation renderer resource {path}"),
            |c| c.attachment,
            |maximum| resource_root.capture(path, maximum),
        )?;
        closure.add(
            "landing.html",
            ResourceKind::Template,
            "text/x-tera",
            bytes.clone(),
            &limits,
        )?;
        shell_sources.push(path.to_owned());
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
    let guide_url = settings
        .public_url
        .as_ref()
        .map(|base| format!("{base}guide/"));
    let mut config = json!({"format":"regen.site-config/1","site_id":"regen-documentation","site":{"title":site_title,"base_url":guide_url.as_deref().unwrap_or("https://example.invalid/regen-documentation/"),"default_language":"en"},
        "languages":[{"code":"en","name":"English","direction":"ltr","data":"language.json"}],"pages":routes,"shared":"shared.json",
        "assets":assets.iter().map(|(resource,destination)|json!({"resource":resource,"destination":destination})).collect::<Vec<_>>(),
        "mode":"offline","adapted_origins":[],"trusted_safe_inputs":[]});
    if diagram_studio {
        closure.add(
            "diagram-studio-inventory.json",
            ResourceKind::StaticInventory,
            "application/json",
            Ceilings::capture(
                &limits,
                "documentation diagram studio inventory",
                |c| c.attachment,
                |maximum| inputs.capture("diagram-studio-inventory.json", maximum),
            )?,
            &limits,
        )?;
        config["static_inventory"] = json!("diagram-studio-inventory.json");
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
        return Ok(None);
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
    let planned = site::plan_outputs_with(&config, &resources, selection)?;
    let declared = documentation_memo::Declared {
        config: &config_bytes,
        blobs: &closure.blobs,
        generation: selection,
        regen_brand,
        diagram_studio,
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
                        &showcases["document-engine"]
                            .presentation("index.html", "guide/assets/showcase/document-engine")?,
                    )?,
                ))
            })
            .transpose()?,
    };
    let (guide_products, landing) = memo.render(&declared, &limits, cancellation, || {
        let rendered = site::render_with(
            Resource {
                name: "site.json",
                kind: ResourceKind::Data,
                artifact: &config_artifact,
                bytes: &config_bytes,
            },
            &resources,
            selection,
            cancellation,
        )?;
        let landing = landing_template
            .as_ref()
            .map(|template| {
                documentation_landing::render(
                    template,
                    &showcases["document-engine"],
                    &pages,
                    &rendered,
                    &stage_path,
                    diagram_studio,
                    settings.public_url.as_deref(),
                    &limits,
                    cancellation,
                )
            })
            .transpose()?;
        Ok((
            rendered.products,
            landing.map(|landing| (landing.site.products, landing.inputs)),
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
    let destination = project.map_or("guide", |(output, _)| output);
    if project.is_some() {
        super::simple::protect_sources(
            Some(&stage_path),
            destination,
            captures
                .sources()?
                .bindings
                .iter()
                .map(|binding| &binding.path),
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
        let handle = declaration
            .with_view(|d| sink.begin(d))
            .map_err(|_| Error::limit("docs output begin"))?;
        for chunk in product.bytes.chunks(65_536) {
            sink.write(handle, chunk)
                .map_err(|_| Error::limit("docs output transfer"))?;
        }
        sink.end(handle)
            .map_err(|_| Error::invalid("docs_output", "output stream did not complete"))?;
    }
    let generation = sink.finish("regen-documentation")?;
    if cancellation.is_cancelled() {
        return Err(Error::new(
            regen_core::contracts::Disposition::Cancelled,
            "docs_cancelled",
            "cancelled",
        ));
    }
    let installation = stage
        .install(&generation, &destinations, destination, &limits)
        .map_err(|error| Error::invalid("docs_installation", error.to_string()))?;
    if project.is_some()
        && installation.outcome == InstallOutcome::Unchanged
        && installation.synchronized
        && !installation.cleanup_pending
        && installation.error.is_none()
    {
        return Ok(None);
    }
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
    if project.is_some() {
        return Ok(None);
    }
    write_new(&stage_path.join("native-inputs/site.json"), &config_bytes)?;
    let mut retained_paths = BTreeMap::new();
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
        "markdown":{"parser":"pulldown-cmark 0.13.5","extensions":["tables","strikethrough","tasklists"],"raw_html":"comments omitted; other raw HTML escaped",
            "task_lists":"disabled checkbox named by its item text, else by its state",
            "tables":"scroll region named by the nearest preceding heading, else by ordinal; unique per page",
            "attachments":"svg, png, jpg, jpeg, gif, webp, webm, mp4, vtt, json and pdf keep name and media type; other regular files are retained as .txt source text",
            "generic_commonmark_qualification":"not_claimed"},
        "source_retention":"exact original bytes in native guide assets; any source archive belongs to the outer assembly scope","native_field_mapping":"normalized JSON only; adapted_origins empty",
        "source_routing":routing_record,
        "resource_roots":{"originals":if routing.is_some() {"explicit SOURCE_ROOT and registered companion roots"} else {"explicit SOURCE_ROOT"},"renderer_shell":if args.len()>=4 {"explicit RENDERER_RESOURCE_ROOT"} else {"SOURCE_ROOT"}},
        "renderer_shell_sources":shell_sources,"subject_brand":if regen_brand {"ReGen 2.0"} else {"source-neutral"},
        "resources":closure.blobs.iter().map(|b|json!({"name":b.name,"artifact":b.artifact,"retained_path":retained_paths.get(b.name.as_str())})).collect::<Vec<_>>(),"configuration":config_artifact,"configuration_path":"native-inputs/site.json","pages":records,
        "installation_initial":installation,"installation_completion":completion,"generation":selection.record(),"qualification":"not_claimed"});
    if settings.title.is_some() || settings.public_url.is_some() || !settings.includes.is_empty() {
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
    for path in std::iter::once("adapter.json".to_owned())
        .chain(std::iter::once("native-inputs/site.json".to_owned()))
        .chain(retained_paths.values().cloned())
    {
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
    Ok(Some(service::Product {
        inventory: Inventory { files, entrypoints },
        editor_catalog: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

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
                description: None,
                features: Vec::new(),
                source: "docs/a.md".into(),
                title: "A".into(),
                slug: "a".into(),
                id: "a".into(),
            },
            Page {
                description: None,
                features: Vec::new(),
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
            excluded_components: &[],
            included: Vec::new(),
            components: BTreeSet::new(),
            limits: &limits,
        };
        let source = "# One\n\n# One\n\n| Key | Value |\n| --- | --- |\n| false | 0 |\n\n```rust\nlet x = false;\n```\n\n[Next](b.md#two)\n";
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
            let error = adapter
                .markdown_inner(
                    &pages[0],
                    fragment,
                    None,
                    &mut Default::default(),
                    Some(&BTreeSet::new()),
                    &mut 1,
                )
                .unwrap_err();
            assert_eq!(error.code, "docs_link");
            assert!(error.message.contains("docs/a.md: unresolved link"));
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
            description: None,
            features: Vec::new(),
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
            excluded_components: &[],
            included: Vec::new(),
            components: BTreeSet::new(),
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
        Ok(())
    }
    #[test]
    fn diagram_fences_render_scoped_components_without_trusting_other_fences() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"));
        let inputs = Inputs::default();
        let root = InputRoot::authorize(path, &inputs).unwrap();
        let pages = vec![Page {
            description: None,
            features: Vec::new(),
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
            excluded_components: &[],
            included: Vec::new(),
            components: BTreeSet::new(),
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
            description: None,
            features: Vec::new(),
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
            excluded_components: &[],
            included: Vec::new(),
            components: BTreeSet::new(),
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
                description: None,
                features: Vec::new(),
                source: "README.md".into(),
                title: "Reading".into(),
                slug: "".into(),
                id: "reading".into(),
            },
            Page {
                description: None,
                features: Vec::new(),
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
            excluded_components: &[],
            included: Vec::new(),
            components: BTreeSet::new(),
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
        assert!(adapter.markdown(&pages[0], &fence.repeat(17)).is_err());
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
            description: None,
            features: Vec::new(),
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
            excluded_components: &[],
            included: Vec::new(),
            components: BTreeSet::new(),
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
            description: None,
            features: Vec::new(),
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
            excluded_components: &[],
            included: Vec::new(),
            components: BTreeSet::new(),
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
        let path = Path::new(env!("CARGO_MANIFEST_DIR"));
        let inputs = Inputs::default();
        let root = InputRoot::authorize(path, &inputs).unwrap();
        let pages = vec![Page {
            description: None,
            features: Vec::new(),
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
            excluded_components: &[],
            included: Vec::new(),
            components: BTreeSet::new(),
            limits: &limits,
            routing: None,
        };
        adapter.markdown(&pages[0], source).unwrap().0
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
    fn generic_consumer(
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
            "the large capacity admits up to 4194304 bytes (--capacity large)",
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
        let larger = vec![0u8; 4_194_304 + 1];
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
            description: None,
            features: Vec::new(),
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
            excluded_components: &[],
            included: Vec::new(),
            components: BTreeSet::new(),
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
    #[test]
    fn the_shell_carries_plex_and_the_terminess_subset_with_their_licenses() {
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
            sources.contains(&format!("crates/regen-render/src/fonts/{name}").as_str())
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
        assert!(
            html.contains(&attribute("assets/regen-fonts.css"))
                && html.contains(&attribute("assets/regen-syntax.css")),
            "{html}"
        );
        assert!(html.contains(&format!(
            "{}>Terminess license",
            attribute(&format!(
                "assets/fonts/{}/terminess-OFL.txt",
                regen_render::fonts::sha256()
            ))
        )));
        assert!(html.contains("<pre><code class=\"language-sh\" data-syntax=\"sh\"><span class=\"tk-fn\">regen</span> documentation <span class=\"tk-var\">&lt;SOURCE_ROOT&gt;</span> <span class=\"tk-flag\">--flag</span> <span class=\"tk-comment\"># note</span>\n</code></pre>"));
        assert!(html.contains("<pre><code class=\"language-text\">plain &lt;b&gt;\n</code></pre>"));
    }
    #[test]
    fn a_shared_font_base_loads_the_subset_from_its_content_address_and_ships_no_font() {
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
        let license = format!(
            "{shared}{}/terminess-OFL.txt",
            regen_render::fonts::sha256()
        )
        .replace('/', "&#x2F;");
        assert!(
            html.contains(&format!("href=\"{license}\">Terminess license")),
            "{html}"
        );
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
    fn a_glossary_marks_prose_resolves_references_and_fills_its_page() {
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
        assert!(glossary.contains("generated from the glossary"));
        assert!(
            stage
                .join("guide/assets/source/docs/glossary.json")
                .is_file()
        );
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
    fn unresolved_or_misplaced_references_refuse_the_build() {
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
        let (directory, args) = generic_consumer("A [[packet|packet]].\n", &[]);
        run(&args).unwrap();
        assert!(
            fs::read_to_string(directory.0.join("stage/guide/index.html"))
                .unwrap()
                .contains("<p>A [[packet|packet]].</p>")
        );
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
        assert!(home.contains("<p class=\"site-title\">Project guidelines</p>"));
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
    fn includes_are_closed_named_and_not_nested() {
        let (_directory, args) =
            included_guide("```regen-include\nabsent\n```\n", include_settings());
        assert!(
            run(&args)
                .unwrap_err()
                .message
                .contains("regen-include absent: not an include of the guide")
        );
        let mut settings = include_settings();
        settings["includes"]["nested"] = json!({"source":"nested.md"});
        let (directory, args) = included_guide("```regen-include\nnested\n```\n", settings);
        fs::write(
            directory.0.join("source/nested.md"),
            "```regen-include\nrules-table\n```\n",
        )
        .unwrap();
        assert!(
            run(&args)
                .unwrap_err()
                .message
                .contains("an included fragment holds no regen-include fence")
        );
        let mut settings = include_settings();
        settings["includes"]["escape"] = json!({"source":"../outside.md"});
        let (_directory, args) = included_guide("text\n", settings);
        assert_eq!(run(&args).unwrap_err().code, "docs_settings");
        let mut settings = include_settings();
        settings["includes"]["both"] = json!({"source":"build/rules.md","data":"rules.toml"});
        let (_directory, args) = included_guide("text\n", settings);
        assert_eq!(run(&args).unwrap_err().code, "docs_settings");
        // Without settings the guide keeps its generic title.
        let (directory, args) = generic_consumer("# Plain\n", &[]);
        run(&args).unwrap();
        assert!(
            fs::read_to_string(directory.0.join("stage/guide/index.html"))
                .unwrap()
                .contains("<p class=\"site-title\">Source documentation</p>")
        );
    }
}
