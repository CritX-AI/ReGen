// SPDX-License-Identifier: Apache-2.0
//! Optional pure site assembly. All bytes enter through explicit artifact custody.
//! Installation, recovery, navigation UI and qualification belong to callers.
#[cfg(test)]
pub(crate) mod collection_tests;
pub mod components;
mod composition;
mod copies;
mod images;
mod links;
mod navigation;
pub mod page_report;
mod page_stage;
mod parallel;
#[cfg(test)]
mod parallel_tests;
pub mod processing;
pub mod provider;
mod routes;
#[cfg(feature = "scss")]
pub mod scss;
pub use composition::{STATIC_INVENTORY_SCHEMA, StaticDeclaration, StaticEntry, StaticInventory};
pub use copies::{
    ASSET_GROUP_DOMAIN, CopiedFile, Copies, MarkupReader, addressed, asset_group_digest,
    check_files, check_processing_destinations,
};
pub use images::{CopiedImage, CopiedImageVariant, ImageOutput, ImageRecipe};
/// Source-neutral shell for a Markdown guide; optional component assets are selected separately.
pub const GUIDE_TEMPLATE: &[u8] = include_bytes!("site/guide.html");
pub const GUIDE_CSS: &[u8] = include_bytes!("site/guide.css");

use crate::{SourceSpan, check, template};
pub use regen_core::capacity::{
    GenerationMode, SiteCapacity, TAILORED_ATTRIBUTE, TAILORED_COMMENT, TAILORED_MARKER,
};
use regen_core::{
    ArtifactStorage, BindingStorage, Cancellation, Error, Result, contracts::Limits,
    site_accounting,
};
use regen_formats::json::{Document, Kind, Node};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const CONFIG_SCHEMA: &[u8] = include_bytes!("../contracts/site-v2.schema.json");
pub const RESULT_SCHEMA: &[u8] = include_bytes!("../contracts/site-results-v2.schema.json");
pub const PROFILE_ID: &str = "regen-site-r02";
pub const CONFIG_ID: &str = "urn:regen:site:config:2";
pub const RESULT_ID: &str = "urn:regen:site:results:5";
pub const PROFILE_VERSION: &str = "2.0.0";
pub const REPORT_FORMAT: &str = "regen.site-report/2";

/// Explicit host selection for one build: admission limits and which derived
/// records are written. Authored or generated data never selects either.
#[derive(Clone, Copy, Debug)]
pub struct Generation {
    pub limits: Limits,
    kind: BuildKind,
    disk_products: bool,
    preview: bool,
    hosted_sitemap: bool,
    record_capacity: Option<SiteCapacity>,
}
impl Generation {
    /// Keep publications and previews on the same render path without changing authored config.
    #[must_use]
    pub fn for_preview(mut self) -> Self {
        self.preview = true;
        self
    }
    /// Full records, with the same delivered bytes as an artifact-only build.
    pub fn full(limits: &Limits) -> Self {
        Self::site(limits, true)
    }
    /// The same selection drives both planning and rendering.
    #[must_use]
    pub fn site(limits: &Limits, complete: bool) -> Self {
        Self {
            limits: *limits,
            disk_products: false,
            preview: false,
            hosted_sitemap: false,
            record_capacity: SiteCapacity::of(limits),
            kind: if complete {
                BuildKind::Complete
            } else {
                BuildKind::Artifact
            },
        }
    }
    /// Select a source inspection with explicit limits and generation mode.
    #[must_use]
    pub fn inspection(limits: &Limits, mode: GenerationMode) -> Self {
        Self {
            limits: *limits,
            disk_products: false,
            preview: false,
            hosted_sitemap: false,
            record_capacity: SiteCapacity::of(limits),
            kind: BuildKind::Inspection(mode),
        }
    }
    /// The host installs the sitemap alongside, but outside, page declarations.
    #[must_use]
    pub fn with_hosted_sitemap(mut self) -> Self {
        self.hosted_sitemap = true;
        self
    }
    pub fn select(capacity: SiteCapacity, mode: GenerationMode) -> Self {
        if mode == GenerationMode::Full {
            Self::full(&capacity.limits())
        } else {
            Self::inspection(&capacity.limits(), mode)
        }
    }
    #[must_use]
    pub fn mode(&self) -> GenerationMode {
        match self.kind {
            BuildKind::Inspection(mode) => mode,
            BuildKind::Artifact | BuildKind::Complete => GenerationMode::Full,
        }
    }
    pub fn record(&self) -> GenerationRecord {
        GenerationRecord {
            capacity: self.record_capacity,
            limits: self
                .record_capacity
                .map_or(self.limits, SiteCapacity::limits),
            mode: self.mode(),
            omitted: self.mode().omitted(),
        }
    }

    fn product_bytes(&self) -> u64 {
        self.record_capacity.map_or_else(
            || regen_core::capacity::product_bytes(&self.limits),
            SiteCapacity::product_bytes,
        )
    }

