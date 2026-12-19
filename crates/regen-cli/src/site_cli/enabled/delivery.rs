// SPDX-License-Identifier: Apache-2.0
//! Publish only the delivery tree. Prepare the detached record before changing either current name.
use super::*;
use regen_core::evidence::{self, Binding, Member};
use std::{fs, path::PathBuf};
#[cfg(test)]
mod interleaving;

pub(crate) fn private_path(path: &str) -> bool {
    path.split('/')
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case(".regen"))
}
fn failed(e: io::Error) -> Error {
    Error::new(
        Disposition::ProtocolError,
        "site_companion_io",
        format!("private site record: {e}"),
    )
}
fn plain(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 == 0
    }
    #[cfg(not(windows))]
    {
        !m.file_type().is_symlink()
    }
}
fn directory(root: &Path, output: &str, create: bool) -> Result<Option<PathBuf>> {
    private_directory(root, output, &[".regen", "runs"], create)
}
fn private_directory(
    root: &Path,
    output: &str,
    prefix: &[&str],
    create: bool,
) -> Result<Option<PathBuf>> {
    if !regen_core::portable_path(output) {
        return Err(Error::invalid(
            "site_output",
            "choose a portable relative output path",
        ));
    }
    let mut path = root.to_path_buf();
    for component in prefix.iter().copied().chain(output.split('/')) {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Ok(m) => {
                if !m.is_dir() || !plain(&m) {
                    return Err(Error::invalid(
                        "site_companion_path",
                        format!("{} is not a real directory", path.display()),
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound && !create => return Ok(None),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut builder = fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                match builder.create(&path) {
                    Ok(()) => (),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        let metadata = fs::symlink_metadata(&path).map_err(failed)?;
                        if !metadata.is_dir() || !plain(&metadata) {
                            return Err(failed(error));
                        }
                    }
                    Err(error) => return Err(failed(error)),
                }
                if let Some(parent) = path.parent() {
                    regen_core::host_fs::sync_directory(parent).map_err(failed)?;
                }
            }
            Err(e) => return Err(failed(e)),
        }
    }
    Ok(Some(path))
}
const OP: &str = "regen.site";
/// Per-output installer lock, independent of whether the output has a record.
const LOCK: &str = "regen-run.lock";
/// A regular file (not a link or reparse point) at `path`, or nothing there.
fn plain_file(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(failed(e)),
        Ok(m) if m.is_file() && plain(&m) => Ok(true),
        Ok(_) => Err(Error::invalid(
            "site_companion_conflict",
            format!(
                "{} is not a regular file; keep it outside the private record directory",
                path.display()
            ),
        )),
    }
}
/// One build's hold on the private run directory of its output, from staging
/// its record to publishing it. The host's installation custody covers the
/// installation of the site only; this lock keeps a second build of the same
/// output from withdrawing, staging or publishing a record in between.
pub(crate) struct Transaction {
    dir: PathBuf,
    run: String,
}
impl Transaction {
    fn open(dir: &Path) -> Result<fs::File> {
        let path = dir.join(LOCK);
        if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file() || !plain(&m)) {
            return Err(Error::invalid(
                "site_companion_conflict",
                format!("{} is not a regular file", path.display()),
            ));
        }
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(failed)
    }
    fn held(dir: PathBuf) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        Self {
            dir,
            run: format!("{}-{nanos}", std::process::id()),
        }
    }
    /// Take the lock, or refuse while another build of this output holds it.
    fn begin(root: &Path, output: &str, recording: bool) -> Result<(fs::File, Option<Self>)> {
        let dir = private_directory(root, output, &[".regen", "cache", "site"], true)?
            .ok_or_else(|| Error::missing("output lock directory"))?;
        let file = Self::open(&dir)?;
        match file.try_lock() {
            Ok(()) => Ok((file, directory(root, output, recording)?.map(Self::held))),
            Err(fs::TryLockError::WouldBlock) => Err(Error::new(
                Disposition::ProtocolError,
                "site_build_running",
                format!(
                    "another build is installing {output} ({}); wait for it to finish, then build again",
                    dir.join(LOCK).display()
                ),
            )),
            Err(fs::TryLockError::Error(e)) => Err(failed(e)),
        }
    }
    fn staged_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("next-{}-{name}", self.run))
    }
    /// A staged record name unique to this run.
    pub(crate) fn staged(&self, name: &str) -> Result<PathBuf> {
        let path = self.staged_path(name);
        if plain_file(&path)? {
            return Err(Error::invalid(
                "site_companion_conflict",
                format!("{} already exists", path.display()),
            ));
        }
        Ok(path)
    }
    /// Move the editor's inspection copy and the current record aside, without
    /// reading either: a withdrawn record is never current beside new pages.
    /// A crash can leave no current record, never the previous record beside
    /// new pages. The editor verifies an inspection copy when it opens one.
    pub(super) fn withdraw(&self) -> Result<()> {
        let cache = self.dir.join("inspection");
        match fs::symlink_metadata(&cache) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(failed(e)),
            Ok(m) if m.is_dir() && plain(&m) => {
                fs::rename(
                    &cache,
                    self.dir.join(format!("withdrawn-inspection-{}", self.run)),
                )
                .map_err(failed)?;
            }
            Ok(_) => {
                return Err(Error::invalid(
                    "editor_session",
                    "inspection cache is not a real directory",
                ));
            }
        }
        for name in format_cli::COMPANION_FILES {
            let current = self.dir.join(name);
            let previous = self.dir.join(format!("previous-{name}"));
            if plain_file(&current)? {
                if plain_file(&previous)? {
                    fs::remove_file(&previous).map_err(failed)?;
                }
                fs::rename(current, previous).map_err(failed)?;
            }
        }
        regen_core::host_fs::sync_directory(&self.dir).map_err(failed)
    }
    /// Make the staged record current. Withdrawn inspections may contain
    /// caller-owned files, so leave the whole directory intact.
    pub(super) fn publish(&self, name: Option<&str>) -> Result<()> {
        if let Some(name) = name {
            fs::rename(self.staged_path(name), self.dir.join(name)).map_err(failed)?;
        }
        self.clear()
    }
    /// Discard this run's staged record `name`.
    pub(super) fn discard(&self, name: &str) -> Result<()> {
        let path = self.staged_path(name);
        if plain_file(&path)? {
            fs::remove_file(path).map_err(failed)?;
        }
        self.clear()
    }
    fn clear(&self) -> Result<()> {
        for entry in fs::read_dir(&self.dir).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            let Some(file) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let path = entry.path();
            let companion = format_cli::COMPANION_FILES.iter().any(|name| {
                file == format!("previous-{name}")
                    || (file.starts_with("next-") && file.ends_with(&format!("-{name}")))
            });
            if companion && plain_file(&path)? {
                fs::remove_file(path).map_err(failed)?;
            }
        }
        regen_core::host_fs::sync_directory(&self.dir).map_err(failed)
    }
}
/// Whether every product a record binds is installed under `output` with
/// exactly its length and digest.
fn installed(root: &HostRoot, output: &str, products: &[(&str, u64, &str)]) -> bool {
    products.iter().all(|(path, bytes, sha256)| {
        root.observe_package(&format!("{output}/{path}"), *bytes, &NeverCancel)
            .is_ok_and(|observed| observed.len() == *bytes && observed.sha256() == *sha256)
    })
}

