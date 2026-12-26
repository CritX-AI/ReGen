// SPDX-License-Identifier: Apache-2.0
//! Declared external custody is not observed native copying or installation.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticEntry {
    /// Final assembly-relative destination, including any serving mount.
    pub destination: String,
    pub artifact: ArtifactStorage,
    /// Declared HTML/SVG IDs; external assembly must verify against exact bytes.
    #[serde(default)]
    pub fragments: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticInventory {
    pub format: String,
    pub entries: Vec<StaticEntry>,
}
pub const STATIC_INVENTORY_SCHEMA: &[u8] =
    include_bytes!("../../contracts/site-static-inventory.schema.json");
#[derive(Debug, Serialize)]
pub struct StaticDeclaration {
    pub source: ArtifactStorage,
    pub inventory: StaticInventory,
    /// Only metadata was verified by this renderer, not external file bytes.
    pub fulfillment: &'static str,
}
pub(super) fn mount_root(config: &Config) -> String {
    if config.mount.is_empty() {
        String::new()
    } else {
        format!("{}/", config.mount)
    }
}
pub(super) fn mounted(config: &Config, path: &str) -> String {
    format!("{}{path}", mount_root(config))
}
pub(super) fn validate_mount(config: &Config) -> Result<()> {
    if !config.mount.is_empty() {
        if config
            .mount
            .split('/')
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case(".regen"))
        {
            return Err(invalid(
                "the .regen directory is private and cannot be a serving mount",
            ));
        }
        if !config.mount.split('/').all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        }) {
            return Err(invalid("mount requires normal unencoded URL segments"));
        }
        let mut paths = routes::Paths::default();
        paths.insert(&format!("{}/index.html", config.mount))?;
    }
    Ok(())
}
pub(super) fn inventory(
    config: &Config,
    resources: &[Resource<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Option<StaticDeclaration>> {
    let Some(name) = config.static_inventory.as_deref() else {
        return Ok(None);
    };
    let source = resource(resources, name, ResourceKind::StaticInventory)?;
    source.artifact.verify(source.bytes)?;
    if source.artifact.media_type() != "application/json"
        || source.artifact.profile() != &json_profile()?
    {
        return Err(invalid("static inventory requires the exact JSON profile"));
    }
    let mut parse_limits = *limits;
    parse_limits.memory_bytes = limits.memory_bytes / 32;
    let document = Document::parse_with_cancel(source.bytes, &parse_limits, cancel)?;
    // Bound serde's owned strings/records as well as the unique-key parse view.
    if document
        .storage_bytes()
        .checked_mul(4)
        .is_none_or(|n| n > limits.memory_bytes / 8)
    {
        return Err(Error::limit("static inventory metadata storage"));
    }
    let inventory: StaticInventory =
        serde_json::from_slice(source.bytes).map_err(|e| invalid(e.to_string()))?;
    if inventory.format != "regen.site-static-inventory/1" {
        return Err(invalid("wrong static inventory format"));
    }
    site_accounting::admit_count(
        "declared external static entries",
        inventory.entries.len() as u64,
        limits,
        site_accounting::installed_count,
    )?;
    let mut paths = routes::Paths::default();
    let mut identities = BTreeMap::new();
    let mut total = 0u64;
    let mut fragment_count = 0u64;
    for entry in &inventory.entries {
        check(cancel)?;
        if entry.artifact.len() > limits.stream_bytes {
            return Err(Error::limit("declared external static stream"));
        }
        total = total
            .checked_add(entry.artifact.len())
            .ok_or_else(|| Error::limit("declared external static bytes"))?;
        paths.insert(&entry.destination)?;
        entry.artifact.validate()?;
        let mut fragments = BTreeSet::new();
        for fragment in &entry.fragments {
            fragment_count += 1;
            site_accounting::admit_count(
                "declared external static fragments",
                fragment_count,
                limits,
                |l| l.units,
            )?;
            if fragment.is_empty()
                || fragment.chars().any(char::is_control)
                || !fragments.insert(fragment)
            {
                return Err(invalid("invalid or duplicate declared static fragment"));
            }
        }
        if total > limits.input_resource_bytes || total > limits.output_bytes {
            return Err(Error::limit("declared external static total"));
        }
        if let Some(previous) = identities.insert(entry.artifact.id(), &entry.artifact)
            && !entry.artifact.with_view(|view| previous.matches(view))
        {
            return Err(invalid("conflicting external artifact identity"));
        }
        if resources.iter().any(|r| {
            r.artifact.id() == entry.artifact.id()
                && !entry.artifact.with_view(|view| r.artifact.matches(view))
        }) {
            return Err(invalid(
                "external artifact conflicts with renderer resource",
            ));
        }
    }
    Ok(Some(StaticDeclaration {
        source: source.artifact.clone(),
        inventory,
        fulfillment: "declared_not_observed",
    }))
}
pub(super) fn root_keys(document: &Document<'_>, images: bool) -> Result<()> {
    const RESERVED: &[&str] = &[
        "project",
        "site",
        "page",
        "shared",
        "language",
        "languages",
        "translation_id",
        "canonical_url",
        "current_path",
        "navigation",
        "alternates",
        "assets",
        "asset_base",
        "libraries",
        "library_stylesheets",
        "library_scripts",
        "site_root",
        "__tera_context",
    ];
    for member in document.root().object()? {
        if RESERVED.contains(&member.key.as_ref()) || (images && member.key == "images") {
            return Err(invalid(
                "root context collides with reserved/generated context",
            ));
        }
    }
    Ok(())
}
pub(super) fn trusted(
    config: &Config,
    configuration: &Resource<'_>,
    resources: &[Resource<'_>],
) -> Result<bool> {
    if config.trusted_safe_inputs.is_empty() {
        return Ok(false);
    }
    let data: BTreeSet<_> = config
        .languages
        .iter()
        .map(|l| l.data.as_str())
        .chain(config.pages.iter().map(|p| p.data.as_str()))
        .chain(std::iter::once(config.shared.as_str()))
        .chain(config.root_context.as_deref())
        .collect();
    // Tera parses the entire supplied template closure; navigation reads titles
    // from every page. Trust must cover that exact closure, not just one entry.
    let mut required = BTreeSet::from([configuration.artifact.id()]);
    for source in resources {
        if source.kind == ResourceKind::Template
            || (matches!(
                source.kind,
                ResourceKind::Data | ResourceKind::GeneratedData
            ) && data.contains(source.name))
        {
            required.insert(source.artifact.id());
        }
    }
    let mut selected = BTreeSet::new();
    for id in &config.trusted_safe_inputs {
        if !selected.insert(id.as_str()) || !required.contains(id.as_str()) {
            return Err(invalid(
                "duplicate, missing or unused trusted-safe artifact selection",
            ));
        }
    }
    if selected != required {
        return Err(invalid(
            "safe trust requires every exact selected template and value artifact",
        ));
    }
    Ok(true)
}