    fn provenance_bytes(&self) -> u64 {
        self.record_capacity
            .map_or(self.limits.memory_bytes / 4, SiteCapacity::provenance_bytes)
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i64>,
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
/// A file installed with exactly its bytes at a destination relative to the
/// mount: never templated, paired as a translation, minified or addressed.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExactFile {
    pub resource: String,
    pub destination: String,
}
/// Where the asset group is published: `assets/…` (stable) or
/// `assets/<digest>/…` (content), the digest naming the whole group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetAddresses {
    #[default]
    Stable,
    Content,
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
/// Languages selected for compaction when publishing the site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Minify {
    pub html: bool,
    pub css: bool,
    pub js: bool,
}
impl Minify {
    #[must_use]
    pub const fn disabled(&self) -> bool {
        !(self.html || self.css || self.js)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub use_components: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_context: Option<components::Context>,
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
    /// Exact files, in the collision domain of routes and assets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ExactFile>,
    /// Stable (`assets/…`, the default) or content-addressed asset paths.
    #[serde(default, skip_serializing_if = "is_default")]
    pub asset_addresses: AssetAddresses,
    #[serde(default, skip_serializing_if = "is_default")]
    pub minify: Minify,
    /// Responsive image recipes; their originals are inputs, not implicit assets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageRecipe>,
}
fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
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
#[derive(Clone, Copy)]
pub struct Resource<'a> {
    pub name: &'a str,
    pub kind: ResourceKind,
    pub artifact: &'a ArtifactStorage,
    pub bytes: &'a [u8],
}
impl std::fmt::Debug for Resource<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resource")
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
#[derive(Debug, Serialize)]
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
#[derive(Debug, Serialize)]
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
#[derive(Debug, Serialize)]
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
#[derive(Debug, Serialize)]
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
#[derive(Debug, Serialize)]
pub struct InventoryEntry {
    pub destination: String,
    pub artifact: ArtifactStorage,
}
#[derive(Debug, Serialize)]
pub struct CopyRecord {
    pub resource: String,
    pub source: ArtifactStorage,
    pub destination: String,
    pub output: ArtifactStorage,
}
/// An explicit source inspection, including the native report graph.
pub struct Inspection {
    pub products: Vec<Product>,
    pub report: Report,
}
impl std::fmt::Debug for Inspection {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Inspection")
            .field("products", &self.products.len())
            .finish_non_exhaustive()
    }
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
    plan_outputs_with(config, resources, &Generation::site(limits, false))
}
/// As `plan_outputs`, for an explicitly selected generation mode.
pub fn plan_outputs_with(
    config: &Config,
    resources: &[Resource<'_>],
    generation: &Generation,
) -> Result<Vec<PlannedOutput>> {
    plan_outputs_copied(config, resources, generation, None)
}
/// As `plan_outputs_with`, with assets and exact files the caller copies
/// itself: they join the collision domain and are no planned output.
pub fn plan_outputs_copied(
    config: &Config,
    resources: &[Resource<'_>],
    generation: &Generation,
    copies: Option<&Copies<'_>>,
) -> Result<Vec<PlannedOutput>> {
    let limits = &generation.limits;
    let (_, _, routes) = routes::routes(config, limits)?;
    let inventory = composition::inventory(config, resources, limits, &regen_core::NeverCancel)?;
    let placement = copies::place(config, resources, copies)?;
    plan_routes(
        config,
        &placement,
        &routes,
        inventory.as_ref(),
        generation,
        generation.hosted_sitemap,
    )
}
fn plan_routes(
    config: &Config,
    placement: &copies::Placement<'_>,
    routes: &[Route],
    inventory: Option<&StaticDeclaration>,
    generation: &Generation,
    hosted_sitemap: bool,
) -> Result<Vec<PlannedOutput>> {
    let mode = generation.mode();
    let record = generation.kind != BuildKind::Artifact;
    let profiles = profiles_digest();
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
        if !record || mode == GenerationMode::Quick {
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
    // Assets and exact files share the collision domain; only those this
    // renderer delivers itself are planned outputs.
    for placed in placement.all() {
        if placed.copied.is_none() {
            add(
                placed.destination.clone(),
                &placed.media_type,
                opaque.clone(),
                false,
            )?;
        }
    }
    if !hosted_sitemap {
        add(
            composition::mounted(config, "sitemap.xml"),
            "application/xml",
            opaque.clone(),
            false,
        )?;
    }
    if mode.tailored() {
        add(
            composition::mounted(config, TAILORED_MARKER),
            "text/plain",
            opaque,
            false,
        )?;
    }
    if record && config.mode == Mode::Offline {
        add(
            composition::mounted(config, "offline-packet.json"),
            "application/json",
            json_profile()?,
            false,
        )?;
    }
    if record {
        add(
            composition::mounted(config, "regen-site.json"),
            "application/json",
            report_profile,
            true,
        )?;
    }
    let sitemap = hosted_sitemap.then(|| composition::mounted(config, "sitemap.xml"));
    check_planned_outputs(
        config,
        placement,
        inventory,
        &mut paths,
        &outputs,
        generation,
        sitemap.as_deref(),
    )?;
    outputs.sort_by(|a, b| a.destination.cmp(&b.destination));
    Ok(outputs)
}

fn check_planned_outputs(
    config: &Config,
    placement: &copies::Placement<'_>,
    inventory: Option<&StaticDeclaration>,
    paths: &mut routes::Paths,
    outputs: &[PlannedOutput],
    generation: &Generation,
    sitemap: Option<&str>,
) -> Result<()> {
    if let Some(path) = sitemap {
        paths.insert(path)?;
    }
    reserve_unwritten_records(config, generation.kind != BuildKind::Artifact, paths)?;
    let mut copied = placement.image_destinations().count();
    for file in placement.all().filter(|file| file.copied.is_some()) {
        let destination = &file.destination;
        paths.insert(destination).map_err(|mut error| {
            error.message = format!("{destination}: {}", error.message);
            error
        })?;
        copied += 1;
    }
    images::plan(config, &placement.asset_root, paths)?;
    site_accounting::admit_count(
        "planned generated site outputs (pages, reports, and in-process products)",
        outputs.len() as u64,
        &generation.limits,
        |l| l.outputs,
    )?;
    check_external(
        config,
        inventory,
        paths,
        outputs,
        sitemap,
        copied,
        &generation.limits,
    )
}

fn reserve_unwritten_records(
    config: &Config,
    record: bool,
    paths: &mut routes::Paths,
) -> Result<()> {
    if !record {
        paths.insert(&composition::mounted(config, "regen-site-pages"))?;
        paths.insert(&composition::mounted(config, "regen-site.json"))?;
    }
    if !record || config.mode != Mode::Offline {
        paths.insert(&composition::mounted(config, "offline-packet.json"))?;
    }
    Ok(())
}

fn check_external(
    config: &Config,
    inventory: Option<&StaticDeclaration>,
    paths: &mut routes::Paths,
    outputs: &[PlannedOutput],
    sitemap: Option<&str>,
    copies: usize,
    limits: &Limits,
) -> Result<()> {
    // External declarations share the same collision domain, not output custody.
    if let Some(inventory) = inventory {
        let ids: BTreeSet<&str> = outputs.iter().map(|output| output.id.as_str()).collect();
        let sitemap_id = sitemap.map(artifact_id);
        for entry in &inventory.inventory.entries {
            paths.insert(&entry.destination)?;
            if ids.contains(entry.artifact.id())
                || sitemap_id.as_deref() == Some(entry.artifact.id())
            {
                return Err(invalid(
                    "external artifact identity collides with native output",
                ));
            }
        }
        site_accounting::admit_count(
            "declared serving entries (outputs, copies, and external entries)",
            (outputs.len()
                + copies
                + usize::from(sitemap.is_some())
                + inventory.inventory.entries.len()) as u64,
            limits,
            site_accounting::installed_count,
        )?;
    }
    site_accounting::admit_count(
        "external navigation declarations",
        config.external_navigation.len() as u64,
        limits,
        |l| l.resources,
    )?;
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
    Ok(())
}
impl Config {
    pub fn decode(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        parse_configuration(bytes, limits, cancel)?;
        let config = serde_json::from_slice(bytes)
            .map_err(|e| Error::invalid("site_config", e.to_string()))?;
        admit_configuration_counts(&config, limits)?;
        Ok(config)
    }
}

fn admit_configuration_counts(config: &Config, limits: &Limits) -> Result<()> {
    type Count = (&'static str, usize, fn(&Limits) -> u64);
    let counts: [Count; 5] = [
        ("generated site pages", config.pages.len(), |l| l.outputs),
        (
            "copied site files (assets and exact files)",
            config.assets.len() + config.files.len(),
            site_accounting::copy_count,
        ),
        ("site languages", config.languages.len(), |l| l.units),
        (
            "adapted origin declarations",
            config.adapted_origins.len(),
            |l| l.units,
        ),
        (
            "trusted input declarations",
            config.trusted_safe_inputs.len(),
            site_accounting::source_count,
        ),
    ];
    for (what, observed, allowed) in counts {
        site_accounting::admit_count(what, observed as u64, limits, allowed)?;
    }
    Ok(())
}

fn parse_configuration<'a>(
    bytes: &'a [u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Document<'a>> {
    let maximum = site_accounting::configuration_bytes(limits);
    if bytes.len() as u64 > maximum {
        return Err(Error::limit(format!(
            "site configuration is {} bytes; the budget allows {maximum} bytes; shorten or split the configuration; {}",
            bytes.len(),
            regen_core::capacity::admitting(limits, |l| bytes.len() as u64
                <= site_accounting::configuration_bytes(l)),
        )));
    }
    let mut parse_limits = *limits;
    parse_limits.memory_bytes = site_accounting::configuration_parse_bytes(limits);
    Document::parse_with_cancel(bytes, &parse_limits, cancel)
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
fn profiles_digest() -> &'static str {
    static DIGEST: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| regen_core::sha256(regen_core::PROFILES_BYTES));
    &DIGEST
}
fn json_profile() -> Result<BindingStorage> {
    BindingStorage::new("json-rfc8259-unique-utf8", "1.0.0", profiles_digest())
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
    let profiles = profiles_digest();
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
        let profiles = profiles_digest();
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
        #[cfg(not(all(feature = "yaml", feature = "toml")))]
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
/// Visit converted values which have an actual native source location.
fn visit_converted(
    format: DataFormat,
    source: &Resource<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mut visit: impl FnMut(String, usize, usize) -> Result<()>,
) -> Result<()> {
    let named = |mut error: Error| {
        error.message = format!(
            "site data {} ({}) source index: {}",
            source.name,
            format.name(),
            error.message
        );
        error
    };
    let profile = match format {
        DataFormat::Json => return Err(invalid("JSON site data is read directly")),
        DataFormat::Toml => regen_formats::Profile::Toml,
        DataFormat::Yaml => regen_formats::Profile::Yaml,
    };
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
            visit(pointer, start, end)
        },
    )
    .map_err(named)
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
fn contains_pointer(mut node: &Node<'_>, pointer: &str) -> bool {
    if pointer.is_empty() {
        return true;
    }
    let Some(parts) = pointer.strip_prefix('/') else {
        return false;
    };
    for token in parts.split('/') {
        let child = match &node.kind {
            Kind::Object(_) => {
                let key = token.replace("~1", "/").replace("~0", "~");
                if ptr(&key) != token {
                    return false;
                }
                node.get(&key)
            }
            Kind::Array(values) if token == "0" || !token.starts_with('0') => token
                .parse::<usize>()
                .ok()
                .filter(|n| n.to_string() == token)
                .and_then(|n| values.get(n)),
            _ => None,
        };
        let Some(child) = child else {
            return false;
        };
        node = child;
    }
    true
}
/// `converted`: the original spans of data read through a checked conversion,
/// by JSON pointer; a value without one keeps no origin (never a JSON offset).
fn original_map(
    node: &Node<'_>,
    prefix: &str,
    source: &Resource<'_>,
    converted: Option<&BTreeMap<String, (usize, usize)>>,
    out: &mut BTreeMap<String, Origin>,
    budget: &mut OriginBudget,
    limits: &Limits,
) -> Result<()> {
    #[cfg(test)]
    collection_tests::COUNTS.with_borrow_mut(|n| n.origins += 1);
    site_accounting::admit_count(
        "site context source mappings",
        out.len() as u64 + 1,
        limits,
        |l| l.units,
    )?;
    budget.charge(prefix)?;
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
                    budget,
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
                    budget,
                    limits,
                )?;
            }
        }
        _ => (),
    }
    Ok(())
}

struct OriginBudget {
    used: u64,
    limit: u64,
}

impl OriginBudget {
    fn new(provenance_limit: u64) -> Self {
        Self {
            used: 0,
            limit: provenance_limit / 4,
        }
    }

