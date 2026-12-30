// SPDX-License-Identifier: Apache-2.0
//! A static composition book and a guide fragment from the same unit records.
use super::{BTreeMap, BTreeSet, Result, invalid, model::*};
use regen_core::{BoundedBytes, NeverCancel, contracts::Limits};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::{self, Write};

#[derive(Serialize)]
pub(super) struct Entry<'a> {
    #[serde(flatten)]
    pub unit: &'a Unit,
    #[serde(flatten)]
    pub record: Record,
    pub counts: Counts,
}

#[derive(Serialize)]
pub(super) struct Data<'a> {
    pub format: &'static str,
    pub id: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub source_links: &'a BTreeMap<String, String>,
    pub inputs: Value,
    pub require_complete_coverage: bool,
    pub summary: Counts,
    pub layers: BTreeMap<String, Counts>,
    pub units: Vec<Entry<'a>>,
}

pub(super) fn encode(value: &impl Serialize, limit: u64) -> Result<Vec<u8>> {
    let mut out = BoundedBytes::new(limit);
    serde_json::to_writer_pretty(&mut out, value)
        .map_err(|e| invalid(format!("split the formalization records: {e}")))?;
    out.write_all(b"\n").map_err(|e| invalid(e.to_string()))?;
    Ok(out.into_bytes())
}

fn short(text: &str, width: usize) -> String {
    let text = words(text);
    if text.chars().count() <= width {
        return text;
    }
    let mut out: String = text.chars().take(width - 1).collect();
    out.push('…');
    out
}

#[derive(Default)]
struct View<'a> {
    ids: BTreeSet<&'a str>,
    edges: Vec<Value>,
}

