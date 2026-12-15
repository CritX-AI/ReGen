// SPDX-License-Identifier: Apache-2.0
use regen_build::host::HostRoot;
use regen_core::{Error, Result, sha256};
use regen_dev::service::{Binding, Captured, Sources};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
#[derive(Default)]
pub struct Inputs {
    pub(super) ceilings: Option<super::Ceilings>,
    pub(super) max_pages: Option<u64>,
    pub(super) stream_maximum: Option<u64>,
    roots: Mutex<BTreeMap<String, (PathBuf, Arc<HostRoot>)>>,
    frozen: Mutex<Option<BTreeSet<String>>>,
    used: Mutex<BTreeSet<Binding>>,
    absent: Mutex<BTreeSet<Binding>>,
    fingerprints: Mutex<BTreeMap<Binding, (String, u64)>>,
    track_discovery: bool,
    snapshot: Option<BTreeMap<Binding, Arc<[u8]>>>,
    virtuals: Mutex<BTreeMap<Binding, Vec<u8>>>,
}
impl Inputs {
    pub(super) fn ceilings(&self, limits: &regen_core::contracts::Limits) -> super::Ceilings {
        self.ceilings.unwrap_or_else(|| super::Ceilings::of(limits))
    }
    pub fn discovery() -> Self {
        Self {
            track_discovery: true,
            ..Self::default()
        }
    }
    pub fn snapshot(captured: &[Captured], frozen: &BTreeSet<String>) -> Self {
        Self {
            frozen: Mutex::new(Some(frozen.clone())),
            snapshot: Some(
                captured
                    .iter()
                    .map(|c| (c.binding.clone(), c.bytes.clone()))
                    .collect(),
            ),
            ..Self::default()
        }
    }
    pub fn sources(&self) -> Result<Sources> {
        Ok(Sources {
            roots: self
                .roots
                .lock()
                .map_err(|_| Error::limit("capture lock"))?
                .iter()
                .map(|(id, (_, root))| (id.clone(), root.clone()))
                .collect(),
            bindings: self
                .used
                .lock()
                .map_err(|_| Error::limit("capture lock"))?
                .iter()
                .cloned()
                .collect(),
        })
    }
    pub fn paths(&self) -> Result<BTreeMap<String, PathBuf>> {
        Ok(self
            .roots
            .lock()
            .map_err(|_| Error::limit("capture lock"))?
            .iter()
            .map(|(id, (path, _))| (id.clone(), path.clone()))
            .collect())
    }
    pub fn clear(&self) -> Result<()> {
        self.absent
            .lock()
            .map_err(|error| Error::limit(error.to_string()))?
            .clear();
        self.used
            .lock()
            .map_err(|_| Error::limit("capture lock"))?
            .clear();
        self.fingerprints
            .lock()
            .map_err(|_| Error::limit("capture lock"))?
            .clear();
        Ok(())
    }
    pub fn fingerprints(&self) -> Result<BTreeMap<Binding, String>> {
        Ok(self
            .fingerprints
            .lock()
            .map_err(|_| Error::limit("capture lock"))?
            .iter()
            .map(|(binding, (digest, _))| (binding.clone(), digest.clone()))
            .collect())
    }
    pub fn file_bindings(&self) -> Result<Vec<(String, u64, String)>> {
        Ok(self
            .fingerprints
            .lock()
            .map_err(|error| Error::limit(error.to_string()))?
            .iter()
            .map(|(binding, (digest, bytes))| (binding.path.clone(), *bytes, digest.clone()))
            .collect())
    }
    pub fn still_absent(&self) -> Result<bool> {
        let absent = self
            .absent
            .lock()
            .map_err(|error| Error::limit(error.to_string()))?;
        let roots = self
            .roots
            .lock()
            .map_err(|error| Error::limit(error.to_string()))?;
        for binding in absent.iter() {
            let (base, root) = roots
                .get(&binding.root)
                .ok_or_else(|| Error::missing("registered source root"))?;
            let path = root.comparison_path(&binding.path)?;
            super::check_link_spelling(base, &binding.path)?;
            if !matches!(std::fs::symlink_metadata(path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
    pub fn freeze(&self, roots: &BTreeSet<String>) -> Result<()> {
        let mut frozen = self
            .frozen
            .lock()
            .map_err(|_| Error::limit("capture lock"))?;
        if frozen.as_ref().is_some_and(|prior| prior != roots) {
            return Err(Error::invalid(
                "docs_roots",
                "source roots changed; restart and explicitly reattach",
            ));
        }
        if frozen.is_none() {
            *frozen = Some(roots.clone());
        }
        Ok(())
    }
}
pub struct InputRoot<'a> {
    host: Arc<HostRoot>,
    id: String,
    inputs: &'a Inputs,
}
impl<'a> InputRoot<'a> {
    pub fn authorize(path: &Path, inputs: &'a Inputs) -> Result<Self> {
        let path = std::fs::canonicalize(path)
            .map_err(|e| Error::invalid("documentation_io", e.to_string()))?;
        Self::authorize_canonical(&path, inputs)
    }
    pub(super) fn authorize_canonical(path: &Path, inputs: &'a Inputs) -> Result<Self> {
        let id = format!("root-{}", sha256(path.as_os_str().as_encoded_bytes()));
        if inputs
            .frozen
            .lock()
            .map_err(|_| Error::limit("capture lock"))?
            .as_ref()
            .is_some_and(|roots| !roots.contains(&id))
        {
            return Err(Error::invalid(
                "docs_roots",
                "source root was not authorized at launch",
            ));
        }
        let mut roots = inputs
            .roots
            .lock()
            .map_err(|_| Error::limit("capture lock"))?;
        let host = if let Some((_, host)) = roots.get(&id) {
            host.clone()
        } else {
            if roots.len() >= 32 {
                return Err(Error::limit("documentation source roots"));
            }
            let host = Arc::new(HostRoot::authorize(path)?);
            roots.insert(id.clone(), (path.to_owned(), host.clone()));
            host
        };
        Ok(Self { host, id, inputs })
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn inputs(&self) -> &'a Inputs {
        self.inputs
    }
    pub fn checked_path(&self, path: &str) -> Result<PathBuf> {
        self.host.comparison_path(path)
    }
    pub fn remember_absent(&self, path: &str) -> Result<()> {
        if self.inputs.track_discovery {
            self.inputs
                .absent
                .lock()
                .map_err(|error| Error::limit(error.to_string()))?
                .insert(Binding {
                    root: self.id.clone(),
                    path: path.into(),
                });
        }
        Ok(())
    }
    pub fn virtual_file(&self, path: &str, bytes: Vec<u8>) -> Result<()> {
        self.inputs
            .virtuals
            .lock()
            .map_err(|_| Error::limit("capture lock"))?
            .insert(
                Binding {
                    root: self.id.clone(),
                    path: path.into(),
                },
                bytes,
            );
        Ok(())
    }
    /// Whether a derived control of this path was prepared in memory.
    pub fn has_virtual(&self, path: &str) -> Result<bool> {
        Ok(self
            .inputs
            .virtuals
            .lock()
            .map_err(|_| Error::limit("capture lock"))?
            .contains_key(&Binding {
                root: self.id.clone(),
                path: path.into(),
            }))
    }
    pub fn capture(&self, path: &str, maximum: u64) -> Result<Vec<u8>> {
        let maximum = maximum.min(self.inputs.stream_maximum.unwrap_or(u64::MAX));
        let binding = Binding {
            root: self.id.clone(),
            path: path.into(),
        };
        if let Some(bytes) = self
            .inputs
            .virtuals
            .lock()
            .map_err(|_| Error::limit("capture lock"))?
            .get(&binding)
        {
            if bytes.len() as u64 > maximum {
                return Err(Error::limit("derived documentation control"));
            }
            return Ok(bytes.clone());
        }
        self.inputs
            .used
            .lock()
            .map_err(|_| Error::limit("capture lock"))?
            .insert(binding.clone());
        let bytes = if let Some(snapshot) = &self.inputs.snapshot {
            let bytes = snapshot
                .get(&binding)
                .ok_or_else(|| Error::missing("original not in selected capture"))?;
            if bytes.len() as u64 > maximum {
                return Err(Error::limit("captured documentation input"));
            }
            bytes.to_vec()
        } else {
            self.host.capture(path, maximum)?
        };
        if self.inputs.track_discovery {
            let digest = sha256(&bytes);
            let previous = self
                .inputs
                .fingerprints
                .lock()
                .map_err(|_| Error::limit("capture lock"))?
                .insert(binding, (digest.clone(), bytes.len() as u64));
            if previous.is_some_and(|(previous, _)| previous != digest) {
                return Err(Error::invalid(
                    "docs_obsolete",
                    "source changed during closure discovery",
                ));
            }
        }
        Ok(bytes)
    }
}
