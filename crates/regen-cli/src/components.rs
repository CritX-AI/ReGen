// SPDX-License-Identifier: Apache-2.0
//! Resolve the author-selected component closure before any page is rendered.
use super::*;
use crate::project_cli::{LibraryRoot, hint};
use regen_render::{
    site::{
        self,
        components::{Context, Library, Script, ScriptKind},
    },
    template,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, VecDeque},
};
mod models;
#[cfg(feature = "scss")]
mod sass;

pub(crate) type Bindings = BTreeMap<String, (u64, String)>;
struct Root {
    host: HostRoot,
    manifest: Library,
}
struct Inputs<'a> {
    project: &'a HostRoot,
    roots: BTreeMap<String, Root>,
    limits: &'a Limits,
    remaining: Cell<u64>,
    observations: RefCell<Option<Bindings>>,
    maximum: u64,
}
impl<'a> Inputs<'a> {
    fn open(args: &Args, project: &'a HostRoot, limits: &'a Limits, record: bool) -> Result<Self> {
        let mut inputs = Self {
            project,
            roots: BTreeMap::new(),
            limits,
            remaining: Cell::new(limits.input_resource_bytes.min(limits.memory_bytes / 8)),
            observations: RefCell::new(record.then(BTreeMap::new)),
            maximum: args.rendering.limit("max_resources", 4096),
        };
        for (alias, location) in &args.rendering.libraries {
            let path = match location {
                LibraryRoot::Tracked(path) => {
                    simple::protect_sources(
                        Some(args.root_path()),
                        args.get("--output")?,
                        std::iter::once(path.as_str()),
                    )?;
                    project.comparison_path(path).map_err(|e| {
                        Error::invalid(
                            "project_library_path",
                            format!(
                                "{}: use a real directory under --root or --library {alias}=PATH",
                                e.code
                            ),
                        )
                    })?
                }
                LibraryRoot::External(path) => path.clone(),
            };
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink()) {
                return Err(Error::invalid(
                    "project_library_path",
                    format!("use --library {alias}=PATH with a real directory"),
                ));
            }
            let host = HostRoot::authorize(&path).map_err(|e| {
                Error::invalid(
                    "project_library_path",
                    format!(
                        "cannot open library {alias} ({}); use --library {alias}=PATH",
                        e.code
                    ),
                )
            })?;
            let bytes = inputs.read(&host, Some(alias), "library.json", limits.control_bytes)?;
            let manifest = Library::decode(&bytes, limits)?;
            inputs.roots.insert(alias.clone(), Root { host, manifest });
        }
        Ok(inputs)
    }
    fn read(&self, host: &HostRoot, alias: Option<&str>, path: &str, max: u64) -> Result<Vec<u8>> {
        let bound = max.min(self.remaining.get()).min(self.limits.stream_bytes);
        let key = alias.map_or_else(|| path.to_owned(), |a| format!("library:{a}/{path}"));
        let bytes = host.capture(path, bound).map_err(|e| {
            let error = Error::new(
                e.disposition,
                e.code,
                format!(
                    "cannot read {key} as a regular file within {bound} bytes: {}",
                    e.message
                ),
            );
            let setting = if bound == self.limits.stream_bytes {
                "stream_bytes"
            } else if bound == self.remaining.get()
                && self.limits.memory_bytes / 8 < self.limits.input_resource_bytes
            {
                "memory_bytes"
            } else if bound == max && max == self.limits.control_bytes {
                "control_bytes"
            } else {
                "input_resource_bytes"
            };
            hint(error, setting)
        })?;
        self.remaining
            .set(self.remaining.get() - bytes.len() as u64);
        if let Some(inputs) = self.observations.borrow_mut().as_mut() {
            inputs.insert(key, (bytes.len() as u64, sha256(&bytes)));
        }
        Ok(bytes)
    }
    fn root(&self, alias: &str) -> Result<&Root> {
        self.roots.get(alias).ok_or_else(|| {
            Error::missing(format!(
                "declare library {alias} or use --library {alias}=PATH"
            ))
        })
    }
    fn library(&self, alias: &str, path: &str) -> Result<Vec<u8>> {
        self.read(
            &self.root(alias)?.host,
            Some(alias),
            path,
            self.limits.input_resource_bytes,
        )
    }
    fn stylesheet(
        &self,
        alias: Option<&str>,
        path: &str,
        active: &BTreeSet<String>,
    ) -> Result<Vec<u8>> {
        #[cfg(feature = "scss")]
        {
            sass::compile(self, alias, path, active)
        }
        #[cfg(not(feature = "scss"))]
        {
            let _ = (alias, active);
            Err(Error::new(
                Disposition::Unsupported,
                "scss_unavailable",
                format!("compile {path} with regen-cli --features scss"),
            ))
        }
    }
}