impl Data<'_> {
    pub(super) fn composition(&self) -> Result<String> {
        // Keep both endpoints with every handoff. The static book draws every
        // view, so a cross-view handoff can repeat a node without losing edges.
        let mut views = Vec::new();
        let mut now = View::default();
        let mut seen = BTreeSet::new();
        let mut serial = 0;
        for entry in &self.units {
            let from = entry.unit.id.as_str();
            for edge in &entry.unit.composes_with {
                let to = edge.to.as_str();
                let new = usize::from(!now.ids.contains(from))
                    + usize::from(!now.ids.contains(to) && to != from);
                if now.ids.len() + new > 9 || now.edges.len() == 12 {
                    views.push(std::mem::take(&mut now));
                }
                now.ids.extend([from, to]);
                seen.extend([from, to]);
                serial += 1;
                now.edges.push(json!({
                    "id":format!("handoff-{serial}"), "from":from, "to":to,
                    "label":short(&edge.label,14), "description":edge.rationale
                }));
            }
        }
        for entry in &self.units {
            let id = entry.unit.id.as_str();
            if !seen.contains(id) {
                if now.ids.len() == 9 {
                    views.push(std::mem::take(&mut now));
                }
                now.ids.insert(id);
            }
        }
        views.push(now);
        if views.len() > 32 {
            return Err(invalid(
                "split the composition into books with at most 32 architecture views",
            ));
        }
        let views = views.into_iter().enumerate().map(|(index, view)| {
            let nodes = self.units.iter()
                .filter(|e| view.ids.contains(e.unit.id.as_str()))
                .map(|entry| {
                    let u = entry.unit;
                    let c = &entry.counts;
                    let technical = format!(
                        "{} Lean theorems, {} Kani harnesses, {} cases. {}",
                        c.lean_theorems, c.kani_harnesses, c.conformance_cases, u.layer
                    );
                    json!({
                        "id":u.id, "label":short(&format!("{} {}", u.id, u.title), 26),
                        "description":u.summary, "technical": short(&technical, 160)
                    })
                }).collect::<Vec<_>>();
            json!({
                "id":format!("composition-{}",index+1), "title":format!("Composition {}",index+1),
                "description":"Each arrow names the property supplied to the receiving unit.",
                "layout":{"kind":"architecture","direction":"right"}, "size":"fit",
                "nodes":nodes, "edges":view.edges
            })
        }).collect::<Vec<_>>();
        let book = json!({
            "format":"regen.diagram/1", "id":format!("{}-composition",self.id),
            "title":short(&format!("{} composition",self.title),120),
            "description":"Formalization units and the properties they use from one another.",
            "interactive":false, "root":"composition-1", "views":views
        });
        let bytes = encode(&book, 1 << 20)?;
        regen_render::diagram::decode(&bytes, &Limits::bounded(), &NeverCancel)?;
        String::from_utf8(bytes).map_err(|e| invalid(e.to_string()))
    }

    pub(super) fn markdown(&self, book: &str) -> Result<Vec<u8>> {
        let mut out = BoundedBytes::new(32 << 20);
        self.write(&mut out, book)
            .map_err(|e| invalid(format!("split the guide fragment at 32 MiB: {e}")))?;
        Ok(out.into_bytes())
    }

    fn write(&self, out: &mut BoundedBytes, book: &str) -> io::Result<()> {
        if !self.description.is_empty() {
            writeln!(out, "{}\n", text(self.description))?;
        }
        writeln!(
            out,
            "| Layer | Units | Lean theorems | Conformance cases | Kani harnesses | Kani selections | Agreement suites |"
        )?;
        writeln!(out, "| --- | ---: | ---: | ---: | ---: | ---: | ---: |")?;
        for (layer, c) in &self.layers {
            writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} | {} |",
                text(layer),
                c.units,
                c.lean_theorems,
                c.conformance_cases,
                c.kani_harnesses,
                c.kani_selections,
                c.agreement_suites
            )?;
        }
        writeln!(out, "\n```regen-diagram\n{book}```\n")?;
        for entry in &self.units {
            let unit = entry.unit;
            let record = &entry.record;
            let c = &entry.counts;
            writeln!(out, "### {} — {}\n", unit.id, text(&unit.title))?;
            let mut trace = vec![text(&unit.layer)];
            trace.extend(unit.paths().map(|path| self.link(path, path, None)));
            trace.extend(record.traced_requirements.keys().map(|id| code(id)));
            trace.extend(record.gsn_nodes.iter().map(|id| code(id)));
            if !record.agreements.is_empty() {
                trace.push(format!("{} conformance cases", c.conformance_cases));
            }
            writeln!(out, "{}\n\n{}\n", trace.join(", "), text(&unit.summary))?;
            for tex in &unit.invariants_math {
                writeln!(out, "$${}$$\n", tex.trim())?;
            }
            scope(out, entry)?;
            writeln!(
                out,
                "<details>\n<summary>Verified properties ({} theorems, {} harnesses, {} agreement suites)</summary>\n",
                c.lean_theorems, c.kani_harnesses, c.agreement_suites
            )?;
            if c.lean_theorems > 0 {
                writeln!(
                    out,
                    "| Lean theorem | Proposition | Meaning | Result | Axioms | Source |\n| --- | --- | --- | --- | --- | --- |"
                )?;
                for module in &record.lean {
                    for d in &module.declarations {
                        if let Some(tex) = &d.proposition_math {
                            let (verdict, axioms) =
                                d.evidence.as_ref().map_or(("Unreported", "—"), |r| {
                                    (r.result.as_str(), r.axioms.as_str())
                                });
                            let source = self.link(&module.path, &module.path, Some(d.line));
                            writeln!(
                                out,
                                "| {} | ${tex}$ | {} | {} | {} | {} |",
                                code(&d.name),
                                text(&d.meaning),
                                text(verdict),
                                text(axioms),
                                source
                            )?;
                        }
                    }
                }
                writeln!(out)?;
            }
            if c.kani_harnesses > 0 {
                writeln!(
                    out,
                    "| Kani harness | Property | Verifies | Domain | Unwind | Workspaces | Satisfied covers | Result |\n| --- | --- | --- | --- | --- | --- | ---: | --- |"
                )?;
                for module in &record.rust {
                    for h in &module.harnesses {
                        let f = &h.function;
                        let link = self.link(&module.path, &f.name, f.line);
                        let property = selected(h, |s| &s.property, &f.doc);
                        let unwind = selected(
                            h,
                            |s| &s.unwind,
                            &h.unwind.map(|n| n.to_string()).unwrap_or_default(),
                        );
                        let covers = if h.selections.is_empty() {
                            format!("Unreported ({} sites)", h.cover_invocations)
                        } else {
                            h.satisfied_covers.to_string()
                        };
                        writeln!(
                            out,
                            "| {link} | {property} | {} | {} | {unwind} | {} | {covers} | {} |",
                            verifies(f),
                            selected(h, |s| &s.domain, "—"),
                            selected(h, |s| &s.workspace, "—"),
                            selected(h, |s| &s.result, "Unreported")
                        )?;
                    }
                }
                writeln!(out)?;
            }
            if !record.agreements.is_empty() {
                writeln!(
                    out,
                    "| Differential conformance | Cases | Disagreements | Enumerated domain |\n| --- | ---: | ---: | --- |"
                )?;
                for a in &record.agreements {
                    writeln!(
                        out,
                        "| {} | {} | {} | {} |",
                        code(&a.kind),
                        a.cases,
                        a.disagreements,
                        text(&a.enumerated_domain)
                    )?;
                }
                writeln!(out)?;
            }
            if c.agreement_suites > 0 {
                writeln!(
                    out,
                    "| Finite agreement suite | Property | Verifies |\n| --- | --- | --- |"
                )?;
                for module in &record.rust {
                    for test in &module.tests {
                        writeln!(
                            out,
                            "| {} | {} | {} |",
                            self.link(&module.path, &test.name, test.line),
                            text(&test.doc),
                            verifies(test)
                        )?;
                    }
                }
                writeln!(out)?;
            }
            writeln!(out, "</details>\n")?;
        }
        Ok(())
    }

    fn link(&self, path: &str, label: &str, line: Option<usize>) -> String {
        let name = code(label);
        let link = self
            .source_links
            .get(path)
            .map_or_else(|| name.clone(), |target| format!("[{name}]({target})"));
        line.map_or_else(|| link.clone(), |n| format!("{link} (line {n})"))
    }
}

