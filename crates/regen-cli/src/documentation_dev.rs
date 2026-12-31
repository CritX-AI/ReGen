// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_dev::service::{Builder, Captured, Product, Sources};
use std::{ffi::OsString, time::Duration};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    format: String,
    #[serde(default)]
    use_components: Vec<String>,
    #[serde(default)]
    minify: Option<site::Minify>,
    #[serde(default)]
    asset_addresses: Option<site::AssetAddresses>,
    #[serde(default)]
    missing_links: MissingLinks,
    pages: Vec<Page>,
    #[serde(default)]
    groups: Vec<Group>,
    supplementary_roots: Vec<String>,
    excluded_components: Vec<String>,
    #[serde(default)]
    supplementary_exclusions: Vec<String>,
    /// The glossary of the guide: `{"source": PATH, "page": PAGE_ID}`.
    #[serde(default)]
    glossary: Option<GlossarySelection>,
    /// The guide's site title; absent: "Source documentation".
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    public_url: Option<String>,
    /// Fragments pages embed with a `regen-include` fence, by name.
    #[serde(default)]
    includes: BTreeMap<String, Include>,
}
pub(super) struct Topology {
    roots: Vec<String>,
    excluded: Vec<String>,
    files: BTreeSet<String>,
    pub(super) glossary: Option<GlossarySelection>,
}
fn markdown_files(root: &Path, roots: &[String], excluded: &[String]) -> Result<BTreeSet<String>> {
    let mut pending = roots.to_vec();
    let mut files = BTreeSet::new();
    let mut seen = 0usize;
    while let Some(relative) = pending.pop() {
        if !regen_core::portable_path(&relative) || relative.split('/').count() > 32 {
            return Err(Error::invalid(
                "docs_selection",
                "unsafe selected source directory",
            ));
        }
        let mut directory = root.to_owned();
        for component in relative.split('/') {
            directory.push(component);
            let metadata = fs::symlink_metadata(&directory).map_err(io)?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err(Error::invalid(
                    "docs_selection",
                    "selected source directory is not a regular in-root directory",
                ));
            }
        }
        for entry in fs::read_dir(&directory).map_err(io)? {
            let entry = entry.map_err(io)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| Error::invalid("docs_selection", "non UTF-8 selected source"))?;
            if excluded.iter().any(|s| s == &name.to_lowercase())
                || name.to_lowercase().starts_with(".env")
            {
                continue;
            }
            seen += 1;
            if seen > 100_000 {
                return Err(Error::limit("guide selection tree"));
            }
            let path = format!("{relative}/{name}");
            let kind = entry.file_type().map_err(io)?;
            if kind.is_symlink() {
                return Err(Error::invalid(
                    "docs_selection",
                    "selected source tree contains symlink",
                ));
            }
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() && name.ends_with(".md") {
                files.insert(path);
            }
        }
    }
    Ok(files)
}
pub(super) fn select(
    root: &Path,
    inputs: &Inputs,
    limits: &Limits,
    selection_path: &str,
) -> Result<Topology> {
    let source = InputRoot::authorize(root, inputs)?;
    let bytes = source
        .capture(selection_path, inputs.ceilings(limits).normalized)
        .map_err(|e| crate::project_cli::hint(e, "normalized_bytes"))?;
    let mut selection: Selection = serde_json::from_slice(&bytes)
        .map_err(|e| Error::invalid("docs_selection", e.to_string()))?;
    if selection.format != "regen.guide-selection/1"
        || selection.supplementary_roots.len() > 8
        || selection.excluded_components.len() > 128
        || selection.supplementary_exclusions.len() > 128
    {
        return Err(Error::invalid(
            "docs_selection",
            "invalid source-owned guide selection",
        ));
    }
    let mut selected = selection
        .pages
        .iter()
        .map(|p| p.source.clone())
        .collect::<BTreeSet<_>>();
    let mut discovery_exclusions = selection.supplementary_exclusions;
    discovery_exclusions.extend_from_slice(&selection.excluded_components);
    let files = markdown_files(root, &selection.supplementary_roots, &discovery_exclusions)?;
    for path in &files {
        if selected.contains(path) {
            continue;
        }
        let bytes = inputs.ceilings(limits).capture(
            limits,
            &format!("documentation Markdown {path}"),
            |c| c.markdown,
            |maximum| source.capture(path, maximum),
        )?;
        let text =
            std::str::from_utf8(&bytes).map_err(|e| Error::invalid("docs_utf8", e.to_string()))?;
        let stem = Path::new(&path)
            .file_stem()
            .and_then(|p| p.to_str())
            .ok_or_else(|| Error::invalid("docs_selection", "invalid source stem"))?;
        let heading = text
            .lines()
            .find_map(|line| line.strip_prefix("# ").map(|s| s.trim().replace('`', "")))
            .unwrap_or_else(|| stem.into());
        let slug = format!(
            "source-{}",
            path.strip_suffix(".md").unwrap_or(path).replace('/', "-")
        )
        .to_lowercase();
        let parent = path.rsplit_once('/').map_or("", |(p, _)| p);
        selection.pages.push(Page {
            order: None,
            description: None,
            features: Vec::new(),
            assurance: Vec::new(),
            source: path.clone(),
            title: format!("{parent}: {heading}"),
            id: slug.clone(),
            slug,
        });
        selected.insert(path.clone());
    }
    if selection.pages.len() as u64 > inputs.max_pages.unwrap_or(limits.outputs) {
        return Err(crate::project_cli::hint(
            Error::limit("documentation guide page population"),
            "max_pages",
        ));
    }
    source.virtual_file("pages.json", encode(&selection.pages)?)?;
    let mut settings = GuideSettings::new(selection.title, selection.includes);
    settings.excluded_components = selection.excluded_components;
    settings.groups = selection.groups;
    settings.use_components = selection.use_components;
    settings.minify = selection.minify;
    settings.asset_addresses = selection.asset_addresses;
    settings.missing_links = selection.missing_links;
    settings.public_url = selection.public_url;
    settings.validate()?;
    source.virtual_file(SETTINGS, encode(&settings)?)?;
    source.virtual_file("source-directory.txt",format!("Original documents and attachments are retained as exact native source downloads. No full API or source-archive release is built by docs-dev.\n\n{}\n",selected.into_iter().collect::<Vec<_>>().join("\n")).into_bytes())?;
    Ok(Topology {
        roots: selection.supplementary_roots,
        excluded: discovery_exclusions,
        files,
        glossary: selection.glossary,
    })
}
/// Source-owned ReGen Markdown adapter; the existing one-shot adapter remains
/// the only preparation, plan, render and installation implementation.
struct Discovery {
    sources: Sources,
    fingerprints: BTreeMap<service::Binding, String>,
    topology: Option<Topology>,
}
pub struct GuideBuilder {
    args: Vec<OsString>,
    inputs: Inputs,
    derived: bool,
    session: String,
    report_root: PathBuf,
    generation: site::Generation,
    /// `complete`: each generation keeps its records privately and carries an
    /// editor catalog; `none`: pages only.
    evidence: Records,
    #[cfg(test)]
    last_inspection_refusal: Option<String>,
    frozen: Option<BTreeSet<String>>,
    discovery: Option<Discovery>,
    /// `--glossary` and `--glossary-page`; with a derived selection, the
    /// selection's own `glossary` member applies instead.
    glossary: Option<GlossarySelection>,
}
impl GuideBuilder {
    pub fn new(
        source: &Path,
        prepared: Option<&Path>,
        resources: Option<&Path>,
        routing: Option<&str>,
        session: &str,
        output: &Path,
    ) -> Result<Self> {
        let source = fs::canonicalize(source).map_err(io)?;
        let mut args = vec![
            source.clone().into_os_string(),
            prepared.unwrap_or(&source).as_os_str().to_owned(),
            OsString::new(),
        ];
        if resources.is_some() || routing.is_some() {
            args.push(resources.unwrap_or(&source).as_os_str().to_owned());
        }
        if let Some(routing) = routing {
            args.push(routing.into());
        }
        Ok(Self {
            args,
            inputs: Inputs::discovery(),
            derived: prepared.is_none(),
            session: session.into(),
            report_root: output.into(),
            generation: generation(None, Records::None)?.for_preview(),
            evidence: Records::None,
            #[cfg(test)]
            last_inspection_refusal: None,
            frozen: None,
            discovery: None,
            glossary: None,
        })
    }
    /// The glossary named on the command line.
    pub fn glossary(mut self, glossary: Option<GlossarySelection>) -> Self {
        self.glossary = glossary;
        self
    }
    /// The glossary of a build: the selection's, or the command line's; never both.
    fn named(&self, topology: Option<&Topology>) -> Result<Option<GlossarySelection>> {
        match (
            topology.and_then(|topology| topology.glossary.clone()),
            &self.glossary,
        ) {
            (Some(_), Some(_)) => Err(Error::invalid(
                "docs_selection",
                "the glossary is named twice: by docs/guide-pages.json and by --glossary",
            )),
            (Some(selected), None) => Ok(Some(selected)),
            (None, explicit) => Ok(explicit.clone()),
        }
    }
    /// One selection governs both the build and its editor catalog.
    pub fn select(mut self, generation: site::Generation, evidence: Records) -> Self {
        self.generation = generation.for_preview();
        self.evidence = evidence;
        self
    }
    fn prepare(&self, inputs: &Inputs) -> Result<Option<GlossarySelection>> {
        let topology = if self.derived {
            Some(select(
                Path::new(&self.args[0]),
                inputs,
                &self.generation.limits,
                "docs/guide-pages.json",
            )?)
        } else {
            None
        };
        self.named(topology.as_ref())
    }

