// SPDX-License-Identifier: Apache-2.0
//! Join the recorded selections to declarations, preserving row identity
//! across workspaces. Coverage is checked against the original rows.
use super::{BTreeMap, BTreeSet, Inputs, Result, invalid, model::*};
use serde::Deserialize;

struct Row<'a> {
    path: &'a str,
    line: usize,
    fields: BTreeMap<&'a str, &'a str>,
}

impl<'a> Row<'a> {
    fn get(&self, names: &[&str]) -> &'a str {
        names
            .iter()
            .find_map(|name| self.fields.get(name).copied())
            .unwrap_or_default()
    }

    fn required(&self, field: &str) -> Result<&'a str> {
        let value = self.get(&[field]);
        if value.is_empty() {
            return Err(invalid(format!(
                "{}:{}: supply {field}",
                self.path, self.line
            )));
        }
        Ok(value)
    }

    fn number(&self, field: &str) -> Result<u64> {
        self.required(field)?.parse().map_err(|_error| {
            invalid(format!(
                "{}:{}: supply an unsigned integer for {field}",
                self.path, self.line
            ))
        })
    }
}

fn table<T>(
    inputs: &mut Inputs<'_>,
    path: Option<&str>,
    fields: &[&str],
    parse: fn(&Row<'_>) -> Result<Option<T>>,
) -> Result<Vec<T>> {
    let Some(path) = path else {
        return Ok(Vec::new());
    };
    let text = inputs.read(path)?;
    let mut lines = text.lines();
    let header = lines.next().unwrap_or_default();
    let names: Vec<_> = header.split('\t').take(65).map(str::trim).collect();
    if names.len() > 64
        || names.contains(&"")
        || names.iter().collect::<BTreeSet<_>>().len() != names.len()
    {
        return Err(invalid(format!(
            "{path}: supply 1 to 64 distinct TSV column names"
        )));
    }
    for field in fields {
        if !names.contains(field) {
            return Err(invalid(format!("{path}: missing {field} column")));
        }
    }
    let mut rows = Vec::new();
    for (index, line) in lines.enumerate() {
        let number = index + 2;
        if number > 65_537 || line.len() > 65_536 {
            return Err(invalid(format!(
                "{path}:{number}: split the TSV at 65536 rows or 65536 bytes per row"
            )));
        }
        let mut values = line.split('\t').map(str::trim);
        let fields: BTreeMap<_, _> = names.iter().copied().zip(values.by_ref()).collect();
        if fields.len() != names.len() || values.next().is_some() {
            return Err(invalid(format!(
                "{path}:{number}: supply exactly {} tab-separated fields",
                names.len()
            )));
        }
        if let Some(record) = parse(&Row {
            path,
            line: number,
            fields,
        })? {
            rows.push(record);
        }
    }
    Ok(rows)
}

fn theorem(row: &Row<'_>) -> Result<Option<LeanResult>> {
    let name = row.required("declaration")?;
    let kind = row.get(&["kind", "declaration_kind"]);
    if !matches!(kind, "" | "theorem")
        || (kind.is_empty() && name == "example")
        || ["def ", "abbrev ", "inductive ", "structure "]
            .iter()
            .any(|prefix| name.starts_with(prefix))
    {
        return Ok(None);
    }
    let location = row.get(&["source:line", "source"]);
    let (source, number) = location
        .rsplit_once(':')
        .unwrap_or((location, row.get(&["line"])));
    let source = source.replace('\\', "/");
    let source = source.trim_start_matches("./");
    let line = number
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| {
            invalid(format!(
                "{}:{}: supply source:line with a positive line number",
                row.path, row.line
            ))
        })?;
    if source.is_empty() || source.split('/').any(|p| p == "..") {
        return Err(invalid(format!(
            "{}:{}: supply a normalized Lean source path",
            row.path, row.line
        )));
    }
    Ok(Some(LeanResult {
        source: source.into(),
        line,
        declaration: name.strip_prefix("theorem ").unwrap_or(name).into(),
        result: row.required("result")?.into(),
        axioms: row.get(&["axioms"]).into(),
    }))
}

fn selection(row: &Row<'_>) -> Result<Option<Selection>> {
    let covers = row.get(&[
        "satisfied_covers",
        "covers_satisfied",
        "covers",
        "cover_satisfied",
        "cover_count",
    ]);
    let satisfied_covers = match covers {
        "" | "-" => 0,
        n => n
            .split_once('/')
            .map_or(n, |(part, _)| part)
            .parse()
            .map_err(|_error| {
                invalid(format!(
                    "{}:{}: supply a numeric satisfied cover count",
                    row.path, row.line
                ))
            })?,
    };
    Ok(Some(Selection {
        harness: row.required("harness")?.into(),
        job: row.get(&["job"]).into(),
        workspace: row.get(&["workspace", "selection"]).into(),
        property: row.get(&["property"]).into(),
        domain: row.get(&["domain", "bounded_domain"]).into(),
        unwind: row.get(&["unwind", "unwind_bound"]).into(),
        result: row.get(&["result", "verdict", "status"]).into(),
        satisfied_covers,
    }))
}