fn selected(h: &Harness, field: fn(&Selection) -> &str, fallback: &str) -> String {
    let fields = h
        .selections
        .iter()
        .map(field)
        .filter(|s| !s.is_empty())
        .collect::<BTreeSet<_>>();
    if fields.is_empty() {
        text(fallback)
    } else {
        fields.into_iter().map(text).collect::<Vec<_>>().join(", ")
    }
}

fn verifies(function: &Function) -> String {
    function
        .verifies
        .iter()
        .map(|id| code(id))
        .collect::<Vec<_>>()
        .join(", ")
}

fn scope(out: &mut BoundedBytes, entry: &Entry<'_>) -> io::Result<()> {
    let mut modelled = BTreeSet::new();
    let mut excluded = BTreeSet::new();
    for scope in entry
        .record
        .lean
        .iter()
        .map(|s| &s.scope)
        .chain(entry.record.rust.iter().map(|s| &s.scope))
    {
        if !scope.modelled.is_empty() {
            modelled.insert(text(&scope.modelled));
        }
        if !scope.not_modelled.is_empty() {
            excluded.insert(text(&scope.not_modelled));
        }
    }
    if modelled.is_empty() && excluded.is_empty() && entry.unit.composes_with.is_empty() {
        return Ok(());
    }
    writeln!(out, "**Scope and composition**\n")?;
    for item in modelled {
        writeln!(out, "- **Modelled** {item}")?;
    }
    for item in excluded {
        writeln!(out, "- **Not modelled** {item}")?;
    }
    for edge in &entry.unit.composes_with {
        writeln!(
            out,
            "- {} receives {}. {}",
            code(&edge.to),
            text(&edge.label),
            text(&edge.rationale)
        )?;
    }
    writeln!(out)
}

// Source comments and titles are prose, never guide directives, links or math.
fn text(input: &str) -> String {
    let mut out = String::new();
    for c in words(input).chars() {
        if "\\|$[]<>*_~&".contains(c) || c == '`' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn code(input: &str) -> String {
    let mark = '`';
    let value = words(input).replace(mark, "′").replace('|', "∣");
    format!("{mark}{value}{mark}")
}
