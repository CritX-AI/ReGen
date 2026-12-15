// SPDX-License-Identifier: Apache-2.0
//! Memo of the native guide generation: the rendered guide products and the
//! landing page, keyed on every input they are generated from. Markdown
//! normalization still runs, because it produces the declared closure; the
//! site rendering and the landing are reused. A hit reproduces the stored
//! bytes, verified, into the same sink and installer as a fresh rendering.
//!
//! The key covers what this host passes to the renderer; the renderer is
//! compiled into the executable, whose digest is keyed. An entry is untrusted
//! data: every stored destination and landing-input path is checked against
//! the stage layout and its own output identity before anything is written,
//! and an entry that fails any check is recreated, never written.
use super::*;
use regen_build::memo::{Key, Lookup, MemoStore, StoredOutput};

/// Format of the guide key record.
pub(super) const KEY_FORMAT: &str = "regen.documentation-guide-key/1";
/// Format of the outcome record printed on stdout.
pub(super) const OUTCOME_FORMAT: &str = "regen.documentation-memo-outcome/1";

/// The explicit memo selection of one documentation build and its outcome.
#[derive(Default)]
pub(super) struct Selection {
    pub directory: Option<PathBuf>,
    pub outcome: Option<Value>,
}

/// Everything the guide rendering and the landing read.
pub(super) struct Declared<'a> {
    pub config: &'a [u8],
    pub blobs: &'a [Blob],
    pub generation: &'a site::Generation,
    /// Whether the guide's records are rendered beside it.
    pub records: Records,
    pub regen_brand: bool,
    pub diagram_studio: bool,
    pub pages: &'a [u8],
    /// Where pages load the machine-text face; it changes the rendered bytes.
    pub font_base: Option<&'a str>,
    /// Present assembly links and the showcase model, when a landing is rendered.
    pub landing: Option<(Vec<&'static str>, Vec<u8>)>,
}
impl Declared<'_> {
    fn key(&self, executable: &str, limits: &Limits) -> Result<Key> {
        let resources: Vec<_> = self
            .blobs
            .iter()
            .map(|blob| json!({"name":blob.name,"kind":blob.kind,"artifact":blob.artifact}))
            .collect();
        let landing = self.landing.as_ref().map(
            |(links, showcase)| json!({"assembly_links":links,"showcase_sha256":sha256(showcase)}),
        );
        Key::of(
            &json!({
                "format":KEY_FORMAT,
                "executable_sha256":executable,
                "features":crate::capabilities::compiled_features(),
                "configuration":{"sha256":sha256(self.config),"bytes":self.config.len()},
                "resources":resources,
                "generation":self.generation.record(),
                "evidence":self.records.name(),
                "regen_brand":self.regen_brand,
                "diagram_studio":self.diagram_studio,
                "pages_sha256":sha256(self.pages),
                "font_base":self.font_base,
                "landing":landing,
            }),
            limits.control_bytes,
        )
    }
}

pub(super) type Landing = (Vec<site::Product>, Vec<(String, Vec<u8>)>);
type Rendered = (Vec<site::Product>, Option<Landing>);

