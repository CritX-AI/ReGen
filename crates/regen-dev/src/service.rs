// SPDX-License-Identifier: Apache-2.0
//! Managed native documentation sessions. Inventory bindings prove bytes, not format semantics.
use crate::{Response, watch::Cancel};
use regen_build::host::HostRoot;
use regen_core::{Cancellation, Error, Result, sha256};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

#[derive(Clone, Debug)]
pub struct Limits {
    pub sources: usize,
    pub capture_bytes: u64,
    pub files: usize,
    pub bytes: u64,
    pub file_bytes: u64,
    pub control_bytes: u64,
}
impl Limits {
    pub fn documentation() -> Self {
        Self {
            sources: 4096,
            capture_bytes: 64 * 1024 * 1024,
            files: 100_000,
            bytes: 8 * 1024 * 1024 * 1024,
            file_bytes: 64 * 1024 * 1024,
            control_bytes: 16 * 1024 * 1024,
        }
    }
    fn validate(&self) -> Result<()> {
        let cap = Self::documentation();
        if self.sources == 0
            || self.sources > cap.sources
            || self.capture_bytes == 0
            || self.capture_bytes > cap.capture_bytes
            || self.files == 0
            || self.files > cap.files
            || self.bytes == 0
            || self.bytes > cap.bytes
            || self.file_bytes == 0
            || self.file_bytes > cap.file_bytes
            || self.control_bytes == 0
            || self.control_bytes > cap.control_bytes
        {
            return Err(Error::limit("documentation service limits"));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Binding {
    pub root: String,
    pub path: String,
}
#[derive(Clone)]
pub struct Sources {
    pub roots: BTreeMap<String, Arc<HostRoot>>,
    pub bindings: Vec<Binding>,
}
impl std::fmt::Debug for Sources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sources")
            .field("roots", &self.roots.len())
            .field("bindings", &self.bindings.len())
            .finish_non_exhaustive()
    }
}
pub struct Captured {
    pub binding: Binding,
    pub bytes: Arc<[u8]>,
    pub sha256: String,
}
impl std::fmt::Debug for Captured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Captured")
            .field("bytes", &self.bytes.len())
            .finish_non_exhaustive()
    }
}
impl Sources {
    pub fn capture(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<Captured>> {
        limits.validate()?;
        if self.bindings.is_empty()
            || self.bindings.len() > limits.sources
            || self.roots.is_empty()
            || self.roots.len() > 16
        {
            return Err(Error::limit("documentation source inventory"));
        }
        let mut seen = BTreeSet::new();
        let mut left = limits.capture_bytes;
        let mut result = Vec::with_capacity(self.bindings.len());
        for binding in &self.bindings {
            cancelled(cancel)?;
            if !seen.insert(binding) {
                return Err(Error::invalid("service_sources", "duplicate source"));
            }
            let root = self
                .roots
                .get(&binding.root)
                .ok_or_else(|| Error::missing("explicit source root"))?;
            let bytes = root.capture(&binding.path, left)?;
            left = left
                .checked_sub(bytes.len() as u64)
                .ok_or_else(|| Error::limit("captured original bytes"))?;
            result.push(Captured {
                binding: binding.clone(),
                sha256: sha256(&bytes),
                bytes: bytes.into(),
            });
        }
        Ok(result)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub media_type: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    pub files: Vec<File>,
    pub entrypoints: Vec<String>,
}
impl Inventory {
    pub fn verify(
        &self,
        root: &HostRoot,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        limits.validate()?;
        if self.files.is_empty()
            || self.files.len() > limits.files
            || self.entrypoints.is_empty()
            || self.entrypoints.len() > 256
        {
            return Err(Error::limit("complete documentation inventory"));
        }
        let mut metadata = regen_core::BoundedBytes::new(limits.control_bytes);
        serde_json::to_writer(&mut metadata, self)
            .map_err(|_| Error::limit("inventory metadata bytes"))?;
        let mut total = 0u64;
        for file in &self.files {
            validate_path(&file.path)?;
            if file.path.split('/').any(|p| {
                p.eq_ignore_ascii_case("__regen") || p.eq_ignore_ascii_case("editor-session.json")
            }) || !mime(&file.media_type)
                || file.sha256.len() != 64
                || !file
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(Error::invalid(
                    "service_inventory",
                    "private path or invalid byte binding",
                ));
            }
            total = total
                .checked_add(file.bytes)
                .ok_or_else(|| Error::limit("inventory bytes"))?;
            if total > limits.bytes || file.bytes > limits.file_bytes {
                return Err(Error::limit("inventory resource bytes"));
            }
        }
        let mut names = BTreeSet::new();
        for file in &self.files {
            if !names.insert(file.path.to_ascii_lowercase()) {
                return Err(Error::invalid(
                    "service_alias",
                    "case or duplicate route alias",
                ));
            }
        }
        let mut directories = BTreeMap::new();
        for file in &self.files {
            for (index, _) in file.path.match_indices('/') {
                let directory = &file.path[..index];
                let folded = directory.to_ascii_lowercase();
                if names.contains(&folded) {
                    return Err(Error::invalid(
                        "service_alias",
                        "file/directory route collision",
                    ));
                }
                if directories
                    .insert(folded, directory)
                    .is_some_and(|previous| previous != directory)
                {
                    return Err(Error::invalid("service_alias", "directory case alias"));
                }
            }
        }
        let mut entries = BTreeSet::new();
        for entry in &self.entrypoints {
            if !entries.insert(entry)
                || !self
                    .files
                    .iter()
                    .any(|f| &f.path == entry && f.media_type == "text/html")
            {
                return Err(Error::invalid(
                    "service_entry",
                    "explicit HTML entrypoint required",
                ));
            }
        }
        for file in &self.files {
            let observed = root.observe_package(&file.path, file.bytes, cancel)?;
            if observed.len() != file.bytes || observed.sha256() != file.sha256 {
                return Err(Error::invalid("service_drift", "inventory bytes changed"));
            }
        }
        Ok(())
    }
}
fn mime(value: &str) -> bool {
    matches!(
        value,
        "text/html"
            | "text/css"
            | "text/plain"
            | "text/markdown"
            | "text/csv"
            | "text/x-tera"
            | "application/json"
            | "application/jsonl"
            | "application/x-ndjson"
            | "application/yaml"
            | "application/toml"
            | "application/xml"
            | "application/javascript"
            | "text/javascript"
            | "application/pdf"
            | "application/zip"
            | "application/gzip"
            | "application/octet-stream"
            | "image/svg+xml"
            | "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/x-icon"
            | "video/webm"
            | "video/mp4"
            | "text/vtt"
            | "font/woff2"
            | "font/woff"
            | "application/wasm"
    )
}
pub(crate) fn validate_path(path: &str) -> Result<()> {
    if path.is_empty()
        || path.len() > 4096
        || path.split('/').any(|p| {
            p.is_empty()
                || p == "."
                || p == ".."
                || p.ends_with('.')
                || p.len() > 255
                || p.to_ascii_lowercase().starts_with(".env")
                || matches!(
                    p.to_ascii_lowercase().as_str(),
                    ".git"
                        | ".ssh"
                        | ".aws"
                        | ".hg"
                        | ".svn"
                        | "target"
                        | ".regen-dev"
                        | ".netrc"
                        | ".npmrc"
                        | ".pypirc"
                        | ".git-credentials"
                        | "credentials"
                        | "credentials.toml"
                        | "node_modules"
                        | "__pycache__"
                )
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!$&'()+,;=@._~-".contains(&b))
                || matches!(
                    p.split('.')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str(),
                    "con"
                        | "prn"
                        | "aux"
                        | "nul"
                        | "com1"
                        | "com2"
                        | "com3"
                        | "com4"
                        | "com5"
                        | "com6"
                        | "com7"
                        | "com8"
                        | "com9"
                        | "lpt1"
                        | "lpt2"
                        | "lpt3"
                        | "lpt4"
                        | "lpt5"
                        | "lpt6"
                        | "lpt7"
                        | "lpt8"
                        | "lpt9"
                )
        })
    {
        return Err(Error::invalid(
            "service_path",
            "noncanonical or private inventory path",
        ));
    }
    Ok(())
}
fn cancelled(cancel: &dyn Cancellation) -> Result<()> {
    if cancel.is_cancelled() {
        Err(Error::new(
            regen_core::contracts::Disposition::Cancelled,
            "service_cancelled",
            "cancelled",
        ))
    } else {
        Ok(())
    }
}
/// Trusted native adapter: no shell command or renderer substitution. Write only into output.
pub trait Builder {
    fn sources(&mut self) -> Result<Sources>;
    fn build(
        &mut self,
        captured: &[Captured],
        generation: &str,
        output: &Path,
        cancel: &dyn Cancellation,
    ) -> Result<Product>;
}
pub struct Product {
    pub inventory: Inventory,
    pub editor_catalog: Option<Vec<u8>>,
}
impl std::fmt::Debug for Product {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Product")
            .field("has_catalog", &self.editor_catalog.is_some())
            .finish_non_exhaustive()
    }
}
struct Publication<'a> {
    root: &'a Path,
    directory: PathBuf,
    catalog: Option<Vec<u8>>,
    accepted: Vec<(Binding, String)>,
}
struct Generation {
    id: String,
    directory: Option<PathBuf>,
    host: HostRoot,
    files: BTreeMap<String, Served>,
    entrypoints: Vec<String>,
}
struct Served {
    bytes: u64,
    sha256: String,
    media_type: String,
}
#[derive(Clone, Serialize)]
pub struct Status {
    pub format: &'static str,
    pub session_id: String,
    pub kind: &'static str,
    pub generation: Option<String>,
    pub last_good: Option<String>,
    pub attempt: u64,
    pub latest_attempt: &'static str,
    pub diagnostic: &'static str,
    pub last_installed: Option<Current>,
}
impl std::fmt::Debug for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Status")
            .field("kind", &self.kind)
            .field("attempt", &self.attempt)
            .field("latest_attempt", &self.latest_attempt)
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Current {
    pub build_id: String,
    pub entry: String,
    pub inventory_sha256: String,
}
struct State {
    status: Status,
    generation: Option<Generation>,
    previous: Option<Generation>,
    roots: Option<BTreeMap<String, Arc<HostRoot>>>,
    accepted: Option<Vec<(Binding, String)>>,
}
#[derive(Clone)]
pub struct Session {
    state: Arc<RwLock<State>>,
    limits: Limits,
    on_failure: Option<fn(&Error)>,
}
impl std::fmt::Debug for Session {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Session")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}
#[derive(Serialize)]
pub struct Ready {
    pub format: &'static str,
    pub session_id: String,
    pub kind: &'static str,
    pub url: String,
    pub status_url: String,
    pub entrypoints: Vec<String>,
    pub editor_session: Option<PathBuf>,
}
impl std::fmt::Debug for Ready {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ready")
            .field("kind", &self.kind)
            .field("entrypoints", &self.entrypoints.len())
            .finish_non_exhaustive()
    }
}
impl Session {
    fn new(id: &str, kind: &'static str, limits: Limits) -> Result<Self> {
        limits.validate()?;
        if !crate::view_id(id) || id.len() > 80 {
            return Err(Error::invalid(
                "service_identity",
                "canonical bounded session identity required",
            ));
        }
        Ok(Self {
            on_failure: None,
            state: Arc::new(RwLock::new(State {
                status: Status {
                    format: "regen.service-status/1",
                    session_id: id.into(),
                    kind,
                    generation: None,
                    last_good: None,
                    attempt: 0,
                    latest_attempt: "idle",
                    diagnostic: "not_built",
                    last_installed: None,
                },
                generation: None,
                roots: None,
                accepted: None,
                previous: None,
            })),
            limits,
        })
    }
    pub fn inspection(
        id: &str,
        root: &Path,
        inventory: Inventory,
        limits: Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let session = Self::new(id, "inspection", limits)?;
        let host = HostRoot::authorize(root)?;
        inventory.verify(&host, &session.limits, cancel)?;
        session.publish(id, host, inventory, None)?;
        Ok(session)
    }
    pub fn development(id: &str, limits: Limits) -> Result<Self> {
        Self::new(id, "development", limits)
    }
    /// Send private build details to the host without exposing them in public status.
    #[must_use]
    pub fn with_diagnostics(mut self, on_failure: fn(&Error)) -> Self {
        self.on_failure = Some(on_failure);
        self
    }
    fn read(&self) -> Result<std::sync::RwLockReadGuard<'_, State>> {
        self.state
            .read()
            .map_err(|error| Error::invalid("service_lock", error.to_string()))
    }
    fn write(&self) -> Result<std::sync::RwLockWriteGuard<'_, State>> {
        self.state
            .write()
            .map_err(|error| Error::invalid("service_lock", error.to_string()))
    }
    pub fn status(&self) -> Result<Status> {
        Ok(self.read()?.status.clone())
    }
    fn attempt(&self, value: &'static str, increment: bool) -> Result<()> {
        let mut state = self.write()?;
        if increment {
            state.status.attempt = state
                .status
                .attempt
                .checked_add(1)
                .ok_or_else(|| Error::limit("attempt sequence"))?;
        }
        state.status.latest_attempt = value;
        state.status.diagnostic = value;
        Ok(())
    }
    fn diagnostic(&self, error: &Error) -> Result<()> {
        if let Some(report) = self.on_failure {
            report(error);
        }
        let value = error.code;
        let mut state = self.write()?;
        state.status.diagnostic = if value.len() <= 100 && crate::view_id(value) {
            value
        } else {
            "native_build_failed"
        };
        Ok(())
    }
    fn publish(
        &self,
        id: &str,
        host: HostRoot,
        inventory: Inventory,
        publication: Option<Publication<'_>>,
    ) -> Result<()> {
        let mut bytes = regen_core::BoundedBytes::new(self.limits.control_bytes);
        serde_json::to_writer(&mut bytes, &inventory)
            .map_err(|_| Error::limit("service inventory metadata"))?;
        let first = inventory
            .entrypoints
            .first()
            .ok_or_else(|| Error::missing("service entrypoint"))?;
        let entry = if publication.is_some() {
            format!("/g/{id}/{first}")
        } else {
            format!("/{first}")
        };
        let current = Current {
            build_id: id.into(),
            entry,
            inventory_sha256: sha256(&bytes.into_bytes()),
        };
        let files = inventory
            .files
            .into_iter()
            .map(|file| {
                (
                    file.path,
                    Served {
                        bytes: file.bytes,
                        sha256: file.sha256,
                        media_type: file.media_type,
                    },
                )
            })
            .collect();
        // Both inventories change under the same lock as the advertised identity.
        // A reader finishes its exact file capture before the directory can retire.
        let mut state = self.write()?;
        let directory = if let Some(publication) = publication {
            // Complete the private catalog change before any HTTP reader can
            // observe the new generation, including when a catalog is withdrawn.
            let result = match publication.catalog {
                Some(bytes) => write_catalog(publication.root, state.status.attempt, &bytes),
                None => withdraw_catalog(publication.root),
            };
            if let Err(error) = result {
                state.status.latest_attempt = "uncertain";
                state.status.diagnostic = "service_publication";
                return Err(error);
            }
            state.accepted = Some(publication.accepted);
            Some(publication.directory)
        } else {
            None
        };
        state.status.generation = Some(id.into());
        state.status.last_good = Some(id.into());
        state.status.latest_attempt = "installed";
        state.status.diagnostic = "complete_inventory";
        state.status.last_installed = Some(current);
        let retired = state.previous.take();
        state.previous = state.generation.replace(Generation {
            id: id.into(),
            directory,
            host,
            files,
            entrypoints: inventory.entrypoints,
        });
        drop(state);
        if let Some(directory) = retired.and_then(|generation| generation.directory)
            && let Err(error) = retire(&directory)
        {
            self.attempt("uncertain", false)?;
            return Err(error);
        }
        Ok(())
    }
    fn capture(
        &self,
        builder: &mut dyn Builder,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<Captured>> {
        let sources = builder.sources()?;
        {
            let mut state = self.write()?;
            if let Some(roots) = &state.roots {
                if roots.len() != sources.roots.len()
                    || roots.iter().any(|(id, root)| {
                        sources
                            .roots
                            .get(id)
                            .is_none_or(|other| !Arc::ptr_eq(root, other))
                    })
                {
                    return Err(Error::invalid(
                        "service_roots",
                        "frozen source roots changed; explicit reattachment required",
                    ));
                }
            } else {
                state.roots = Some(sources.roots.clone());
            }
        }
        sources.capture(&self.limits, cancel)
    }
    pub fn ready(
        &self,
        address: std::net::SocketAddr,
        editor_session: Option<PathBuf>,
    ) -> Result<Ready> {
        let state = self.read()?;
        let generation = state
            .generation
            .as_ref()
            .ok_or_else(|| Error::missing("successful initial generation"))?;
        let base = format!("http://{address}");
        let prefix = if state.status.kind == "inspection" {
            String::new()
        } else {
            format!("/g/{}", generation.id)
        };
        let entrypoints = generation
            .entrypoints
            .iter()
            .map(|p| format!("{base}{prefix}/{p}"))
            .collect::<Vec<_>>();
        Ok(Ready {
            format: "regen.service-ready/1",
            session_id: state.status.session_id.clone(),
            kind: state.status.kind,
            url: if state.status.kind == "development" {
                format!("{base}/")
            } else {
                entrypoints[0].clone()
            },
            status_url: format!("{base}{}", crate::STATUS_PATH),
            entrypoints,
            editor_session,
        })
    }
    pub fn respond(&self, method: &str, path: &str) -> Result<Response> {
        // Only a live shell URL has a session prefix outside the page bound.
        const MAX_LIVE_PATH: usize = "/__regen/preview/".len() + 80 + 1 + 4096;
        if !matches!(method, "GET" | "HEAD") {
            return Ok(Response::error(405, "Method not allowed"));
        }
        if path.len() > MAX_LIVE_PATH || path.contains(['?', '#', '%', '\\']) {
            return Ok(Response::error(400, "Invalid path"));
        }
        let state = self.read()?;
        #[cfg(feature = "http")]
        if state.status.kind == "development" {
            let shell = path
                .strip_prefix("/__regen/preview/")
                .and_then(|route| route.split_once('/'))
                .is_some_and(|(session, page)| {
                    session == state.status.session_id
                        && page.len() <= 4096
                        && (page.is_empty()
                            || validate_path(page.strip_suffix('/').unwrap_or(page)).is_ok())
                });
            if let Some(mut response) = crate::preview::response(if shell { "/" } else { path }) {
                if method == "HEAD" {
                    response.body = Arc::from([]);
                }
                return Ok(response);
            }
        }
        if path.len() > 4097 {
            return Ok(Response::error(400, "Invalid path"));
        }
        if path == crate::STATUS_PATH {
            let bytes = crate::encode(&state.status)?;
            let mut response = Response::bytes("application/json", bytes.into());
            if method == "HEAD" {
                response.body = Arc::from([]);
            }
            return Ok(response);
        }
        let Some(current) = &state.generation else {
            return Ok(Response::error(503, "No installed generation"));
        };
        let route = if state.status.kind == "inspection" {
            path.strip_prefix('/').map(|page| (current, page))
        } else {
            path.strip_prefix("/g/")
                .and_then(|route| route.split_once('/'))
                .and_then(|(id, page)| {
                    std::iter::once(current)
                        .chain(state.previous.as_ref())
                        .find(|generation| generation.id == id)
                        .map(|generation| (generation, page))
                })
        };
        let Some((generation, page)) = route else {
            return Ok(Response::error(404, "Not found"));
        };
        let index;
        let path = if page.is_empty() || page.ends_with('/') {
            index = format!("{page}index.html");
            index.as_str()
        } else {
            page
        };
        let Some(file) = generation.files.get(path) else {
            return Ok(Response::error(404, "Not found"));
        };
        // File-backed inventory: no API-tree preload. Exact readback fails closed on drift.
        if method == "HEAD" {
            let observed =
                generation
                    .host
                    .observe_package(path, file.bytes, &regen_core::NeverCancel)?;
            if observed.len() != file.bytes || observed.sha256() != file.sha256 {
                return Err(Error::invalid("service_drift", "served inventory changed"));
            }
            return Ok(Response {
                status: 200,
                media_type: file.media_type.clone(),
                length: file.bytes,
                sha256: file.sha256.clone(),
                body: Arc::from([]),
                file: None,
            });
        }
        let body = generation.host.capture(path, file.bytes)?;
        if body.len() as u64 != file.bytes || sha256(&body) != file.sha256 {
            return Err(Error::invalid("service_drift", "served inventory changed"));
        }
        Ok(Response {
            status: 200,
            media_type: file.media_type.clone(),
            length: file.bytes,
            sha256: file.sha256.clone(),
            body: body.into(),
            file: None,
        })
    }
    fn previous_attempt(&self) -> Result<&'static str> {
        match self.read()?.status.latest_attempt {
            "uncertain" => Err(Error::invalid(
                "service_uncertain",
                "explicit recovery required",
            )),
            value => Ok(value),
        }
    }
    /// One native attempt. Frozen roots are selected by the builder at launch;
    /// the service compares complete original captures before publication.
    pub fn rebuild(
        &self,
        builder: &mut dyn Builder,
        root: &Path,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        self.previous_attempt()?;
        let captured = self.capture(builder, cancel);
        self.build_captured(builder, root, cancel, captured)
    }
    fn build_captured(
        &self,
        builder: &mut dyn Builder,
        root: &Path,
        cancel: &dyn Cancellation,
        captured: Result<Vec<Captured>>,
    ) -> Result<bool> {
        self.attempt("started", true)?;
        let status = self.status()?;
        let attempt = status.attempt;
        let id = format!("{}-{attempt}", status.session_id);
        let output = root.join("generations").join(&id);
        let sources = match captured {
            Ok(s) => s,
            Err(error) => {
                self.attempt("failed", false)?;
                self.diagnostic(&error)?;
                return Ok(false);
            }
        };
        std::fs::create_dir(&output)
            .map_err(|e| Error::invalid("service_output", e.to_string()))?;
        let product = match builder.build(&sources, &id, &output, cancel) {
            Ok(p) => p,
            Err(error) => {
                let uncertain = error.code == "docs_installation"
                    || error.code == "service_publication"
                    || error.code == "service_uncertain";
                self.attempt(
                    if uncertain {
                        "uncertain"
                    } else if cancel.is_cancelled() {
                        "cancelled"
                    } else {
                        "failed"
                    },
                    false,
                )?;
                self.diagnostic(&error)?;
                if uncertain {
                    return Err(Error::invalid(
                        "service_uncertain",
                        "native installation/publication is uncertain; inspect private stderr and retained generation before explicit recovery",
                    ));
                }
                retire(&output)?;
                return Ok(false);
            }
        };
        if let Err(error) = cancelled(cancel) {
            self.attempt("cancelled", false)?;
            retire(&output)?;
            return Err(error);
        }
        let host = HostRoot::authorize(&output)?;
        if let Err(error) = product.inventory.verify(&host, &self.limits, cancel) {
            self.attempt("failed", false)?;
            self.diagnostic(&error)?;
            retire(&output)?;
            return Ok(false);
        }
        let Ok(after) = self.capture(builder, cancel) else {
            self.attempt("obsolete", false)?;
            retire(&output)?;
            return Ok(false);
        };
        if sources.len() != after.len()
            || sources
                .iter()
                .zip(&after)
                .any(|(a, b)| a.binding != b.binding || a.sha256 != b.sha256)
        {
            self.attempt("obsolete", false)?;
            retire(&output)?;
            return Ok(false);
        }
        if let Err(error) = cancelled(cancel) {
            self.attempt("cancelled", false)?;
            retire(&output)?;
            return Err(error);
        }
        if product
            .editor_catalog
            .as_ref()
            .is_some_and(|bytes| bytes.len() as u64 > self.limits.control_bytes)
        {
            self.attempt("failed", false)?;
            retire(&output)?;
            return Err(Error::limit("private editor catalog"));
        }
        let publication = Publication {
            root,
            directory: output,
            catalog: product.editor_catalog,
            accepted: sources.into_iter().map(|s| (s.binding, s.sha256)).collect(),
        };
        self.publish(&id, host, product.inventory, Some(publication))?;
        Ok(true)
    }
    fn watch_step(
        &self,
        builder: &mut dyn Builder,
        root: &Path,
        observed: &mut Option<Vec<(Binding, String)>>,
        cancel: &Cancel,
    ) -> Result<()> {
        let latest = self.previous_attempt()?;
        let captured = self.capture(builder, cancel);
        if cancel.is_cancelled() {
            return Ok(());
        }
        // Build the very capture that triggered the change. A second discovery
        // here could fail on a transient save and suppress the original edit.
        let unchanged = match (&captured, observed.as_ref()) {
            (Ok(files), Some(previous)) => files
                .iter()
                .map(|s| (&s.binding, &s.sha256))
                .eq(previous.iter().map(|(binding, digest)| (binding, digest))),
            (Err(_), None) => true,
            _ => false,
        };
        if !unchanged || latest == "obsolete" {
            *observed = captured.as_ref().ok().map(|files| {
                files
                    .iter()
                    .map(|s| (s.binding.clone(), s.sha256.clone()))
                    .collect()
            });
            self.build_captured(builder, root, cancel, captured)?;
        }
        Ok(())
    }
    pub fn watch(
        &self,
        builder: &mut dyn Builder,
        root: &Path,
        interval: Duration,
        cancel: &Cancel,
    ) -> Result<()> {
        if interval < Duration::from_millis(25) || interval > Duration::from_secs(60) {
            return Err(Error::invalid(
                "service_interval",
                "bounded interval required",
            ));
        }
        let mut observed = self.read()?.accepted.clone();
        while !cancel.is_cancelled() {
            std::thread::sleep(interval);
            if cancel.is_cancelled() {
                break;
            }
            self.watch_step(builder, root, &mut observed, cancel)?;
        }
        Ok(())
    }
}
#[cfg(feature = "http")]
impl crate::http::Responder for Session {
    fn respond(&self, method: &str, path: &str) -> Result<Response> {
        Session::respond(self, method, path)
    }
    fn document(&self, path: &str) -> Result<(Response, Option<String>)> {
        let response = self.respond("GET", path)?;
        let Some((id, page)) = path.strip_prefix("/g/").and_then(|p| p.split_once('/')) else {
            return Ok((response, None));
        };
        let state = self.read()?;
        let status = &state.status;
        if status.kind != "development" || status.generation.as_deref() == Some(id) {
            return Ok((response, None));
        }
        // Only a successful, digest-checked read from the retained inventory
        // qualifies. The relative Location preserves the browser's fragment.
        if response.status == 200 && response.media_type == "text/html" {
            let location = format!("/__regen/preview/{}/{page}", status.session_id);
            return Ok((
                Response::error(307, "Open the live preview"),
                Some(location),
            ));
        }
        if response.status == 404
            && id
                .strip_prefix(&status.session_id)
                .and_then(|s| s.strip_prefix('-'))
                .and_then(|s| s.parse::<u64>().ok())
                .is_some_and(|n| n > 0 && n < status.attempt)
        {
            // No archive of retired path bindings: never guess a replacement.
            let mut expired = Response::bytes(
                "text/html; charset=utf-8",
                Arc::from(
                    b"<!doctype html><html lang=\"en\"><title>Preview page unavailable</title>\
                    <p>This snapshot or page is unavailable. <a href=\"/\">Open the live preview</a>.</p></html>"
                        .as_slice(),
                ),
            );
            expired.status = 404;
            return Ok((expired, None));
        }
        Ok((response, None))
    }
}

fn retire(path: &Path) -> Result<()> {
    // Only fresh service-owned private generations enter this function. The
    // recursive remover does not follow symlinks inside an owned generation.
    if !std::fs::symlink_metadata(path)
        .map_err(|e| Error::invalid("service_retire", e.to_string()))?
        .file_type()
        .is_dir()
    {
        return Err(Error::invalid(
            "service_retire",
            "owned generation directory changed",
        ));
    }
    std::fs::remove_dir_all(path).map_err(|e| Error::invalid("service_retire", e.to_string()))
}
fn withdraw_catalog(root: &Path) -> Result<()> {
    match std::fs::remove_file(root.join("editor-session.json")) {
        Ok(()) => regen_core::host_fs::sync_directory(root)
            .map_err(|e| Error::invalid("service_publication", e.to_string())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Error::invalid("service_publication", error.to_string())),
    }
}
fn write_catalog(root: &Path, attempt: u64, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let pending = root.join(format!("editor-session-{attempt}.pending"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let write = || -> std::io::Result<()> {
        let mut file = options.open(&pending)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&pending, root.join("editor-session.json"))?;
        regen_core::host_fs::sync_directory(root)
    };
    write().map_err(|e| Error::invalid("service_publication", e.to_string()))
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