fn agreement(row: &Row<'_>) -> Result<Option<Agreement>> {
    let kind = row.required("kind")?.to_owned();
    let disagreements = row.number("disagreements")?;
    if disagreements != 0 {
        return Err(invalid(format!(
            "{}:{}: resolve {disagreements} disagreements in {kind}",
            row.path, row.line
        )));
    }
    Ok(Some(Agreement {
        kind,
        cases: row.number("cases")?,
        disagreements,
        enumerated_domain: row.required("enumerated_domain")?.into(),
    }))
}

fn requirements(text: &str) -> Result<BTreeMap<String, Requirement>> {
    let mut result = BTreeMap::<String, Requirement>::new();
    let mut table = false;
    for line in text.lines().map(str::trim) {
        if let Some((id, title)) = line.strip_prefix("### ").and_then(|s| s.split_once(" — ")) {
            let item = result.entry(id.trim_matches('`').to_owned()).or_default();
            if !item.title.is_empty() {
                return Err(invalid(format!("duplicate requirement heading {id}")));
            }
            item.title = title.into();
        }
        if !line.starts_with('|') {
            table = false;
            continue;
        }
        let mut cells = Vec::new();
        let mut tail = line.trim_matches('|');
        for _ in 0..4 {
            let at = tail
                .match_indices('|')
                .find(|(i, _)| !tail.split_at(*i).0.ends_with('\\'))
                .map(|(i, _)| i);
            let Some(at) = at else {
                break;
            };
            let (cell, rest) = tail.split_at(at);
            cells.push(cell.trim());
            tail = rest.split_at(1).1;
        }
        cells.push(tail.trim());
        if cells == ["ID", "Shall", "Acceptance", "Strength"] {
            table = true;
            continue;
        }
        if !table {
            continue;
        }
        let [id, shall, acceptance, strength] = cells.as_slice() else {
            return Err(invalid(
                "supply ID, Shall, Acceptance and Strength in each requirements table row",
            ));
        };
        if id.trim_matches([':', '-']).is_empty() {
            continue;
        }
        let id = id.trim_matches('`');
        let item = result.entry(id.into()).or_default();
        if !item.shall.is_empty() {
            return Err(invalid(format!("duplicate requirement row {id}")));
        }
        item.shall = shall.replace(r"\|", "|");
        item.acceptance = acceptance.replace(r"\|", "|");
        item.strength = strength.replace(r"\|", "|");
    }
    Ok(result)
}

#[derive(Deserialize)]
struct Case {
    format: String,
    nodes: Vec<Node>,
    #[serde(default)]
    links: Vec<Link>,
}
#[derive(Deserialize)]
struct Node {
    id: String,
    evidence: Option<Citation>,
    #[serde(default)]
    cites: Vec<Citation>,
}
#[derive(Deserialize)]
struct Citation {
    path: String,
}
#[derive(Deserialize)]
struct Link {
    kind: String,
    from: String,
    to: String,
}

#[derive(Default)]
struct Trace {
    nodes: BTreeMap<String, BTreeSet<String>>,
    parents: BTreeMap<String, BTreeSet<String>>,
}

impl Trace {
    fn from_case(case: Case) -> Result<Self> {
        if !matches!(
            case.format.as_str(),
            "critx.assurance-case/1" | "critx.assurance-case/2"
        ) {
            return Err(invalid(
                "supply critx.assurance-case/1 or critx.assurance-case/2",
            ));
        }
        let mut trace = Self::default();
        for node in case.nodes {
            if !regen_core::valid_id(&node.id) {
                return Err(invalid(
                    "supply assurance node IDs of 1 to 128 portable bytes",
                ));
            }
            let citations = if node.id.starts_with("Sn") {
                node.evidence.into_iter().collect()
            } else if node.id.starts_with('C') {
                node.cites
            } else {
                continue;
            };
            for cite in citations {
                trace
                    .nodes
                    .entry(cite.path)
                    .or_default()
                    .insert(node.id.clone());
            }
        }
        for link in case.links {
            if matches!(link.kind.as_str(), "supported_by" | "in_context_of")
                && link.from.starts_with('G')
            {
                trace.parents.entry(link.to).or_default().insert(link.from);
            }
        }
        Ok(trace)
    }