fn product_output(kind: &str, product: &site::Product) -> StoredOutput {
    StoredOutput {
        id: format!("{kind}/{}", product.destination),
        sha256: sha256(&product.bytes),
        bytes: product.bytes.len() as u64,
        metadata: json!({"kind":kind,"destination":product.destination,"artifact":product.artifact}),
    }
}
fn unusable(message: &str) -> Error {
    Error::invalid("docs_memo", message)
}
/// Where a stored landing product may be written: a portable path inside the
/// stage, outside the guide, the landing inputs and every assembly product.
fn landing_destination(destination: &str) -> bool {
    let first = destination.split('/').next().unwrap_or_default();
    regen_core::portable_path(destination)
        && !["guide", "native-inputs"].contains(&first)
        && !documentation_landing::ASSEMBLY_LINKS
            .iter()
            .any(|(path, _)| path.split('/').next() == Some(first))
}
/// Where a stored landing input may be written: one file directly below the
/// documented landing-input prefix.
fn landing_input(path: &str) -> bool {
    regen_core::portable_path(path)
        && path
            .strip_prefix(documentation_landing::INPUT_PREFIX)
            .is_some_and(|name| !name.is_empty() && !name.contains('/'))
}
/// Rebuild the rendered products from a verified entry. The entry is data
/// from the cache directory: each stored output must carry the identity its
/// own metadata implies (`kind/destination`, the site artifact ID of its
/// destination, its exact bytes), every path must stay in its place in the
/// stage, no path may repeat, and an expected landing must be complete.
/// Anything else is an error, and the caller recreates the node.
fn reproduce(
    store: &MemoStore,
    outputs: &[StoredOutput],
    landing: bool,
    evidence: Records,
    limits: &Limits,
    cancellation: &dyn Cancellation,
) -> Result<Rendered> {
    let mut guide = Vec::new();
    let mut landing = landing.then(|| (Vec::new(), Vec::new()));
    let mut paths = BTreeSet::new();
    for output in outputs {
        let kind = output.metadata["kind"].as_str().unwrap_or_default();
        if kind == "landing-input" {
            let path = output.metadata["path"]
                .as_str()
                .ok_or_else(|| unusable("stored landing input has no path"))?;
            if !landing_input(path)
                || output.id != format!("landing-input/{path}")
                || !paths.insert(path.to_owned())
            {
                return Err(unusable("stored landing input path is not a landing input"));
            }
            let bytes = store.read_object_bytes(output, limits.stream_bytes, cancellation)?;
            landing
                .as_mut()
                .ok_or_else(|| unusable("unexpected landing input"))?
                .1
                .push((path.to_owned(), bytes));
            continue;
        }
        let destination = output.metadata["destination"]
            .as_str()
            .ok_or_else(|| unusable("stored product has no destination"))?
            .to_owned();
        let artifact: ArtifactStorage = serde_json::from_value(output.metadata["artifact"].clone())
            .map_err(|e| unusable(&e.to_string()))?;
        if output.id != format!("{kind}/{destination}")
            || artifact.id() != site::artifact_id(&destination)
            || artifact.digest() != output.sha256
            || artifact.len() != output.bytes
        {
            return Err(unusable(
                "stored product identity differs from its destination",
            ));
        }
        let placed = match kind {
            "guide" => {
                regen_core::portable_path(&destination)
                    && paths.insert(format!("guide/{destination}"))
            }
            "landing" => landing_destination(&destination) && paths.insert(destination.clone()),
            _ => return Err(unusable("unknown stored product kind")),
        };
        if !placed {
            return Err(unusable(
                "stored product destination leaves its place in the stage",
            ));
        }
        let bytes = store.read_object_bytes(output, limits.stream_bytes, cancellation)?;
        artifact.verify(&bytes)?;
        let product = site::Product {
            destination,
            artifact,
            bytes,
        };
        if kind == "guide" {
            guide.push(product);
        } else {
            landing
                .as_mut()
                .ok_or_else(|| unusable("unexpected landing product"))?
                .0
                .push(product);
        }
    }
    if let Some((products, inputs)) = &landing
        && (!products
            .iter()
            .any(|product| product.destination == "index.html")
            || (evidence == Records::Complete)
                != inputs.iter().any(|(path, _)| {
                    *path == format!("{}site.json", documentation_landing::INPUT_PREFIX)
                }))
    {
        return Err(unusable("stored landing is incomplete"));
    }
    Ok((guide, landing))
}

/// The absolute form of `path` through its nearest existing ancestor, which
/// is canonicalized; the names below it may not exist yet (a `..` there has
/// no file name and is refused).
fn absolute(path: &Path) -> Result<PathBuf> {
    let mut existing = path.to_owned();
    let mut missing = Vec::new();
    while !existing.try_exists().map_err(io)? {
        let name = existing
            .file_name()
            .ok_or_else(|| Error::invalid("usage", "--memo-cache names no directory"))?
            .to_owned();
        missing.push(name);
        existing = match existing.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_owned(),
            _ => PathBuf::from("."),
        };
    }
    let mut absolute = fs::canonicalize(&existing).map_err(io)?;
    absolute.extend(missing.iter().rev());
    Ok(absolute)
}