/// Publish the staged record after a completed installation, or withdraw a
/// record published meanwhile by another build. A record becomes current only
/// while the installed site still has exactly the products it binds.
fn finish_record(
    reply: &mut Value,
    code: u8,
    held: Option<&Transaction>,
    name: Option<&str>,
    matches: impl FnOnce() -> bool,
) -> u8 {
    let Some(tx) = held else {
        return code;
    };
    if code != 0 {
        return code;
    }
    let (published, message) = match name {
        Some(name) if !matches() => (
            tx.discard(name),
            Some(
                "Site installation completed, but another build changed the output before this build's record became current; the record was not kept. Build again to record this generation.",
            ),
        ),
        _ => (tx.publish(name), None),
    };
    let message = match (published, message) {
        (Err(error), _) => format!(
            "Site installation completed but private record publication did not: {}. Inspect the installed generation and private record before rebuilding.",
            error.diagnostic()
        ),
        (Ok(()), Some(message)) => message.to_owned(),
        (Ok(()), None) => return code,
    };
    kept_cli::put(reply, "message", json!(message));
    if let Some(evidence) = reply.get_mut("evidence") {
        kept_cli::put(evidence, "state", json!("publication_failed"));
    }
    8
}

#[cfg(feature = "documentation")]
pub(crate) mod guide;
#[cfg(feature = "evidence-zip")]
pub(crate) mod inspection;