    fn references(&self, unit: &Unit, remaining: &mut usize) -> Result<BTreeSet<String>> {
        let mut result = BTreeSet::new();
        for id in unit
            .paths()
            .filter_map(|path| self.nodes.get(path))
            .flatten()
        {
            if !result.contains(id) {
                reserve(remaining, &[id])?;
                result.insert(id.clone());
                if let Some(goals) = self.parents.get(id) {
                    for goal in goals {
                        reserve(remaining, &[goal])?;
                        result.insert(goal.clone());
                    }
                }
            }
        }
        Ok(result)
    }
}

// One row can be selected by several units. Bound the total retained copies,
// including a charge for the row and its owned strings before cloning them.
fn reserve(remaining: &mut usize, fields: &[&str]) -> Result<()> {
    let charge = fields
        .iter()
        .fold(256usize, |n, s| n.saturating_add(s.len()));
    *remaining = remaining.checked_sub(charge).ok_or_else(|| {
        invalid("joined results exceed 64 MiB; narrow selectors or split the specification")
    })?;
    Ok(())
}

pub(super) struct Evidence {
    lean: Vec<LeanResult>,
    kani: Vec<Selection>,
    agreements: Vec<Agreement>,
    requirements: Option<BTreeMap<String, Requirement>>,
    trace: Trace,
    matched_lean: BTreeSet<usize>,
    matched_kani: BTreeSet<usize>,
    matched_agreement: BTreeSet<usize>,
    comparisons: usize,
    remaining: usize,
}

fn suffix(full: &str, short: &str, separator: char) -> bool {
    full == short
        || full
            .strip_suffix(short)
            .is_some_and(|s| s.ends_with(separator))
}

impl Evidence {
    pub(super) fn load(inputs: &mut Inputs<'_>, spec: &Spec) -> Result<Self> {
        let lean = table(
            inputs,
            spec.lean_tsv.as_deref(),
            &["declaration", "result", "axioms"],
            theorem,
        )?;
        let kani = table(inputs, spec.kani_tsv.as_deref(), &["harness"], selection)?;
        let agreements = table(
            inputs,
            spec.agreement_tsv.as_deref(),
            &["kind", "cases", "disagreements", "enumerated_domain"],
            agreement,
        )?;
        let requirements = spec
            .requirements_md
            .as_ref()
            .map(|path| requirements(&inputs.read(path)?))
            .transpose()?;
        let trace = if let Some(path) = &spec.assurance_case_json {
            Trace::from_case(inputs.json(path)?)?
        } else {
            Trace::default()
        };
        Ok(Self {
            lean,
            kani,
            agreements,
            requirements,
            trace,
            matched_lean: BTreeSet::new(),
            matched_kani: BTreeSet::new(),
            matched_agreement: BTreeSet::new(),
            comparisons: 0,
            remaining: 64 << 20,
        })
    }

    fn charge(&mut self, n: usize) -> Result<()> {
        self.comparisons = self.comparisons.saturating_add(n);
        if self.comparisons > 16_777_216 {
            return Err(invalid(
                "more than 16777216 row comparisons; split the specification or result tables",
            ));
        }
        Ok(())
    }

    fn attach_lean(&mut self, module: &mut Lean) -> Result<()> {
        for decl in &mut module.declarations {
            if decl.kind != "theorem" {
                continue;
            }
            self.charge(self.lean.len())?;
            let matches = self.lean.iter().enumerate().filter(|(_, row)| {
                (suffix(&module.path, &row.source, '/') || suffix(&row.source, &module.path, '/'))
                    && (suffix(&row.declaration, &decl.name, '.')
                        || suffix(&decl.name, &row.declaration, '.'))
            });
            let mut candidates = matches.clone();
            if let Some(first) = candidates.next() {
                let (i, row) = if candidates.next().is_none() {
                    first
                } else {
                    let mut same_line = matches.filter(|(_, row)| row.line == decl.line);
                    same_line
                        .next()
                        .filter(|_| same_line.next().is_none())
                        .ok_or_else(|| {
                            invalid(format!(
                                "{}:{}: disambiguate Lean rows for {}",
                                module.path, decl.line, decl.name
                            ))
                        })?
                };
                reserve(
                    &mut self.remaining,
                    &[&row.source, &row.declaration, &row.result, &row.axioms],
                )?;
                self.matched_lean.insert(i);
                decl.evidence = Some(row.clone());
            }
        }
        Ok(())
    }

