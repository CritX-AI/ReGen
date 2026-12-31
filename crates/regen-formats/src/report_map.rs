// SPDX-License-Identifier: Apache-2.0
//! Select typed report rows and retain their original byte ranges.
use regen_core::{
    Cancellation, Error, MapLimit, Result,
    contracts::{DiagnosticPhase, Limits},
};
use serde::Serialize;
use serde_json::Value;
use std::{collections::BTreeMap, ops::Range};
mod grammar;
pub mod industrial;
#[cfg(feature = "xml")]
mod junit;
mod lines;
mod native;
mod region;
mod template;
mod verification;
use grammar::{Path, Plan, Slot, Step};
pub use industrial::{BuiltinFormat, COVERAGE_REPORT_FORMAT, coverage_report, map_builtin};
use native::Node;
pub use template::Item;
#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MapLimits {
    pub mapping_bytes: usize,
    pub report_bytes: usize,
    pub steps: usize,
    pub rows: usize,
    /// Selector visits, member comparisons, repeated headers, used source bytes and addressed line bytes.
    pub work: usize,
    pub output_bytes: usize,
}
impl Default for MapLimits {
    fn default() -> Self {
        Self {
            mapping_bytes: 64 << 10,
            report_bytes: 4 << 20,
            steps: 64,
            rows: 100_000,
            work: 16_000_000,
            output_bytes: 8 << 20,
        }
    }
}
#[derive(Debug, Serialize)]
pub struct Selected {
    pub value: Value,
    pub bytes: Range<usize>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub member_bytes: BTreeMap<String, Range<usize>>,
}
pub type Fields = BTreeMap<String, Selected>;
#[derive(Debug)]
pub struct Row {
    sarif: bool,
    #[cfg(feature = "xml")]
    implicit: Option<junit::Implicit>,
    pub run_index: Option<usize>,
    pub non_file_locations: usize,
    pub bytes: Range<usize>,
    pub fields: Fields,
    pub locations: Vec<Fields>,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub limits: MapLimits,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<region::Source>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub column_units: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub newline_rules: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failed_invocations: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub junit_line_base: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub junit_implicit_pass: Option<&'static str>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub ignored_case_children: BTreeMap<String, usize>,
    pub format: &'static str,
    pub dialect: String,
    pub rows: Vec<Row>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion: Option<Selected>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_subjects: Option<Vec<Selected>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omissions: Option<Vec<Selected>>,
}
impl Report {
    fn empty(dialect: String, limits: MapLimits) -> Self {
        Self {
            format: "regen.mapped-report/1",
            limits,
            sources: Vec::new(),
            column_units: Vec::new(),
            newline_rules: Vec::new(),
            failed_invocations: Vec::new(),
            junit_line_base: None,
            junit_implicit_pass: None,
            ignored_case_children: BTreeMap::new(),
            dialect,
            rows: Vec::new(),
            completion: None,
            completed_subjects: None,
            omissions: None,
        }
    }
}
fn context(mut e: Error, line: usize, at: Option<usize>) -> Error {
    let at = at.filter(|_| e.disposition != regen_core::contracts::Disposition::Cancelled);
    e.mapping_line = Some(line);
    e.offset = at.map(|n| n as u64);
    let location = at.map_or_else(String::new, |n| format!(", input byte {n}"));
    let mut message = format!("mapping line {line}{location}: ");
    for ch in e.message.chars() {
        // Leave room for one escaped control and the visible cut.
        if message.len() >= 390 {
            message.push('…');
            break;
        }
        if ch.is_control() {
            message.extend(ch.escape_default());
        } else {
            message.push(ch);
        }
    }
    e.message = message;
    e
}
fn fault(code: &'static str, line: usize, at: Option<usize>, msg: &str) -> Error {
    context(Error::invalid(code, msg), line, at)
}
fn limit(line: usize, at: Option<usize>, name: MapLimit) -> Error {
    context(Error::mapping_limit(name), line, at)
}
struct Eval<'a> {
    limits: &'a MapLimits,
    cancel: &'a dyn Cancellation,
    remaining: usize,
    work: std::cell::Cell<usize>,
    sources: &'a BTreeMap<String, Vec<u8>>,
    used: BTreeMap<String, region::Source>,
    bases: BTreeMap<String, Option<String>>,
    lines: BTreeMap<String, lines::Lines<'a>>,
}
impl<'a> Eval<'a> {
    fn new(
        limits: &'a MapLimits,
        sources: &'a BTreeMap<String, Vec<u8>>,
        cancel: &'a dyn Cancellation,
    ) -> Self {
        Self {
            limits,
            cancel,
            remaining: limits.output_bytes,
            work: limits.work.into(),
            sources,
            used: BTreeMap::new(),
            bases: BTreeMap::new(),
            lines: BTreeMap::new(),
        }
    }
}
impl Eval<'_> {
    fn visit(&self, line: usize, node: Node<'_>) -> Result<()> {
        crate::source::check_cancel(self.cancel).map_err(|e| context(e, line, None))?;
        self.work.set(
            self.work
                .get()
                .checked_sub(1)
                .ok_or_else(|| limit(line, node.start(), MapLimit::Work))?,
        );
        Ok(())
    }
    fn charge(&mut self, n: usize, line: usize, at: Option<usize>) -> Result<()> {
        self.remaining = self
            .remaining
            .checked_sub(n)
            .ok_or_else(|| limit(line, at, MapLimit::OutputBytes))?;
        Ok(())
    }
    fn select<'a>(
        &self,
        p: &Path,
        base: Node<'a>,
        array: bool,
        optional: bool,
    ) -> Result<Vec<Node<'a>>> {
        let mut nodes = vec![base];
        let mut iter = false;
        let each = |n: Node<'a>, out: &mut Vec<Node<'a>>| -> Result<()> {
            let at = n.start();
            let len = n
                .len()
                .ok_or_else(|| fault("mapping_expected_array", p.line, at, "expected an array"))?;
            if len > self.limits.rows.saturating_sub(out.len()) {
                return Err(limit(p.line, at, MapLimit::Rows));
            }
            for i in 0..len {
                self.visit(p.line, n)?;
                if let Some(child) = n.at(i) {
                    out.push(child);
                }
            }
            Ok(())
        };
        for step in &p.steps {
            let mut next = Vec::new();
            for node in nodes {
                self.visit(p.line, node)?;
                match step {
                    Step::Key(k) => match node.key(k, || self.visit(p.line, node))? {
                        Some(v) if optional && v.is_null() => (),
                        Some(v) => next.push(v),
                        None if optional && node.object() => (),
                        None => {
                            return Err(fault(
                                "mapping_missing_member",
                                p.line,
                                node.start(),
                                &format!("missing member {k}"),
                            ));
                        }
                    },
                    Step::Each => {
                        each(node, &mut next)?;
                        iter = true;
                    }
                    Step::Filter(k, v) => {
                        if !node.object() {
                            return Err(fault(
                                "mapping_filter_object",
                                p.line,
                                node.start(),
                                "a filter needs an object; iterate with [*] first",
                            ));
                        }
                        if let Some(n) = node.key(k, || self.visit(p.line, node))? {
                            if n.object() || n.len().is_some() {
                                return Err(fault(
                                    "mapping_filter_scalar",
                                    p.line,
                                    n.start(),
                                    &format!("filter member {k} is not a scalar"),
                                ));
                            }
                            if n.matches(v, p.line)? {
                                next.push(node);
                            }
                        }
                    }
                }
            }
            nodes = next;
        }
        if array && !iter {
            let mut out = Vec::new();
            for n in nodes {
                each(n, &mut out)?;
            }
            Ok(out)
        } else {
            Ok(nodes)
        }
    }
    fn collection(&mut self, node: Node<'_>, slot: &Slot) -> Result<Selected> {
        let line = slot.path.line;
        let bytes = node.selected_span(line)?;
        let len = node.len().ok_or_else(|| {
            fault(
                "mapping_expected_array",
                line,
                node.start(),
                "supply an array",
            )
        })?;
        let mut values = Vec::new();
        let mut member_bytes = BTreeMap::new();
        for i in 0..len {
            self.visit(line, node)?;
            let element = node.at(i).ok_or_else(|| {
                fault(
                    "mapping_type",
                    line,
                    node.start(),
                    "expected an array element",
                )
            })?;
            let mut string = |this: &mut Self, n: Node<'_>, pointer: String| -> Result<Value> {
                let span = n.selected_span(line)?;
                this.charge(64 + span.len(), line, n.start())?;
                member_bytes.insert(pointer, span);
                n.scalar(this.limits, this.cancel)?
                    .filter(Value::is_string)
                    .ok_or_else(|| fault("mapping_type", line, n.start(), "expected a string"))
            };
            if slot.kind == "strings" {
                values.push(string(self, element, format!("/{i}"))?);
            } else {
                if !element.object() {
                    return Err(fault(
                        "mapping_type",
                        line,
                        element.start(),
                        "supply a suppression object",
                    ));
                }
                let mut object = serde_json::Map::new();
                for key in ["kind", "status", "justification"] {
                    // SARIF 2.1.0 §3.35: keep only the suppression state and its explanation.
                    if let Some(n) = element.key(key, || self.visit(line, element))? {
                        object.insert(key.into(), string(self, n, format!("/{i}/{key}"))?);
                    } else if key == "kind" {
                        return Err(fault(
                            "mapping_missing_member",
                            line,
                            element.start(),
                            "supply suppression.kind",
                        ));
                    }
                }
                values.push(Value::Object(object));
            }
        }
        Ok(Selected {
            value: Value::Array(values),
            bytes,
            member_bytes,
        })
    }
    fn fingerprints(&mut self, node: Node<'_>, slot: &Slot) -> Result<Selected> {
        let line = slot.path.line;
        let bytes = node.selected_span(line)?;
        let Node::Json(jnode, base) = node else {
            return Err(fault(
                "mapping_type",
                line,
                node.start(),
                "supply a JSON object of string fingerprints",
            ));
        };
        let crate::json::Kind::Object(entries) = &jnode.kind else {
            return Err(fault(
                "mapping_type",
                line,
                node.start(),
                "supply a JSON object of string fingerprints",
            ));
        };
        let mut map = serde_json::Map::new();
        let mut member_bytes = BTreeMap::new();
        for entry in entries {
            let child = Node::Json(&entry.value, base);
            self.visit(line, child)?;
            let span = child.selected_span(line)?;
            self.charge(64 + entry.key.len() + span.len(), line, child.start())?;
            let val = child
                .scalar(self.limits, self.cancel)?
                .filter(Value::is_string)
                .ok_or_else(|| {
                    fault(
                        "mapping_type",
                        line,
                        child.start(),
                        "partialFingerprints values must be strings",
                    )
                })?;
            member_bytes.insert(format!("/{}", entry.key), span);
            map.insert(entry.key.to_string(), val);
        }
        Ok(Selected {
            value: Value::Object(map),
            bytes,
            member_bytes,
        })
    }
    fn values(&mut self, s: &Slot, base: Node<'_>, many: bool) -> Result<Vec<Selected>> {
        let nodes = self.select(&s.path, base, false, s.optional)?;
        let line = s.path.line;
        let at = base.start();
        if !many && (nodes.len() > 1 || (nodes.is_empty() && !s.optional)) {
            return Err(fault(
                "mapping_cardinality",
                line,
                at,
                "expected exactly one selected scalar",
            ));
        }
        nodes
            .into_iter()
            .map(|n| {
                if s.kind == "fingerprints" {
                    return self.fingerprints(n, s);
                }
                if matches!(s.kind.as_str(), "strings" | "suppressions") {
                    return self.collection(n, s);
                }
                let bytes = n.selected_span(line)?;
                let at = Some(bytes.start);
                let invalid = || fault("mapping_type", line, at, &format!("expected {}", s.kind));
                let mut value = n
                    .scalar(self.limits, self.cancel)
                    .map_err(|e| context(e, line, at))?
                    .ok_or_else(invalid)?;
                if !match s.kind.as_str() {
                    "boolean" => value.is_boolean(),
                    "integer" => value
                        .as_number()
                        .is_some_and(|v| !v.as_str().contains(['.', 'e', 'E'])),
                    _ => value.is_string(),
                } {
                    return Err(invalid());
                }
                if let Some(translate) = &s.translate {
                    let converted = translate
                        .get(value.as_str().unwrap_or_default())
                        .ok_or_else(|| {
                            fault("mapping_unmapped_value", line, at, "unmapped enum value")
                        })?;
                    self.charge(converted.len(), line, at)?;
                    value = Value::String(converted.clone());
                }
                self.charge(
                    64 + value.as_str().map_or_else(
                        || value.as_number().map_or(0, |v| v.as_str().len()),
                        str::len,
                    ),
                    line,
                    at,
                )?;
                Ok(Selected {
                    value,
                    bytes,
                    member_bytes: BTreeMap::new(),
                })
            })
            .collect()
    }
    fn fields(
        &mut self,
        fields: &BTreeMap<String, Slot>,
        n: Node<'_>,
        group: Node<'_>,
    ) -> Result<Fields> {
        let mut out = Fields::new();
        for (k, s) in fields {
            if let Some(v) = self
                .values(s, if s.run_relative { group } else { n }, false)?
                .pop()
            {
                self.charge(k.len(), s.path.line, n.start())?;
                out.insert(k.clone(), v);
            }
        }
        Ok(out)
    }
    fn column_unit(
        &mut self,
        slot: &Slot,
        group: Node<'_>,
        report: &mut Report,
    ) -> Result<Option<Selected>> {
        let selected = self.values(slot, group, false)?.pop();
        if let Some(v) = &selected
            && !matches!(
                v.value.as_str(),
                Some("utf16CodeUnits" | "unicodeCodePoints")
            )
        {
            return Err(fault(
                "mapping_column_unit",
                slot.path.line,
                Some(v.bytes.start),
                "use utf16CodeUnits or unicodeCodePoints",
            ));
        }
        report.column_units.push(
            selected
                .as_ref()
                .map_or_else(|| Value::from("unit_independent"), |u| serde_json::json!(u)),
        );
        Ok(selected)
    }
    fn report_header(
        &mut self,
        dialect: String,
        run: &BTreeMap<String, Slot>,
        root: Node<'_>,
    ) -> Result<Report> {
        let mut report = Report::empty(dialect, *self.limits);
        for (k, s) in run {
            match k.as_str() {
                "completion" => report.completion = self.values(s, root, false)?.pop(),
                "omissions" => report.omissions = Some(self.values(s, root, true)?),
                _ => report.completed_subjects = Some(self.values(s, root, true)?),
            }
        }
        Ok(report)
    }
    fn group_newlines(
        &self,
        source: &str,
        line: usize,
        group: Node<'_>,
        report: &mut Report,
    ) -> Result<lines::Newlines> {
        if source != "sarif@2.1.0" {
            return Ok(lines::Newlines::Default);
        }
        let rule = self.newlines(group, line)?;
        report.newline_rules.push(rule.label());
        Ok(rule)
    }
    fn apply(&mut self, plan: Plan, root: Node<'_>) -> Result<Report> {
        let mut report = self.report_header(plan.dialect, &plan.run, root)?;
        let mut sites = 0;
        let groups = if plan.source == "sarif@2.1.0" {
            self.sarif_runs(root, plan.source_line)?
        } else {
            vec![root]
        };
        for (index, &group) in groups.iter().enumerate() {
            if plan.source == "sarif@2.1.0" {
                self.check_invocations(group, index, plan.source_line, &mut report)?;
            }
            let newlines =
                self.group_newlines(&plan.source, plan.source_line, group, &mut report)?;
            let unit = if let Some((_, _, slot)) = &plan.regions {
                self.column_unit(slot, group, &mut report)?
            } else {
                None
            };
            for n in self.select(&plan.rows, group, true, false)? {
                if report.rows.len() >= self.limits.rows {
                    return Err(limit(plan.rows.line, n.start(), MapLimit::Rows));
                }
                let bytes = n.selected_span(plan.rows.line)?;
                self.charge(64, plan.rows.line, Some(bytes.start))?;
                let fields = self.fields(&plan.fields, n, group)?;
                let (slot, allowed) = template::value_set(&report.dialect);
                if let Some(v) = fields.get(slot)
                    && !v.value.as_str().is_some_and(|v| allowed.contains(&v))
                {
                    return Err(fault(
                        "mapping_dialect_value",
                        plan.fields[slot].path.line,
                        Some(v.bytes.start),
                        &format!("{slot} must be one of {}", allowed.join(", ")),
                    ));
                }
                let mut locations = Vec::new();
                let mut non_file_locations = 0;
                if let Some((p, slots)) = &plan.sites {
                    for loc in self.select(p, n, true, false)? {
                        loc.selected_span(p.line)?;
                        if sites >= self.limits.rows {
                            return Err(limit(p.line, loc.start(), MapLimit::Rows));
                        }
                        sites += 1;
                        let f = self.fields(slots, loc, group)?;
                        let offset = |name: &str| f.get(name).and_then(|v| v.value.as_u64());
                        if !offset("byte_start")
                            .zip(offset("byte_end"))
                            .is_some_and(|(a, b)| a <= b)
                        {
                            return Err(fault(
                                "mapping_byte_range",
                                p.line,
                                loc.start(),
                                "expected ordered unsigned byte range",
                            ));
                        }
                        locations.push(f);
                    }
                } else if let Some((p, physical, _)) = &plan.regions {
                    for loc in self.select(p, n, true, true)? {
                        if sites >= self.limits.rows {
                            return Err(limit(p.line, loc.start(), MapLimit::Rows));
                        }
                        sites += 1;
                        if let Some(site) = self.region(
                            loc,
                            physical,
                            unit.as_ref().and_then(|v| v.value.as_str()),
                            newlines,
                        )? {
                            locations.push(site);
                        } else {
                            non_file_locations += 1;
                        }
                    }
                }
                let row = Row {
                    sarif: report.dialect == "sarif@2.1.0",
                    #[cfg(feature = "xml")]
                    implicit: None,
                    run_index: (plan.source == "sarif@2.1.0").then_some(index),
                    non_file_locations,
                    bytes,
                    fields,
                    locations,
                };
                #[cfg(feature = "xml")]
                let row = self.junit_row(row, n, plan.junit_line_base)?;
                report.rows.push(row);
            }
        }
        if plan.source == "sarif@2.1.0" && !self.used.is_empty() {
            for group in groups {
                self.check_artifacts(group, plan.source_line)?;
            }
        }
        report.sources = std::mem::take(&mut self.used).into_values().collect();
        Ok(report)
    }
}
/// Apply only the supplied mapping; the report cannot select a parser or policy.
pub fn apply(
    mapping: &[u8],
    raw: &[u8],
    limits: &MapLimits,
    cancel: &dyn Cancellation,
) -> Result<Report> {
    apply_with_sources(mapping, raw, &BTreeMap::new(), limits, cancel)
}
/// Apply a mapping with named artifact bytes. No path in a report opens a file.
///
/// # Errors
/// Refuses invalid mappings, reports, unbound locations and exceeded budgets.
pub fn apply_with_sources(
    mapping: &[u8],
    raw: &[u8],
    sources: &BTreeMap<String, Vec<u8>>,
    limits: &MapLimits,
    cancel: &dyn Cancellation,
) -> Result<Report> {
    compile(mapping, limits, cancel)?.apply(raw, sources, cancel)
}