    fn inspection_refused(&mut self, error: &Error) {
        let diagnostic = inspection_refusal(error);
        notice!("{diagnostic}");
        #[cfg(test)]
        {
            self.last_inspection_refusal = Some(diagnostic.to_string());
        }
    }
}
// Source navigation for the landing figure. The implementation files are
// checkout references, not claims about the running binary.
pub(super) const SHOWCASE_CODE: [&str; 6] = [
    "crates/regen-cli/src/documentation_deployment.rs",
    "crates/regen-cli/src/documentation_requirements.rs",
    "crates/regen-cli/src/documentation_showcase_views.rs",
    "crates/regen-cli/src/documentation_launch.rs",
    "crates/regen-formats/src/workload.rs",
    "crates/regen-render/src/showcase.rs",
];

fn showcase_sources(captured: &[Captured], root: &str, catalog: &[u8]) -> Result<Vec<u8>> {
    let mut files = BTreeMap::new();
    for input in captured {
        let path = input.binding.path.as_str();
        if input.binding.root == root
            && (documentation_showcase::DEPLOYMENT.inputs.contains(&path)
                || path == documentation_showcase::DEPLOYMENT.path
                || SHOWCASE_CODE.contains(&path)
                || matches!(
                    path,
                    "crates/regen-render/src/showcase/component.css"
                        | "crates/regen-render/src/showcase/component.js"
                        | "libraries/regen-docs/docs.css"
                ))
        {
            files.insert(path, &input.sha256);
        }
    }
    encode(
        &json!({"format":"regen.showcase-sources/1", "catalog_sha256":sha256(catalog), "files":files}),
    )
}