    fn attach_kani(
        &mut self,
        source: &Source,
        module: &mut Rust,
        assigned: &mut BTreeSet<usize>,
    ) -> Result<()> {
        if source.kani_prefixes.is_empty() && source.kani_harnesses.is_empty() {
            return Ok(());
        }
        self.charge(
            self.kani.len().saturating_mul(
                source
                    .kani_prefixes
                    .len()
                    .saturating_add(source.kani_harnesses.len()),
            ),
        )?;
        let mut by_name: BTreeMap<String, usize> = module
            .harnesses
            .iter()
            .enumerate()
            .map(|(i, h)| (h.function.name.clone(), i))
            .collect();
        for (i, row) in self.kani.iter().enumerate() {
            if !source
                .kani_prefixes
                .iter()
                .any(|p| row.harness.starts_with(p))
                && !source
                    .kani_harnesses
                    .iter()
                    .any(|name| name == &row.harness || name == &row.job)
            {
                continue;
            }
            if !assigned.insert(i) {
                continue;
            }
            reserve(
                &mut self.remaining,
                &[
                    &row.harness,
                    &row.job,
                    &row.workspace,
                    &row.property,
                    &row.domain,
                    &row.unwind,
                    &row.result,
                ],
            )?;
            self.matched_kani.insert(i);
            let function = row.harness.rsplit("::").next().unwrap_or(&row.harness);
            let name = if by_name.contains_key(function) {
                function
            } else {
                &row.harness
            };
            let index = *by_name.entry(name.into()).or_insert_with(|| {
                module.harnesses.push(Harness {
                    function: Function {
                        name: name.into(),
                        ..Function::default()
                    },
                    ..Harness::default()
                });
                module.harnesses.len() - 1
            });
            let harness = module
                .harnesses
                .get_mut(index)
                .ok_or_else(|| invalid("missing harness declaration"))?;
            harness.satisfied_covers =
                harness
                    .satisfied_covers
                    .checked_add(row.satisfied_covers)
                    .ok_or_else(|| invalid(format!("{}: cover total exceeds u64", row.harness)))?;
            harness.selections.push(row.clone());
        }
        if !source.include_in_file_kani {
            module.harnesses.retain(|h| !h.selections.is_empty());
        }
        Ok(())
    }

    pub(super) fn attach(&mut self, unit: &Unit, record: &mut Record) -> Result<()> {
        for module in &mut record.lean {
            self.attach_lean(module)?;
        }
        let mut ids = unit.requirements.iter().cloned().collect::<BTreeSet<_>>();
        let mut assigned = BTreeSet::new();
        for (source, module) in unit.rust_sources.iter().zip(&mut record.rust) {
            self.attach_kani(source, module, &mut assigned)?;
            ids.extend(module.implements.iter().cloned());
            for function in module
                .tests
                .iter()
                .chain(module.harnesses.iter().map(|h| &h.function))
            {
                ids.extend(function.verifies.iter().cloned());
            }
        }
        for id in ids {
            let requirement = if let Some(items) = &self.requirements {
                let item = items.get(&id).ok_or_else(|| {
                    invalid(format!(
                        "{}: declare requirement {id} in requirements_md",
                        unit.id
                    ))
                })?;
                reserve(
                    &mut self.remaining,
                    &[&item.title, &item.shall, &item.acceptance, &item.strength],
                )?;
                item.clone()
            } else {
                Requirement::default()
            };
            record.traced_requirements.insert(id, requirement);
        }
        record.gsn_nodes = self.trace.references(unit, &mut self.remaining)?;
        self.charge(
            self.agreements
                .len()
                .saturating_mul(unit.agreement_kinds.len()),
        )?;
        for kind in &unit.agreement_kinds {
            let before = record.agreements.len();
            for (i, row) in self
                .agreements
                .iter()
                .enumerate()
                .filter(|(_, a)| a.kind == *kind)
            {
                reserve(&mut self.remaining, &[&row.kind, &row.enumerated_domain])?;
                self.matched_agreement.insert(i);
                record.agreements.push(row.clone());
            }
            if before == record.agreements.len() {
                return Err(invalid(format!(
                    "{}: supply an agreement_tsv row for {kind}",
                    unit.id
                )));
            }
        }
        Ok(())
    }

    pub(super) fn check(&self) -> Result<()> {
        for (i, row) in self.lean.iter().enumerate() {
            if !self.matched_lean.contains(&i) {
                return Err(invalid(format!(
                    "unclaimed Lean theorem {} at {}:{}; assign its module to a unit",
                    row.declaration, row.source, row.line
                )));
            }
        }
        for (i, row) in self.kani.iter().enumerate() {
            if !self.matched_kani.contains(&i) {
                return Err(invalid(format!(
                    "unclaimed Kani harness {} ({}); assign a prefix, harness or job to a unit",
                    row.harness, row.job
                )));
            }
        }
        for (i, row) in self.agreements.iter().enumerate() {
            if !self.matched_agreement.contains(&i) {
                return Err(invalid(format!(
                    "unclaimed agreement kind {}; add it to agreement_kinds",
                    row.kind
                )));
            }
        }
        Ok(())
    }
}