struct Build<'a> {
    components: &'a components::Plan,
    args: &'a Args,
    config: &'a Config,
    sources: &'a [Captured<'a>],
    /// Assets and exact files the host copied: bound by the bytes it staged.
    copies: &'a [regen_core::CopyBinding],
    copy_inputs: &'a [regen_core::CopyBinding],
    sitemap: &'a site::InventoryEntry,
    processing: &'a site::processing::Processing,
    config_bytes: &'a [u8],
    project: Option<&'a project_cli::ProjectBinding>,
    products: BTreeMap<&'a str, &'a build::AcceptedArtifact>,
    members: BTreeMap<&'a str, &'a build::AcceptedArtifact>,
    evaluation: &'a build::Evaluation,
    package: &'a str,
    request: &'a str,
    limits: &'a Limits,
}
impl Build<'_> {
    fn stage_record(
        &self,
        tx: &Transaction,
        level: evidence::Level,
        recording: evidence::Recording,
        token: &evidence::Inputs,
    ) -> Result<&'static str> {
        let artifacts = |role: &str, key: &str, a: &ArtifactStorage| {
            Binding::new(
                token,
                role.into(),
                key.into(),
                Some(a.len()),
                a.digest().to_owned(),
            )
        };
        let mut inputs: Vec<_> = self
            .sources
            .iter()
            .filter(|b| !self.components.templates.contains_key(&b.name))
            .map(|b| artifacts("resource", &b.name, &b.artifact))
            .collect();
        for (key, (length, hash)) in &self.components.bindings {
            inputs.push(Binding::new(
                token,
                "resource".into(),
                key.clone(),
                Some(*length),
                hash.clone(),
            ));
        }
        for copy in self.copy_inputs {
            inputs.push(Binding::new(
                token,
                "resource".into(),
                copy.resource.clone(),
                Some(copy.length),
                copy.sha256.clone(),
            ));
        }
        inputs.push(Binding::new(
            token,
            "configuration".into(),
            self.args.get("--config")?.into(),
            Some(self.config_bytes.len() as u64),
            sha256(self.config_bytes),
        ));
        if let Some(p) = self.project {
            inputs.push(Binding::new(
                token,
                "project".into(),
                p.path.clone(),
                Some(p.bytes as u64),
                p.sha256.clone(),
            ));
        }
        let sort = |rows: &mut Vec<Binding>| {
            rows.sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)))
        };
        sort(&mut inputs);
        // A resource copied both as an asset and as an exact file is one input.
        inputs.dedup_by(|a, b| a.role == b.role && a.key == b.key && a.sha256 == b.sha256);
        let mut outputs: Vec<_> = self
            .products
            .iter()
            .map(|(&path, a)| artifacts("product", path, &a.metadata))
            .chain(std::iter::once(artifacts(
                "product",
                &self.sitemap.destination,
                &self.sitemap.artifact,
            )))
            .chain(self.copies.iter().map(|copy| {
                // A copy is bound by the bytes the host staged; the site
                // report names generated products only.
                Binding::new(
                    token,
                    "copy".into(),
                    copy.destination.clone(),
                    Some(copy.length),
                    copy.sha256.clone(),
                )
            }))
            .collect();
        sort(&mut outputs);
        let producer = evidence::Producer {
            version: env!("CARGO_PKG_VERSION").into(),
            sha256: self.package.into(),
        };
        let record = evidence::Record::new(token, &producer, OP, &inputs, &outputs);
        let name = match recording {
            evidence::Recording::Summary(_) => "regen-summary.json",
            evidence::Recording::Complete(_) => "regen-evidence.zip",
        };
        let path = tx.staged(name)?;
        match recording {
            evidence::Recording::Summary(summary) => {
                summary.write(&path, record, &evidence::Counts::unmeasured(token))?
            }
            evidence::Recording::Complete(writer) => {
                let mut bindings: Vec<_> = inputs
                    .iter()
                    .chain(&outputs)
                    .map(|b| {
                        Binding::new(
                            token,
                            b.role.clone(),
                            b.key.clone(),
                            b.bytes,
                            b.sha256.clone(),
                        )
                    })
                    .collect();
                let mut bodies = BTreeMap::new();
                for (&path, member) in &self.members {
                    let role = if path.ends_with("regen-site.json") {
                        "site-report"
                    } else if path.ends_with("offline-packet.json") {
                        "offline-packet"
                    } else {
                        "page-report"
                    };
                    bindings.push(artifacts(role, path, &member.metadata));
                    bodies.insert(
                        path,
                        (
                            role,
                            member.read_bytes(self.limits.stream_bytes, &NeverCancel)?,
                        ),
                    );
                }
                let processing_path = "site-processing.json";
                let mut processing_bytes =
                    BoundedBytes::new(self.limits.report_bytes.min(self.limits.memory_bytes / 8));
                #[derive(serde::Serialize)]
                struct Companion<'a> {
                    format: &'static str,
                    package_sha256: &'a str,
                    products: &'a [site::processing::Record],
                    #[serde(skip_serializing_if = "<[_]>::is_empty")]
                    derived_images: &'a [site::processing::DerivedImage],
                }
                serde_json::to_writer(
                    &mut processing_bytes,
                    &Companion {
                        format: site::processing::FORMAT,
                        package_sha256: self.package,
                        products: &self.processing.records,
                        derived_images: &self.processing.derived_images,
                    },
                )
                .map_err(|e| Error::limit(format!("site processing record: {e}")))?;
                let processing_bytes = processing_bytes.into_bytes();
                build::validate_report_schema(
                    site::processing::SCHEMA,
                    &processing_bytes,
                    self.limits,
                )?;
                bindings.push(Binding::new(
                    token,
                    "site-processing".into(),
                    processing_path.into(),
                    Some(processing_bytes.len() as u64),
                    sha256(&processing_bytes),
                ));
                bodies.insert(
                    processing_path,
                    ("site-processing", Cow::Owned(processing_bytes)),
                );
                let receipt = parse_json(&self.evaluation.report_json()?)?;
                let validation = receipt
                    .pointer("/nodes/0/format_validity")
                    .and_then(Value::as_str);
                if validation != Some("actual_inputs_and_outputs_checked_by_registered_parser") {
                    return Err(Error::invalid(
                        "site_record",
                        "missing final output validator result",
                    ));
                }
                let observation = serde_json::to_vec(&json!({"format":"regen.site-validation/1","outcome":"passed","checked_routes":self.config.pages.len(),"nodes":receipt.get("nodes"),"products":outputs})).map_err(|e| Error::invalid("site_record",e.to_string()))?;
                let observation_path = "native-observation.json";
                bodies.insert(
                    observation_path,
                    ("native-observation", Cow::Borrowed(observation.as_slice())),
                );
                bindings.push(Binding::new(
                    token,
                    "native-observation".into(),
                    observation_path.into(),
                    Some(observation.len() as u64),
                    sha256(&observation),
                ));
                bindings.push(Binding::new(
                    token,
                    "implementation".into(),
                    "regen-site".into(),
                    None,
                    producer.sha256.clone(),
                ));
                sort(&mut bindings);
                let mut members: Vec<_> = bodies
                    .iter()
                    .map(|(&path, (role, bytes))| Member {
                        path,
                        role,
                        stage: "main",
                        bytes: Some(bytes.len() as u64),
                    })
                    .collect();
                members.insert(
                    members.partition_point(|m| m.path < "run.json"),
                    Member {
                        path: "run.json",
                        role: "run",
                        stage: "main",
                        bytes: None,
                    },
                );
                let options = if self.project.is_some() {
                    vec![
                        ["command".into(), "\"run\"".into()],
                        ["kind".into(), "\"site\"".into()],
                    ]
                } else {
                    vec![["command".into(), "\"site\"".into()]]
                };
                let check = evidence::Check {
                    checker: ["implementation".into(), "regen-site".into()],
                    id: "site-validation".into(),
                    observation: Some(evidence::Observation {
                        path: observation_path.into(),
                        pointer: "/outcome".into(),
                    }),
                    outcome: "passed".into(),
                    stage: "main".into(),
                };
                let named = site::SiteCapacity::of(self.limits);
                let site_cap = match named {
                    Some(capacity) => capacity,
                    None => self
                        .args
                        .values
                        .get("--capacity")
                        .map_or(Ok(site::SiteCapacity::SITE), |n| {
                            site::SiteCapacity::from_name(n)
                        })?,
                };
                let selection = evidence::Selection {
                    capacity: site_cap.name().into(),
                    checks: vec![[check.stage.clone(), check.id.clone()]],
                    evidence: "complete".into(),
                    origin: level.origin.as_str().into(),
                    parameters: evidence::Parameters {
                        destination: Some(self.args.get("--output")?.into()),
                        request_id: Some(self.request.into()),
                        options: Some(options),
                        ..Default::default()
                    },
                    site_capacity: named.map(|c| c.id().into()),
                };
                let run = evidence::Run::new(token, OP.into(), selection, bindings, vec![check]);
                writer.write(&path, record, &run, &members, |m| {
                    bodies
                        .get(m.path)
                        .map(|(_, b)| io::Cursor::new(b.as_ref()))
                        .ok_or_else(|| Error::missing("site record member"))
                })?;
            }
        }
        Ok(name)
    }
}

