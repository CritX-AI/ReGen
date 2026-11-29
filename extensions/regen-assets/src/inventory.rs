// SPDX-License-Identifier: Apache-2.0
use crate::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    pub request: String,
    pub target: String,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilePlan {
    pub artifact: String,
    pub path: String,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub output_id: Option<String>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub output_path: Option<String>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub source_support_id: Option<String>,
    pub mode: String,
    pub minify: bool,
    pub stage_owner: String,
    pub notices: Vec<String>,
    pub dependencies: Vec<Dependency>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourcePlan {
    pub logical_id: String,
    pub syntax: String,
    pub mode: String,
    pub aliases: Vec<String>,
    pub dependencies: Vec<Dependency>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub format: String,
    pub files: Vec<FilePlan>,
    pub resources: Vec<ResourcePlan>,
    #[serde(deserialize_with = "regen_core::required_nullable")]
    pub loss_policy: Option<String>,
    pub comparison: String,
}
pub(crate) fn safe(path: &str) -> bool {
    regen_core::portable_path(path)
        && !path.starts_with('/')
        && path.split('/').all(|part| {
            let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
            !part.ends_with('.')
                && !matches!(
                    stem.as_str(),
                    "CON"
                        | "PRN"
                        | "AUX"
                        | "NUL"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                )
        })
}
impl Config {
    pub fn admit(&self, invocation: &Invocation<'_>, language: Language) -> Result<()> {
        if self.format != "regen.assets-config/1"
            || self.files.len() != invocation.inputs.len()
            || self.files.len() as u64 > invocation.limits.artifacts
            || self.resources.len() as u64 > invocation.limits.resources
            || !["not_requested", "source_exact", "normalized_structure"]
                .contains(&self.comparison.as_str())
        {
            return Err(Error::invalid(
                "asset_inventory",
                "invalid/incomplete asset configuration",
            ));
        }
        let mut inputs = BTreeSet::new();
        let mut paths = BTreeSet::new();
        let mut outputs = BTreeSet::new();
        let mut output_paths = BTreeSet::new();
        let transform = *invocation.operation.operation == Operation::Transform;
        for (file, input) in self.files.iter().zip(invocation.inputs) {
            if file.artifact != input.id.0
                || !inputs.insert(file.artifact.as_str())
                || !safe(&file.path)
                || (!paths.insert(file.path.to_ascii_lowercase())
                    && *invocation.operation.operation != Operation::Compare)
                || !regen_core::valid_id(&file.stage_owner)
                || (transform
                    && file.stage_owner != invocation.operation.implementation.adapter_id.0)
                || (!transform
                    && (file.output_id.is_some()
                        || file.output_path.is_some()
                        || file.source_support_id.is_some()))
            {
                return Err(Error::invalid(
                    "asset_file",
                    "missing/duplicate/unsafe input or stage ownership",
                ));
            }
            if transform {
                let id = file
                    .output_id
                    .as_deref()
                    .ok_or_else(|| Error::missing("transform output identity"))?;
                let path = file
                    .output_path
                    .as_deref()
                    .ok_or_else(|| Error::missing("transform output path"))?;
                if !regen_core::valid_id(id)
                    || !outputs.insert(id)
                    || !safe(path)
                    || !output_paths.insert(path.to_ascii_lowercase())
                {
                    return Err(Error::invalid(
                        "asset_output",
                        "duplicate/unsafe output path or identity",
                    ));
                }
                if let Some(support) = &file.source_support_id
                    && (!regen_core::valid_id(support) || !outputs.insert(support))
                {
                    return Err(Error::invalid(
                        "asset_support",
                        "duplicate/invalid source support",
                    ));
                }
            }
            if language == Language::Javascript {
                if !["script", "module"].contains(&file.mode.as_str()) {
                    return Err(Error::invalid(
                        "javascript_mode",
                        "explicit script/module mode required",
                    ));
                }
            } else if file.mode
                != if language == Language::Copy {
                    "opaque"
                } else {
                    "stylesheet"
                }
            {
                return Err(Error::invalid(
                    "asset_mode",
                    "explicit source grammar mode differs",
                ));
            }
            if language == Language::Copy && file.minify {
                return Err(Error::invalid(
                    "opaque_policy",
                    "opaque copy cannot infer syntax/minify policy",
                ));
            }
            let mut notices = BTreeSet::new();
            for notice in &file.notices {
                if !notices.insert(notice)
                    || !invocation
                        .resources
                        .resources
                        .iter()
                        .any(|r| r.artifact.id.0 == notice && r.artifact.role.0 == "license-notice")
                {
                    return Err(Error::missing(
                        "missing/duplicate declared license-notice resource",
                    ));
                }
            }
        }
        let mut logical = BTreeSet::new();
        let mut aliases = BTreeSet::new();
        for resource in &self.resources {
            let primary = invocation
                .inputs
                .iter()
                .zip(&self.files)
                .any(|(input, file)| {
                    file.path == resource.logical_id
                        && invocation.resources.resources.iter().any(|r| {
                            r.logical_id.0 == resource.logical_id && r.artifact.id.0 == input.id.0
                        })
                });
            if !safe(&resource.logical_id)
                || !logical.insert(resource.logical_id.as_str())
                || (!paths.insert(resource.logical_id.to_ascii_lowercase())
                    && !(!transform && primary))
                || !["css", "javascript", "scss", "sass", "opaque"]
                    .contains(&resource.syntax.as_str())
            {
                return Err(Error::invalid(
                    "asset_resources",
                    "unsafe/duplicate/colliding source resource path or unsupported syntax",
                ));
            }
            let mut supplied = invocation.resources.resources.iter().filter(|r| {
                r.logical_id.0 == resource.logical_id
                    && matches!(r.kind, ResourceKind::Import | ResourceKind::Partial)
            });
            if supplied.next().is_none() {
                return Err(Error::missing("missing source resource declaration"));
            }
            if supplied.next().is_some() {
                return Err(Error::invalid(
                    "asset_resources",
                    "ambiguous source resource declaration",
                ));
            }
            let expected = if resource.syntax == "javascript" {
                matches!(resource.mode.as_str(), "script" | "module")
            } else {
                resource.mode
                    == if resource.syntax == "opaque" {
                        "opaque"
                    } else {
                        "stylesheet"
                    }
            };
            if !expected {
                return Err(Error::invalid(
                    "resource_mode",
                    "every source resource requires its exact explicit grammar mode",
                ));
            }
            if language == Language::Copy && resource.syntax != "opaque" {
                return Err(Error::invalid(
                    "opaque_policy",
                    "opaque resource does not claim an inner grammar",
                ));
            }
            for alias in &resource.aliases {
                if !safe(alias)
                    || !aliases.insert(alias.as_str())
                    || !paths.insert(alias.to_ascii_lowercase())
                {
                    return Err(Error::invalid(
                        "asset_alias",
                        "unsafe/ambiguous portable resource alias",
                    ));
                }
            }
        }
        let mut resource_artifacts = BTreeSet::new();
        for resource in invocation
            .resources
            .resources
            .iter()
            .filter(|r| matches!(r.kind, ResourceKind::Import | ResourceKind::Partial))
        {
            if (transform && inputs.contains(resource.artifact.id.0))
                || !resource_artifacts.insert(resource.artifact.id.0)
            {
                return Err(Error::invalid(
                    "asset_resources",
                    "duplicate input/resource artifact occurrence identity",
                ));
            }
        }
        if aliases.iter().any(|alias| logical.contains(*alias)) {
            return Err(Error::invalid(
                "asset_alias",
                "alias collides with canonical logical path",
            ));
        }
        for resource in invocation.resources.resources {
            if matches!(resource.kind, ResourceKind::Import | ResourceKind::Partial)
                && !logical.contains(resource.logical_id.0)
            {
                return Err(Error::invalid(
                    "asset_resources",
                    "source resource omitted from complete inventory",
                ));
            }
        }
        let mut graph: BTreeMap<&str, &[Dependency]> = BTreeMap::new();
        for file in &self.files {
            graph.insert(&file.path, &file.dependencies);
        }
        for resource in &self.resources {
            if graph
                .insert(&resource.logical_id, &resource.dependencies)
                .is_some()
                && transform
            {
                return Err(Error::invalid(
                    "asset_resources",
                    "resource collides with input path",
                ));
            }
        }
        for edges in graph.values() {
            let mut requests = BTreeSet::new();
            for dependency in *edges {
                if dependency.request.is_empty()
                    || !requests.insert(&dependency.request)
                    || !logical.contains(dependency.target.as_str())
                {
                    return Err(Error::missing(
                        "missing/duplicate dependency target or request",
                    ));
                }
            }
        }
        fn visit<'a>(
            node: &'a str,
            graph: &BTreeMap<&'a str, &'a [Dependency]>,
            active: &mut BTreeSet<&'a str>,
            done: &mut BTreeSet<&'a str>,
            depth: u64,
            maximum: u64,
        ) -> Result<()> {
            if depth > maximum {
                return Err(Error::limit("asset import closure depth"));
            }
            if done.contains(node) {
                return Ok(());
            }
            if !active.insert(node) {
                return Err(Error::invalid("asset_cycle", "cyclic resource closure"));
            }
            if let Some(edges) = graph.get(node) {
                for edge in *edges {
                    visit(&edge.target, graph, active, done, depth + 1, maximum)?;
                }
            }
            active.remove(node);
            done.insert(node);
            Ok(())
        }
        let mut active = BTreeSet::new();
        let mut done = BTreeSet::new();
        for key in graph.keys() {
            visit(
                key,
                &graph,
                &mut active,
                &mut done,
                0,
                invocation.limits.alias_depth,
            )?;
        }
        Ok(())
    }
}
/// Exact independent byte inventory. Empty artifacts retain a zero-length root.
/// Opaque bytes have no internal lexical/syntax/value/branch claim.
pub fn source_units<'e>(
    bytes: &[u8],
    artifact: &str,
    language: Language,
    events: impl IntoIterator<Item = &'e Event>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mut emit: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    use regen_formats::source::Inventory;
    let mut inventory = Inventory::new(artifact, bytes, limits, cancel, |unit| emit(unit))?;
    inventory.emit(Universe::SourceBytes, Some(0..bytes.len()), &["asset-root"])?;
    if language == Language::Copy {
        return Ok(());
    }
    let source = std::str::from_utf8(bytes)
        .map_err(|e| Error::invalid("utf8", "malformed UTF-8 asset source").at(e.valid_up_to()))?;
    inventory.emit(Universe::Syntax, Some(0..bytes.len()), &[])?;
    inventory.emit(Universe::TypedValues, Some(0..bytes.len()), &[])?;
    if bytes.is_empty() {
        inventory.emit(Universe::LexicalTrivia, Some(0..0), &[])?;
    }
    // Unicode-scalar leaves own every original byte, including BOM, comments,
    // delimiters, escapes, indentation, CRLF and terminal whitespace. They are
    // source atoms, NOT regex-derived grammar tokens or a substitute AST.
    for (start, ch) in source.char_indices() {
        inventory.emit(
            Universe::LexicalTrivia,
            Some(start..start + ch.len_utf8()),
            &["original-source-atom"],
        )?;
    }
    for event in events {
        cancelled(cancel)?;
        // Native scanner ranges may overlap/backtrack. They remain in the
        // observation report, not the exact once-only lexical byte partition.
        if event.universe == Universe::LexicalTrivia {
            continue;
        }
        let span = match (event.start, event.end) {
            (Some(start), Some(end))
                if start <= end
                    && end <= bytes.len()
                    && source.is_char_boundary(start)
                    && source.is_char_boundary(end) =>
            {
                Some(start..end)
            }
            (None, None) => None,
            _ => {
                return Err(Error::invalid(
                    "native_span",
                    "parser observation span outside bound UTF-8 source",
                ));
            }
        };
        if event.kind.len() > 4096 {
            return Err(Error::limit("native observation kind"));
        }
        if event.path_encodings.len() != event.path.len() {
            return Err(Error::invalid(
                "native_encoding",
                "observation path encoding arity differs",
            ));
        }
        let mut path = Vec::with_capacity(event.path.len() * 2 + 2);
        path.push("pinned-parser-observation");
        path.push(event.kind.as_str());
        for (component, encoding) in event.path.iter().zip(&event.path_encodings) {
            path.push(encoding.as_str());
            path.push(component.as_str());
        }
        inventory.emit(event.universe, span, &path)?;
    }
    Ok(())
}
