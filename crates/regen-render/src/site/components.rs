// SPDX-License-Identifier: Apache-2.0
//! Portable component manifests and the resource names selected for a page.
use super::{BTreeMap, Deserialize, Document, Error, Limits, Result, Serialize};
use serde_json::{Map, Value, json};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub format: String,
    pub id: String,
    pub version: String,
    pub license: String,
    pub notices: Vec<String>,
    #[serde(default)]
    pub scss_load_paths: Vec<String>,
    pub shell: Option<Shell>,
    pub components: BTreeMap<String, Component>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shell {
    pub page_template: String,
    #[serde(default)]
    pub default_components: Vec<String>,
}
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Component {
    pub requires: Vec<String>,
    pub templates: BTreeMap<String, String>,
    pub stylesheets: Vec<String>,
    pub scripts: Vec<Script>,
    pub assets: Vec<File>,
    pub state_models: Vec<Model>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub source: String,
    pub destination: String,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    pub path: String,
    pub kind: ScriptKind,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ScriptKind {
    Defer,
    Module,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub name: String,
    pub wasm: String,
    pub model: String,
    pub numeric_policy: String,
    pub schemas: Schemas,
    pub initial_state: String,
    pub initial_snapshots: Option<String>,
    pub capacity_profile: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schemas {
    pub state: String,
    pub command: String,
    pub projection: String,
    pub snapshot: String,
}
impl Model {
    pub fn files(&self) -> impl Iterator<Item = (&'static str, &str)> {
        [
            ("model", self.model.as_str()),
            ("numeric_policy", &self.numeric_policy),
            ("state_schema", &self.schemas.state),
            ("command_schema", &self.schemas.command),
            ("projection_schema", &self.schemas.projection),
            ("snapshot_schema", &self.schemas.snapshot),
            ("wasm_module", &self.wasm),
            ("initial_state", &self.initial_state),
        ]
        .into_iter()
        .chain(
            self.initial_snapshots
                .as_deref()
                .map(|path| ("initial_snapshots", path)),
        )
    }
}
fn id(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
impl Component {
    fn invalid_paths(&self) -> bool {
        self.templates
            .iter()
            .any(|(key, path)| !regen_core::portable_path(key) || !regen_core::portable_path(path))
            || self.stylesheets.iter().any(|p| {
                !regen_core::portable_path(p)
                    || ![".css", ".sass", ".scss"]
                        .iter()
                        .any(|suffix| p.ends_with(suffix))
            })
            || self
                .scripts
                .iter()
                .any(|s| !regen_core::portable_path(&s.path))
            || self.assets.iter().any(|a| {
                !regen_core::portable_path(&a.source) || !regen_core::portable_path(&a.destination)
            })
            || self.state_models.iter().any(|m| {
                !id(&m.name)
                    || std::path::Path::new(&m.wasm)
                        .extension()
                        .is_none_or(|ext| ext != "wasm")
                    || m.files().any(|(_, p)| !regen_core::portable_path(p))
                    || !matches!(
                        m.capacity_profile.as_str(),
                        "regen.model-capacity.bounded/1" | "regen.model-capacity.large/1"
                    )
            })
    }
}
impl Library {
    /// Decode a closed manifest and validate its entire sibling graph without reading payloads.
    ///
    /// # Errors
    /// Refuses unknown fields, invalid paths, missing dependencies and cycles.
    pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        if bytes.len() as u64 > limits.control_bytes {
            return Err(Error::limit("library control bytes"));
        }
        Document::parse(bytes, limits)?;
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|e| Error::invalid("component_library", e.to_string()))?;
        let fail = || {
            Error::invalid(
                "component_library",
                "expected regen.component-library/1 with portable paths, version, license and named components",
            )
        };
        if manifest.format != "regen.component-library/1"
            || !id(&manifest.id)
            || !regen_core::valid_version(&manifest.version)
            || manifest.license.trim().is_empty()
            || manifest.components.is_empty()
            || manifest
                .notices
                .iter()
                .chain(&manifest.scss_load_paths)
                .any(|p| !regen_core::portable_path(p))
        {
            return Err(fail());
        }
        let mut edges = 0u64;
        let mut unresolved = BTreeMap::new();
        let mut dependents = BTreeMap::<&str, Vec<&str>>::new();
        let mut ready = Vec::new();
        for (name, component) in &manifest.components {
            if !id(name) || component.invalid_paths() {
                return Err(fail());
            }
            edges += component.requires.len() as u64;
            if edges > limits.dag_edges || manifest.components.len() as u64 > limits.dag_nodes {
                return Err(Error::limit("component dependency population"));
            }
            if component.requires.is_empty() {
                ready.push(name.as_str());
            }
            unresolved.insert(name.as_str(), component.requires.len());
            for dep in &component.requires {
                if !manifest.components.contains_key(dep) {
                    return Err(Error::invalid(
                        "component_dependency",
                        format!("{name} requires unknown component {dep}"),
                    ));
                }
                dependents.entry(dep).or_default().push(name);
            }
        }
        while let Some(name) = ready.pop() {
            unresolved.remove(name);
            for dependent in dependents.get(name).into_iter().flatten() {
                let left = unresolved.get_mut(dependent).ok_or_else(fail)?;
                *left -= 1;
                if *left == 0 {
                    ready.push(dependent);
                }
            }
        }
        if let Some((name, _)) = unresolved.first_key_value() {
            return Err(Error::invalid(
                "component_library_cycle",
                format!("break the requires cycle affecting {name}"),
            ));
        }
        if let Some(shell) = &manifest.shell {
            let (owner, template) = shell.page_template.split_once('/').ok_or_else(fail)?;
            if !manifest
                .components
                .get(owner)
                .is_some_and(|c| c.templates.contains_key(template))
                || shell
                    .default_components
                    .iter()
                    .any(|key| !manifest.components.contains_key(key))
            {
                return Err(Error::invalid(
                    "component_shell",
                    "use a component/template export and existing default components",
                ));
            }
        }
        Ok(manifest)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub libraries: BTreeMap<String, Exports>,
    pub stylesheets: Vec<String>,
    pub scripts: Vec<Script>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exports {
    pub assets: BTreeMap<String, String>,
    pub notices: Vec<String>,
    pub models: BTreeMap<String, String>,
}
impl Context {
    pub(super) fn urls(&self, assets: &BTreeMap<&str, String>) -> Map<String, Value> {
        let url = |key: &String| assets.get(key.as_str()).map(String::as_str);
        let map = |items: &BTreeMap<String, String>| {
            items
                .iter()
                .map(|(k, v)| (k.clone(), json!(url(v))))
                .collect::<Map<_, _>>()
        };
        let libraries = self.libraries.iter().map(|(name,exports)|(name.clone(),json!({"assets":map(&exports.assets),"notices":exports.notices.iter().map(url).collect::<Vec<_>>(),"models":map(&exports.models)}))).collect::<Map<_,_>>();
        let mut result = Map::new();
        result.insert("libraries".into(), libraries.into());
        result.insert(
            "library_stylesheets".into(),
            json!(self.stylesheets.iter().map(url).collect::<Vec<_>>()),
        );
        result.insert(
            "library_scripts".into(),
            Value::Array(
                self.scripts
                    .iter()
                    .map(|s| json!({"src":url(&s.path),"kind":s.kind}))
                    .collect(),
            ),
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{Library, Limits, Result, json};

    #[test]
    fn nested_dependencies_are_discovered_without_linking_unreached_templates() -> Result<()> {
        let source=br#"{% extends "layout.html" %}{% block body %}{% if show %}{% include ["one.html", "two.html"] %}{% endif %}{% endblock body %}"#;
        let targets = crate::template::dependencies(
            "entry.html",
            source,
            &Limits::bounded(),
            &regen_core::NeverCancel,
        )?;
        assert_eq!(targets, ["layout.html", "one.html", "two.html"]);
        Ok(())
    }

    #[test]
    fn refuse_unused_model_escapes_and_invalid_sibling_graphs() -> Result<()> {
        let manifest = |file: &str, requires: Vec<&str>| {
            json!({"format":"regen.component-library/1","id":"kit","version":"1.0.0","license":"MIT","notices":[],"components":{
            "panel":{"requires":requires,"state_models":[{"name":"meter","wasm":"counter.wasm","model":"model.json","numeric_policy":"policy.json","schemas":{"state":"s.json","command":"c.json","projection":"p.json","snapshot":"snap.json"},"initial_state":"start.json","initial_snapshots":file,"capacity_profile":"regen.model-capacity.bounded/1"}]},
            "theme":{"requires":["panel"]}
        }}).to_string()
        };
        let decode = |file, requires| {
            Library::decode(manifest(file, requires).as_bytes(), &Limits::bounded())
        };
        let valid = decode("initial.json", vec![])?;
        assert_eq!(valid.components.len(), 2);
        for (file, requires, code) in [
            ("../outside.json", vec![], "component_library"),
            ("initial.json", vec!["missing"], "component_dependency"),
            ("initial.json", vec!["theme"], "component_library_cycle"),
        ] {
            assert!(matches!(decode(file,requires),Err(e) if e.code==code));
        }
        Ok(())
    }
}