pub(in crate::site_cli) fn run(
    args: &Args,
    limits: &Limits,
    level: evidence::Level,
    project: Option<&project_cli::ProjectBinding>,
) -> Result<(Value, u8)> {
    let root = HostRoot::authorize(args.root_path())?;
    let output = args.get("--output")?;
    build::host::validate_destinations(&[("site".into(), output.into())])?;
    if private_path(output) {
        return Err(Error::invalid(
            "site_output",
            "choose an output outside .regen",
        ));
    }
    let renderer = Renderer::new(limits)?;
    // Assets and exact files take the host's byte path: staged first, in the
    // host's call order, so that pages are rendered with their final places.
    // Verification (explicit, or any record) reads every input and installed copy.
    let verify = args.values.contains_key("--verify") || level.recording.is_some();
    let config_path = args.get("--config")?;
    if private_path(config_path) {
        return Err(Error::invalid(
            "site_resource",
            "private .regen state is not a site resource",
        ));
    }
    simple::protect_sources(Some(args.root_path()), output, std::iter::once(config_path))?;
    let config_bytes = root.capture(config_path, site_accounting::configuration_bytes(limits))?;
    let mut site_config = Config::decode(&config_bytes, limits, &NeverCancel)?;
    let mut components = components::Plan::site(
        args,
        &root,
        &mut site_config,
        limits,
        level.recording.is_some(),
    )?;
    for (path, binding) in &args.rendering.staged.inputs {
        components
            .bindings
            .insert(format!("step-input/{path}"), binding.clone());
    }
    let (_installer, held) =
        Transaction::begin(args.root_path(), output, level.recording.is_some())?;
    let mut copier = copying::Copier::stage(
        &root,
        args,
        &site_config,
        limits,
        copying::Options {
            components: &components,
            verify,
            complete: level.name == "complete",
            package: renderer.package_sha256(),
        },
        &NeverCancel,
    )?;
    let copy_bindings = if level.recording.is_some() || args.json {
        copier.bindings().to_vec()
    } else {
        Vec::new()
    };
    let copy_inputs = if level.recording.is_some() {
        copier.input_bindings().to_vec()
    } else {
        Vec::new()
    };
    let mut processing = std::mem::take(&mut copier.processing);
    // Accepted pages leave memory for disk beside the installation's stage;
    // a complete record still reads them back, so it keeps them in memory.
    let rendering_limits = copier.remaining_limits();
    let pages = if level.name == "complete" {
        None
    } else {
        copier.page_store(&rendering_limits)?
    };
    // The fragment reader needs the locked stage until rendering finishes.
    // Only the success callback may consume it for installation.
    let copy_data = copier.take_copy_data();
    let staged = std::cell::RefCell::new(Some(copier));
    let markup = |file: &site::CopiedFile, maximum| {
        let held = staged.borrow();
        let copier = held.as_ref().ok_or_else(|| Error::missing("staged site"))?;
        copier.reader()(file, maximum)
    };
    let copies = copy_data.with_markup(&markup);
    let sitemap = std::cell::RefCell::new(None);
    let stage_sitemap = |product: site::Product| {
        staged
            .borrow_mut()
            .as_mut()
            .ok_or_else(|| Error::missing("staged site"))?
            .stage_sitemap(&product, &NeverCancel)?;
        sitemap.replace(Some(site::InventoryEntry {
            destination: product.destination,
            artifact: product.artifact,
        }));
        Ok(())
    };
    let capacity = regen_core::capacity::SiteCapacity::of(limits);
    let result = evaluate_copied(
        &renderer,
        args,
        &rendering_limits,
        &NeverCancel,
        level,
        Some(&copies),
        pages,
        SiteControl {
            components: &components,
            capacity,
            sitemap: &stage_sitemap,
        },
        false,
        |path, maximum| {
            simple::protect_sources(Some(args.root_path()), output, std::iter::once(path))?;
            if path == config_path {
                if config_bytes.len() as u64 > maximum {
                    return Err(Error::limit(format!(
                        "{config_path}: configuration has {} bytes; allowed {maximum} bytes; shorten or split the site",
                        config_bytes.len()
                    )));
                }
                return Ok(Cow::Borrowed(config_bytes.as_slice()));
            }
            if let Some(bytes) = args.rendering.staged.files.get(path) {
                if bytes.len() as u64 > maximum {
                    return Err(Error::limit(format!(
                        "{path}: generated resource exceeds {maximum} bytes"
                    )));
                }
                return Ok(Cow::Borrowed(bytes.as_slice()));
            }
            root.capture(path, maximum).map(Cow::Owned)
        },
        |evaluation, config, sources, _, request, mut pages| {
            // Asset and page processors own disjoint languages.
            processing.processors.append(&mut pages.processors);
            processing.records.append(&mut pages.records);
            processing.guards.append(&mut pages.guards);
            if !args.json {
                discarded_warnings(&processing, write_notice);
            }
            let mount = if config.mount.is_empty() {
                String::new()
            } else {
                format!("{}/", config.mount)
            };
            let mut products = BTreeMap::new();
            let mut members = BTreeMap::new();
            if level.recording.is_some() || args.json {
                for (id, path) in &evaluation.destinations {
                    let artifact = evaluation
                        .generation
                        .get(id)
                        .ok_or_else(|| Error::missing("site plan output"))?;
                    let relative = path.strip_prefix(&mount).ok_or_else(|| {
                        Error::invalid("site_mount", "output outside serving mount")
                    })?;
                    if matches!(relative, "regen-site.json" | "offline-packet.json")
                        || relative.starts_with("regen-site-pages/")
                    {
                        members.insert(path.as_str(), artifact);
                    } else {
                        products.insert(path.as_str(), artifact);
                    }
                }
            }
            let sitemap = sitemap.borrow();
            let sitemap = sitemap
                .as_ref()
                .ok_or_else(|| Error::missing("staged sitemap"))?;
            let build = Build {
                components: &components,
                args,
                config,
                sources,
                copies: &copy_bindings,
                copy_inputs: &copy_inputs,
                sitemap,
                processing: &processing,
                config_bytes: &config_bytes,
                project,
                products,
                members,
                evaluation: &evaluation,
                package: renderer.package.sha256(),
                request,
                limits,
            };
            let name = evidence::record_if_requested(level.recording, |recording, token| {
                build.stage_record(
                    held.as_ref()
                        .ok_or_else(|| Error::missing("private run directory"))?,
                    level,
                    recording,
                    token,
                )
            })
            .transpose()?;
            let entry = format!("{mount}index.html");
            let mut result = json!({"convenience":{"entry":entry,"request_id":request,"generated":{"request":!args.values.contains_key("--request")},"capacity":capacity.map(|c| c.id())},"evidence":{"level":level.name,"origin":level.origin.as_str()},"output":output});
            kept_cli::put(&mut result, "processing", processing_summary(&processing));
            // The existing provider and sink keep custody of every asset. Only a
            // complete evaluation needs its delivered subset staged apart from reports.
            let subset = if build.members.is_empty() {
                None
            } else {
                let bytes = build
                    .products
                    .values()
                    .map(|a| a.read_bytes(limits.stream_bytes, &NeverCancel))
                    .collect::<Result<Vec<_>>>()?;
                let files = build
                    .products
                    .iter()
                    .zip(&bytes)
                    .map(|((&path, a), data)| project_cli::File {
                        path: path.into(),
                        media: a.metadata.media_type(),
                        bytes: data.as_ref(),
                    })
                    .collect::<Vec<_>>();
                Some(project_cli::stage(&files, request, &rendering_limits)?)
            };
            let (generation, destinations) = subset.as_ref().map_or(
                (&evaluation.generation, &evaluation.destinations),
                |(g, d)| (g, d),
            );
            if let Some(tx) = &held {
                tx.withdraw()?;
            }
            let copier = staged
                .borrow_mut()
                .take()
                .ok_or_else(|| Error::missing("staged site"))?;
            let (observation, mut trust) = copier.install(generation, destinations);
            #[cfg(test)]
            interleaving::after_install(args.root_path())?;
            let code = match observation {
                // One verification, under the stage's lock: no second cleanup pass.
                Ok(installed)
                    if installed.outcome.holds_accepted()
                        && installed.synchronized
                        && installed.recovery.is_none()
                        && installed.error.is_none() =>
                {
                    result["installation"] = json!(installed);
                    result["installation_initial"] = json!(installed);
                    0
                }
                other => report_installation(
                    &mut result,
                    &root,
                    output,
                    installation(other),
                    limits,
                    true,
                ),
            };
            // Parsed inputs (the configuration, pages, data and templates) are always read.
            trust.inputs_read += sources.len() as u64 + 1 + u64::from(project.is_some());
            kept_cli::put(&mut result, "trust", trust.json());
            let bound: Vec<_> = build
                .products
                .iter()
                .map(|(&path, a)| (path, a.metadata.len(), a.metadata.digest()))
                .chain(std::iter::once((
                    sitemap.destination.as_str(),
                    sitemap.artifact.len(),
                    sitemap.artifact.digest(),
                )))
                .chain(
                    copy_bindings
                        .iter()
                        .map(|c| (c.destination.as_str(), c.length, c.sha256.as_str())),
                )
                .collect();
            let code = finish_record(&mut result, code, held.as_ref(), name, || {
                installed(&root, output, &bound)
            });
            if code == 0 {
                if args.json {
                    let copies: BTreeMap<_, _> = config
                        .assets
                        .iter()
                        .map(|a| {
                            let path = format!("{mount}{}", a.destination);
                            (path, &a.resource)
                        })
                        .collect();
                    let mut inventory: Vec<_> = build.products.iter().map(|(&path,p)| (path, json!({"path":path,"media_type":p.metadata.media_type(),"bytes":p.metadata.len(),"sha256":p.metadata.digest(),"resource":copies.get(path)}))).collect();
                    inventory.push((sitemap.destination.as_str(), json!({
                        "path":sitemap.destination,"media_type":sitemap.artifact.media_type(),
                        "bytes":sitemap.artifact.len(),"sha256":sitemap.artifact.digest(),"resource":null,
                    })));
                    for copy in &copy_bindings {
                        inventory.push((copy.destination.as_str(), json!({"path":copy.destination,"media_type":asset_media(&copy.destination),"bytes":copy.length,"sha256":copy.sha256,"resource":copy.resource})));
                    }
                    inventory.sort_by(|a, b| a.0.cmp(b.0));
                    kept_cli::put(
                        &mut result,
                        "inventory",
                        json!(
                            inventory
                                .into_iter()
                                .map(|(_, entry)| entry)
                                .collect::<Vec<_>>()
                        ),
                    );
                }
                let companion = name.map(|n| format!(".regen/runs/{output}/{n}"));
                if let Some(evidence) = result.get_mut("evidence") {
                    kept_cli::put(evidence, "companion", json!(companion));
                }
                let processors = processing_line(&result);
                kept_cli::put(
                    &mut result,
                    "message",
                    json!(match companion {
                        Some(path) => format!(
                            "Installed {output}/{entry}. Evidence: {path}. {}{processors}",
                            trust.line()
                        ),
                        None => format!("Installed {output}/{entry}. {}{processors}", trust.line()),
                    }),
                );
            }
            Ok((result, code))
        },
    );
    match result {
        Ok(done) => Ok(done),
        Err(failure) => provider_failure_result(
            project_cli::limit_hint(failure.error),
            &failure.provider_diagnostics,
            limits.report_bytes.min(limits.memory_bytes / 8),
            args.json,
        ),
    }
}