#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) templates: BTreeMap<String, Vec<u8>>,
    pub(crate) assets: BTreeMap<String, Vec<u8>>,
    pub(crate) entries: Vec<site::Asset>,
    pub(crate) head: Context,
    pub(crate) shell: Option<String>,
    #[cfg(feature = "documentation")]
    pub(crate) skill_template: Option<String>,
    pub(crate) bindings: Bindings,
    pub(crate) config: Option<Vec<u8>>,
}
fn collision(name: &str) -> Error {
    Error::invalid(
        "component_template_collision",
        format!("choose a distinct template name for {name}"),
    )
}
fn sass_path(path: &str) -> bool {
    path.ends_with(".scss") || path.ends_with(".sass")
}
impl Plan {
    fn resolve(
        inputs: &Inputs<'_>,
        args: &Args,
        entries: impl IntoIterator<Item = String>,
        requested: &[String],
        document: bool,
    ) -> Result<Self> {
        let mut plan = Plan::default();
        let mut queue = VecDeque::from_iter(entries);
        let entry_names: BTreeSet<_> = queue.iter().cloned().collect();
        let mut selected = Vec::new();
        let mut exports = BTreeMap::new();
        for (alias, root) in &inputs.roots {
            for (owner, component) in &root.manifest.components {
                for (key, path) in &component.templates {
                    let name = format!("{alias}/{key}");
                    if args.sources.contains_key(&name)
                        || exports.insert(name.clone(), (alias, owner, path)).is_some()
                    {
                        return Err(collision(&name));
                    }
                }
            }
        }
        if let Some(alias) = &args.rendering.shell {
            let shell = inputs.root(alias)?.manifest.shell.as_ref().ok_or_else(|| {
                Error::invalid("component_shell", format!("{alias} declares no shell"))
            })?;
            let (_, name) = shell
                .page_template
                .split_once('/')
                .ok_or_else(|| collision(&shell.page_template))?;
            let name = format!("{alias}/{name}");
            queue.push_back(name.clone());
            plan.shell = Some(name);
            selected.extend(
                shell
                    .default_components
                    .iter()
                    .map(|name| format!("{alias}/{name}")),
            );
        }
        selected.extend_from_slice(requested);
        let mut seen = BTreeSet::new();
        let mut edges = 0u64;
        while let Some(name) = queue.pop_front() {
            if !seen.insert(name.clone()) {
                continue;
            }
            if seen.len() as u64 > inputs.maximum {
                return Err(hint(Error::limit("template population"), "max_resources"));
            }
            let library = exports.get(&name);
            let bytes = if let Some((alias, owner, path)) = library {
                selected.push(format!("{alias}/{owner}"));
                inputs.library(alias, path)?
            } else {
                let path = if document && name == "document.html" {
                    args.get("--template")?.to_owned()
                } else if let Some(path) = args.sources.get(&name) {
                    path.clone()
                } else if !document
                    && args.command == "site"
                    && entry_names.contains(&name)
                    && regen_core::portable_path(&name)
                {
                    site_cli::enabled::source_path(args, &name)?
                } else {
                    continue;
                };
                inputs.read(
                    inputs.project,
                    None,
                    &path,
                    inputs.limits.input_resource_bytes,
                )?
            };
            let targets = template::dependencies(&name, &bytes, inputs.limits, &NeverCancel)?;
            edges += targets.len() as u64;
            if edges > inputs.limits.dag_edges {
                return Err(Error::limit("template dependency edges"));
            }
            queue.extend(targets);
            if library.is_some() {
                plan.templates.insert(name, bytes);
            }
        }
        if document {
            return Ok(plan);
        }
        let mut ordered = Vec::new();
        let mut reached = BTreeSet::new();
        let mut active = BTreeSet::new();
        let mut work: Vec<_> = selected
            .into_iter()
            .rev()
            .map(|name| (name, false))
            .collect();
        while let Some((name, done)) = work.pop() {
            if done {
                ordered.push(name);
                continue;
            }
            if !reached.insert(name.clone()) {
                continue;
            }
            let (alias, key) = name
                .split_once('/')
                .ok_or_else(|| Error::invalid("component_name", "use alias/component"))?;
            let component = inputs
                .root(alias)?
                .manifest
                .components
                .get(key)
                .ok_or_else(|| Error::missing(format!("unknown component {name}")))?;
            active.insert(alias.to_owned());
            work.push((name.clone(), true));
            work.extend(
                component
                    .requires
                    .iter()
                    .rev()
                    .map(|k| (format!("{alias}/{k}"), false)),
            );
        }
        for alias in &active {
            let notices = &inputs.root(alias)?.manifest.notices;
            let mut export = site::components::Exports::default();
            for path in notices {
                let key = plan.add(
                    alias,
                    &format!("notices/{path}"),
                    inputs.library(alias, path)?,
                )?;
                export.notices.push(key);
            }
            plan.head.libraries.insert(alias.clone(), export);
        }
        let mut staged = BTreeSet::new();
        for name in &ordered {
            let (alias, key) = name
                .split_once('/')
                .ok_or_else(|| Error::missing("component"))?;
            let c = inputs
                .root(alias)?
                .manifest
                .components
                .get(key)
                .ok_or_else(|| Error::missing(name))?;
            for path in &c.stylesheets {
                if path.rsplit('/').next().is_some_and(|p| p.starts_with('_'))
                    || !staged.insert((alias, path.as_str(), "css"))
                {
                    continue;
                }
                let (dest, bytes) = if sass_path(path) {
                    (
                        format!(
                            "{}.css",
                            path.rsplit_once('.')
                                .map_or(path.as_str(), |(stem, _)| stem)
                        ),
                        inputs.stylesheet(Some(alias), path, &active)?,
                    )
                } else {
                    (path.clone(), inputs.library(alias, path)?)
                };
                let resource = plan.add(alias, &dest, bytes)?;
                plan.head.stylesheets.push(resource);
            }
            for script in &c.scripts {
                if !staged.insert((alias, script.path.as_str(), "script")) {
                    continue;
                }
                let path = plan.add(alias, &script.path, inputs.library(alias, &script.path)?)?;
                plan.head.scripts.push(Script {
                    path,
                    kind: script.kind,
                });
            }
            for file in &c.assets {
                let resource = plan.add(
                    alias,
                    &file.destination,
                    inputs.library(alias, &file.source)?,
                )?;
                let assets = &mut plan
                    .head
                    .libraries
                    .get_mut(alias)
                    .ok_or_else(|| Error::missing(alias))?
                    .assets;
                assets.insert(file.destination.clone(), resource);
            }
            for model in &c.state_models {
                plan.model(inputs, alias, model)?;
            }
        }
        if (plan.assets.len() + plan.templates.len() + args.sources.len()) as u64 > inputs.maximum {
            return Err(hint(
                Error::limit("component resource population"),
                "max_resources",
            ));
        }
        Ok(plan)
    }
    fn add(&mut self, alias: &str, dest: &str, bytes: Vec<u8>) -> Result<String> {
        let resource = format!("libraries/{alias}/{dest}");
        if self.assets.insert(resource.clone(), bytes).is_some() {
            return Err(Error::invalid(
                "component_asset_collision",
                format!("duplicate library destination {resource}"),
            ));
        }
        self.entries.push(site::Asset {
            resource: resource.clone(),
            destination: format!("assets/{resource}"),
        });
        Ok(resource)
    }
    pub(crate) fn site(
        args: &Args,
        root: &HostRoot,
        config: &mut site::Config,
        limits: &Limits,
        record: bool,
    ) -> Result<Self> {
        args.rendering.pages(config.pages.len(), limits)?;
        let mut styles = Vec::new();
        for a in &config.assets {
            let path = site_cli::enabled::source_path(args, &a.resource)?;
            if sass_path(&path) {
                if !a.destination.ends_with(".css") {
                    return Err(Error::invalid(
                        "scss_destination",
                        "map Sass entries to a .css destination",
                    ));
                }
                styles.push((&a.resource, path));
            }
        }
        if config.library_context.is_some() {
            return Err(Error::invalid(
                "component_context",
                "library_context is generated from the component closure",
            ));
        }
        if args.rendering.libraries.is_empty()
            && config.use_components.is_empty()
            && styles.is_empty()
        {
            return Ok(Self::default());
        }
        let inputs = Inputs::open(args, root, limits, record)?;
        let mut plan = Self::resolve(
            &inputs,
            args,
            config.pages.iter().map(|p| p.template.clone()),
            &config.use_components,
            false,
        )?;
        let active = plan.head.libraries.keys().cloned().collect();
        for (resource, path) in styles {
            plan.assets
                .insert(resource.clone(), inputs.stylesheet(None, &path, &active)?);
        }
        if !plan.head.libraries.is_empty() {
            for entry in &plan.entries {
                if args.sources.contains_key(&entry.resource)
                    || config.assets.iter().any(|a| a.resource == entry.resource)
                {
                    return Err(Error::invalid("component_asset_collision", &entry.resource));
                }
            }
            config.assets.append(&mut plan.entries);
            config.library_context = Some(std::mem::take(&mut plan.head));
            let mut out = regen_core::BoundedBytes::new(
                regen_core::site_accounting::configuration_bytes(limits),
            );
            serde_json::to_writer(&mut out, config)
                .map_err(|e| hint(Error::limit(e.to_string()), "control_bytes"))?;
            plan.config = Some(out.into_bytes());
        }
        plan.bindings = inputs.observations.into_inner().unwrap_or_default();
        Ok(plan)
    }
    #[cfg(feature = "documentation")]
    pub(crate) fn guide(
        args: &Args,
        requested: &[String],
        has_skills: bool,
        limits: &Limits,
        record: bool,
    ) -> Result<Self> {
        let root = HostRoot::authorize(args.root_path())?;
        let inputs = Inputs::open(args, &root, limits, record)?;
        // An export on a different component is not a shell override.
        let mut skill = None;
        if has_skills && let Some(alias) = &args.rendering.shell {
            let library = &inputs.root(alias)?.manifest;
            if let Some(shell) = &library.shell
                && let Some((owner, _)) = shell.page_template.split_once('/')
                && let Some(component) = library.components.get(owner)
                && component.templates.contains_key("skill.html")
            {
                skill = Some(format!("{alias}/skill.html"));
            }
        }
        let mut plan = Self::resolve(&inputs, args, skill.iter().cloned(), requested, false)?;
        plan.skill_template = skill;
        plan.bindings = inputs.observations.into_inner().unwrap_or_default();
        Ok(plan)
    }
    // Guides own an in-memory product closure. Address the library group before
    // adding it to that closure; source downloads keep their Markdown links.
    #[cfg(feature = "documentation")]
    pub(crate) fn derive_guide(
        &mut self,
        minify: site::Minify,
        addresses: site::AssetAddresses,
        limits: &Limits,
    ) -> Result<()> {
        use regen_render::compact::{Language, Outcome};
        let mut group = Vec::new();
        for entry in &self.entries {
            let bytes = self
                .assets
                .get_mut(&entry.resource)
                .ok_or_else(|| Error::missing("guide library resource"))?;
            let processor = match site_cli::enabled::asset_media(&entry.destination) {
                "text/css" if minify.css => Some(Language::Css),
                "text/javascript" if minify.js => Some(Language::Js),
                _ => None,
            };
            if let Some(language) = processor
                && !entry.resource.contains("/notices/")
                && let Outcome::Compacted(candidate) = language.compact(bytes, limits)
                && language.check(bytes, candidate.bytes(), limits).is_ok()
            {
                *bytes = candidate.into_parts().0;
            }
            if addresses == site::AssetAddresses::Content {
                group.push((
                    entry.destination.as_str(),
                    bytes.len() as u64,
                    sha256(bytes),
                ));
            }
        }
        if !group.is_empty() {
            let rows = group
                .iter()
                .map(|(path, length, hash)| (*path, *length, hash.as_str()))
                .collect::<Vec<_>>();
            let digest = site::asset_group_digest(&rows);
            for entry in &mut self.entries {
                entry.destination = site::addressed(&entry.destination, Some(&digest));
            }
        }
        Ok(())
    }
    pub(crate) fn document(args: &Args, limits: &Limits, record: bool) -> Result<Self> {
        if args.rendering.libraries.is_empty() {
            return Ok(Self::default());
        }
        let root = HostRoot::authorize(args.root_path())?;
        let inputs = Inputs::open(args, &root, limits, record)?;
        let mut plan = Self::resolve(&inputs, args, ["document.html".to_owned()], &[], true)?;
        plan.bindings = inputs.observations.into_inner().unwrap_or_default();
        Ok(plan)
    }
}
