// SPDX-License-Identifier: Apache-2.0
use super::*;
use regen_render::site::scss;
use std::path::PathBuf;

struct Files<'a> {
    inputs: &'a Inputs<'a>,
    active: &'a BTreeSet<String>,
    error: RefCell<Option<Error>>,
    reads: Cell<u64>,
}
impl std::fmt::Debug for Files<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("authorized stylesheet inputs")
    }
}
// Resolve only the suffix: a parent step must never consume the virtual root or alias.
fn relative(path: &str) -> Option<String> {
    let mut file = String::new();
    for part in path.split('/') {
        match part {
            "." => continue,
            ".." => {
                if file.is_empty() {
                    return None;
                }
                file.truncate(file.rfind('/').unwrap_or(0));
            }
            "" => return None,
            _ => {
                if !file.is_empty() {
                    file.push('/');
                }
                file.push_str(part);
            }
        }
    }
    regen_core::portable_path(&file).then_some(file)
}

impl Files<'_> {
    fn locate(&self, path: &Path) -> Option<(Option<&str>, &HostRoot, String)> {
        let name = path.to_str()?.replace(std::path::MAIN_SEPARATOR, "/");
        let (space, rel) = name.split_once('/')?;
        if space == "project" {
            return Some((None, self.inputs.project, relative(rel)?));
        }
        let (alias, path) = rel.split_once('/')?;
        let path = relative(path)?;
        let alias = self.active.get(alias)?.as_str();
        let root = self.inputs.roots.get(alias)?;
        if space == "library" {
            return Some((Some(alias), &root.host, path));
        }
        if space == "imports" {
            for dir in &root.manifest.scss_load_paths {
                let file = format!("{dir}/{path}");
                if root.host.open_regular_no_follow(Path::new(&file)).is_ok() {
                    return Some((Some(alias), &root.host, file));
                }
            }
        }
        None
    }
}
impl scss::Fs for Files<'_> {
    // Virtual directories only result in more index-file probes, never a directory listing.
    fn is_dir(&self, path: &Path) -> bool {
        path.is_relative()
    }
    fn is_file(&self, path: &Path) -> bool {
        self.locate(path)
            .is_some_and(|(_, root, file)| root.open_regular_no_follow(Path::new(&file)).is_ok())
    }
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        let (alias, _, file) = self.locate(path).ok_or(io::ErrorKind::NotFound)?;
        Ok(alias
            .map_or_else(
                || format!("project/{file}"),
                |a| format!("library/{a}/{file}"),
            )
            .into())
    }
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        let (alias, root, file) = self.locate(path).ok_or(io::ErrorKind::PermissionDenied)?;
        self.reads.set(self.reads.get() + 1);
        let result = if self.reads.get() > self.inputs.maximum {
            Err(hint(
                Error::limit("Sass resource population"),
                "max_resources",
            ))
        } else {
            self.inputs
                .read(root, alias, &file, self.inputs.limits.input_resource_bytes)
        };
        result.map_err(|error| {
            self.error.replace(Some(error));
            io::ErrorKind::InvalidData.into()
        })
    }
}
pub(super) fn compile(
    inputs: &Inputs<'_>,
    alias: Option<&str>,
    path: &str,
    active: &BTreeSet<String>,
) -> Result<Vec<u8>> {
    let mut paths = vec!["imports".to_owned()];
    let entry = if let Some(alias) = alias {
        paths.extend(
            inputs
                .root(alias)?
                .manifest
                .scss_load_paths
                .iter()
                .map(|dir| format!("library/{alias}/{dir}")),
        );
        format!("library/{alias}/{path}")
    } else {
        format!("project/{path}")
    };
    paths.push("project".into());
    let files = Files {
        inputs,
        active,
        error: RefCell::new(None),
        reads: Cell::new(0),
    };
    let result = scss::compile(&entry, &paths, &files, inputs.limits);
    if let Some(error) = files.error.into_inner() {
        return Err(error);
    }
    result
}