fn discarded_warnings(
    processing: &site::processing::Processing,
    mut emit: impl FnMut(std::fmt::Arguments<'_>),
) {
    let mut faults = processing
        .processors
        .values()
        .flat_map(|counts| &counts.discarded);
    for fault in faults.by_ref().take(MAX_NOTICES) {
        emit(format_args!(
            "regen: warning: discarded compacted {}: {}; delivering original bytes. Check the original or disable this compactor.",
            bounded_message(&fault.path),
            bounded_message(&fault.reason)
        ));
    }
    let omitted = faults.count();
    if omitted != 0 {
        emit(format_args!(
            "regen: warning: {omitted} compaction failures omitted; see processing.processors in --json"
        ));
    }
}

fn processing_summary(processing: &site::processing::Processing) -> Value {
    let processors = processing
        .processors
        .iter()
        .map(|(name, counts)| {
            let mut row = json!(counts);
            kept_cli::put(&mut row, "faults", json!(counts.discarded.len()));
            ((*name).to_owned(), row)
        })
        .collect::<serde_json::Map<_, _>>();
    json!({"processors": processors, "guards": processing.guards})
}

pub(crate) fn processing_line(result: &Value) -> String {
    let Some(processors) = result
        .pointer("/processing/processors")
        .and_then(Value::as_object)
    else {
        return String::new();
    };
    let mut ran = processors
        .iter()
        .filter(|(_, row)| {
            row.get("processed")
                .and_then(Value::as_u64)
                .is_some_and(|n| n != 0)
        })
        .map(|(name, _)| name.as_str());
    let mut line = if let Some(first) = ran.next() {
        let mut line = format!(" Processors: {first}");
        for next in ran {
            line.push_str(", ");
            line.push_str(next);
        }
        line.push('.');
        line
    } else if processors.is_empty() {
        String::new()
    } else {
        " Processors: none (reused installed assets).".to_owned()
    };
    if let Some(row) = processors.get("images") {
        let count = |key| row.get(key).and_then(Value::as_u64).unwrap_or_default();
        use std::fmt::Write as _;
        let _ = write!(
            line,
            " Images: {} originals processed, {} variants ({} created, {} reused), {} input bytes, {} delivered bytes.",
            count("processed"),
            count("variants"),
            count("derived_created"),
            count("derived_reused"),
            count("bytes_before"),
            count("bytes_after")
        );
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use site::processing::{Notice, Processing};

    #[test]
    fn discarded_compactions_warn_for_pages_and_assets() {
        let mut processing = Processing::default();
        for (processor, path, reason) in [
            ("html", "index.html", "page tree differs"),
            ("css", "assets/site.css", "CSS token differs"),
            ("js", "assets/main.js", "JavaScript token differs"),
        ] {
            processing
                .processors
                .entry(processor)
                .or_default()
                .discarded
                .push(Notice {
                    path: path.into(),
                    reason: reason.into(),
                });
        }
        processing
            .processors
            .entry("css")
            .or_default()
            .unchanged
            .push(Notice {
                path: "assets/original.css".into(),
                reason: "source_map".into(),
            });
        let mut warnings = Vec::new();
        discarded_warnings(&processing, |warning| warnings.push(warning.to_string()));
        assert_eq!(
            warnings,
            [
                "regen: warning: discarded compacted assets/site.css: CSS token differs; delivering original bytes. Check the original or disable this compactor.",
                "regen: warning: discarded compacted index.html: page tree differs; delivering original bytes. Check the original or disable this compactor.",
                "regen: warning: discarded compacted assets/main.js: JavaScript token differs; delivering original bytes. Check the original or disable this compactor.",
            ]
        );
        let pages = processing.processors.entry("html").or_default();
        pages.discarded.extend((1..=8).map(|i| Notice {
            path: format!("page-{i}.html"),
            reason: "page tree differs".into(),
        }));
        warnings.clear();
        discarded_warnings(&processing, |warning| warnings.push(warning.to_string()));
        assert_eq!(warnings.len(), 9);
        assert!(
            warnings
                .last()
                .is_some_and(|line| line.contains("3 compaction failures omitted"))
        );
    }
}