    fn charge(&mut self, prefix: &str) -> Result<()> {
        // Tree-node/Origin headers, owned bindings and both pointer copies.
        // Also covers declared adapter binding metadata added later.
        self.used = self
            .used
            .checked_add(2048)
            .and_then(|n| n.checked_add((prefix.len() as u64).saturating_mul(2)))
            .ok_or_else(|| Error::limit("site origin storage"))?;
        if self.used > self.limit {
            return Err(evidence_limit_with_larger(
                "provenance_bytes",
                self.used,
                self.limit,
                SiteCapacity::LARGEST.provenance_bytes() / 4,
            ));
        }
        Ok(())
    }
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
    site_accounting::admit_count("generated site outputs", count as u64, limits, |l| {
        l.outputs
    })?;
    if length as u64 > limits.stream_bytes {
        return Err(Error::limit(format!(
            "generated site output is {length} bytes; stream_bytes allows {} bytes; reduce the output size",
            limits.stream_bytes,
        )));
    }
    let next = total
        .checked_add(length as u64)
        .ok_or_else(|| Error::limit("site output bytes"))?;
    if next > limits.output_bytes {
        return Err(Error::limit("site retained complete payloads"));
    }
    *total = next;
    Ok(())
}
/// Assemble the complete site without filesystem, URL fetches, environment
/// discovery or output writes. The caller installs only a fully accepted result.
/// # Errors
/// Refuses invalid inputs, unsafe rendering, unresolved references and exhausted limits.
pub fn render(
    config_source: Resource<'_>,
    resources: &[Resource<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Site> {
    render_with(
        config_source,
        resources,
        &Generation::site(limits, false),
        cancel,
    )
}
/// Build the source-rich view used by the documentation assembler and live editor.
/// # Errors
/// Refuses any failed site check or report which exceeds the selected capacity.
pub fn inspect(
    config_source: Resource<'_>,
    resources: &[Resource<'_>],
    generation: &Generation,
    cancel: &dyn Cancellation,
) -> Result<Inspection> {
    let mut delivery = render_with(
        config_source,
        resources,
        &Generation {
            preview: generation.preview,
            ..Generation::inspection(&generation.limits, generation.mode())
        },
        cancel,
    )
    .map_err(|mut error| {
        if error.hint == Some(SUMMARY_HINT) {
            error.hint = Some(INSPECTION_HINT);
        }
        error
    })?;
    delivery.products.append(&mut delivery.members);
    delivery
        .products
        .sort_by(|a, b| a.destination.cmp(&b.destination));
    Ok(Inspection {
        products: delivery.products,
        report: delivery
            .graph
            .ok_or_else(|| invalid("missing inspection report"))?,
    })
}

/// Bytes for an installation and, separately, any requested evidence members.
pub struct Site {
    pub products: Vec<Product>,
    pub members: Vec<Product>,
    pub processing: processing::Processing,
    graph: Option<Report>,
}

impl std::fmt::Debug for Site {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Site")
            .field("products", &self.products.len())
            .field("members", &self.members.len())
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BuildKind {
    Artifact,
    Complete,
    Inspection(GenerationMode),
}

#[derive(Serialize)]
struct Header<'a> {
    project: &'a serde_json::Value,
    language: serde_json::Value,
    languages: &'a [serde_json::Value],
    translation_id: &'a str,
    canonical_url: &'a str,
    current_path: String,
    navigation: &'a serde_json::value::RawValue,
    alternates: &'a [serde_json::Value],
    assets: &'a serde_json::value::RawValue,
    #[serde(flatten)]
    libraries: &'a serde_json::Map<String, serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    images: Option<&'a serde_json::value::RawValue>,
    asset_base: &'a str,
    site_root: &'a str,
}
/// Render the selected generation. Install `products` only; `members` belong in
/// the private companion. No record is built for an artifact-only selection.
/// # Errors
/// Refuses invalid inputs, unsafe rendering, unresolved references and exhausted limits.
pub fn render_with(
    config_source: Resource<'_>,
    resources: &[Resource<'_>],
    generation: &Generation,
    cancel: &dyn Cancellation,
) -> Result<Site> {
    let mut products = Vec::new();
    let mut site = render_to(
        config_source,
        resources,
        generation,
        cancel,
        &mut |product| {
            products.push(product);
            Ok(())
        },
        None,
    )?;
    products.sort_by(|a, b| a.destination.cmp(&b.destination));
    site.products = products;
    Ok(site)
}
/// As [`render_with`], handing each installable product to `deliver` as soon as
/// its own checks have passed: a page after its insertion, parse and link
/// checks, an asset and the sitemap when they are formed. The returned `Site`
/// has no `products`; its `members` are the requested records. A delivered
/// product is not accepted until this call returns `Ok`: the cross-page
/// fragment check and the output totals run after the last page, and a
/// refusal there refuses the whole site. `parser` supplies the HTML trees for
/// the insertion check and, when selected, the compaction check. It cannot
/// bypass the host's format operation.
/// # Errors
/// Refuses invalid inputs, unsafe rendering, unresolved references and exhausted limits.
pub fn render_to(
    config_source: Resource<'_>,
    resources: &[Resource<'_>],
    generation: &Generation,
    cancel: &dyn Cancellation,
    deliver: &mut dyn FnMut(Product) -> Result<()>,
    parser: Option<&dyn template::PageParser>,
) -> Result<Site> {
    render_copied(
        config_source,
        resources,
        generation,
        None,
        cancel,
        deliver,
        parser,
    )
}
/// As [`render_to`], with the assets and exact files the caller copies itself
/// (`copies`): they are no product and none of their bytes is read, except
/// the one copied HTML or SVG file a rendered fragment link points into.
/// `parser` is as for [`render_to`].
/// # Errors
/// Refuses invalid inputs, unsafe rendering, unresolved references and exhausted limits.
pub fn render_copied(
    config_source: Resource<'_>,
    resources: &[Resource<'_>],
    generation: &Generation,
    copies: Option<&Copies<'_>>,
    cancel: &dyn Cancellation,
    deliver: &mut dyn FnMut(Product) -> Result<()>,
    parser: Option<&dyn template::PageParser>,
) -> Result<Site> {
    render_copied_inner(
        config_source,
        resources,
        generation,
        copies,
        cancel,
        deliver,
        parser,
        None,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "optional host custody for the sitemap"
)]
fn render_copied_inner(
    config_source: Resource<'_>,
    resources: &[Resource<'_>],
    generation: &Generation,
    copies: Option<&Copies<'_>>,
    cancel: &dyn Cancellation,
    deliver: &mut dyn FnMut(Product) -> Result<()>,
    parser: Option<&dyn template::PageParser>,
    sitemap_sink: Option<&dyn Fn(Product) -> Result<()>>,
) -> Result<Site> {
    use std::io::Write;
    let kind = generation.kind;
    let record = kind != BuildKind::Artifact;
    let limits = &generation.limits;
    let product_limit = generation.product_bytes();
    let output_limits = Limits {
        output_bytes: if generation.disk_products && !record {
            limits.output_bytes
        } else {
            limits.output_bytes.min(product_limit)
        },
        ..*limits
    };
    let mode = generation.mode();
    limits.validate()?;
    check(cancel)?;
    config_source.artifact.verify(config_source.bytes)?;
    let config_document = parse_configuration(config_source.bytes, limits, cancel)?;
    let config: Config =
        serde_json::from_slice(config_source.bytes).map_err(|e| invalid(e.to_string()))?;
    let mut retained = config_source.bytes.len() as u64;
    let mut document_memory = 0u64;
    let mut names = BTreeMap::new();
    let mut identities = BTreeMap::new();
    identities.insert(config_source.artifact.id(), config_source.artifact);
    let profiles = profiles_digest();
    let tera = BindingStorage::new("tera-pinned-renderer", "1.0.0", profiles)?;
    let opaque = BindingStorage::new("asset-inventory-and-opaque-copy", "1.0.0", profiles)?;
    site_accounting::admit_count(
        "captured site sources",
        resources.len() as u64,
        limits,
        site_accounting::source_count,
    )?;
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
    // Borrowed source custody and retained parsed JSON have separate budgets.
    // Native Tera/Pest keeps its own guarded token/AST/depth admission.
    let source_maximum = site_accounting::captured_source_bytes(limits);
    if retained > source_maximum {
        return Err(Error::limit(format!(
            "captured site source bytes total {retained}; the capture budget allows {source_maximum} bytes; reduce source bytes or split the site; {}",
            regen_core::capacity::admitting(limits, |l| retained
                <= site_accounting::captured_source_bytes(l)),
        )));
    }
    let source_generation = matches!(kind, BuildKind::Inspection(_))
        .then(|| navigation::source_generation(config_source.artifact, &names, limits))
        .transpose()?;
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
    let placement = copies::place(&config, resources, copies)?;
    let mut processing = processing::Processing::default();
    let compact_html =
        (!generation.preview && !matches!(kind, BuildKind::Inspection(_)) && config.minify.html)
            .then(|| page_stage::options(copies, &placement, &mut processing));
    plan_routes(
        &config,
        &placement,
        &routes,
        static_inventory.as_ref(),
        generation,
        sitemap_sink.is_some(),
    )?;
    if !config.images.is_empty() && placement.images.is_empty() {
        return Err(invalid("images require caller-derived variants"));
    }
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
    let provenance_limit = generation.provenance_bytes();
    let mut origin_budget = OriginBudget::new(provenance_limit);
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
    // Data every page reads: locale data, `shared` and the root context. An
    // artifact build keeps only these parsed; it reads a page's own data again
    // when that page renders and keeps only its title for navigation.
    let shared_names: BTreeSet<&str> = config
        .languages
        .iter()
        .map(|l| l.data.as_str())
        .chain(std::iter::once(config.shared.as_str()))
        .chain(config.root_context.as_deref())
        .collect();
    let page_names: BTreeSet<&str> = config.pages.iter().map(|p| p.data.as_str()).collect();
    // Adapted declarations by data name: an artifact build checks each pointer
    // against its document while that document is parsed.
    let mut adapted: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for origin in &config.adapted_origins {
        adapted
            .entry(origin.data.as_str())
            .or_default()
            .push(origin.pointer.as_str());
    }
    let selected_data = |name: &str| {
        names
            .get(name)
            .copied()
            .filter(|r| matches!(r.kind, ResourceKind::Data | ResourceKind::GeneratedData))
    };
    let generated_misuse = |name: &str| {
        config.root_context.as_deref() != Some(name)
            || config.shared == name
            || config.languages.iter().any(|l| l.data == name)
            || page_names.contains(name)
    };
    let mut titles: BTreeMap<&str, String> = BTreeMap::new();
    // TOML and YAML data are read by ReGen's own readers and converted to JSON
    // first; the converted bytes outlive every document parsed from them.
    let mut converted = BTreeMap::new();
    for &name in &data_names {
        let source = selected_data(name)
            .ok_or_else(|| invalid(format!("missing selected site data {name}")))?;
        let format = DataFormat::of_resource(source)?;
        if let Some(declared) = config.data_formats.get(name)
            && declared != format.name()
        {
            return Err(invalid(format!(
                "site data {name} is declared {declared} in data_formats but supplied as {}",
                format.name()
            )));
        }
        let page_only = !record && !shared_names.contains(name);
        if page_only {
            // Check this page data now, keep its title, and drop the parse.
            if source.kind == ResourceKind::GeneratedData && generated_misuse(name) {
                return Err(invalid(
                    "generated data is only admitted as explicit root context",
                ));
            }
            let json = if format == DataFormat::Json {
                std::borrow::Cow::Borrowed(source.bytes)
            } else {
                std::borrow::Cow::Owned(data_json(format, name, source.bytes, limits, cancel)?)
            };
            let document = page_document(name, &json, limits, document_memory, cancel)?;
            for pointer in adapted.get(name).into_iter().flatten() {
                if !pointer.is_empty() && !contains_pointer(document.root(), pointer) {
                    return Err(invalid(
                        "adapted pointer does not identify an actual typed value",
                    ));
                }
            }
            let root = document.root();
            let title = root.field("title")?.string()?;
            root.field("description")?.string()?;
            titles.insert(name, title.to_owned());
            continue;
        }
        if format != DataFormat::Json {
            let json = data_json(format, name, source.bytes, limits, cancel)?;
            let mut spans = BTreeMap::new();
            if record {
                visit_converted(format, source, limits, cancel, |pointer, start, end| {
                    if spans.len() as u64 >= limits.units {
                        return Err(Error::limit("site converted data spans"));
                    }
                    spans.entry(pointer).or_insert((start, end));
                    Ok(())
                })?;
            } else {
                // Validate only the declarations. Do not retain native spans or
                // build a pointer-to-origin map on the product path.
                let mut needed: BTreeSet<_> = config
                    .adapted_origins
                    .iter()
                    .filter(|o| o.data == name && !o.pointer.is_empty())
                    .map(|o| o.pointer.as_str())
                    .collect();
                if !needed.is_empty() {
                    visit_converted(format, source, limits, cancel, |pointer, _, _| {
                        needed.remove(pointer.as_str());
                        Ok(())
                    })?;
                    if !needed.is_empty() {
                        return Err(invalid(
                            "adapted pointer does not identify an actual typed value",
                        ));
                    }
                }
            }
            retained = retained
                .checked_add(json.len() as u64)
                .filter(|n| *n <= source_maximum)
                .ok_or_else(|| Error::limit("site converted data bytes"))?;
            converted.insert(name, (json, spans));
        }
    }
    let mut documents = BTreeMap::new();
    for name in data_names
        .iter()
        .copied()
        .filter(|name| record || shared_names.contains(name))
    {
        let source = selected_data(name).ok_or_else(|| invalid("missing selected JSON data"))?;
        if source.kind == ResourceKind::GeneratedData && generated_misuse(name) {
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
        let document =
            Document::parse_with_cancel(json, &parse_limits, cancel).map_err(|mut e| {
                e.message = format!("site data {name}: {}", e.message);
                e
            })?;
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
        if record && source.kind != ResourceKind::GeneratedData {
            original_map(
                document.root(),
                "",
                source,
                spans,
                &mut origins,
                &mut origin_budget,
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
            !config.images.is_empty(),
        )?;
    }
    for page in &config.pages {
        // Page data an artifact build does not keep was checked when it was read.
        if let Some(data) = documents.get(page.data.as_str()) {
            let root = data.document.root();
            let title = root.field("title")?.string()?;
            root.field("description")?.string()?;
            titles
                .entry(page.data.as_str())
                .or_insert_with(|| title.to_owned());
        }
    }
    let mut mapped = BTreeSet::new();
    for origin in &config.adapted_origins {
        origin.adapter.validate()?;
        if !mapped.insert((&origin.data, &origin.pointer)) {
            return Err(invalid("duplicate adapted source pointer"));
        }
        if !data_names.contains(origin.data.as_str()) {
            return Err(invalid("adapted data is not a selected site input"));
        }
        let original = names
            .get(origin.source.as_str())
            .copied()
            .filter(|r| r.kind == ResourceKind::Original)
            .ok_or_else(|| Error::missing(format!("undeclared site resource {}", origin.source)))?;
        if origin
            .source_pointer
            .as_ref()
            .is_some_and(|p| !p.is_empty() && !p.starts_with('/'))
        {
            return Err(invalid("invalid adapted source JSON pointer"));
        }
        if !record {
            let source = names
                .get(origin.data.as_str())
                .ok_or_else(|| invalid("missing adapted data"))?;
            // A page data document an artifact build does not keep had its
            // pointers checked while it was parsed.
            if source.kind == ResourceKind::GeneratedData
                || documents
                    .get(origin.data.as_str())
                    .is_some_and(|data| !contains_pointer(data.document.root(), &origin.pointer))
            {
                return Err(invalid(
                    "adapted pointer does not identify an actual typed value",
                ));
            }
            verified_span(original, origin.start..origin.end)?;
            continue;
        }
        let data = documents
            .get_mut(origin.data.as_str())
            .ok_or_else(|| invalid("adapted data is not a selected site input"))?;
        let value = data
            .origins
            .get_mut(&origin.pointer)
            .ok_or_else(|| invalid("adapted pointer does not identify an actual typed value"))?;
        value.span = verified_span(original, origin.start..origin.end)?;
        value.profile = original.artifact.profile().clone();
        value.pointer.clone_from(&origin.source_pointer);
        value.basis = "adapter_declared";
        value.adapter = Some(origin.adapter.clone());
    }
    let mut config_origins = BTreeMap::new();
    // Only these authored configuration values enter the page context. Do not
    // retain source maps for adapter declarations or the complete page table.
    if record {
        original_map(
            config_document.root().field("site")?,
            "/site",
            &config_source,
            None,
            &mut config_origins,
            &mut origin_budget,
            limits,
        )?;
        original_map(
            config_document.root().field("languages")?,
            "/languages",
            &config_source,
            None,
            &mut config_origins,
            &mut origin_budget,
            limits,
        )?;
        for (pointer, origin) in &mut config_origins {
            if !pointer.is_empty() {
                origin.pointer = Some(pointer.clone());
            }
        }
    }
    drop(config_document);
    let mut fragments = links::Fragments::default();
    let mut copy_records = Vec::new();
    let mut records = Vec::new();
    let mut retained_graph_bytes = 0u64;
    // Retained native graph storage and encoded report bytes are distinct
    // budgets. Table encoding never relaxes the aggregate wire-report ceiling.
    let retained_graph_limit = provenance_limit;
    let mut output_bytes = 0u64;
    // What a record names of every product (destination and artifact), in the
    // order produced. Only a record keeps it; no payload bytes are retained.
    let mut inventory = Vec::new();
    let mut produced = 0usize;
    let mut emit = |product: Product, inventory: &mut Vec<InventoryEntry>| -> Result<()> {
        if record {
            inventory.push(InventoryEntry {
                destination: product.destination.clone(),
                artifact: product.artifact.clone(),
            });
        }
        deliver(product)
    };
    let pages: BTreeMap<_, _> = config
        .pages
        .iter()
        .map(|p| ((p.language.as_str(), p.translation_id.as_str()), p))
        .collect();
    // `routes` is ordered by declared language, then translation ID.
    let mut translations: BTreeMap<&str, Vec<&Route>> = BTreeMap::new();
    let mut localized: BTreeMap<&str, Vec<&Route>> = BTreeMap::new();
    for route in &routes {
        translations
            .entry(&route.translation_id)
            .or_default()
            .push(route);
        localized.entry(&route.language).or_default().push(route);
    }
    let (mut html_engine, mut text_engine) = (None, None);
    let link_context = links::Context::new(
        &config,
        &routes,
        &placement.destinations(),
        static_inventory.as_ref(),
        matches!(kind, BuildKind::Inspection(_)),
        limits,
        cancel,
    )?;
    let languages: Vec<_> = config
        .languages
        .iter()
        .map(|l| serde_json::json!({"code":l.code,"name":l.name,"direction":l.direction}))
        .collect();
    let project = serde_json::json!({"title":config.site.title,"base_url":base,"default_language":config.site.default_language});
    // The generated context of a page is bounded as the JSON it would be.
    let context_bound = limits
        .input_resource_bytes
        .min(limits.stream_bytes)
        .min(limits.memory_bytes / 8);
    // An artifact build assembles each context from values built once per
    // site or locale; only the page's own members are built per page.
    let mut values = if record {
        None
    } else {
        Some(Values::new(
            &config, &documents, &languages, &project, cancel,
        )?)
    };
    let mut cached_language = None;
    let mut cached_dir = None;
    let mut asset_urls = None;
    let mut encoded_assets = None;
    let mut encoded_images = None;
    let mut encoded_navigation = None;
    let mut navigation = Vec::new();
    let mut navigation_origins = BTreeMap::new();
    // The pages of a build without a record are rendered on worker threads;
    // one worker is this thread's own loop below.
    let workers = if values.is_some() {
        parallel::workers(routes.len())
    } else {
        1
    };
    let mut sequential = routes.as_slice();
    if workers > 1
        && let Some(site_values) = values.take()
    {
        let inputs = parallel::Inputs {
            output_limits: &output_limits,
            config: &config,
            routes: &routes,
            pages: &pages,
            names: &names,
            titles: &titles,
            documents: &documents,
            localized: &localized,
            translations: &translations,
            placement: &placement,
            serving_base,
            templates: &templates,
            policy: &policy,
            text_policy: &text_policy,
            link_context: &link_context,
            limits,
            document_memory,
            context_bound,
            parser,
            compact_html,
        };
        parallel::render(
            &inputs,
            site_values,
            workers,
            cancel,
            &mut parallel::Outputs {
                fragments: &mut fragments,
                produced: &mut produced,
                output_bytes: &mut output_bytes,
                deliver: &mut |product| emit(product, &mut inventory),
                processing: &mut processing,
            },
        )?;
        sequential = &[];
    }
    for route in sequential {
        check(cancel)?;
        let page = pages
            .get(&(route.language.as_str(), route.translation_id.as_str()))
            .ok_or_else(|| invalid("route has no authored page"))?;
        let (language_index, language) = config
            .languages
            .iter()
            .enumerate()
            .find(|(_, l)| l.code == page.language)
            .ok_or_else(|| invalid("undefined language"))?;
        if !names
            .get(page.template.as_str())
            .is_some_and(|r| r.kind == ResourceKind::Template)
        {
            return Err(Error::missing(format!(
                "undeclared site resource {}",
                page.template
            )));
        }
        // Deployed URLs are independent of the current page. Routes are grouped
        // by locale, so one menu suffices. Offline URLs depend on the source directory.
        let changed = cached_language != Some(&route.language);
        let directory = url_directory(&config, route);
        let urls_changed = cached_dir != Some(directory);
        let navigation_changed = changed || urls_changed;
        if navigation_changed {
            cached_language = Some(&route.language);
            navigation.clear();
            navigation_origins.clear();
            for target in localized
                .get(page.language.as_str())
                .ok_or_else(|| invalid("missing localized routes"))?
            {
                let target_page = pages
                    .get(&(target.language.as_str(), target.translation_id.as_str()))
                    .ok_or_else(|| invalid("missing navigation page"))?;
                let title = titles
                    .get(target_page.data.as_str())
                    .ok_or_else(|| invalid("missing navigation data"))?;
                let index = navigation.len();
                navigation.push(serde_json::json!({"id":target.translation_id,"title":title,
                "media_type":target.media_type,"url":target.canonical,"path":routes::link(&config,serving_base,&route.destination,&target.destination,&target.route)}));
                if let Some(origin) = documents
                    .get(target_page.data.as_str())
                    .and_then(|data| data.origins.get("/title"))
                {
                    navigation_origins.insert(format!("/navigation/{index}/title"), origin.clone());
                }
            }
        }
        let alternates: Vec<_> = config.languages.iter().zip(translations.get(route.translation_id.as_str()).ok_or_else(|| invalid("missing translation group"))?)
            .map(|(language, target)| serde_json::json!({"code":language.code,"name":language.name,"direction":language.direction,
                "path":routes::link(&config,serving_base,&route.destination,&target.destination,&target.route),"url":target.canonical}))
            .collect();
        if urls_changed {
            cached_dir = Some(directory);
            let mut urls = AssetUrls::new(&config, serving_base, &placement, route);
            if let Some(values) = values.as_mut() {
                values.assets(urls)?;
            } else {
                encoded_assets = Some(header_value(&urls.assets, context_bound)?);
                encoded_images = urls
                    .images
                    .take()
                    .map(|images| header_value(&images, context_bound))
                    .transpose()?;
                asset_urls = Some(urls);
            }
        }
        let current_path = routes::link(
            &config,
            serving_base,
            &route.destination,
            &route.destination,
            &route.route,
        );
        let context_id = format!(
            "site-context-{}",
            regen_core::sha256(route.destination.as_bytes())
        );
        let html = route.media_type == HTML;
        let (engine, selected) = if html {
            (&mut html_engine, &policy)
        } else {
            (&mut text_engine, &text_policy)
        };
        let engine = match engine {
            Some(engine) => engine,
            None => engine.insert(template::compile(&templates, selected, limits, cancel)?),
        };
        let page_id = page_id(&config.site_id, &page.translation_id, &page.language);
        if let Some(values) = values.as_mut() {
            if changed {
                values.locale(
                    language_index,
                    &documents
                        .get(language.data.as_str())
                        .ok_or_else(|| invalid("missing selected data"))?
                        .document,
                    cancel,
                )?;
            }
            if navigation_changed {
                values.navigation(&navigation)?;
            }
            let data = names
                .get(page.data.as_str())
                .copied()
                .ok_or_else(|| invalid("missing selected data"))?;
            let page_value = if let Some(kept) = documents.get(page.data.as_str()) {
                PageValue::new(kept.json.len(), &kept.document, cancel)?
            } else {
                let format = DataFormat::of_resource(data)?;
                let json = if format == DataFormat::Json {
                    std::borrow::Cow::Borrowed(data.bytes)
                } else {
                    std::borrow::Cow::Owned(data_json(
                        format,
                        page.data.as_str(),
                        data.bytes,
                        limits,
                        cancel,
                    )?)
                };
                let document = page_document(&page.data, &json, limits, document_memory, cancel)?;
                PageValue::new(json.len(), &document, cancel)?
            };
            let members = PageMembers {
                translation_id: &page.translation_id,
                canonical_url: &route.canonical,
                current_path: &current_path,
                alternates: &alternates,
            };
            let (context, context_bytes) = values.page(
                &members,
                page_value,
                limits,
                engine.context_storage_limit(limits),
            )?;
            if context_bytes > context_bound {
                return Err(Error::limit(format!(
                    "page {} generated context is {context_bytes} bytes; the selected capacity allows {context_bound}",
                    route.destination
                )));
            }
            #[cfg(test)]
            collection_tests::COUNTS.with_borrow_mut(|n| n.contexts.push(context_bytes));
            let (rendering, outcome) = page_stage::Page {
                route,
                artifact: &artifact_id(&route.destination),
                parser,
                limits,
                cancel,
                bounded: false,
            }
            .render_artifact(
                engine,
                (&page.template, context, context_bytes),
                compact_html,
            )?;
            let bytes = deliverable(
                rendering,
                html,
                route,
                &link_context,
                &mut fragments,
                limits,
                cancel,
            )?;
            if let Some(outcome) = outcome {
                outcome.collect(&route.destination, &mut processing);
            }
            produced += 1;
            account(&mut output_bytes, produced, bytes.len(), &output_limits)?;
            emit(
                product(
                    route.destination.clone(),
                    bytes,
                    &route.media_type,
                    page_profile(&route.media_type)?,
                )?,
                &mut inventory,
            )?;
            continue;
        }
        let urls = asset_urls
            .as_ref()
            .ok_or_else(|| invalid("missing page asset URLs"))?;
        if navigation_changed {
            encoded_navigation = Some(header_value(&navigation, context_bound)?);
        }
        let generated = Header {
            project: &project,
            language: languages
                .get(language_index)
                .cloned()
                .ok_or_else(|| invalid("undefined language"))?,
            languages: &languages,
            translation_id: &page.translation_id,
            canonical_url: &route.canonical,
            current_path,
            navigation: encoded_navigation
                .as_deref()
                .ok_or_else(|| invalid("missing page navigation"))?,
            alternates: &alternates,
            assets: encoded_assets
                .as_deref()
                .ok_or_else(|| invalid("missing page asset URLs"))?,
            images: encoded_images.as_deref(),
            libraries: &urls.libraries,
            asset_base: &urls.asset_base,
            site_root: &urls.site_root,
        };
        // The generated context is a data artifact, not control metadata. It
        // obeys the bound of a page context as a whole.
        let mut context = regen_core::BoundedBytes::new(context_bound);
        let mut header = crate::json(&generated, context_bound)?;
        if header.pop() != Some(b'}') {
            return Err(invalid("generated context is not an object"));
        }
        context
            .write_all(&header)
            .map_err(|e| Error::limit(e.to_string()))?;
        let mut origins = navigation_origins.clone();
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
        #[cfg(test)]
        collection_tests::COUNTS.with_borrow_mut(|n| n.contexts.push(context.len() as u64));
        let artifact = artifact_id(&route.destination);
        let mut delivered_report = None;
        let mut finish = |document: crate::html::HtmlDocument<'_>,
                          observations: &mut [template::Observation]| {
            let project =
                |document: crate::html::HtmlDocument<'_>,
                 change: Option<(&[u8], &[crate::html::compact::Edit])>| {
                    let edits = change.map_or([].as_slice(), |(_, edits)| edits);
                    links::validate_tree(
                        document.tree(),
                        &route.destination,
                        &link_context,
                        &mut fragments,
                    )?;
                    let mut elements = elements(
                        observations,
                        &origins,
                        resources,
                        &context_id,
                        &page_id,
                        limits,
                    )?;
                    let offsets = page_stage::OffsetMap::new(edits);
                    let navigation = navigation::project(
                        &document,
                        &mut elements,
                        resources,
                        &page_id,
                        limits,
                        cancel,
                        change.map(|(original, _)| navigation::Projection::Compacted {
                            original,
                            offsets: &offsets,
                        }),
                    )?;
                    if !edits.is_empty() {
                        for observation in observations {
                            if let template::Observation::Emit { start, end, .. } = observation {
                                *start = offsets.output(*start);
                                *end = offsets.output(*end);
                            }
                        }
                    }
                    Ok((
                        elements,
                        navigation,
                        navigation::fingerprint(&document, limits)?,
                    ))
                };
            let replacement = if let Some(options) = compact_html {
                let (replacement, report, outcome) = page_stage::Page {
                    route,
                    artifact: &artifact,
                    parser,
                    limits,
                    cancel,
                    bounded: false,
                }
                .process(document, options, true, project)?;
                if let Some(record) = &outcome.record {
                    retained_graph_bytes +=
                        provenance_size(record, retained_graph_bytes, retained_graph_limit)?;
                }
                outcome.collect(&route.destination, &mut processing);
                delivered_report = Some(report);
                replacement
            } else {
                delivered_report = Some(project(document, None)?);
                None
            };
            Ok(template::PageOutput {
                replacement,
                tree: None,
            })
        };
        let mut rendering = engine.render(
            &page.template,
            template::ContextInput {
                bytes: &context,
                artifact: &context_id,
            },
            None,
            cancel,
            record,
            (html && kind == BuildKind::Complete).then_some(template::PageCheck {
                site: true,
                artifact: &artifact,
                parser,
                finish: Some(&mut finish),
            }),
        )?;
        let relative_destination = route
            .destination
            .strip_prefix(&composition::mount_root(&config))
            .ok_or_else(|| invalid("page escaped serving mount"))?;
        // A quick build writes no page report: it derives no element graph.
        let mut elements = if delivered_report.is_some() || mode == GenerationMode::Quick {
            Vec::new()
        } else {
            elements(
                &rendering.observations,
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
        if let Some(generation) = &source_generation
            && html
        {
            navigation::annotate(
                &mut rendering,
                generation,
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
            let (template::Observation::Lookup { direct, .. }
            | template::Observation::Function { direct, .. }) = event
            else {
                continue;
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
        let (navigation, dom_sha256) = if let Some((projected, navigation, digest)) =
            delivered_report
        {
            elements = projected;
            (navigation, digest)
        } else if html {
            let document = links::validate(
                &rendering.bytes,
                &artifact,
                &route.destination,
                &link_context,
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
                        (generation.preview && mode == GenerationMode::Full)
                            .then_some(navigation::Projection::Preview(&rendering.observations)),
                    )?,
                    navigation::fingerprint(&document, limits)?,
                )
            }
        } else {
            json_page(&rendering.bytes, route, limits, cancel)?;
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
        produced += 1;
        account(&mut output_bytes, produced, bytes.len(), &output_limits)?;
        emit(
            product(
                route.destination.clone(),
                bytes,
                &route.media_type,
                page_profile(&route.media_type)?,
            )?,
            &mut inventory,
        )?;
        let context_artifact = ArtifactStorage::capture(
            &context_id,
            "derived-site-context",
            "application/json",
            json_profile()?,
            &context,
        )?;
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
        retained_graph_bytes +=
            provenance_size(&record, retained_graph_bytes, retained_graph_limit)?;
        records.push(record);
    }
    drop(values);
    if record {
        correspond(
            &mut records,
            &config.languages,
            limits,
            (
                retained_graph_limit,
                retained_graph_limit - retained_graph_bytes,
            ),
        )?;
    }
    // A file the caller copies is no product: its bytes stay on its byte path.
    for placed in placement.all() {
        check(cancel)?;
        let Some(source) = placed.source else {
            continue;
        };
        produced += 1;
        account(
            &mut output_bytes,
            produced,
            source.bytes.len(),
            &output_limits,
        )?;
        let output = product(
            placed.destination.clone(),
            source.bytes.to_vec(),
            source.artifact.media_type(),
            opaque.clone(),
        )?;
        if record {
            copy_records.push(CopyRecord {
                resource: placed.resource.to_owned(),
                source: source.artifact.clone(),
                destination: output.destination.clone(),
                output: output.artifact.clone(),
            });
        }
        emit(output, &mut inventory)?;
    }
    let mut destinations: links::Destinations<'_> = routes
        .iter()
        .map(|route| {
            (
                route.destination.as_str(),
                (route.media_type.as_str(), None),
            )
        })
        .collect();
    destinations.extend(placement.all().map(|placed| {
        let markup = placed
            .copied
            .map(links::Markup::Staged)
            .or_else(|| placed.source.map(links::Markup::Captured));
        (
            placed.destination.as_str(),
            (placed.media_type.as_str(), markup),
        )
    }));
    destinations.extend(
        placement
            .image_destinations()
            .map(|(destination, media)| (destination, (media, None))),
    );
    fragments.finish(
        static_inventory.as_ref(),
        &destinations,
        copies.map(|copies| copies.markup),
        limits,
        cancel,
    )?;
    drop(destinations);
    let mut sitemap = regen_core::BoundedBytes::new(
        limits
            .stream_bytes
            .min(output_limits.output_bytes - output_bytes),
    );
    sitemap.write_all(b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n").map_err(|e| Error::limit(e.to_string()))?;
    for route in routes.iter().filter(|route| route.media_type == HTML) {
        write!(sitemap, "<url><loc>{}</loc>", xml(&route.canonical))
            .map_err(|e| Error::limit(e.to_string()))?;
        for target in translations
            .get(route.translation_id.as_str())
            .ok_or_else(|| invalid("missing translation group"))?
            .iter()
            .filter(|target| target.media_type == HTML)
        {
            write!(
                sitemap,
                "<xhtml:link rel=\"alternate\" hreflang=\"{}\" href=\"{}\"/>",
                xml(&target.language),
                xml(&target.canonical)
            )
            .map_err(|e| Error::limit(e.to_string()))?;
        }
        sitemap
            .write_all(b"</url>\n")
            .map_err(|e| Error::limit(e.to_string()))?;
    }
    sitemap
        .write_all(b"</urlset>\n")
        .map_err(|e| Error::limit(e.to_string()))?;
    let sitemap = sitemap.into_bytes();
    // The host can keep this fixed control outside the page plan and output count.
    // It still shares byte admission and the same installation transaction.
    produced += usize::from(sitemap_sink.is_none());
    account(&mut output_bytes, produced, sitemap.len(), &output_limits)?;
    let sitemap = product(
        composition::mounted(&config, "sitemap.xml"),
        sitemap,
        "application/xml",
        opaque.clone(),
    )?;
    if let Some(stage) = sitemap_sink {
        if record {
            inventory.push(InventoryEntry {
                destination: sitemap.destination.clone(),
                artifact: sitemap.artifact.clone(),
            });
        }
        stage(sitemap)?;
    } else {
        emit(sitemap, &mut inventory)?;
    }
    if mode.tailored() {
        let notice = tailored_notice(mode);
        produced += 1;
        account(&mut output_bytes, produced, notice.len(), &output_limits)?;
        emit(
            product(
                composition::mounted(&config, TAILORED_MARKER),
                notice,
                "text/plain",
                opaque,
            )?,
            &mut inventory,
        )?;
    }
    if !record {
        if output_bytes
            .checked_add(external_bytes)
            .is_none_or(|n| n > limits.output_bytes)
        {
            return Err(Error::limit("complete renderer and external output bytes"));
        }
        return Ok(Site {
            products: Vec::new(),
            members: Vec::new(),
            processing,
            graph: None,
        });
    }
    let mut members = Vec::new();
    let mut emitted_report_bytes = 0u64;
    let member =
        |product: Product, inventory: &mut Vec<InventoryEntry>, members: &mut Vec<Product>| {
            inventory.push(InventoryEntry {
                destination: product.destination.clone(),
                artifact: product.artifact.clone(),
            });
            members.push(product);
        };
    if config.mode == Mode::Offline {
        let packet = serde_json::json!({"format":"regen.offline-packet/1","site_id":config.site_id,
            "entrypoints":routes.iter().filter(|r| r.route == "/" || config.pages.iter().any(|p| p.language == r.language && p.translation_id == r.translation_id && page_is_home(p))).map(|r| &r.destination).collect::<Vec<_>>(),
            "payloads":&inventory,
            "declared_external_static":static_inventory,
            "links":"relative files; canonical metadata retains the deployment URL","generator_network_access":"none","asset_dependency_closure":"caller_declared"});
        let bytes = record_json(
            &packet,
            emitted_report_bytes,
            output_bytes,
            product_limit,
            limits,
        )?;
        emitted_report_bytes += bytes.len() as u64;
        produced += 1;
        account(&mut output_bytes, produced, bytes.len(), &output_limits)?;
        member(
            product(
                composition::mounted(&config, "offline-packet.json"),
                bytes,
                "application/json",
                json_profile()?,
            )?,
            &mut inventory,
            &mut members,
        );
    }
    // Serialize complete bodies only after all native page/link/counterpart checks.
    // Both index and bodies share the existing aggregate report/output ceilings.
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
        let bytes = record_json(
            &body,
            emitted_report_bytes,
            output_bytes,
            product_limit,
            limits,
        )?;
        emitted_report_bytes += bytes.len() as u64;
        produced += 1;
        account(&mut output_bytes, produced, bytes.len(), &output_limits)?;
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
        member(output, &mut inventory, &mut members);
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
        copies: copy_records,
        routes,
        pages: records,
        page_reports,
        payloads: inventory,
    };
    let bytes = record_json(
        &report,
        emitted_report_bytes,
        output_bytes,
        product_limit,
        limits,
    )?;
    produced += 1;
    account(&mut output_bytes, produced, bytes.len(), &output_limits)?;
    members.push(product(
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
    members.sort_by(|a, b| a.destination.cmp(&b.destination));
    Ok(Site {
        products: Vec::new(),
        members,
        processing,
        graph: matches!(kind, BuildKind::Inspection(_)).then_some(report),
    })
}
const SUMMARY_HINT: &str = "use --evidence summary to build without the complete record";
const INSPECTION_HINT: &str = "use --evidence none to build pages without source inspection";

fn evidence_limit(budget: &str, observed: u64, allowed: u64) -> Error {
    let large = SiteCapacity::LARGEST;
    let larger = match budget {
        "report_bytes" => large.report_bytes(),
        "provenance_bytes" => large.provenance_bytes(),
        "product_bytes" => large.product_bytes(),
        _ => allowed,
    };
    evidence_limit_with_larger(budget, observed, allowed, larger)
}

fn evidence_limit_with_larger(budget: &str, observed: u64, allowed: u64, larger: u64) -> Error {
    let mut error = Error::limit(format!(
        "complete site evidence {budget}: observed {observed} bytes; allowed {allowed} bytes"
    ));
    if larger > allowed && observed <= larger {
        error
            .message
            .push_str("; --capacity large admits the observed bytes");
    }
    error.hint = Some(SUMMARY_HINT);
    error
}

fn record_json(
    value: &impl Serialize,
    reports: u64,
    outputs: u64,
    product_limit: u64,
    limits: &Limits,
) -> Result<Vec<u8>> {
    let mut budget = (limits.report_bytes - reports, reports, "report_bytes");
    for candidate in [
        (limits.output_bytes - outputs, outputs, "output_bytes"),
        (product_limit - outputs, outputs, "product_bytes"),
        (limits.stream_bytes, 0, "stream_bytes"),
    ] {
        if candidate.0 < budget.0 {
            budget = candidate;
        }
    }
    let (remaining, retained, name) = budget;
    if let Ok(bytes) = crate::json(value, remaining) {
        return Ok(bytes);
    }
    let observed = json_length(value)?.saturating_add(retained);
    Err(evidence_limit(name, observed, remaining + retained))
}

fn provenance_size(value: &impl Serialize, retained: u64, maximum: u64) -> Result<u64> {
    if let Ok(bytes) = json_size(value, maximum - retained) {
        return Ok(bytes);
    }
    let observed = json_length(value)?.saturating_add(retained);
    Err(evidence_limit("provenance_bytes", observed, maximum))
}
/// Parse one page's data: an object with its own budget, named in a refusal.
fn page_document<'a>(
    name: &str,
    json: &'a [u8],
    limits: &Limits,
    retained: u64,
    cancel: &dyn Cancellation,
) -> Result<Document<'a>> {
    let mut parse_limits = *limits;
    parse_limits.memory_bytes = (limits.memory_bytes / 8)
        .checked_sub(retained)
        .filter(|n| *n > 0)
        .ok_or_else(|| Error::limit("site retained JSON shape"))?;
    let document = Document::parse_with_cancel(json, &parse_limits, cancel).map_err(|mut e| {
        e.message = format!("site data {name}: {}", e.message);
        e
    })?;
    if !matches!(document.root().kind, Kind::Object(_)) {
        return Err(invalid(format!(
            "site data {name} must be an object (a JSON object, TOML table or YAML mapping)"
        )));
    }
    Ok(document)
}
/// A JSON page must be unique-key JSON whatever the evidence level.
fn json_page(
    bytes: &[u8],
    route: &Route,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    if route.media_type == "application/json" {
        Document::parse_with_cancel(bytes, limits, cancel).map_err(|error| {
            invalid(format!(
                "page {} is application/json, but its rendering is not unique-key JSON: {}",
                route.destination, error.message
            ))
        })?;
    }
    Ok(())
}
/// The checked bytes of an artifact page: its HTML tree, already parsed
/// strictly for the insertion check, passes the link check; any other page
/// keeps its exact bytes, a JSON page after its unique-key check.
fn deliverable(
    mut rendering: template::Rendered,
    html: bool,
    route: &Route,
    link_context: &links::Context<'_>,
    fragments: &mut links::Fragments,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if let Some(tree) = rendering.checked_tree.take() {
        links::validate_tree(&tree, &route.destination, link_context, fragments)?;
    } else if html {
        return Err(invalid(format!(
            "page {} has no checked HTML tree",
            route.destination
        )));
    } else {
        json_page(&rendering.bytes, route, limits, cancel)?;
    }
    Ok(rendering.bytes)
}
fn header_value(value: &impl Serialize, bound: u64) -> Result<Box<serde_json::value::RawValue>> {
    let json = String::from_utf8(crate::json(value, bound)?).map_err(|e| invalid(e.to_string()))?;
    serde_json::value::RawValue::from_string(json).map_err(|e| invalid(e.to_string()))
}
fn url_directory<'a>(config: &Config, route: &'a Route) -> &'a str {
    if config.mode == Mode::Offline {
        route
            .destination
            .rsplit_once('/')
            .map_or("", |(dir, _)| dir)
    } else {
        ""
    }
}
struct AssetUrls<'a> {
    libraries: serde_json::Map<String, serde_json::Value>,
    assets: BTreeMap<&'a str, String>,
    images: Option<serde_json::Value>,
    asset_base: String,
    site_root: String,
}
impl<'a> AssetUrls<'a> {
    fn new(config: &Config, base: &str, placement: &copies::Placement<'a>, route: &Route) -> Self {
        let link = |to: &str| routes::asset_link(config, base, &route.destination, to);
        let assets = placement
            .assets
            .iter()
            .map(|a| (a.resource, link(&a.destination)))
            .collect();
        let images = (!placement.images.is_empty()).then(|| {
            serde_json::Value::Object(
                placement
                    .images
                    .iter()
                    .map(|(&name, recipe)| {
                        let originals = recipe
                            .originals
                            .iter()
                            .map(|row| {
                                let variants: Vec<_> = row
                                    .variants
                                    .iter()
                                    .map(|(destination, variant)| {
                                        serde_json::json!({
                                            "url": link(destination),
                                            "width": variant.width,
                                            "height": variant.height,
                                            "type": recipe.media_type,
                                        })
                                    })
                                    .collect();
                                serde_json::json!({
                                    "original": row.original.original,
                                    "width": row.original.width,
                                    "height": row.original.height,
                                    "variants": variants,
                                })
                            })
                            .collect();
                        (name.into(), serde_json::Value::Array(originals))
                    })
                    .collect(),
            )
        });
        let root = link(&composition::mount_root(config));
        Self {
            libraries: config
                .library_context
                .as_ref()
                .map_or_else(serde_json::Map::new, |head| head.urls(&assets)),
            assets,
            images,
            asset_base: link(&placement.asset_root).trim_end_matches('/').into(),
            site_root: if root.is_empty() { "./".into() } else { root },
        }
    }
}
/// The members of a page's context an artifact build builds per page.
struct PageMembers<'a> {
    translation_id: &'a str,
    canonical_url: &'a str,
    current_path: &'a str,
    alternates: &'a [serde_json::Value],
}
/// Shape of members in the assembled JSON object. The parser grows its
/// arrays of nodes, members and key fingerprints at capacities 4, 8, 16, ...
#[derive(Clone, Copy, Default)]
struct ContextShape {
    count: u64,
    depth: u64,
    storage: u64,
}
impl ContextShape {
    fn slots(len: usize) -> u64 {
        if len == 0 {
            0
        } else {
            (2 * len.max(4).next_power_of_two() - 4) as u64
        }
    }
    fn object(len: usize) -> u64 {
        Self::slots(len) * (size_of::<regen_formats::json::Member<'_>>() + size_of::<u64>()) as u64
    }
    fn escaped(text: &str) -> u64 {
        let extra: u64 = text
            .bytes()
            .map(|b| match b {
                b'"' | b'\\' | 8 | 9 | 10 | 12 | 13 => 1,
                0..=31 => 5,
                _ => 0,
            })
            .sum();
        if extra == 0 {
            0
        } else {
            text.len() as u64 + extra
        }
    }
    fn add(&mut self, other: Self) {
        self.count += other.count;
        self.depth = self.depth.max(other.depth);
        self.storage += other.storage;
    }
    fn value(value: &serde_json::Value, depth: u64) -> Self {
        let mut shape = Self {
            count: 1,
            depth,
            storage: 0,
        };
        match value {
            serde_json::Value::Object(map) => {
                shape.storage += Self::object(map.len());
                for (key, value) in map {
                    shape.storage += Self::escaped(key);
                    shape.add(Self::value(value, depth + 1));
                }
            }
            serde_json::Value::Array(items) => {
                shape.storage += Self::slots(items.len()) * size_of::<Node<'_>>() as u64;
                for value in items {
                    shape.add(Self::value(value, depth + 1));
                }
            }
            serde_json::Value::String(text) => shape.storage += Self::escaped(text),
            _ => (),
        }
        shape
    }
    fn raw_storage(doc: &Document<'_>) -> u64 {
        doc.storage_bytes() - doc.source().len() as u64 - 64 - size_of::<Node<'_>>() as u64
    }
}
/// A page's own data as a context value, with its JSON length and parsed storage.
struct PageValue {
    value: serde_json::Value,
    bytes: u64,
    shape: ContextShape,
}
impl PageValue {
    fn new(bytes: usize, document: &Document<'_>, cancel: &dyn Cancellation) -> Result<Self> {
        let value = template::to_tera(document.root(), cancel)?;
        let mut shape = ContextShape::value(&value, 1);
        shape.storage = ContextShape::raw_storage(document);
        Ok(Self {
            value,
            bytes: bytes as u64,
            shape,
        })
    }
}
/// The length `value` has as compact JSON.
fn json_length(value: &impl Serialize) -> Result<u64> {
    json_size(value, u64::MAX)
}
/// JSON length of one object member `"key":value` whose value is `value_bytes` long.
fn member_length(key: &str, value_bytes: u64) -> Result<u64> {
    json_length(&key)?
        .checked_add(1)
        .and_then(|n| n.checked_add(value_bytes))
        .ok_or_else(|| Error::limit("site generated context bytes"))
}
/// The context values an artifact build reuses: those of the site, built once,
/// and those of the current locale, built when the locale changes (and for
/// every page of an offline site, whose navigation paths are relative).
#[derive(Clone)]
struct Values {
    /// The values every page shares; each page then sets its own members.
    context: tera::Context,
    languages: Vec<serde_json::Value>,
    /// JSON length of the shared members: the locale's header members, the
    /// locale data, `shared` and the root context, with their separators.
    shared_bytes: u64,
    shared_shape: ContextShape,
    root_members: usize,
    site_bytes: u64,
    locale_shape: ContextShape,
    navigation_shape: ContextShape,
    navigation_bytes: u64,
    asset_bytes: u64,
    asset_shape: ContextShape,
    language_bytes: u64,
}
impl Values {
    fn shared_storage(&self) -> u64 {
        self.shared_bytes
            + self.site_bytes
            + self.navigation_bytes
            + self.asset_bytes
            + self.language_bytes
            + self.shared_shape.storage
            + self.locale_shape.storage
            + self.navigation_shape.storage
            + self.asset_shape.storage
    }
    fn new(
        config: &Config,
        documents: &BTreeMap<&str, Data<'_>>,
        languages: &[serde_json::Value],
        project: &serde_json::Value,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let mut context = tera::Context::new();
        let mut map = serde_json::Map::new();
        let mut shared_bytes = 0u64;
        let mut shared_shape = ContextShape::default();
        let mut add = |key: &str, value: serde_json::Value, bytes: u64| -> Result<()> {
            shared_bytes = shared_bytes
                .checked_add(1)
                .and_then(|n| n.checked_add(member_length(key, bytes).ok()?))
                .ok_or_else(|| Error::limit("site generated context bytes"))?;
            shared_shape.add(ContextShape::value(&value, 1));
            map.insert(key.into(), value);
            Ok(())
        };
        add("project", project.clone(), json_length(project)?)?;
        let languages_value = serde_json::Value::Array(languages.to_vec());
        add(
            "languages",
            languages_value.clone(),
            json_length(&languages_value)?,
        )?;
        let shared = documents
            .get(config.shared.as_str())
            .ok_or_else(|| invalid("missing selected data"))?;
        add(
            "shared",
            template::to_tera(shared.document.root(), cancel)?,
            shared.json.len() as u64,
        )?;
        let mut raw = ContextShape::raw_storage(&shared.document);
        if let Some(name) = config.root_context.as_deref() {
            let data = documents
                .get(name)
                .ok_or_else(|| invalid("missing root context"))?;
            for member in data.document.root().object()? {
                let raw = data.document.raw(&member.value)?.len() as u64;
                add(
                    member.key.as_ref(),
                    template::to_tera(&member.value, cancel)?,
                    raw,
                )?;
            }
            let keys = data.document.root().object()?;
            // The input document retains an exact member array. Its parse scratch
            // and duplicate-key index have already been released.
            raw += ContextShape::raw_storage(&data.document) - size_of_val(keys) as u64;
            for member in keys {
                if matches!(member.key, std::borrow::Cow::Owned(_)) {
                    raw -= (member.key_span.len() - 2) as u64;
                }
                raw += ContextShape::escaped(&member.key);
            }
        }
        // Reserved generated names never collide with a root member
        // (`composition::root_keys`), so one map holds them all.
        shared_shape.storage = raw
            + ContextShape::value(project, 1).storage
            + ContextShape::value(&languages_value, 1).storage;
        let root_members = map.len() + 11 + usize::from(!config.images.is_empty());
        context.extend(
            tera::Context::from_value(serde_json::Value::Object(map))
                .map_err(|e| invalid(e.to_string()))?,
        );
        Ok(Self {
            context,
            languages: languages.to_vec(),
            shared_bytes,
            shared_shape,
            root_members,
            site_bytes: 0,
            locale_shape: ContextShape::default(),
            navigation_shape: ContextShape::default(),
            navigation_bytes: 0,
            asset_bytes: 0,
            asset_shape: ContextShape::default(),
            language_bytes: 0,
        })
    }
    /// Set the members of the locale `language`: the language and its data.
    fn locale(
        &mut self,
        language: usize,
        site: &Document<'_>,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        let value = self
            .languages
            .get(language)
            .cloned()
            .ok_or_else(|| invalid("undefined language"))?;
        self.language_bytes = json_length(&value)?;
        self.site_bytes = site.source().len() as u64;
        let data = template::to_tera(site.root(), cancel)?;
        let mut shape = ContextShape::value(&data, 1);
        shape.storage = ContextShape::raw_storage(site);
        shape.add(ContextShape::value(&value, 1));
        self.locale_shape = shape;
        let mut map = serde_json::Map::new();
        map.insert("language".into(), value);
        map.insert("site".into(), data);
        self.context.extend(
            tera::Context::from_value(serde_json::Value::Object(map))
                .map_err(|e| invalid(e.to_string()))?,
        );
        Ok(())
    }
    /// Set the locale's navigation: once per locale of a deployed site, and
    /// for every page of an offline site.
    fn navigation(&mut self, navigation: &[serde_json::Value]) -> Result<()> {
        let navigation = serde_json::Value::Array(navigation.to_vec());
        self.navigation_bytes = json_length(&navigation)?;
        self.navigation_shape = ContextShape::value(&navigation, 1);
        let mut map = serde_json::Map::new();
        map.insert("navigation".into(), navigation);
        self.context.extend(
            tera::Context::from_value(serde_json::Value::Object(map))
                .map_err(|e| invalid(e.to_string()))?,
        );
        Ok(())
    }
    fn assets(&mut self, urls: AssetUrls<'_>) -> Result<()> {
        let mut map = urls.libraries;
        map.insert(
            "assets".into(),
            serde_json::to_value(urls.assets).map_err(|e| invalid(e.to_string()))?,
        );
        map.insert("asset_base".into(), urls.asset_base.into());
        map.insert("site_root".into(), urls.site_root.into());
        if let Some(images) = urls.images {
            map.insert("images".into(), images);
        }
        self.asset_bytes = 0;
        self.asset_shape = ContextShape::default();
        for (key, value) in &map {
            self.asset_bytes += 1 + member_length(key, json_length(value)?)?;
            self.asset_shape.add(ContextShape::value(value, 1));
        }
        self.context
            .extend(tera::Context::from_value(map.into()).map_err(|e| invalid(e.to_string()))?);
        Ok(())
    }
    /// Set a page's own members and return the context with its JSON length
    /// and the parsed storage it stands for.
    fn page(
        &mut self,
        members: &PageMembers<'_>,
        page: PageValue,
        limits: &Limits,
        storage_limit: u64,
    ) -> Result<(&tera::Context, u64)> {
        let alternates = serde_json::Value::Array(members.alternates.to_vec());
        let strings = [
            ("translation_id", members.translation_id),
            ("canonical_url", members.canonical_url),
            ("current_path", members.current_path),
        ];
        // The JSON the context would be: generated context, `site`, `page`,
        // `shared` and the root members, in one object.
        let mut bytes = self
            .shared_bytes
            .checked_add(1)
            .and_then(|n| n.checked_add(member_length("language", self.language_bytes).ok()?))
            .and_then(|n| n.checked_add(1))
            .and_then(|n| n.checked_add(member_length("navigation", self.navigation_bytes).ok()?))
            .and_then(|n| n.checked_add(1))
            .and_then(|n| n.checked_add(member_length("site", self.site_bytes).ok()?))
            .and_then(|n| n.checked_add(1))
            .and_then(|n| n.checked_add(member_length("page", page.bytes).ok()?))
            .and_then(|n| n.checked_add(1))
            .and_then(|n| {
                n.checked_add(member_length("alternates", json_length(&alternates).ok()?).ok()?)
            })
            .and_then(|n| n.checked_add(self.asset_bytes))
            .ok_or_else(|| Error::limit("site generated context bytes"))?;
        let mut map = serde_json::Map::new();
        for (key, value) in strings {
            bytes = bytes
                .checked_add(1)
                .and_then(|n| n.checked_add(member_length(key, json_length(&value).ok()?).ok()?))
                .ok_or_else(|| Error::limit("site generated context bytes"))?;
            map.insert(key.into(), serde_json::Value::String(value.to_owned()));
        }
        // Braces, less the separator counted before the first member.
        bytes = bytes
            .checked_add(1)
            .ok_or_else(|| Error::limit("site generated context bytes"))?;
        map.insert("alternates".into(), alternates);
        let mut shape = self.shared_shape;
        shape.add(self.locale_shape);
        shape.add(self.navigation_shape);
        shape.add(self.asset_shape);
        shape.add(page.shape);
        for value in map.values() {
            shape.add(ContextShape::value(value, 1));
        }
        if shape.depth > limits.depth {
            return Err(Error::limit("JSON depth"));
        }
        if shape.count + 1 > limits.units {
            return Err(Error::limit("JSON value count"));
        }
        let storage = bytes
            + 64
            + size_of::<Node<'_>>() as u64
            + ContextShape::object(self.root_members)
            + shape.storage;
        if storage > storage_limit {
            return Err(Error::limit("JSON view storage"));
        }
        map.insert("page".into(), page.value);
        self.context.extend(
            tera::Context::from_value(serde_json::Value::Object(map))
                .map_err(|e| invalid(e.to_string()))?,
        );
        Ok((&self.context, bytes))
    }
}
fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn elements(
    observations: &[template::Observation],
    origins: &BTreeMap<String, Origin>,
    resources: &[Resource<'_>],
    context: &str,
    page_id: &str,
    limits: &Limits,
) -> Result<Vec<Element>> {
    let mut result = Vec::new();
    let mut repetitions = BTreeMap::<String, usize>::new();
    for event in observations {
        let template::Observation::Emit {
            contributor_events,
            occurrences,
            start,
            end,
        } = event
        else {
            continue;
        };
        let contributions = element_contributions(
            observations,
            origins,
            resources,
            context,
            page_id,
            limits,
            contributor_events.iter().chain(occurrences).copied(),
        )?;
        for (structure, origin) in contributions {
            site_accounting::admit_count("site elements", result.len() as u64 + 1, limits, |l| {
                l.units
            })?;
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

fn element_contributions(
    observations: &[template::Observation],
    origins: &BTreeMap<String, Origin>,
    resources: &[Resource<'_>],
    context: &str,
    page_id: &str,
    limits: &Limits,
    edges: impl Iterator<Item = usize>,
) -> Result<BTreeMap<String, Origin>> {
    let mut pending: Vec<_> = edges.collect();
    let mut visited = BTreeSet::new();
    let mut contributions = BTreeMap::new();
    while let Some(index) = pending.pop() {
        if !visited.insert(index) {
            continue;
        }
        site_accounting::admit_count(
            "site observation edges",
            visited.len() as u64,
            limits,
            |l| l.units,
        )?;
        let event = observations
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
                let consumer = consumer.and_then(|i| observations.get(i));
                if matches!(
                    consumer,
                    Some(template::Observation::Enter {
                        kind: "if" | "for",
                        ..
                    })
                ) {
                    continue;
                }
                pending.extend(binding);
                let Some(pointer) = direct
                    .as_ref()
                    .filter(|value| value.span.artifact_id == context)
                    .and_then(|value| value.pointer.as_ref())
                else {
                    continue;
                };
                let Some(origin) = navigation_origin(origins, pointer) else {
                    continue;
                };
                let site = match consumer {
                    Some(
                        template::Observation::Enter { span, .. }
                        | template::Observation::Evaluate { span, .. },
                    ) => format!("{}:{}:{}", span.artifact_id, span.start, span.end),
                    _ => format!("native-consumer-unavailable:{page_id}"),
                };
                contributions.insert(
                    format!("value:{pointer}:{}:{site}", origin.value_kind),
                    origin.clone(),
                );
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
    Ok(contributions)
}

fn correspond(
    records: &mut [PageRecord],
    languages: &[Language],
    limits: &Limits,
    (maximum, mut remaining): (u64, u64),
) -> Result<()> {
    let elements: u64 = records
        .iter()
        .map(|record| record.elements.len() as u64)
        .sum();
    site_accounting::admit_count(
        "site counterpart entries",
        elements.saturating_mul(languages.len() as u64),
        limits,
        |l| l.units.min(l.memory_bytes / 4096),
    )?;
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
                    remaining -= provenance_size(&counterpart, maximum - remaining, maximum)?;
                    Ok(counterpart)
                })
                .collect::<Result<_>>()?;
        }
    }
    Ok(())
}