impl Builder for GuideBuilder {
    fn sources(&mut self) -> Result<Sources> {
        // Exact byte hashes plus the complete selected Markdown topology avoid
        // re-normalizing every document while idle. These are only discovery
        // cache keys; service capture still binds every build and publication.
        if let Some(discovery) = &self.discovery {
            let same_bytes = discovery.fingerprints.iter().all(|(binding, digest)| {
                discovery.sources.roots[&binding.root]
                    .observe_package(&binding.path, 64 * 1024 * 1024, &NeverCancel)
                    .is_ok_and(|observed| observed.sha256() == digest)
            });
            let same_topology = discovery.topology.as_ref().is_none_or(|topology| {
                markdown_files(
                    Path::new(&self.args[0]),
                    &topology.roots,
                    &topology.excluded,
                )
                .is_ok_and(|files| files == topology.files)
            });
            if same_bytes && same_topology && self.inputs.still_absent()? {
                return Ok(discovery.sources.clone());
            }
        }
        self.inputs.clear()?;
        let topology = if self.derived {
            Some(select(
                Path::new(&self.args[0]),
                &self.inputs,
                &self.generation.limits,
                "docs/guide-pages.json",
            )?)
        } else {
            None
        };
        let glossary = self.named(topology.as_ref())?;
        run_selected(
            &self.args,
            &self.generation,
            self.evidence,
            None,
            glossary.as_ref(),
            &self.inputs,
            Pass::Discover { layout: false },
            &NeverCancel,
        )?;
        let sources = self.inputs.sources()?;
        let roots = sources.roots.keys().cloned().collect::<BTreeSet<_>>();
        if self.frozen.as_ref().is_some_and(|f| f != &roots) {
            return Err(Error::invalid(
                "docs_roots",
                "source roots changed; explicit reattachment required",
            ));
        }
        self.inputs.freeze(&roots)?;
        self.frozen = Some(roots);
        self.discovery = Some(Discovery {
            sources: sources.clone(),
            fingerprints: self.inputs.fingerprints()?,
            topology,
        });
        Ok(sources)
    }
    fn build(
        &mut self,
        captured: &[Captured],
        generation: &str,
        output: &Path,
        cancel: &dyn Cancellation,
    ) -> Result<Product> {
        let snapshot = Inputs::snapshot(
            captured,
            self.frozen.as_ref().ok_or_else(|| {
                Error::invalid("docs_roots", "discover and freeze sources before building")
            })?,
        );
        let glossary = self.prepare(&snapshot)?;
        let mut args = self.args.clone();
        args[2] = output.as_os_str().to_owned();
        let build = |evidence: Records, generation: &site::Generation, pass| {
            run_selected(
                &args,
                generation,
                evidence,
                None,
                glossary.as_ref(),
                &snapshot,
                pass,
                cancel,
            )?
            .ok_or_else(|| Error::missing("actual documentation products"))
        };
        if self.evidence == Records::None {
            return build(Records::None, &self.generation, Pass::Build);
        }
        // Source inspection: the records stay in the private generation
        // directory and only the pages are served. A capacity refusal of the
        // records leaves the preview working on a build without them.
        let mut catalog = None;
        let mut product = match build(
            Records::Complete,
            &self.generation,
            Pass::Live(&mut catalog),
        ) {
            Ok(product) => product,
            Err(error)
                if error.disposition == regen_core::contracts::Disposition::LimitExceeded =>
            {
                self.inspection_refused(&error);
                clear(output)?;
                return build(
                    Records::None,
                    &site::Generation::site(&self.generation.limits, false).for_preview(),
                    Pass::Build,
                );
            }
            Err(error) => return Err(error),
        };
        product
            .inventory
            .files
            .retain(|file| !record_path(&file.path));
        let source = InputRoot::authorize(Path::new(&args[0]), &snapshot)?;
        let pages: Vec<Page> = serde_json::from_slice(
            &InputRoot::authorize(Path::new(&args[1]), &snapshot)?.capture(
                "pages.json",
                Ceilings::of(&self.generation.limits).normalized,
            )?,
        )
        .map_err(|e| Error::invalid("docs_pages", e.to_string()))?;
        let mut locators = BTreeMap::new();
        for page in pages {
            locators.insert(
                format!(
                    "docs-{}",
                    sha256(format!("original/{}", page.source).as_bytes())
                ),
                SourceLocator {
                    root: source.id().into(),
                    path: page.source,
                },
            );
        }
        let resource_path = if args.len() >= 4 {
            Path::new(&args[3])
        } else {
            Path::new(&args[0])
        };
        let resource = InputRoot::authorize(resource_path, &snapshot)?;
        let template = |name: &str| {
            (
                format!("docs-{}", sha256(name.as_bytes())),
                SourceLocator {
                    root: resource.id().into(),
                    path: format!("libraries/regen-docs/templates/{name}"),
                },
            )
        };
        let paths = self.inputs.paths()?;
        let limits = &self.generation.limits;
        let encode = |catalog: spans::Catalog| {
            // The landing and the guide have distinct site IDs and distinct
            // index.html routes. Bind the immutable landing report inside this
            // generation, never as a second independently live attachment.
            if product
                .inventory
                .entrypoints
                .iter()
                .any(|p| p == "index.html")
            {
                let landing = BTreeMap::from([template("landing.html")]);
                let bytes = regen_dev::editor::create(
                    &CatalogRequest {
                        session_id: &self.session,
                        generation,
                        live: false,
                        report_root: &self.report_root,
                        report_path: &format!("generations/{generation}/regen-site.json"),
                        source_roots: &paths,
                        sources: &landing,
                    },
                    limits,
                )?;
                write_new(
                    &output.join("native-inputs/landing/editor-session.json"),
                    &bytes,
                )?;
                write_new(
                    &output.join("native-inputs/landing/showcase-sources.json"),
                    &showcase_sources(captured, resource.id(), &bytes)?,
                )?;
                locators.extend(landing);
            }
            locators.extend([template("page.html")]);
            let skill = template("skill.html");
            if captured
                .iter()
                .any(|file| file.binding.root == skill.1.root && file.binding.path == skill.1.path)
            {
                locators.extend([skill]);
            }
            catalog.encode(
                &CatalogRequest {
                    session_id: &self.session,
                    generation,
                    live: true,
                    report_root: &self.report_root,
                    report_path: &format!("generations/{generation}/guide/regen-site.json"),
                    source_roots: &paths,
                    sources: &locators,
                },
                limits,
            )
        };
        match catalog
            .ok_or_else(|| Error::missing("live guide inspection"))?
            .and_then(encode)
        {
            Ok(catalog) => product.editor_catalog = Some(catalog),
            Err(error)
                if error.disposition == regen_core::contracts::Disposition::LimitExceeded =>
            {
                self.inspection_refused(&error);
            }
            Err(error) => return Err(error),
        }
        Ok(product)
    }
}
/// Files of a guide generation that belong to its records, never to the pages
/// a development session serves.
fn record_path(path: &str) -> bool {
    let inner = path.strip_prefix("guide/").unwrap_or(path);
    matches!(inner, "regen-site.json" | "offline-packet.json")
        || inner.starts_with("regen-site-pages/")
        || path == "adapter.json"
        || path.starts_with("native-inputs/")
}
/// Keep the failing layer's observed quantities and capacity advice. In
/// docs-dev the alternative to complete records is pages without a record.
fn inspection_refusal(error: &Error) -> impl std::fmt::Display + '_ {
    std::fmt::from_fn(move |out| {
        write!(
            out,
            "regen: warning: source inspection is not available for this generation: {}. The pages are served without it, and no source location is guessed in its place. Restart with --evidence none to build only pages.",
            error.diagnostic()
        )
    })
}
/// Empty a generation directory a refused attempt wrote into, keeping the directory.
fn clear(output: &Path) -> Result<()> {
    for entry in fs::read_dir(output).map_err(io)? {
        let entry = entry.map_err(io)?;
        let kind = entry.file_type().map_err(io)?;
        if kind.is_dir() && !kind.is_symlink() {
            fs::remove_dir_all(entry.path()).map_err(io)?;
        } else {
            fs::remove_file(entry.path()).map_err(io)?;
        }
    }
    Ok(())
}
pub fn run(args: &BTreeMap<String, String>) -> Result<()> {
    let required = |name: &str| {
        args.get(name)
            .map(String::as_str)
            .ok_or_else(|| Error::invalid("usage", format!("missing --{name}")))
    };
    let source = Path::new(required("source-root")?);
    let output = PathBuf::from(required("output")?);
    let output = if output.is_absolute() {
        output
    } else {
        std::env::current_dir().map_err(io)?.join(output)
    };
    let session = required("session")?;
    let address = args
        .get("http")
        .map_or("127.0.0.1:0", String::as_str)
        .parse()
        .map_err(|_| Error::invalid("usage", "numeric loopback IP:PORT required"))?;
    if let Some(mode) = args.get("mode") {
        return Err(removed_mode(mode));
    }
    let evidence = Records::select(args.get("evidence").map(String::as_str))?;
    let generation = generation(args.get("capacity").map(String::as_str), evidence)?;
    if evidence == Records::None {
        notice!(
            "regen: source inspection is off: generations carry pages only. Restart with --evidence complete to map each page back to its sources."
        );
    }
    let mut builder = GuideBuilder::new(
        source,
        args.get("inputs-root").map(Path::new),
        args.get("resource-root").map(Path::new),
        args.get("source-routing").map(String::as_str),
        session,
        &output,
    )?
    .select(generation, evidence)
    .glossary(glossary_selection(
        args.get("glossary").map(String::as_str),
        args.get("glossary-page").map(String::as_str),
    )?);
    regen_dev::service_run::run(
        service::Session::development(session, service::Limits::documentation())?
            .with_diagnostics(|error| notice!("regen: guide build failed: {}", error.diagnostic())),
        address,
        Some(regen_dev::service_run::Development {
            builder: &mut builder,
            output: &output,
            interval: Duration::from_secs(1),
        }),
    )
}

#[cfg(test)]
#[path = "documentation_dev_tests.rs"]
mod tests;
