// SPDX-License-Identifier: Apache-2.0
//! Optional pure site assembly. All bytes enter through explicit artifact custody.
//! Installation, recovery, navigation UI and qualification belong to callers.
mod composition;
mod links;
mod navigation;
pub mod page_report;
pub mod provider;
mod routes;
pub use composition::{STATIC_INVENTORY_SCHEMA, StaticDeclaration, StaticEntry, StaticInventory};
/// Source-neutral shell for a Markdown guide; optional component assets are selected separately.
pub const GUIDE_TEMPLATE: &[u8] = include_bytes!("site/guide.html");
pub const GUIDE_CSS: &[u8] = include_bytes!("site/guide.css");

use crate::{SourceSpan, check, template};
pub use regen_core::capacity::{
    GenerationMode, SiteCapacity, TAILORED_ATTRIBUTE, TAILORED_COMMENT, TAILORED_MARKER,
};
use regen_core::{ArtifactStorage, BindingStorage, Cancellation, Error, Result, contracts::Limits};
use regen_formats::json::{Document, Kind, Node};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const CONFIG_SCHEMA: &[u8] = include_bytes!("../contracts/site.schema.json");
pub const RESULT_SCHEMA: &[u8] = include_bytes!("../contracts/site-results.schema.json");
pub const PROFILE_ID: &str = "regen-site-r02";
pub const CONFIG_ID: &str = "urn:regen:site:config:1";
pub const RESULT_ID: &str = "urn:regen:site:results:4";
pub const PROFILE_VERSION: &str = "2.0.0";
pub const REPORT_FORMAT: &str = "regen.site-report/2";