impl Selection {
    /// Refuse a memo directory that would be written into the assembly or read
    /// as input: one that overlaps the stage or the prepared input root, that
    /// contains (or is) the source or renderer root, or that holds a page
    /// source. A memo below the source root elsewhere is allowed (the
    /// assembler keeps it in the checkout's `target/`); the build reads only
    /// named files there.
    pub(super) fn check_disjoint(
        &self,
        stage: &Path,
        inputs: &Path,
        roots: &[&Path],
        pages: &[&Path],
    ) -> Result<()> {
        let Some(directory) = &self.directory else {
            return Ok(());
        };
        let memo = absolute(directory)?;
        let refuse = |what: &str, path: &Path| {
            Err(Error::invalid(
                "usage",
                format!(
                    "--memo-cache {} overlaps {what} {}: the memo must be outside the stage, the prepared inputs and every page source",
                    directory.display(),
                    path.display()
                ),
            ))
        };
        for (what, root) in [("the stage", stage), ("the prepared input root", inputs)] {
            let root = absolute(root)?;
            if memo.starts_with(&root) || root.starts_with(&memo) {
                return refuse(what, &root);
            }
        }
        for root in roots {
            let root = absolute(root)?;
            if root.starts_with(&memo) {
                return refuse("the source root", &root);
            }
        }
        for page in pages {
            if absolute(page)?.starts_with(&memo) {
                return refuse("the page source", page);
            }
        }
        Ok(())
    }
    /// Reuse the stored products for `declared`, or `render` and store them.
    pub(super) fn render(
        &mut self,
        declared: &Declared<'_>,
        limits: &Limits,
        cancellation: &dyn Cancellation,
        render: impl FnOnce() -> Result<Rendered>,
    ) -> Result<Rendered> {
        let Some(directory) = &self.directory else {
            return render();
        };
        let store = MemoStore::open(directory)?;
        // A key over the control bound only means no reuse.
        let Ok(key) = declared.key(&crate::memo_cli::executable_sha256()?, limits) else {
            let rendered = render()?;
            self.outcome = Some(
                json!({"format":OUTCOME_FORMAT,"node":"guide","outcome":"recreated","key_sha256":null,
                "reason":"key_unavailable","changed":[],"stored":false}),
            );
            return Ok(rendered);
        };
        let changed = store.changed_since_last("documentation-guide", &key);
        let (lookup, reason) = match store.lookup(&key, cancellation)? {
            Lookup::Hit(outputs) => (Some(outputs), "verified_entry"),
            Lookup::Miss => (None, "no_entry"),
            Lookup::Unverified => (None, "entry_unverified"),
        };
        if let Some(outputs) = lookup {
            // A stored entry that fails to reproduce is never used.
            if let Ok(rendered) = reproduce(
                &store,
                &outputs,
                declared.landing.is_some(),
                declared.records,
                limits,
                cancellation,
            ) {
                self.outcome = Some(
                    json!({"format":OUTCOME_FORMAT,"node":"guide","outcome":"reused","key_sha256":key.sha256,
                    "reason":reason,"changed":[],"stored":false}),
                );
                return Ok(rendered);
            }
            return self.recreate(
                &store,
                &key,
                "entry_unverified",
                Vec::new(),
                cancellation,
                render,
            );
        }
        self.recreate(&store, &key, reason, changed, cancellation, render)
    }
    fn recreate(
        &mut self,
        store: &MemoStore,
        key: &Key,
        reason: &str,
        changed: Vec<String>,
        cancellation: &dyn Cancellation,
        render: impl FnOnce() -> Result<Rendered>,
    ) -> Result<Rendered> {
        let rendered = render()?;
        let mut outputs: Vec<(StoredOutput, &[u8])> = rendered
            .0
            .iter()
            .map(|product| (product_output("guide", product), product.bytes.as_slice()))
            .collect();
        if let Some((products, inputs)) = &rendered.1 {
            outputs.extend(
                products
                    .iter()
                    .map(|product| (product_output("landing", product), product.bytes.as_slice())),
            );
            outputs.extend(inputs.iter().map(|(path, bytes)| {
                (
                    StoredOutput {
                        id: format!("landing-input/{path}"),
                        sha256: sha256(bytes),
                        bytes: bytes.len() as u64,
                        metadata: json!({"kind":"landing-input","path":path}),
                    },
                    bytes.as_slice(),
                )
            }));
        }
        let stored = store.store_bytes(key, &outputs, cancellation).is_ok();
        self.outcome = Some(
            json!({"format":OUTCOME_FORMAT,"node":"guide","outcome":"recreated","key_sha256":key.sha256,
            "reason":reason,"changed":changed,"stored":stored}),
        );
        Ok(rendered)
    }
}