/// A mapping admitted before the caller opens its report or bound files.
#[derive(Debug)]
pub struct Compiled {
    plan: Plan,
    limits: MapLimits,
}

/// Compile the selectors and check source feature availability.
///
/// # Errors
/// Returns an admission diagnostic for an invalid mapping or unavailable reader.
pub fn compile(mapping: &[u8], limits: &MapLimits, cancel: &dyn Cancellation) -> Result<Compiled> {
    let plan = grammar::compile(mapping, limits, &Limits::bounded(), cancel)
        .map_err(|e| e.in_phase(DiagnosticPhase::Admission))?;
    Ok(Compiled {
        plan,
        limits: *limits,
    })
}
impl Compiled {
    /// Whether to read supplied source bindings. Outcome-only mappings use none.
    #[must_use]
    pub fn maps_positions(&self) -> bool {
        self.plan.source != "junit" || self.plan.junit_line_base.is_some()
    }
    /// Apply the admitted mapping to supplied bytes.
    ///
    /// # Errors
    /// Refuses invalid input, unbound locations and exceeded budgets.
    pub fn apply(
        self,
        raw: &[u8],
        sources: &BTreeMap<String, Vec<u8>>,
        cancel: &dyn Cancellation,
    ) -> Result<Report> {
        let Self { plan, ref limits } = self;
        let bounds = Limits::bounded();
        let line = plan.source_line;
        if raw.len() > limits.report_bytes {
            return Err(limit(
                line,
                Some(limits.report_bytes),
                MapLimit::ReportBytes,
            ));
        }
        let error = |e: Error| {
            let at = e.offset.and_then(|n| usize::try_from(n).ok());
            context(e, line, at).in_phase(DiagnosticPhase::Input)
        };
        let mut eval = Eval::new(limits, sources, cancel);
        let report = match plan.source.as_str() {
            #[cfg(feature = "xml")]
            "junit" => {
                let d = crate::xml::Document::with_grammar(
                    raw,
                    &bounds,
                    cancel,
                    crate::xml::Grammar::Xml,
                )
                .map_err(error)?;
                let mut ignored = BTreeMap::new();
                let cases =
                    junit::cases(&d, &mut eval, &mut ignored, plan.junit_implicit_pass, line)
                        .map_err(|e| e.in_phase(DiagnosticPhase::Input))?;
                let base = plan
                    .junit_line_base
                    .map_or_else(|| Value::from("none"), |(base, _)| base.into());
                let implicit_pass = plan.junit_implicit_pass.then_some("passed");
                eval.apply(plan, Node::Junit(junit::View::Rows(&cases, raw.len())))
                    .map(|mut report| {
                        report.junit_line_base = Some(base);
                        report.junit_implicit_pass = implicit_pass;
                        report.ignored_case_children = ignored;
                        report
                    })
            }
            "json" | "sarif@2.1.0" => {
                let d = crate::json::Document::parse_with_cancel(raw, &bounds, cancel)
                    .map_err(error)?;
                eval.apply(plan, Node::Json(d.root(), 0))
            }
            "jsonl" => {
                let d = crate::jsonl::Document::parse_with_cancel(raw, &bounds, cancel)
                    .map_err(error)?;
                eval.apply(plan, Node::Lines(d.records(), raw.len()))
            }
            "yaml" => {
                let d = crate::yaml::Document::parse_with_cancel(raw, &bounds, cancel)
                    .map_err(error)?;
                eval.apply(plan, Node::Yaml(&d, d.root()))
            }
            _ => {
                let d = crate::toml::Document::parse_with_cancel(raw, &bounds, cancel)
                    .map_err(error)?;
                eval.apply(plan, Node::Toml(d.root_item(), d.source()))
            }
        }
        .map_err(|e| e.in_phase(DiagnosticPhase::Input))?;
        check_encoded_size(line, limits, cancel, &report)?;
        Ok(report)
    }
}
fn check_encoded_size(
    line: usize,
    limits: &MapLimits,
    cancel: &dyn Cancellation,
    report: &impl Serialize,
) -> Result<()> {
    // Serialized escapes and envelope members also count; count without allocating another report.
    struct Count<'a>(&'a mut usize, &'a dyn Cancellation);
    impl std::io::Write for Count<'_> {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            if self.1.is_cancelled() {
                return Err(std::io::ErrorKind::Other.into());
            }
            *self.0 = self
                .0
                .checked_sub(b.len())
                .ok_or(std::io::ErrorKind::FileTooLarge)?;
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut remaining = limits.output_bytes;
    serde_json::to_writer(Count(&mut remaining, cancel), report).map_err(|error| {
        match error.io_error_kind() {
            Some(std::io::ErrorKind::FileTooLarge) => limit(line, None, MapLimit::OutputBytes),
            Some(std::io::ErrorKind::Other) => context(
                Error::new(
                    regen_core::contracts::Disposition::Cancelled,
                    "cancelled",
                    "map cancelled",
                ),
                line,
                None,
            ),
            _ => fault("internal_result", line, None, &error.to_string()),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_unlocated_toml_row() -> std::result::Result<(), Box<dyn std::error::Error>> {
        // Select a row without supplying its source bytes.
        let doc = crate::toml::Document::parse(b"[[a]]\nx=1", &Limits::bounded())?;
        let limits = MapLimits::default();
        let cancel = &regen_core::NeverCancel;
        let plan = grammar::compile(
            b"source='toml'\ndialect='junit'\nrows='$.a'\n[fields]",
            &limits,
            &Limits::bounded(),
            cancel,
        )
        .unwrap();
        let err = Eval {
            limits: &limits,
            cancel,
            remaining: limits.output_bytes,
            work: limits.work.into(),
            sources: &BTreeMap::new(),
            used: BTreeMap::new(),
            bases: BTreeMap::new(),
            lines: BTreeMap::new(),
        }
        .apply(plan, Node::Toml(doc.root_item(), ""))
        .err()
        .ok_or("accepted a row without source bytes")?;
        assert_eq!(
            (err.code, err.mapping_line, err.offset),
            ("mapping_no_span", Some(3), None)
        );
        Ok(())
    }

    #[test]
    fn byte_regions_do_not_decode_the_artifact()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mapping = b"source='json'\ndialect='sarif@2.1.0'\nrows='$.rows'\n[fields]\n[regions]\nrows='sites'\nphysical_location='at'\ncolumn_kind={select='$.unit:string',optional=true}";
        let raw = br#"{"rows":[{"sites":[{"at":{"artifactLocation":{"uri":"blob"},"region":{"byteOffset":0,"byteLength":1}}}]}]}"#;
        let files = BTreeMap::from([("blob".into(), vec![0xff])]);
        let report = apply_with_sources(
            mapping,
            raw,
            &files,
            &MapLimits::default(),
            &regen_core::NeverCancel,
        )?;
        let value = serde_json::to_value(report)?;
        assert_eq!(
            value.pointer("/rows/0/result/locations/0/physicalLocation/region/byteLength"),
            Some(&Value::from(1))
        );
        Ok(())
    }
}
