// SPDX-License-Identifier: Apache-2.0
//! Closed input contract and extracted records. Source declarations remain
//! distinct from the outcomes reported by an optional verification run.
use super::{BTreeMap, BTreeSet, Result, invalid};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spec {
    pub format: String,
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub kani_tsv: Option<String>,
    pub lean_tsv: Option<String>,
    pub agreement_tsv: Option<String>,
    pub requirements_md: Option<String>,
    pub assurance_case_json: Option<String>,
    #[serde(default)]
    pub source_links: BTreeMap<String, String>,
    #[serde(default = "yes")]
    pub require_complete_coverage: bool,
    pub units: Vec<Unit>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Unit {
    pub id: String,
    pub title: String,
    pub layer: String,
    pub summary: String,
    #[serde(default)]
    pub invariants_math: Vec<String>,
    #[serde(default)]
    pub composes_with: Vec<Edge>,
    #[serde(default)]
    pub lean_modules: Vec<String>,
    #[serde(default)]
    pub rust_sources: Vec<Source>,
    #[serde(default)]
    pub agreement_kinds: Vec<String>,
    #[serde(default)]
    pub requirements: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edge {
    pub to: String,
    pub label: String,
    pub rationale: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Source {
    pub path: String,
    #[serde(default)]
    pub kani_prefixes: Vec<String>,
    #[serde(default)]
    pub kani_harnesses: Vec<String>,
    #[serde(default = "yes")]
    pub include_in_file_kani: bool,
    #[serde(default)]
    pub agreement_tests: Vec<String>,
}

impl Unit {
    pub(super) fn paths(&self) -> impl Iterator<Item = &str> {
        self.lean_modules
            .iter()
            .map(String::as_str)
            .chain(self.rust_sources.iter().map(|s| s.path.as_str()))
    }
}

fn check_names(names: &[String], field: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    for name in names {
        if name.trim().is_empty()
            || name.len() > 512
            || name.chars().any(char::is_control)
            || !seen.insert(name)
        {
            return Err(invalid(format!(
                "{field}: supply distinct nonempty names of at most 512 bytes"
            )));
        }
    }
    Ok(())
}

impl Spec {
    pub(super) fn validate(&self) -> Result<()> {
        if self.format != "regen.formalization-spec/1"
            || self.title.trim().is_empty()
            || self.units.is_empty()
        {
            return Err(invalid(
                "supply regen.formalization-spec/1 with a title and at least one unit",
            ));
        }
        if self.id.is_empty()
            || self.id.len() > 52
            || !self
                .id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return Err(invalid(
                "use a spec ID of 1 to 52 ASCII letters, digits, hyphens or underscores for the composition book",
            ));
        }
        if self.units.len() > 288 {
            return Err(invalid(
                "more than 288 units; split the composition into diagram books",
            ));
        }
        for (path, target) in &self.source_links {
            if !regen_core::portable_path(path) || !regen_core::portable_path(target) {
                return Err(invalid(format!(
                    "{path}: use a root-relative source and a relative guide link without parent steps"
                )));
            }
        }
        let mut previous = "";
        for unit in &self.units {
            let id = &unit.id;
            if !regen_core::valid_id(id) || id.len() > 26 || id.as_str() <= previous {
                return Err(invalid(format!(
                    "{id}: supply unique unit IDs up to 26 bytes in ascending order"
                )));
            }
            previous = id;
            if [&unit.title, &unit.layer, &unit.summary]
                .iter()
                .any(|s| s.trim().is_empty())
            {
                return Err(invalid(format!("{id}: supply a title, layer and summary")));
            }
            if unit.summary.chars().count() > 4096
                || unit.title.len() > 4096
                || unit.layer.len() > 4096
            {
                return Err(invalid(format!(
                    "{id}: shorten the summary to 4096 characters and title and layer to 4096 bytes each"
                )));
            }
            for edge in &unit.composes_with {
                if self.units.iter().all(|u| u.id != edge.to)
                    || edge.label.trim().is_empty()
                    || edge.rationale.trim().is_empty()
                {
                    return Err(invalid(format!(
                        "{id}: declare the target {} and supply its label and rationale",
                        edge.to
                    )));
                }
            }
            for tex in &unit.invariants_math {
                regen_render::mathml::render_display(tex)
                    .map_err(|e| invalid(format!("{id} invariants_math: {e}")))?;
                if tex.contains('$') || tex.trim().lines().any(|s| s.trim().is_empty()) {
                    return Err(invalid(format!(
                        "{id}: omit dollar delimiters and blank lines inside invariants_math"
                    )));
                }
            }
            check_names(&unit.requirements, "requirements")?;
            check_names(&unit.agreement_kinds, "agreement_kinds")?;
            let mut paths = BTreeSet::new();
            for path in unit.paths() {
                if !regen_core::portable_path(path) || !paths.insert(path) {
                    return Err(invalid(format!(
                        "{id}: supply distinct root-relative source paths, found {path:?}"
                    )));
                }
            }
            for rust in &unit.rust_sources {
                check_names(&rust.kani_prefixes, "kani_prefixes")?;
                check_names(&rust.kani_harnesses, "kani_harnesses")?;
                check_names(&rust.agreement_tests, "agreement_tests")?;
            }
        }
        Ok(())
    }
}

#[derive(Default, Serialize)]
pub(super) struct Scope {
    pub summary: String,
    pub modelled: String,
    pub not_modelled: String,
}

pub(super) fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Scope {
    pub(super) fn parse(comment: &str) -> Self {
        let mut scope = Self::default();
        let mut part = Some(&mut scope.summary);
        for line in comment.trim().lines().map(str::trim) {
            let text = if let Some(value) = line.strip_prefix("Modelled:") {
                part = Some(&mut scope.modelled);
                value
            } else if let Some(value) = line.strip_prefix("Not modelled:") {
                part = Some(&mut scope.not_modelled);
                value
            } else if line.is_empty()
                || ["Implements:", "Lean:", "Verifies:"]
                    .iter()
                    .any(|tag| line.starts_with(tag))
            {
                part = None;
                continue;
            } else {
                line
            };
            if let Some(field) = &mut part {
                if !field.is_empty() {
                    field.push(' ');
                }
                field.push_str(text.trim());
            }
        }
        scope
    }
}

#[derive(Default, Serialize)]
pub(super) struct Lean {
    pub path: String,
    #[serde(flatten)]
    pub scope: Scope,
    pub imports: Vec<String>,
    pub namespaces: Vec<String>,
    pub declarations: Vec<Declaration>,
}

#[derive(Serialize)]
pub(super) struct Declaration {
    pub name: String,
    pub kind: String,
    pub line: usize,
    pub meaning: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposition_math: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<LeanResult>,
}

#[derive(Serialize, Clone)]
pub(super) struct LeanResult {
    pub source: String,
    pub line: usize,
    pub declaration: String,
    pub result: String,
    pub axioms: String,
}

#[derive(Default, Serialize)]
pub(super) struct Rust {
    pub path: String,
    #[serde(flatten)]
    pub scope: Scope,
    pub implements: BTreeSet<String>,
    pub lean: Vec<String>,
    pub tests: Vec<Function>,
    pub harnesses: Vec<Harness>,
}

#[derive(Default, Serialize)]
pub(super) struct Function {
    pub name: String,
    pub line: Option<usize>,
    pub doc: String,
    pub verifies: BTreeSet<String>,
}

#[derive(Default, Serialize)]
pub(super) struct Harness {
    #[serde(flatten)]
    pub function: Function,
    #[serde(skip)]
    pub qualified: String,
    pub unwind: Option<u64>,
    pub cover_invocations: usize,
    pub selections: Vec<Selection>,
    pub satisfied_covers: u64,
}

#[derive(Serialize, Clone)]
pub(super) struct Selection {
    pub harness: String,
    pub job: String,
    pub workspace: String,
    pub property: String,
    pub domain: String,
    pub unwind: String,
    pub result: String,
    pub satisfied_covers: u64,
}

#[derive(Serialize, Clone)]
pub(super) struct Agreement {
    pub kind: String,
    pub cases: u64,
    pub disagreements: u64,
    pub enumerated_domain: String,
}

#[derive(Default, Serialize, Clone)]
pub(super) struct Requirement {
    pub title: String,
    pub shall: String,
    pub acceptance: String,
    pub strength: String,
}

#[derive(Serialize, Default)]
pub(super) struct Record {
    pub lean: Vec<Lean>,
    pub rust: Vec<Rust>,
    pub agreements: Vec<Agreement>,
    pub traced_requirements: BTreeMap<String, Requirement>,
    pub gsn_nodes: BTreeSet<String>,
}

#[derive(Default, Serialize)]
pub(super) struct Counts {
    pub units: usize,
    pub lean_theorems: usize,
    pub conformance_cases: u64,
    pub kani_harnesses: usize,
    pub kani_selections: usize,
    pub agreement_suites: usize,
}

impl Counts {
    pub(super) fn add(&mut self, r: &Record) -> Result<()> {
        self.units += 1;
        self.lean_theorems += r
            .lean
            .iter()
            .flat_map(|m| &m.declarations)
            .filter(|d| d.kind == "theorem")
            .count();
        for src in &r.rust {
            self.agreement_suites += src.tests.len();
            self.kani_harnesses += src.harnesses.len();
            self.kani_selections += src
                .harnesses
                .iter()
                .map(|h| h.selections.len())
                .sum::<usize>();
        }
        for a in &r.agreements {
            self.conformance_cases = self
                .conformance_cases
                .checked_add(a.cases)
                .ok_or_else(|| invalid("case total exceeds u64; split the agreement table"))?;
        }
        Ok(())
    }
}