/// Explicit host selection for one build: admission limits and which derived
/// records are written. Authored or generated data never selects either.
#[derive(Clone, Copy, Debug)]
pub struct Generation {
    pub limits: Limits,
    pub mode: GenerationMode,
}
impl Generation {
    /// Complete build under explicit limits; the behavior of `render`.
    pub fn full(limits: &Limits) -> Self {
        Self {
            limits: *limits,
            mode: GenerationMode::Full,
        }
    }
    pub fn select(capacity: SiteCapacity, mode: GenerationMode) -> Self {
        Self {
            limits: capacity.limits(),
            mode,
        }
    }
    pub fn record(&self) -> GenerationRecord {
        GenerationRecord {
            capacity: SiteCapacity::of(&self.limits),
            limits: self.limits,
            mode: self.mode,
            omitted: self.mode.omitted(),
        }
    }
}
/// What a build states about itself in `regen-site.json`: the named capacity
/// when its limits are exactly one, the exact limits, the mode and its losses.
#[derive(Clone, Debug, Serialize)]
pub struct GenerationRecord {
    pub capacity: Option<SiteCapacity>,
    pub limits: Limits,
    pub mode: GenerationMode,
    pub omitted: &'static [&'static str],
}
/// Reader-visible statement element inserted as the last element of the body
/// of every page of a tailored build. Fixed bytes: no authored or generated
/// value enters it and the mode is one of two closed names. It needs no script
/// or stylesheet, stays in view while scrolling and is part of a printed page.
pub fn tailored_banner(mode: GenerationMode) -> Vec<u8> {
    format!("<div {TAILORED_ATTRIBUTE}=\"{0}\" role=\"note\" style=\"position:fixed;left:0;right:0;bottom:0;z-index:2147483647;margin:0;padding:6px 12px;border-top:2px solid #000;background:#ffd54a;color:#000;font:600 13px/1.4 system-ui,sans-serif;text-align:center;print-color-adjust:exact\">ReGen tailored build (--mode {0}): not a complete build. Do not verify, assemble or publish it.</div>",
        mode.name()).into_bytes()
}
/// Reader-visible statement installed at the mount root of a tailored build.
pub fn tailored_notice(mode: GenerationMode) -> Vec<u8> {
    format!("ReGen tailored build: mode {}\n\nThis output was generated with --mode {} and is not a complete build.\nOmitted relative to --mode full: {}.\nIt must not be verified, assembled, released or published.\nRegenerate with the default mode (--mode full) for a complete build.\n",
        mode.name(), mode.name(), mode.omitted().join(", ")).into_bytes()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub title: String,
    pub base_url: String,
    pub default_language: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Language {
    pub code: String,
    pub name: String,
    pub direction: String,
    /// Locale-owned JSON data, not the current page's data.
    pub data: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub translation_id: String,
    pub language: String,
    pub slug: String,
    pub template: String,
    pub data: String,
    /// File name of the page's output in its directory; absent: `index.html`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Media type of the page's output; absent: the type of `file`'s extension.
    /// Only `text/html` pages receive HTML processing (escaping, link checks,
    /// source binding, navigation projection); every other page is written as
    /// the template renders it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub resource: String,
    pub destination: String,
}
/// Explicit adapter lineage for non-JSON originals. This is a declared mapping,
/// not independently established semantic equivalence. Missing maps stay on the
/// actual normalized JSON artifact and are never reassigned to a page original.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdaptedOrigin {
    pub data: String,
    pub pointer: String,
    pub source: String,
    pub start: usize,
    pub end: usize,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub source_pointer: Option<String>,
    pub adapter: BindingStorage,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub format: String,
    pub site_id: String,
    pub site: Project,
    /// Author order is preserved for alternates and language selectors.
    pub languages: Vec<Language>,
    pub pages: Vec<Page>,
    /// Root context `shared`, with its own original ownership.
    pub shared: String,
    pub assets: Vec<Asset>,
    pub mode: Mode,
    pub adapted_origins: Vec<AdaptedOrigin>,
    /// Additional root keys; never allowed to shadow generated/namespaced keys.
    #[serde(default)]
    pub root_context: Option<String>,
    /// Exact verified artifact IDs granting BOTH template and value trust.
    #[serde(default)]
    pub trusted_safe_inputs: Vec<String>,
    /// Byte-bound metadata only: external bytes are not renderer products.
    #[serde(default)]
    pub static_inventory: Option<String>,
    /// Relative serving mount, independent of canonical URL identity.
    #[serde(default)]
    pub mount: String,
    /// Explicit serving assembly root; canonical page identity stays in `site.base_url`.
    /// An absent value preserves the canonical base as the serving root.
    #[serde(default)]
    pub serving_base_url: Option<String>,
    /// Exact deployment-relative navigation targets owned outside this render.
    /// They are declarations, not observed artifacts or resource permissions.
    #[serde(default)]
    pub external_navigation: Vec<String>,
    /// Explicit format (`json`, `toml`, `yaml`) of named data resources. A data
    /// resource without an entry is read by its extension, JSON otherwise.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub data_formats: BTreeMap<String, String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Deployed,
    Offline,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    Template,
    Data,
    GeneratedData,
    StaticInventory,
    Asset,
    Original,
}
pub struct Resource<'a> {
    pub name: &'a str,
    pub kind: ResourceKind,
    pub artifact: &'a ArtifactStorage,
    pub bytes: &'a [u8],
}
#[derive(Serialize)]
pub struct ResourceRecord {
    pub logical_name: String,
    pub kind: ResourceKind,
    pub artifact: ArtifactStorage,
}
#[derive(Clone, Debug, Serialize)]
pub struct Route {
    pub translation_id: String,
    pub language: String,
    pub route: String,
    pub destination: String,
    pub canonical: String,
    pub url: String,
    pub media_type: String,
}
#[derive(Debug)]
pub struct Product {
    pub destination: String,
    pub artifact: ArtifactStorage,
    pub bytes: Vec<u8>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Origin {
    pub span: SourceSpan,
    pub profile: BindingStorage,
    pub pointer: Option<String>,
    pub basis: &'static str,
    pub adapter: Option<BindingStorage>,
    pub value_kind: &'static str,
}
#[derive(Serialize)]
pub struct PageRecord {
    pub id: String,
    pub translation_id: String,
    pub language: String,
    pub destination: String,
    pub context_artifact: ArtifactStorage,
    /// Generated aggregate context has an explicit derived identity.
    /// Only `origins` contains navigable original locations.
    pub origins: BTreeMap<String, Origin>,
    pub rendering: template::Rendered,
    pub elements: Vec<Element>,
    /// Exact native DOM child-node paths, independent of visible text.
    pub navigation: Vec<navigation::Target>,
    /// Native DOM-shape binding: a matching tag/path alone is not authority.
    pub dom_sha256: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Counterpart {
    pub language: String,
    pub available: bool,
    pub page_id: Option<String>,
    pub element_id: Option<String>,
    pub destination: Option<String>,
    pub origins: Vec<Origin>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Element {
    pub id: String,
    pub structure: String,
    pub output_start: usize,
    pub output_end: usize,
    pub origin: Origin,
    pub counterparts: Vec<Counterpart>,
}
#[derive(Serialize)]
pub struct Report {
    pub format: &'static str,
    pub site_id: String,
    pub configuration: ArtifactStorage,
    pub mode: Mode,
    pub languages: Vec<Language>,
    pub resources: Vec<ResourceRecord>,
    pub copies: Vec<CopyRecord>,
    pub routes: Vec<Route>,
    /// Native complete graph; the wire carries only byte-bound page locators.
    #[serde(skip)]
    pub pages: Vec<PageRecord>,
    pub page_reports: Vec<PageReportEntry>,
    pub generation: GenerationRecord,
    pub mount: String,
    pub static_inventory: Option<StaticDeclaration>,
    /// Nonrecursive inventory: excludes this report itself; the ordinary host
    /// supplies the final inventory including reports, before installation.
    pub payloads: Vec<InventoryEntry>,
}
#[derive(Serialize)]
pub struct PageReportEntry {
    pub id: String,
    pub translation_id: String,
    pub language: String,
    /// HTML destination, not the JSON report destination.
    pub destination: String,
    /// Nonauthorizing source-to-page locator, derived from native elements.
    pub source_ids: Vec<String>,
    pub report: InventoryEntry,
}
#[derive(Serialize)]
pub struct InventoryEntry {
    pub destination: String,
    pub artifact: ArtifactStorage,
}
#[derive(Serialize)]
pub struct CopyRecord {
    pub resource: String,
    pub source: ArtifactStorage,
    pub destination: String,
    pub output: ArtifactStorage,
}
pub struct Site {
    pub products: Vec<Product>,
    pub report: Report,
}
#[derive(Clone, Debug, Serialize)]
pub struct PlannedOutput {
    pub destination: String,
    pub id: String,
    pub media_type: String,
    pub profile: BindingStorage,
    pub report: bool,
}
/// Predeclare exact destinations and profiles before closing an ordinary plan.
pub fn plan_outputs(
    config: &Config,
    resources: &[Resource<'_>],
    limits: &Limits,
) -> Result<Vec<PlannedOutput>> {
    plan_outputs_with(config, resources, &Generation::full(limits))
}
/// As `plan_outputs`, for an explicitly selected generation mode.
pub fn plan_outputs_with(
    config: &Config,
    resources: &[Resource<'_>],
    generation: &Generation,
) -> Result<Vec<PlannedOutput>> {
    let limits = &generation.limits;
    let (_, _, routes) = routes::routes(config, limits)?;
    let inventory = composition::inventory(config, resources, limits, &regen_core::NeverCancel)?;
    plan_routes(
        config,
        resources,
        &routes,
        inventory.as_ref(),
        limits,
        generation.mode,
    )
}
fn plan_routes(
    config: &Config,
    resources: &[Resource<'_>],
    routes: &[Route],
    inventory: Option<&StaticDeclaration>,
    limits: &Limits,
    mode: GenerationMode,
) -> Result<Vec<PlannedOutput>> {
    let profiles = regen_core::sha256(regen_core::PROFILES_BYTES);
    let opaque = BindingStorage::new("asset-inventory-and-opaque-copy", "1.0.0", profiles)?;
    let mut paths = routes::Paths::default();
    let mut outputs = Vec::new();
    let report_profile = profile()?;
    let mut add = |destination: String,
                   media_type: &str,
                   profile: BindingStorage,
                   report: bool|
     -> Result<()> {
        paths.insert(&destination)?;
        outputs.push(PlannedOutput {
            id: artifact_id(&destination),
            destination,
            media_type: media_type.into(),
            profile,
            report,
        });
        Ok(())
    };
    for route in routes {
        add(
            route.destination.clone(),
            &route.media_type,
            page_profile(&route.media_type)?,
            false,
        )?;
        if mode == GenerationMode::Quick {
            continue;
        }
        let id = page_id(&config.site_id, &route.translation_id, &route.language);
        add(
            page_report_destination(config, &id),
            "application/json",
            report_profile.clone(),
            true,
        )?;
    }
    for asset in &config.assets {
        let source = resource(resources, &asset.resource, ResourceKind::Asset)?;
        if !asset.destination.starts_with("assets/") {
            return Err(invalid("assets must use the reserved assets/ namespace"));
        }
        add(
            composition::mounted(config, &asset.destination),
            source.artifact.media_type(),
            opaque.clone(),
            false,
        )?;
    }
    add(
        composition::mounted(config, "sitemap.xml"),
        "application/xml",
        opaque.clone(),
        false,
    )?;
    if mode.tailored() {
        add(
            composition::mounted(config, TAILORED_MARKER),
            "text/plain",
            opaque,
            false,
        )?;
    }
    if config.mode == Mode::Offline {
        add(
            composition::mounted(config, "offline-packet.json"),
            "application/json",
            json_profile()?,
            false,
        )?;
    }
    add(
        composition::mounted(config, "regen-site.json"),
        "application/json",
        report_profile,
        true,
    )?;
    if outputs.len() as u64 > limits.outputs {
        return Err(Error::limit("complete planned site outputs"));
    }
    outputs.sort_by(|a, b| a.destination.cmp(&b.destination));
    // External declarations share the same collision domain, not output custody.
    if let Some(inventory) = inventory {
        for entry in &inventory.inventory.entries {
            paths.insert(&entry.destination)?;
            if outputs
                .iter()
                .any(|output| output.id == entry.artifact.id())
            {
                return Err(invalid(
                    "external artifact identity collides with native output",
                ));
            }
        }
        if outputs
            .len()
            .checked_add(inventory.inventory.entries.len())
            .is_none_or(|n| n as u64 > limits.outputs)
        {
            return Err(Error::limit(
                "complete declared serving inventory population",
            ));
        }
    }
    if config.external_navigation.len() as u64 > limits.resources {
        return Err(Error::limit("external navigation population"));
    }
    if config.mode == Mode::Offline && !config.external_navigation.is_empty() {
        return Err(invalid(
            "offline packets require actual local navigation targets or explicit absolute external links",
        ));
    }
    for destination in &config.external_navigation {
        // Shared portable collision domain prevents reclassifying an actual
        // generated/static artifact to bypass its byte or fragment checks.
        paths.insert(destination)?;
    }
    Ok(outputs)
}
impl Config {
    pub fn decode(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        if bytes.len() as u64 > limits.control_bytes {
            return Err(Error::limit("site configuration bytes"));
        }
        let mut parse_limits = *limits;
        parse_limits.memory_bytes = limits.memory_bytes / 64;
        Document::parse_with_cancel(bytes, &parse_limits, cancel)?;
        serde_json::from_slice(bytes).map_err(|e| Error::invalid("site_config", e.to_string()))
    }
}
/// Site assembly semantics and its structured report share this profile.
/// The independently bound result schema controls report wire admission.
pub fn profile() -> Result<BindingStorage> {
    BindingStorage::new(
        PROFILE_ID,
        PROFILE_VERSION,
        regen_core::sha256(RESULT_SCHEMA),
    )
}
fn json_profile() -> Result<BindingStorage> {
    BindingStorage::new(
        "json-rfc8259-unique-utf8",
        "1.0.0",
        regen_core::sha256(regen_core::PROFILES_BYTES),
    )
}
fn ptr(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}
fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("site_config", message)
}
/// Media type of HTML pages: the only output that receives HTML processing.
pub const HTML: &str = "text/html";
/// The output file name of a page in its directory: declared, else `index.html`.
pub fn page_file(page: &Page) -> Result<&str> {
    let Some(file) = page.file.as_deref() else {
        return Ok("index.html");
    };
    if file.is_empty()
        || file.len() > 255
        || file.starts_with('.')
        || file.ends_with('.')
        || !file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(invalid(format!(
            "page {} file {file:?} must be one plain file name (letters, digits, '-', '_', '.')",
            page.translation_id
        )));
    }
    Ok(file)
}
/// Whether the page is its locale's home page: an empty slug written as `index.html`.
pub fn page_is_home(page: &Page) -> bool {
    page.slug.is_empty() && page.file.as_deref().is_none_or(|file| file == "index.html")
}
/// The media type a file extension names in a page or asset destination.
pub fn extension_media_type(file: &str) -> Option<&'static str> {
    let (_, extension) = file.rsplit_once('.')?;
    Some(match extension.to_ascii_lowercase().as_str() {
        "html" | "htm" => HTML,
        "txt" | "text" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "json" => "application/json",
        "xml" => "application/xml",
        "csv" => "text/csv",
        "tsv" => "text/tab-separated-values",
        "svg" => "image/svg+xml",
        "yaml" | "yml" => "application/yaml",
        "toml" => "application/toml",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "ics" => "text/calendar",
        "atom" => "application/atom+xml",
        "rss" => "application/rss+xml",
        "webmanifest" => "application/manifest+json",
        _ => return None,
    })
}
fn valid_media_type(media: &str) -> bool {
    let token = |part: &str| {
        !part.is_empty()
            && part.len() <= 127
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"!#$&^_.+-".contains(&b))
    };
    media
        .split_once('/')
        .is_some_and(|(kind, subtype)| token(kind) && token(subtype))
}
/// The media type of a page's output: declared, else known from its file's extension.
pub fn page_media_type(page: &Page) -> Result<String> {
    let file = page_file(page)?;
    match &page.media_type {
        Some(media) if valid_media_type(media) => Ok(media.clone()),
        Some(media) => Err(invalid(format!(
            "page {} media_type {media:?} is not a lowercase type/subtype without parameters",
            page.translation_id
        ))),
        None => extension_media_type(file)
            .map(str::to_owned)
            .ok_or_else(|| {
                invalid(format!(
                    "page {} file {file:?} has no known media type; declare \"media_type\"",
                    page.translation_id
                ))
            }),
    }
}
/// The output profile of a page of `media`: HTML tree construction for HTML,
/// unique-key JSON for JSON, exact opaque bytes for every other type.
fn page_profile(media: &str) -> Result<BindingStorage> {
    let profiles = regen_core::sha256(regen_core::PROFILES_BYTES);
    match media {
        HTML => BindingStorage::new("html-pinned-tree-construction", "1.0.0", profiles),
        "application/json" => json_profile(),
        _ => BindingStorage::new("asset-inventory-and-opaque-copy", "1.0.0", profiles),
    }
}
/// Media types of the pages written as opaque bytes (neither HTML nor JSON):
/// a site provider descriptor declares each beside the asset media types.
pub fn page_output_media(config: &Config) -> Result<Vec<String>> {
    let mut media = BTreeSet::new();
    for page in &config.pages {
        let selected = page_media_type(page)?;
        if !matches!(selected.as_str(), HTML | "application/json") {
            media.insert(selected);
        }
    }
    Ok(media.into_iter().collect())
}
/// The structured formats site data is read in. JSON is parsed directly; TOML
/// and YAML are read by ReGen's own readers and their checked conversion to
/// JSON, and their values keep their spans in the original file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataFormat {
    Json,
    Toml,
    Yaml,
}
impl DataFormat {
    pub const ALL: [Self; 3] = [Self::Json, Self::Toml, Self::Yaml];
    pub fn name(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Toml => "toml",
            Self::Yaml => "yaml",
        }
    }
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Json => "application/json",
            Self::Toml => "application/toml",
            Self::Yaml => "application/yaml",
        }
    }
    /// The ReGen profile of the format, as `regen.profiles/1` names it.
    pub fn profile_id(self) -> &'static str {
        match self {
            Self::Json => "json-rfc8259-unique-utf8",
            Self::Toml => "toml11",
            Self::Yaml => "yaml12-core-single-string-keys",
        }
    }
    pub fn from_name(name: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|format| format.name() == name)
            .ok_or_else(|| {
                invalid(format!(
                    "unknown data format {name:?}; use json, toml or yaml"
                ))
            })
    }
    /// The format a data file's extension names, if any.
    pub fn of_extension(name: &str) -> Option<Self> {
        match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "toml" => Some(Self::Toml),
            "yaml" | "yml" => Some(Self::Yaml),
            _ => None,
        }
    }
    fn of_resource(resource: &Resource<'_>) -> Result<Self> {
        let profiles = regen_core::sha256(regen_core::PROFILES_BYTES);
        Self::ALL.into_iter().find(|format| resource.artifact.media_type() == format.media_type()
            && resource.artifact.profile().id() == format.profile_id() && resource.artifact.profile().version() == "1.0.0"
            && resource.artifact.profile().digest() == profiles)
            .ok_or_else(|| invalid(format!("site data {} requires JSON, TOML or YAML bound to its exact ReGen profile; select a format adapter explicitly", resource.name)))
    }
}
/// The format of the named data resource: its `data_formats` entry, else its
/// extension, else JSON.
pub fn data_format(config: &Config, name: &str) -> Result<DataFormat> {
    match config.data_formats.get(name) {
        Some(format) => DataFormat::from_name(format),
        None => Ok(DataFormat::of_extension(name).unwrap_or(DataFormat::Json)),
    }
}
/// JSON of structured data in `format`, read by ReGen's own reader: JSON after
/// its unique-key parse, TOML and YAML through their checked conversion to JSON.
/// `name` names the data in a refusal.
pub fn data_json(
    format: DataFormat,
    name: &str,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let named = |mut error: Error| {
        error.message = format!("data {name} ({}): {}", format.name(), error.message);
        error
    };
    match format {
        DataFormat::Json => {
            Document::parse_with_cancel(bytes, limits, cancel).map_err(named)?;
            Ok(bytes.to_vec())
        }
        #[cfg(feature = "toml")]
        DataFormat::Toml => regen_formats::toml::Document::parse_with_cancel(bytes, limits, cancel)
            .and_then(|document| document.to_json_checked(limits, cancel))
            .map_err(named),
        #[cfg(feature = "yaml")]
        DataFormat::Yaml => regen_formats::yaml::Document::parse_with_cancel(bytes, limits, cancel)
            .and_then(|document| document.to_json_checked(limits, cancel))
            .map_err(named),
        #[allow(unreachable_patterns)]
        _ => Err(Error::new(
            regen_core::contracts::Disposition::Unsupported,
            "format_feature",
            format!(
                "data {name} is {}, which this build does not read; build with the {} feature",
                format.name(),
                format.name()
            ),
        )),
    }
}
/// JSON of a TOML or YAML data resource through ReGen's checked conversion, and
/// the span in the original of each value the conversion carries, by JSON pointer.
fn convert_data(
    format: DataFormat,
    source: &Resource<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Vec<u8>, BTreeMap<String, (usize, usize)>)> {
    let named = |mut error: Error| {
        error.message = format!(
            "site data {} ({}) source index: {}",
            source.name,
            format.name(),
            error.message
        );
        error
    };
    let json = data_json(format, source.name, source.bytes, limits, cancel)?;
    let profile = match format {
        DataFormat::Json => return Err(invalid("JSON site data is read directly")),
        DataFormat::Toml => regen_formats::Profile::Toml,
        DataFormat::Yaml => regen_formats::Profile::Yaml,
    };
    let mut spans = BTreeMap::new();
    regen_formats::source_index(
        profile,
        source.bytes,
        source.artifact.id(),
        limits,
        cancel,
        |node| {
            let (Some(start), Some(end)) = (node.start, node.end) else {
                return Ok(());
            };
            let mut pointer = String::new();
            for part in node.address {
                match (part.kind, part.value) {
                    ("value", regen_formats::SourceAddressValue::Key(key)) => {
                        pointer.push('/');
                        pointer.push_str(&ptr(key));
                    }
                    ("ordinal", regen_formats::SourceAddressValue::Ordinal(index)) => {
                        pointer.push('/');
                        pointer.push_str(&index.to_string());
                    }
                    // Aliases and other native roles have no JSON pointer of their own.
                    _ => return Ok(()),
                }
            }
            if spans.len() as u64 >= limits.units {
                return Err(Error::limit("site converted data spans"));
            }
            spans.entry(pointer).or_insert((start, end));
            Ok(())
        },
    )
    .map_err(named)?;
    Ok((json, spans))
}
fn resource<'a>(
    resources: &'a [Resource<'a>],
    name: &str,
    kind: ResourceKind,
) -> Result<&'a Resource<'a>> {
    resources
        .iter()
        .find(|r| r.name == name && r.kind == kind)
        .ok_or_else(|| Error::missing(format!("undeclared site resource {name}")))
}
// All callers have already verified the complete immutable artifact bytes.
// Reuse that bound digest instead of hashing the entire source for each value.
fn verified_span(source: &Resource<'_>, range: std::ops::Range<usize>) -> Result<SourceSpan> {
    if range.start > range.end || range.end > source.bytes.len() {
        return Err(invalid("invalid original source occurrence"));
    }
    Ok(SourceSpan {
        artifact_id: source.artifact.id().into(),
        sha256: source.artifact.digest().into(),
        start: range.start,
        end: range.end,
    })
}
fn navigation_origin<'a>(
    origins: &'a BTreeMap<String, Origin>,
    pointer: &str,
) -> Option<&'a Origin> {
    let nested = pointer.strip_prefix('/').is_some_and(|p| p.contains('/'));
    origins.get(pointer).filter(|origin| match origin.basis {
        "adapter_declared" => {
            nested
                && origin.pointer.as_deref() != Some("")
                && (origin.pointer.is_some() || !matches!(origin.value_kind, "object" | "array"))
        }
        _ => origin.pointer.is_some(),
    })
}
/// `converted`: the original spans of data read through a checked conversion,
/// by JSON pointer; a value without one keeps no origin (never a JSON offset).
fn original_map(
    node: &Node<'_>,
    prefix: &str,
    source: &Resource<'_>,
    converted: Option<&BTreeMap<String, (usize, usize)>>,
    out: &mut BTreeMap<String, Origin>,
    memory: &mut u64,
    limits: &Limits,
) -> Result<()> {
    if out.len() as u64 >= limits.units {
        return Err(Error::limit("site context source mappings"));
    }
    // Tree-node/Origin headers, owned binding strings, and both pointer copies.
    // This reservation also covers later declared adapter binding metadata.
    *memory = memory
        .checked_add(2048)
        .and_then(|n| n.checked_add((prefix.len() as u64).saturating_mul(2)))
        .ok_or_else(|| Error::limit("site origin storage"))?;
    if *memory > limits.memory_bytes / 16 {
        return Err(Error::limit("site retained origin shape"));
    }
    let located = match converted {
        None => Some((node.span.clone(), "native_json")),
        Some(spans) => spans
            .get(prefix)
            .map(|&(start, end)| (start..end, "native_converted"))
            .or_else(|| {
                prefix
                    .is_empty()
                    .then_some((0..source.bytes.len(), "native_converted"))
            }),
    };
    if let Some((range, basis)) = located {
        out.insert(
            prefix.into(),
            Origin {
                span: verified_span(source, range)?,
                profile: source.artifact.profile().clone(),
                pointer: None,
                basis,
                adapter: None,
                value_kind: match &node.kind {
                    Kind::Null => "null",
                    Kind::Bool(_) => "boolean",
                    Kind::Number(_) => "number",
                    Kind::String(_) => "string",
                    Kind::Array(_) => "array",
                    Kind::Object(_) => "object",
                },
            },
        );
    }
    match &node.kind {
        Kind::Object(members) => {
            for member in members {
                original_map(
                    &member.value,
                    &format!("{prefix}/{}", ptr(&member.key)),
                    source,
                    converted,
                    out,
                    memory,
                    limits,
                )?;
            }
        }
        Kind::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                original_map(
                    value,
                    &format!("{prefix}/{index}"),
                    source,
                    converted,
                    out,
                    memory,
                    limits,
                )?;
            }
        }
        _ => (),
    }
    Ok(())
}
struct Data<'a> {
    /// The JSON the context carries: the source's bytes, or their conversion.
    json: &'a [u8],
    document: Document<'a>,
    origins: BTreeMap<String, Origin>,
}
fn append_data(
    context: &mut regen_core::BoundedBytes,
    namespace: &str,
    data: &Data<'_>,
    origins: &mut BTreeMap<String, Origin>,
    limits: &Limits,
) -> Result<()> {
    use std::io::Write;
    write!(context, ",\"{namespace}\":").map_err(|e| Error::limit(e.to_string()))?;
    context
        .write_all(data.json)
        .map_err(|e| Error::limit(e.to_string()))?;
    if (origins.len() as u64)
        .checked_add(data.origins.len() as u64)
        .is_none_or(|n| n > limits.units)
    {
        return Err(Error::limit("site context mapping population"));
    }
    for (pointer, origin) in &data.origins {
        origins.insert(format!("/{namespace}{pointer}"), origin.clone());
    }
    Ok(())
}
/// Output identity is independent of payload bytes and available before render.
pub fn artifact_id(destination: &str) -> String {
    format!("site-{}", regen_core::sha256(destination.as_bytes()))
}
/// Logical page identity is stable across localized slug/content changes.
pub fn page_id(site: &str, translation: &str, language: &str) -> String {
    format!(
        "page-{}",
        regen_core::sha256(format!("{site}\0{translation}\0{language}").as_bytes())
    )
}
/// Exact mounted report path, available before rendering any page.
pub fn page_report_destination(config: &Config, id: &str) -> String {
    composition::mounted(config, &format!("regen-site-pages/{id}.json"))
}
fn product(
    destination: String,
    bytes: Vec<u8>,
    media: &str,
    profile: BindingStorage,
) -> Result<Product> {
    // Path-derived IDs are fixed-size and independent of payload identity.
    let id = artifact_id(&destination);
    let artifact = ArtifactStorage::capture(&id, &id, media, profile, &bytes)?;
    Ok(Product {
        destination,
        artifact,
        bytes,
    })
}
fn json_size(value: &impl Serialize, maximum: u64) -> Result<u64> {
    struct Counter {
        bytes: u64,
        maximum: u64,
    }
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let next = self
                .bytes
                .checked_add(bytes.len() as u64)
                .filter(|n| *n <= self.maximum)
                .ok_or_else(|| std::io::Error::other("site report byte limit"))?;
            self.bytes = next;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter { bytes: 0, maximum };
    serde_json::to_writer(&mut counter, value).map_err(|e| Error::limit(e.to_string()))?;
    Ok(counter.bytes)
}
fn account(total: &mut u64, count: usize, length: usize, limits: &Limits) -> Result<()> {
    if count as u64 > limits.outputs || length as u64 > limits.stream_bytes {
        return Err(Error::limit("site output population or stream"));
    }
    let next = total
        .checked_add(length as u64)
        .ok_or_else(|| Error::limit("site output bytes"))?;
    if next > limits.output_bytes || next > limits.memory_bytes / 8 {
        return Err(Error::limit("site retained complete payloads"));
    }
    *total = next;
    Ok(())
}
/// Assemble the complete site without filesystem, URL fetches, environment
/// discovery or output writes. The caller installs only a fully accepted result.
pub fn render(
    config_source: Resource<'_>,
    resources: &[Resource<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Site> {
    render_with(config_source, resources, &Generation::full(limits), cancel)
}
/// As `render`, for an explicitly selected generation mode. A tailored mode
/// writes fewer derived records and states so in the report index, in every
/// page and in a mount-root notice; it runs the same escaping, containment,
/// input isolation and link validation as a full build.
pub fn render_with(
    config_source: Resource<'_>,
    resources: &[Resource<'_>],
    generation: &Generation,
    cancel: &dyn Cancellation,
) -> Result<Site> {
    use std::io::Write;
    let limits = &generation.limits;
    let mode = generation.mode;
    limits.validate()?;
    check(cancel)?;
    config_source.artifact.verify(config_source.bytes)?;
    if config_source.bytes.len() as u64 > limits.control_bytes {
        return Err(Error::limit("site configuration bytes"));
    }
    let mut config_limits = *limits;
    config_limits.memory_bytes = limits.memory_bytes / 64;
    let config_document = Document::parse_with_cancel(config_source.bytes, &config_limits, cancel)?;
    let config: Config =
        serde_json::from_slice(config_source.bytes).map_err(|e| invalid(e.to_string()))?;
    let mut retained = config_source.bytes.len() as u64;
    let mut document_memory = config_document.storage_bytes();
    let mut names = BTreeMap::new();
    let mut identities = BTreeMap::new();
    identities.insert(config_source.artifact.id(), config_source.artifact);
    let profiles = regen_core::sha256(regen_core::PROFILES_BYTES);
    let tera = BindingStorage::new("tera-pinned-renderer", "1.0.0", profiles.clone())?;
    let opaque = BindingStorage::new("asset-inventory-and-opaque-copy", "1.0.0", profiles)?;
    if resources.len() as u64 > limits.resources {
        return Err(Error::limit("site resource count"));
    }
    for source in resources {
        check(cancel)?;
        source.artifact.verify(source.bytes)?;
        if source.kind == ResourceKind::Template
            && (source.artifact.media_type() != "text/x-tera" || source.artifact.profile() != &tera)
        {
            return Err(invalid(
                "site templates require the exact current Tera renderer profile",
            ));
        }
        if !regen_core::portable_path(source.name) || names.insert(source.name, source).is_some() {
            return Err(invalid("duplicate or unsafe site resource name"));
        }
        if let Some(previous) = identities.insert(source.artifact.id(), source.artifact)
            && !source.artifact.with_view(|view| previous.matches(view))
        {
            return Err(invalid("conflicting site artifact identity"));
        }
        retained = retained
            .checked_add(source.bytes.len() as u64)
            .ok_or_else(|| Error::limit("site resources"))?;
        if source.bytes.len() as u64 > limits.stream_bytes {
            return Err(Error::limit("site resource stream"));
        }
    }
    let source_generation = navigation::source_generation(config_source.artifact, &names, limits)?;
    // Borrowed source custody and retained parsed JSON have separate budgets.
    // Native Tera/Pest keeps its own guarded token/AST/depth admission.
    if retained > limits.input_resource_bytes || retained > limits.memory_bytes / 8 {
        return Err(Error::limit("site closure memory admission"));
    }
    let static_inventory = composition::inventory(&config, resources, limits, cancel)?;
    let external_bytes = static_inventory.as_ref().map_or(0, |i| {
        i.inventory
            .entries
            .iter()
            .map(|e| e.artifact.len())
            .sum::<u64>()
    });
    if retained
        .checked_add(external_bytes)
        .is_none_or(|n| n > limits.input_resource_bytes)
    {
        return Err(Error::limit("complete renderer and external input bytes"));
    }
    if static_inventory.as_ref().is_some_and(|i| {
        i.inventory.entries.iter().any(|e| {
            e.artifact.id() == config_source.artifact.id()
                && !e
                    .artifact
                    .with_view(|view| config_source.artifact.matches(view))
        })
    }) {
        return Err(invalid(
            "external artifact conflicts with configuration identity",
        ));
    }
    let (base, serving_base, routes) = routes::routes(&config, limits)?;
    let serving_base = serving_base.as_deref().unwrap_or(&base);
    plan_routes(
        &config,
        resources,
        &routes,
        static_inventory.as_ref(),
        limits,
        mode,
    )?;
    let mut templates: Vec<_> = resources
        .iter()
        .filter(|r| r.kind == ResourceKind::Template)
        .map(|r| template::Resource {
            name: r.name,
            artifact: r.artifact.id(),
            bytes: r.bytes,
        })
        .collect();
    templates.sort_by(|a, b| a.name.cmp(b.name));
    let trusted_safe = composition::trusted(&config, &config_source, resources)?;
    let policy = template::Policy {
        context: template::OutputContext::HtmlText,
        trusted_safe,
        environment: BTreeMap::new(),
        attributes: template::AttributePolicy::SafeQuotedSite,
    };
    // Every other page is text the template writes: no autoescape, no HTML checks.
    let text_policy = template::Policy {
        context: template::OutputContext::PlainText,
        trusted_safe,
        environment: BTreeMap::new(),
        attributes: template::AttributePolicy::Deny,
    };
    let mut origin_memory = 0u64;
    let data_names: BTreeSet<_> = config
        .languages
        .iter()
        .map(|l| l.data.as_str())
        .chain(config.pages.iter().map(|p| p.data.as_str()))
        .chain(std::iter::once(config.shared.as_str()))
        .chain(config.root_context.as_deref())
        .collect();
    for name in config.data_formats.keys() {
        if !data_names.contains(name.as_str()) {
            return Err(invalid(format!(
                "data_formats names {name}, which is not a selected data resource"
            )));
        }
    }
    // TOML and YAML data are read by ReGen's own readers and converted to JSON
    // first; the converted bytes outlive every document parsed from them.
    let mut converted = BTreeMap::new();
    for &name in &data_names {
        let source = resources
            .iter()
            .find(|r| {
                r.name == name && matches!(r.kind, ResourceKind::Data | ResourceKind::GeneratedData)
            })
            .ok_or_else(|| invalid(format!("missing selected site data {name}")))?;
        let format = DataFormat::of_resource(source)?;
        if config
            .data_formats
            .get(name)
            .is_some_and(|declared| declared != format.name())
        {
            return Err(invalid(format!(
                "site data {name} is declared {} in data_formats but supplied as {}",
                config.data_formats[name],
                format.name()
            )));
        }
        if format != DataFormat::Json {
            let (json, spans) = convert_data(format, source, limits, cancel)?;
            retained = retained
                .checked_add(json.len() as u64)
                .filter(|n| *n <= limits.input_resource_bytes && *n <= limits.memory_bytes / 8)
                .ok_or_else(|| Error::limit("site converted data bytes"))?;
            converted.insert(name, (json, spans));
        }
    }
    let mut documents = BTreeMap::new();
    for name in data_names {
        let source = resources
            .iter()
            .find(|r| {
                r.name == name && matches!(r.kind, ResourceKind::Data | ResourceKind::GeneratedData)
            })
            .ok_or_else(|| invalid("missing selected JSON data"))?;
        if source.kind == ResourceKind::GeneratedData
            && (config.root_context.as_deref() != Some(name)
                || config.shared == name
                || config.languages.iter().any(|l| l.data == name)
                || config.pages.iter().any(|p| p.data == name))
        {
            return Err(invalid(
                "generated data is only admitted as explicit root context",
            ));
        }
        let mut parse_limits = *limits;
        parse_limits.memory_bytes = (limits.memory_bytes / 8)
            .checked_sub(document_memory)
            .filter(|n| *n > 0)
            .ok_or_else(|| Error::limit("site retained JSON shape"))?;
        let (json, spans) = match converted.get(name) {
            Some((json, spans)) => (json.as_slice(), Some(spans)),
            None => (source.bytes, None),
        };
        let document = Document::parse_with_cancel(json, &parse_limits, cancel)?;
        if !matches!(document.root().kind, Kind::Object(_)) {
            return Err(invalid(format!(
                "site data {name} must be an object (a JSON object, TOML table or YAML mapping)"
            )));
        }
        document_memory = document_memory
            .checked_add(document.storage_bytes())
            .ok_or_else(|| Error::limit("site parsed data"))?;
        if document_memory > limits.memory_bytes / 8 {
            return Err(Error::limit("site retained JSON shape"));
        }
        let mut origins = BTreeMap::new();
        if source.kind != ResourceKind::GeneratedData {
            original_map(
                document.root(),
                "",
                source,
                spans,
                &mut origins,
                &mut origin_memory,
                limits,
            )?;
        }
        for (pointer, origin) in &mut origins {
            // A root aggregate is retained, but not a manufactured navigation point.
            if !pointer.is_empty() && !pointer.contains('\0') {
                origin.pointer = Some(pointer.clone());
            }
        }
        documents.insert(
            name,
            Data {
                json,
                document,
                origins,
            },
        );
    }
    if let Some(name) = config.root_context.as_deref() {
        composition::root_keys(
            &documents
                .get(name)
                .ok_or_else(|| invalid("missing root context"))?
                .document,
        )?;
    }
    for page in &config.pages {
        let document = &documents
            .get(page.data.as_str())
            .ok_or_else(|| invalid("missing page data"))?
            .document;
        document.root().field("title")?.string()?;
        document.root().field("description")?.string()?;
    }
    let mut mapped = BTreeSet::new();
    for origin in &config.adapted_origins {
        origin.adapter.validate()?;
        if !mapped.insert((&origin.data, &origin.pointer)) {
            return Err(invalid("duplicate adapted source pointer"));
        }
        let data = documents
            .get_mut(origin.data.as_str())
            .ok_or_else(|| invalid("adapted data is not a selected site input"))?;
        let value = data
            .origins
            .get_mut(&origin.pointer)
            .ok_or_else(|| invalid("adapted pointer does not identify an actual typed value"))?;
        let original = resource(resources, &origin.source, ResourceKind::Original)?;
        if origin
            .source_pointer
            .as_ref()
            .is_some_and(|p| !p.is_empty() && !p.starts_with('/'))
        {
            return Err(invalid("invalid adapted source JSON pointer"));
        }
        value.span = verified_span(original, origin.start..origin.end)?;
        value.profile = original.artifact.profile().clone();
        value.pointer.clone_from(&origin.source_pointer);
        value.basis = "adapter_declared";
        value.adapter = Some(origin.adapter.clone());
    }
    let mut config_origins = BTreeMap::new();
    // Only these authored configuration values enter the page context. Do not
    // retain source maps for adapter declarations or the complete page table.
    original_map(
        config_document.root().field("site")?,
        "/site",
        &config_source,
        None,
        &mut config_origins,
        &mut origin_memory,
        limits,
    )?;
    original_map(
        config_document.root().field("languages")?,
        "/languages",
        &config_source,
        None,
        &mut config_origins,
        &mut origin_memory,
        limits,
    )?;
    for (pointer, origin) in &mut config_origins {
        if !pointer.is_empty() {
            origin.pointer = Some(pointer.clone());
        }
    }
    let mut products = Vec::new();
    let mut fragments = links::Fragments::default();
    let mut copies = Vec::new();
    let mut records = Vec::new();
    let mut retained_graph_bytes = 0u64;
    // Retained native graph storage and encoded report bytes are distinct
    // budgets. Table encoding never relaxes the aggregate wire-report ceiling.
    let retained_graph_limit = limits.memory_bytes / 4;
    let mut output_bytes = 0u64;
    for route in &routes {
        check(cancel)?;
        let page = config
            .pages
            .iter()
            .find(|p| p.translation_id == route.translation_id && p.language == route.language)
            .ok_or_else(|| invalid("route has no authored page"))?;
        let language = config
            .languages
            .iter()
            .find(|l| l.code == page.language)
            .ok_or_else(|| invalid("undefined language"))?;
        resource(resources, &page.template, ResourceKind::Template)?;
        let mut navigation = Vec::new();
        let mut navigation_origins = BTreeMap::new();
        for target in routes.iter().filter(|r| r.language == page.language) {
            let target_page = config
                .pages
                .iter()
                .find(|p| {
                    p.translation_id == target.translation_id && p.language == target.language
                })
                .ok_or_else(|| invalid("missing navigation page"))?;
            let data = documents
                .get(target_page.data.as_str())
                .ok_or_else(|| invalid("missing navigation data"))?;
            let index = navigation.len();
            navigation.push(serde_json::json!({"id":target.translation_id,"title":data.document.root().field("title")?.string()?,
                "media_type":target.media_type,"url":target.canonical,"path":routes::link(&config,serving_base,&route.destination,&target.destination,&target.route)}));
            if let Some(origin) = data.origins.get("/title") {
                navigation_origins.insert(format!("/navigation/{index}/title"), origin.clone());
            }
        }
        let alternates: Vec<_> = config.languages.iter().map(|language| {
            let target = routes.iter().find(|r| r.language == language.code && r.translation_id == route.translation_id)
                .ok_or_else(|| invalid("missing complete translation counterpart"))?;
            Ok(serde_json::json!({"code":language.code,"name":language.name,"direction":language.direction,
                "path":routes::link(&config,serving_base,&route.destination,&target.destination,&target.route),"url":target.canonical}))
        }).collect::<Result<_>>()?;
        let assets: BTreeMap<_, _> = config
            .assets
            .iter()
            .map(|asset| {
                (
                    asset.resource.as_str(),
                    routes::asset_link(
                        &config,
                        serving_base,
                        &route.destination,
                        &composition::mounted(&config, &asset.destination),
                    ),
                )
            })
            .collect();
        let site_root = routes::asset_link(
            &config,
            serving_base,
            &route.destination,
            &composition::mount_root(&config),
        );
        let site_root = if site_root.is_empty() {
            "./".to_owned()
        } else {
            site_root
        };
        let asset_base = routes::asset_link(
            &config,
            serving_base,
            &route.destination,
            &composition::mounted(&config, "assets/"),
        )
        .trim_end_matches('/')
        .to_owned();
        let generated = serde_json::json!({"project":{"title":config.site.title,"base_url":base,"default_language":config.site.default_language},
            "language":{"code":language.code,"name":language.name,"direction":language.direction},
            "languages":config.languages.iter().map(|l|serde_json::json!({"code":l.code,"name":l.name,"direction":l.direction})).collect::<Vec<_>>(),
            "translation_id":page.translation_id,"canonical_url":route.canonical,
            "current_path":routes::link(&config,serving_base,&route.destination,&route.destination,&route.route),
            "navigation":navigation,"alternates":alternates,"assets":assets,"asset_base":asset_base,"site_root":site_root});
        // The generated context is a data artifact, not control metadata.
        // Its contained header/configuration still obey the control ceiling.
        let mut context = regen_core::BoundedBytes::new(
            limits
                .input_resource_bytes
                .min(limits.stream_bytes)
                .min(limits.memory_bytes / 8),
        );
        let mut header = crate::json(&generated, limits.control_bytes)?;
        if header.pop() != Some(b'}') {
            return Err(invalid("generated context is not an object"));
        }
        context
            .write_all(&header)
            .map_err(|e| Error::limit(e.to_string()))?;
        let mut origins = navigation_origins;
        for (from, to) in [
            ("/site/title", "/project/title"),
            ("/site/default_language", "/project/default_language"),
        ] {
            if let Some(origin) = config_origins.get(from) {
                origins.insert(to.into(), origin.clone());
            }
        }
        if config.site.base_url == base
            && let Some(origin) = config_origins.get("/site/base_url")
        {
            origins.insert("/project/base_url".into(), origin.clone());
        }
        for (index, locale) in config.languages.iter().enumerate() {
            for field in ["code", "name", "direction"] {
                let pointer = format!("/languages/{index}/{field}");
                if let Some(origin) = config_origins.get(&pointer) {
                    origins.insert(pointer, origin.clone());
                    origins.insert(format!("/alternates/{index}/{field}"), origin.clone());
                    if locale.code == page.language {
                        origins.insert(format!("/language/{field}"), origin.clone());
                    }
                }
            }
        }
        for (namespace, name) in [
            ("site", language.data.as_str()),
            ("page", page.data.as_str()),
            ("shared", config.shared.as_str()),
        ] {
            let data = documents
                .get(name)
                .ok_or_else(|| invalid("missing selected data"))?;
            append_data(&mut context, namespace, data, &mut origins, limits)?;
        }
        if let Some(name) = config.root_context.as_deref() {
            let data = documents
                .get(name)
                .ok_or_else(|| invalid("missing root context"))?;
            for member in data.document.root().object()? {
                context
                    .write_all(b",")
                    .map_err(|e| Error::limit(e.to_string()))?;
                serde_json::to_writer(&mut context, member.key.as_ref())
                    .map_err(|e| Error::limit(e.to_string()))?;
                context
                    .write_all(b":")
                    .map_err(|e| Error::limit(e.to_string()))?;
                context
                    .write_all(data.document.raw(&member.value)?.as_bytes())
                    .map_err(|e| Error::limit(e.to_string()))?;
            }
            if origins
                .len()
                .checked_add(data.origins.len())
                .is_none_or(|n| n as u64 > limits.units)
            {
                return Err(Error::limit("root context origins"));
            }
            origins.extend(
                data.origins
                    .iter()
                    .filter(|(pointer, _)| !pointer.is_empty())
                    .map(|(p, o)| (p.clone(), o.clone())),
            );
        }
        context
            .write_all(b"}")
            .map_err(|e| Error::limit(e.to_string()))?;
        let context = context.into_bytes();
        let context_id = format!(
            "site-context-{}",
            regen_core::sha256(route.destination.as_bytes())
        );
        let context_artifact = ArtifactStorage::capture(
            &context_id,
            "derived-site-context",
            "application/json",
            json_profile()?,
            &context,
        )?;
        let html = route.media_type == HTML;
        let mut rendering = template::render(
            &templates,
            &page.template,
            template::ContextInput {
                bytes: &context,
                artifact: &context_id,
            },
            if html { &policy } else { &text_policy },
            None,
            limits,
            cancel,
        )?;
        let page_id = page_id(&config.site_id, &page.translation_id, &page.language);
        let relative_destination = route
            .destination
            .strip_prefix(&composition::mount_root(&config))
            .ok_or_else(|| invalid("page escaped serving mount"))?;
        // A quick build writes no page report: it derives no element graph.
        let mut elements = if mode == GenerationMode::Quick {
            Vec::new()
        } else {
            elements(
                &rendering,
                &origins,
                resources,
                &context_id,
                &page_id,
                limits,
            )?
        };
        // A tailored HTML page says so to its reader, before its bytes are bound.
        // Other pages stay exactly as rendered; the mount-root notice states it.
        let statement = if mode.tailored() && html {
            Some(navigation::mark(
                &mut rendering.bytes,
                &mut elements,
                resources,
                mode,
                limits,
            )?)
        } else {
            None
        };
        if html {
            navigation::annotate(
                &mut rendering,
                &source_generation,
                &page_id,
                relative_destination,
                limits,
            )?;
        }
        if mode.tailored() && html {
            let comment = format!("{TAILORED_COMMENT}{}-->", mode.name());
            if rendering.bytes.len().saturating_add(comment.len()) as u64 > limits.stream_bytes {
                return Err(Error::limit("annotated page bytes"));
            }
            rendering.bytes.extend_from_slice(comment.as_bytes());
        }
        // Replace direct generated-context origins with exact mapped originals.
        // Unmapped project/routing/container values stay unknown, never line 1.
        // Only a full build retains and reports the complete rendering trace.
        if mode != GenerationMode::Full {
            rendering.observations = Vec::new();
        }
        for event in &mut rendering.observations {
            let direct = match event {
                template::Observation::Lookup { direct, .. }
                | template::Observation::Function { direct, .. } => direct,
                _ => continue,
            };
            if direct
                .as_ref()
                .is_some_and(|d| d.span.artifact_id == context_id)
            {
                *direct = direct
                    .as_ref()
                    .and_then(|d| d.pointer.as_ref())
                    .and_then(|p| navigation_origin(&origins, p))
                    .map(|o| template::ValueOrigin {
                        pointer: o.pointer.clone(),
                        span: o.span.clone(),
                    });
            }
        }
        let (navigation, dom_sha256) = if html {
            let document = links::validate(
                &rendering.bytes,
                &artifact_id(&route.destination),
                &route.destination,
                &links::Context {
                    config: &config,
                    routes: &routes,
                    inventory: static_inventory.as_ref(),
                    limits,
                    cancel,
                },
                &mut fragments,
            )?;
            if let Some(at) = statement
                && !navigation::marked(&document, at)
            {
                return Err(invalid(format!(
                    "page {} cannot carry the tailored build statement as an element of its body; use --mode full",
                    route.destination
                )));
            }
            if mode == GenerationMode::Quick {
                (Vec::new(), String::new())
            } else {
                (
                    navigation::project(
                        &document,
                        &mut elements,
                        resources,
                        &page_id,
                        limits,
                        cancel,
                    )?,
                    navigation::fingerprint(&document, limits)?,
                )
            }
        } else {
            if route.media_type == "application/json" {
                Document::parse_with_cancel(&rendering.bytes, limits, cancel).map_err(|error| {
                    invalid(format!(
                        "page {} is application/json, but its rendering is not unique-key JSON: {}",
                        route.destination, error.message
                    ))
                })?;
            }
            // A page without a DOM binds the digest of its exact bytes instead.
            (
                Vec::new(),
                if mode == GenerationMode::Quick {
                    String::new()
                } else {
                    regen_core::sha256(&rendering.bytes)
                },
            )
        };
        let bytes = std::mem::take(&mut rendering.bytes);
        account(&mut output_bytes, products.len() + 1, bytes.len(), limits)?;
        products.push(product(
            route.destination.clone(),
            bytes,
            &route.media_type,
            page_profile(&route.media_type)?,
        )?);
        let record = PageRecord {
            id: page_id,
            translation_id: page.translation_id.clone(),
            language: page.language.clone(),
            destination: route.destination.clone(),
            context_artifact,
            origins,
            rendering,
            elements,
            navigation,
            dom_sha256,
        };
        retained_graph_bytes+=json_size(&record,retained_graph_limit-retained_graph_bytes).map_err(|mut error|{
            error.message=format!("page {} retained provenance ({} bytes available, {} bytes already retained): {}",
                route.destination,retained_graph_limit-retained_graph_bytes,retained_graph_bytes,error.message);
            error
        })?;
        records.push(record);
    }
    correspond(
        &mut records,
        &config.languages,
        limits,
        retained_graph_limit - retained_graph_bytes,
    )?;
    for asset in &config.assets {
        check(cancel)?;
        let source = resource(resources, &asset.resource, ResourceKind::Asset)?;
        account(
            &mut output_bytes,
            products.len() + 1,
            source.bytes.len(),
            limits,
        )?;
        let output = product(
            composition::mounted(&config, &asset.destination),
            source.bytes.to_vec(),
            source.artifact.media_type(),
            opaque.clone(),
        )?;
        copies.push(CopyRecord {
            resource: asset.resource.clone(),
            source: source.artifact.clone(),
            destination: output.destination.clone(),
            output: output.artifact.clone(),
        });
        products.push(output);
    }
    fragments.finish(static_inventory.as_ref(), &products, limits, cancel)?;
    let mut sitemap = regen_core::BoundedBytes::new(
        limits
            .stream_bytes
            .min(limits.output_bytes - output_bytes)
            .min(limits.memory_bytes / 8 - output_bytes),
    );
    sitemap.write_all(b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n").map_err(|e| Error::limit(e.to_string()))?;
    for route in routes.iter().filter(|route| route.media_type == HTML) {
        writeln!(sitemap, "<url><loc>{}</loc></url>", xml(&route.canonical))
            .map_err(|e| Error::limit(e.to_string()))?;
    }
    sitemap
        .write_all(b"</urlset>\n")
        .map_err(|e| Error::limit(e.to_string()))?;
    let sitemap = sitemap.into_bytes();
    account(&mut output_bytes, products.len() + 1, sitemap.len(), limits)?;
    products.push(product(
        composition::mounted(&config, "sitemap.xml"),
        sitemap,
        "application/xml",
        opaque.clone(),
    )?);
    if mode.tailored() {
        let notice = tailored_notice(mode);
        account(&mut output_bytes, products.len() + 1, notice.len(), limits)?;
        products.push(product(
            composition::mounted(&config, TAILORED_MARKER),
            notice,
            "text/plain",
            opaque,
        )?);
    }
    if config.mode == Mode::Offline {
        let packet = serde_json::json!({"format":"regen.offline-packet/1","site_id":config.site_id,
            "entrypoints":routes.iter().filter(|r| r.route == "/" || config.pages.iter().any(|p| p.language == r.language && p.translation_id == r.translation_id && page_is_home(p))).map(|r| &r.destination).collect::<Vec<_>>(),
            "payloads":products.iter().map(|p|InventoryEntry {destination:p.destination.clone(),artifact:p.artifact.clone()}).collect::<Vec<_>>(),
            "declared_external_static":static_inventory,
            "links":"relative files; canonical metadata retains the deployment URL","generator_network_access":"none","asset_dependency_closure":"caller_declared"});
        let bytes = crate::json(
            &packet,
            limits
                .report_bytes
                .min(limits.output_bytes - output_bytes)
                .min(limits.memory_bytes / 8 - output_bytes),
        )?;
        account(&mut output_bytes, products.len() + 1, bytes.len(), limits)?;
        products.push(product(
            composition::mounted(&config, "offline-packet.json"),
            bytes,
            "application/json",
            json_profile()?,
        )?);
    }
    // Serialize complete bodies only after all native page/link/counterpart checks.
    // Both index and bodies share the existing aggregate report/output ceilings.
    let mut emitted_report_bytes = 0u64;
    let mut page_reports = Vec::new();
    let report_profile = profile()?;
    for page in records.iter().filter(|_| mode != GenerationMode::Quick) {
        check(cancel)?;
        let body = page_report::PageReport::new(
            &config.site_id,
            config_source.artifact,
            page,
            mode,
            limits,
        )?;
        let maximum = (limits.report_bytes - emitted_report_bytes)
            .min(limits.output_bytes - output_bytes)
            .min(limits.memory_bytes / 8 - output_bytes)
            .min(limits.stream_bytes);
        let bytes = crate::json(&body, maximum).map_err(|mut error| {
            error.message = format!(
                "page report {} ({} bytes available, {} report bytes already retained): {}",
                page.id, maximum, emitted_report_bytes, error.message
            );
            error
        })?;
        emitted_report_bytes += bytes.len() as u64;
        account(&mut output_bytes, products.len() + 1, bytes.len(), limits)?;
        let output = product(
            page_report_destination(&config, &page.id),
            bytes,
            "application/json",
            report_profile.clone(),
        )?;
        let source_ids = page
            .elements
            .iter()
            .map(|element| element.origin.span.artifact_id.as_str())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(str::to_owned)
            .collect();
        page_reports.push(PageReportEntry {
            id: page.id.clone(),
            translation_id: page.translation_id.clone(),
            language: page.language.clone(),
            destination: page.destination.clone(),
            source_ids,
            report: InventoryEntry {
                destination: output.destination.clone(),
                artifact: output.artifact.clone(),
            },
        });
        products.push(output);
    }
    let mut resource_records: Vec<_> = resources
        .iter()
        .map(|r| ResourceRecord {
            logical_name: r.name.into(),
            kind: r.kind,
            artifact: r.artifact.clone(),
        })
        .collect();
    resource_records.sort_by(|a, b| a.logical_name.cmp(&b.logical_name));
    let report_destination = composition::mounted(&config, "regen-site.json");
    let report = Report {
        format: REPORT_FORMAT,
        site_id: config.site_id,
        configuration: config_source.artifact.clone(),
        generation: generation.record(),
        mode: config.mode,
        mount: config.mount.clone(),
        static_inventory,
        languages: config.languages,
        resources: resource_records,
        copies,
        routes,
        pages: records,
        page_reports,
        payloads: products
            .iter()
            .map(|p| InventoryEntry {
                destination: p.destination.clone(),
                artifact: p.artifact.clone(),
            })
            .collect(),
    };
    let maximum = (limits.report_bytes - emitted_report_bytes)
        .min(limits.output_bytes - output_bytes)
        .min(limits.memory_bytes / 8 - output_bytes)
        .min(limits.stream_bytes);
    let bytes = crate::json(&report,maximum).map_err(|mut error|{
        error.message=format!("site report index ({} bytes available, {} page-report bytes retained, {} output bytes retained): {}",maximum,emitted_report_bytes,output_bytes,error.message);
        error
    })?;
    account(&mut output_bytes, products.len() + 1, bytes.len(), limits)?;
    products.push(product(
        report_destination,
        bytes,
        "application/json",
        report_profile,
    )?);
    if output_bytes
        .checked_add(external_bytes)
        .is_none_or(|n| n > limits.output_bytes)
    {
        return Err(Error::limit("complete renderer and external output bytes"));
    }
    products.sort_by(|a, b| a.destination.cmp(&b.destination));
    Ok(Site { products, report })
}
fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn elements(
    rendering: &template::Rendered,
    origins: &BTreeMap<String, Origin>,
    resources: &[Resource<'_>],
    context: &str,
    page_id: &str,
    limits: &Limits,
) -> Result<Vec<Element>> {
    let mut result = Vec::new();
    let mut repetitions = BTreeMap::<String, usize>::new();
    for event in &rendering.observations {
        let template::Observation::Emit {
            contributor_events,
            occurrences,
            start,
            end,
        } = event
        else {
            continue;
        };
        let mut pending: Vec<_> = contributor_events
            .iter()
            .chain(occurrences)
            .copied()
            .collect();
        let mut visited = BTreeSet::new();
        let mut contributions = BTreeMap::new();
        while let Some(index) = pending.pop() {
            if !visited.insert(index) {
                continue;
            }
            if visited.len() as u64 > limits.units {
                return Err(Error::limit("site observation traversal"));
            }
            let event = rendering
                .observations
                .get(index)
                .ok_or_else(|| invalid("invalid native observation edge"))?;
            match event {
                template::Observation::Lookup {
                    direct,
                    binding,
                    consumer,
                    ..
                } => {
                    // A branch/iteration condition controls whether bytes are
                    // emitted; it is not the value displayed by each child.
                    // Keep it in the complete rendering trace, not as a false
                    // content-language target on every descendant element.
                    if consumer
                        .and_then(|i| rendering.observations.get(i))
                        .is_some_and(|event| {
                            matches!(
                                event,
                                template::Observation::Enter {
                                    kind: "if" | "for",
                                    ..
                                }
                            )
                        })
                    {
                        continue;
                    }
                    pending.extend(binding);
                    if let Some(direct) = direct.as_ref().filter(|d| d.span.artifact_id == context)
                    {
                        let Some(pointer) = direct.pointer.as_ref() else {
                            continue;
                        };
                        let Some(origin) = navigation_origin(origins, pointer) else {
                            continue;
                        };
                        let site = consumer
                            .and_then(|i| rendering.observations.get(i))
                            .and_then(|event| match event {
                                template::Observation::Enter { span, .. }
                                | template::Observation::Evaluate { span, .. } => Some(span),
                                _ => None,
                            });
                        let site = site
                            .map(|s| format!("{}:{}:{}", s.artifact_id, s.start, s.end))
                            .unwrap_or_else(|| format!("native-consumer-unavailable:{page_id}"));
                        contributions.insert(
                            format!("value:{pointer}:{}:{site}", origin.value_kind),
                            origin.clone(),
                        );
                    }
                }
                template::Observation::Assignment {
                    contributor_events, ..
                }
                | template::Observation::Argument {
                    contributor_events, ..
                }
                | template::Observation::LoopBinding {
                    contributor_events, ..
                } => pending.extend(contributor_events),
                template::Observation::Enter { span, .. }
                | template::Observation::Evaluate { span, .. } => {
                    let Some(source) = resources.iter().find(|r| {
                        r.artifact.id() == span.artifact_id && r.kind == ResourceKind::Template
                    }) else {
                        continue;
                    };
                    let kind = match event {
                        template::Observation::Enter { kind, .. } => *kind,
                        _ => "expression",
                    };
                    contributions.insert(
                        format!(
                            "template:{}:{}:{}:{kind}",
                            source.name, span.start, span.end
                        ),
                        Origin {
                            span: span.clone(),
                            profile: source.artifact.profile().clone(),
                            pointer: None,
                            basis: "native_template",
                            adapter: None,
                            value_kind: "template",
                        },
                    );
                }
                _ => (),
            }
        }
        for (structure, origin) in contributions {
            if result.len() as u64 >= limits.units {
                return Err(Error::limit("site element population"));
            }
            let ordinal = repetitions.entry(structure.clone()).or_default();
            let structure = format!("{structure}:occurrence:{ordinal}");
            *ordinal += 1;
            let id = format!(
                "element-{}",
                regen_core::sha256(format!("{page_id}\0{structure}").as_bytes())
            );
            result.push(Element {
                id,
                structure,
                output_start: *start,
                output_end: *end,
                origin,
                counterparts: Vec::new(),
            });
        }
    }
    Ok(result)
}
fn correspond(
    records: &mut [PageRecord],
    languages: &[Language],
    limits: &Limits,
    mut remaining: u64,
) -> Result<()> {
    let elements = records.iter().try_fold(0u64, |total, record| {
        total
            .checked_add(record.elements.len() as u64)
            .ok_or_else(|| Error::limit("site counterpart population"))
    })?;
    if elements
        .checked_mul(languages.len() as u64)
        .is_none_or(|count| count > limits.units || count > limits.memory_bytes / 4096)
    {
        return Err(Error::limit("site counterpart storage admission"));
    }
    let mut available = BTreeMap::<String, BTreeMap<String, _>>::new();
    for record in records.iter() {
        let elements = record
            .elements
            .iter()
            .map(|e| (e.structure.clone(), (e.id.clone(), e.origin.clone())))
            .collect::<BTreeMap<_, _>>();
        available
            .entry(record.translation_id.clone())
            .or_default()
            .insert(
                record.language.clone(),
                (record.id.clone(), record.destination.clone(), elements),
            );
    }
    for record in records {
        for element in &mut record.elements {
            element.counterparts = languages
                .iter()
                .map(|language| -> Result<Counterpart> {
                    let page = available
                        .get(record.translation_id.as_str())
                        .and_then(|pages| pages.get(language.code.as_str()));
                    let target = page.and_then(|page| {
                        page.2
                            .get(&element.structure)
                            .map(|target| (&page.0, &page.1, &target.0, &target.1))
                    });
                    let counterpart = Counterpart {
                        language: language.code.clone(),
                        available: target.is_some(),
                        page_id: target.map(|t| t.0.clone()),
                        destination: target.map(|t| t.1.clone()),
                        element_id: target.map(|t| t.2.clone()),
                        origins: target.map(|t| t.3.clone()).into_iter().collect(),
                    };
                    remaining -= json_size(&counterpart, remaining)?;
                    Ok(counterpart)
                })
                .collect::<Result<_>>()?;
        }
    }
    Ok(())
}
