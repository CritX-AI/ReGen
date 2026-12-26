// SPDX-License-Identifier: Apache-2.0
//! Bounded offline readers for industrial reports, measurements and execution traces.

use super::{
    Fields, MapLimits, Report, Row, fault, limit,
    lines::Lines,
    region::{Source, selected},
    verification,
};
use regen_core::{
    Cancellation, Error, MapLimit, Result,
    contracts::{DiagnosticPhase, Limits},
    sha256,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// Format identifier for offline coverage summaries bound to source digests.
pub const COVERAGE_REPORT_FORMAT: &str = "critx.coverage-report/1";

/// Built-in industrial report formats supported by `regen map --format <FORMAT>`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuiltinFormat {
    Lcov,
    Cobertura,
    LlvmCov,
    GccJson,
    CTestXml,
    CppcheckXml,
    ClangTidy,
    CbmcJson,
    KaniJson,
    TelemetryCsv,
    InstrumentationJsonl,
    Otr,
    CycloneDx,
}

impl BuiltinFormat {
    /// Parse a CLI format name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "lcov" => Some(Self::Lcov),
            "cobertura" => Some(Self::Cobertura),
            "llvm-cov" => Some(Self::LlvmCov),
            "gcc-json" => Some(Self::GccJson),
            "ctest-xml" => Some(Self::CTestXml),
            "cppcheck-xml" => Some(Self::CppcheckXml),
            "clang-tidy" => Some(Self::ClangTidy),
            "cbmc-json" => Some(Self::CbmcJson),
            "kani-json" => Some(Self::KaniJson),
            "telemetry-csv" => Some(Self::TelemetryCsv),
            "instrumentation-jsonl" => Some(Self::InstrumentationJsonl),
            "otr" => Some(Self::Otr),
            "cyclonedx@1.6" | "cyclonedx" => Some(Self::CycloneDx),
            _ => None,
        }
    }

    /// Canonical format label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lcov => "lcov",
            Self::Cobertura => "cobertura",
            Self::LlvmCov => "llvm-cov",
            Self::GccJson => "gcc-json",
            Self::CTestXml => "ctest-xml",
            Self::CppcheckXml => "cppcheck-xml",
            Self::ClangTidy => "clang-tidy",
            Self::CbmcJson => "cbmc-json",
            Self::KaniJson => "kani-json",
            Self::TelemetryCsv => "telemetry-csv",
            Self::InstrumentationJsonl => "instrumentation-jsonl",
            Self::Otr => "otr",
            Self::CycloneDx => "cyclonedx@1.6",
        }
    }

    /// Whether this format produces line/branch coverage data eligible for `critx.coverage-report/1`.
    #[must_use]
    pub const fn is_coverage(self) -> bool {
        matches!(self, Self::Lcov | Self::Cobertura | Self::LlvmCov)
    }
}

#[derive(Debug, Default)]
struct FileCoverage {
    path: String,
    span: Range<usize>,
    lines: BTreeMap<usize, u64>,
    declared_lf: Option<usize>,
    declared_lh: Option<usize>,
    branches: Vec<(usize, String, String, Option<u64>)>,
    declared_brf: Option<usize>,
    declared_brh: Option<usize>,
}

pub(super) fn check_size(raw: &[u8], limits: &MapLimits) -> Result<()> {
    if raw.len() > limits.report_bytes {
        return Err(limit(1, Some(limits.report_bytes), MapLimit::ReportBytes)
            .in_phase(DiagnosticPhase::Input));
    }
    Ok(())
}

fn bind_optional_source(
    path: &str,
    sources: &BTreeMap<String, Vec<u8>>,
    used: &mut BTreeMap<String, Source>,
    max_line: Option<usize>,
) -> Result<Option<String>> {
    let Some(bytes) = sources.get(path) else {
        return Ok(None);
    };
    if let Some(line_num) = max_line
        && line_num > 0
    {
        let text = std::str::from_utf8(bytes).map_err(|_err| {
            fault(
                "mapping_source_encoding",
                1,
                None,
                "bound coverage source must be UTF-8",
            )
            .in_phase(DiagnosticPhase::Input)
        })?;
        let line_count = text.lines().count().max(1);
        if line_num > line_count {
            return Err(fault(
                "coverage_line_out_of_bounds",
                1,
                None,
                &format!("reported line {line_num} exceeds bound source line count {line_count}"),
            )
            .in_phase(DiagnosticPhase::Input));
        }
    }
    let digest = sha256(bytes);
    used.entry(path.to_owned()).or_insert_with(|| Source {
        uri: path.to_owned(),
        sha256: digest.clone(),
        length: bytes.len(),
    });
    Ok(Some(digest))
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: single-pass LCOV record parser keeps record state machine cohesive"
)]
fn parse_lcov(
    raw: &[u8],
    limits: &MapLimits,
    cancel: &dyn Cancellation,
) -> Result<Vec<FileCoverage>> {
    check_size(raw, limits)?;
    let text = std::str::from_utf8(raw).map_err(|_err| {
        fault("lcov_utf8", 1, None, "LCOV input must be valid UTF-8")
            .in_phase(DiagnosticPhase::Input)
    })?;
    let mut files = Vec::new();
    let mut current: Option<FileCoverage> = None;
    let mut offset = 0usize;
    let mut work = limits.work;
    for raw_line in text.split_inclusive('\n') {
        crate::source::check_cancel(cancel)?;
        work = work.checked_sub(1).ok_or_else(|| {
            limit(1, Some(offset), MapLimit::Work).in_phase(DiagnosticPhase::Input)
        })?;
        let line_start = offset;
        let line_end = offset + raw_line.len();
        offset = line_end;
        let line = raw_line.trim_end_matches(['\r', '\n']);
        if line.is_empty() || line.starts_with("TN:") || line.starts_with('#') {
            continue;
        }
        if line == "end_of_record" {
            let mut finished = current.take().ok_or_else(|| {
                fault(
                    "lcov_syntax",
                    1,
                    Some(line_start),
                    "end_of_record without an open SF record",
                )
                .in_phase(DiagnosticPhase::Input)
            })?;
            finished.span.end = line_end;
            files.push(finished);
            continue;
        }
        let (tag, body) = line.split_once(':').ok_or_else(|| {
            fault(
                "lcov_syntax",
                1,
                Some(line_start),
                "LCOV lines must use TAG:VALUE syntax or end_of_record",
            )
            .in_phase(DiagnosticPhase::Input)
        })?;
        match tag {
            "SF" => {
                if current.is_some() {
                    return Err(fault(
                        "lcov_syntax",
                        1,
                        Some(line_start),
                        "SF started before previous record ended with end_of_record",
                    )
                    .in_phase(DiagnosticPhase::Input));
                }
                if files.len() >= limits.rows {
                    return Err(
                        limit(1, Some(line_start), MapLimit::Rows).in_phase(DiagnosticPhase::Input)
                    );
                }
                if body.trim().is_empty() {
                    return Err(fault(
                        "lcov_syntax",
                        1,
                        Some(line_start),
                        "SF path must be non-empty",
                    )
                    .in_phase(DiagnosticPhase::Input));
                }
                current = Some(FileCoverage {
                    path: body.trim().to_owned(),
                    span: line_start..line_end,
                    ..FileCoverage::default()
                });
            }
            "DA" => {
                let rec = current.as_mut().ok_or_else(|| {
                    fault("lcov_syntax", 1, Some(line_start), "DA outside SF record")
                        .in_phase(DiagnosticPhase::Input)
                })?;
                let parts: Vec<&str> = body.split(',').collect();
                let (Some(ln_s), Some(hits_s)) = (parts.first(), parts.get(1)) else {
                    return Err(
                        fault("lcov_syntax", 1, Some(line_start), "DA requires line,hits")
                            .in_phase(DiagnosticPhase::Input),
                    );
                };
                let ln = ln_s
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| {
                        fault("lcov_syntax", 1, Some(line_start), "DA line must be >= 1")
                            .in_phase(DiagnosticPhase::Input)
                    })?;
                let hits = hits_s.parse::<u64>().map_err(|_err| {
                    fault(
                        "lcov_syntax",
                        1,
                        Some(line_start),
                        "DA hits must be unsigned",
                    )
                    .in_phase(DiagnosticPhase::Input)
                })?;
                let entry = rec.lines.entry(ln).or_insert(0);
                *entry = entry.saturating_add(hits);
            }
            "BRDA" => {
                let rec = current.as_mut().ok_or_else(|| {
                    fault("lcov_syntax", 1, Some(line_start), "BRDA outside SF record")
                        .in_phase(DiagnosticPhase::Input)
                })?;
                let parts: Vec<&str> = body.split(',').collect();
                let (Some(ln_s), Some(blk), Some(br), Some(taken_s)) =
                    (parts.first(), parts.get(1), parts.get(2), parts.get(3))
                else {
                    return Err(fault(
                        "lcov_syntax",
                        1,
                        Some(line_start),
                        "BRDA requires line,block,branch,taken",
                    )
                    .in_phase(DiagnosticPhase::Input));
                };
                let ln = ln_s
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| {
                        fault("lcov_syntax", 1, Some(line_start), "BRDA line must be >= 1")
                            .in_phase(DiagnosticPhase::Input)
                    })?;
                let taken = if *taken_s == "-" {
                    Some(0)
                } else {
                    Some(taken_s.parse::<u64>().map_err(|_err| {
                        fault(
                            "lcov_syntax",
                            1,
                            Some(line_start),
                            "BRDA taken must be an unsigned integer or '-'",
                        )
                        .in_phase(DiagnosticPhase::Input)
                    })?)
                };
                rec.branches
                    .push((ln, (*blk).to_owned(), (*br).to_owned(), taken));
            }
            "LF" => {
                if let Some(rec) = current.as_mut() {
                    rec.declared_lf = Some(body.parse::<usize>().map_err(|_err| {
                        fault("lcov_syntax", 1, Some(line_start), "LF must be unsigned")
                            .in_phase(DiagnosticPhase::Input)
                    })?);
                }
            }
            "LH" => {
                if let Some(rec) = current.as_mut() {
                    rec.declared_lh = Some(body.parse::<usize>().map_err(|_err| {
                        fault("lcov_syntax", 1, Some(line_start), "LH must be unsigned")
                            .in_phase(DiagnosticPhase::Input)
                    })?);
                }
            }
            "BRF" => {
                if let Some(rec) = current.as_mut() {
                    rec.declared_brf = Some(body.parse::<usize>().map_err(|_err| {
                        fault("lcov_syntax", 1, Some(line_start), "BRF must be unsigned")
                            .in_phase(DiagnosticPhase::Input)
                    })?);
                }
            }
            "BRH" => {
                if let Some(rec) = current.as_mut() {
                    rec.declared_brh = Some(body.parse::<usize>().map_err(|_err| {
                        fault("lcov_syntax", 1, Some(line_start), "BRH must be unsigned")
                            .in_phase(DiagnosticPhase::Input)
                    })?);
                }
            }
            "FN" | "FNDA" | "FNF" | "FNH" | "VER" => {}
            _ => {
                return Err(fault(
                    "lcov_syntax",
                    1,
                    Some(line_start),
                    "Unsupported LCOV record tag",
                )
                .in_phase(DiagnosticPhase::Input));
            }
        }
    }
    if current.is_some() {
        return Err(fault(
            "lcov_syntax",
            1,
            Some(offset),
            "Unterminated LCOV SF record; missing end_of_record",
        )
        .in_phase(DiagnosticPhase::Input));
    }
    Ok(files)
}

#[cfg(feature = "xml")]
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: single-pass Cobertura XML parser traverses class/lines/line hierarchy"
)]
fn parse_cobertura(
    raw: &[u8],
    limits: &MapLimits,
    cancel: &dyn Cancellation,
) -> Result<Vec<FileCoverage>> {
    check_size(raw, limits)?;
    let bounds = Limits::bounded();
    let doc = crate::xml::Document::with_grammar(raw, &bounds, cancel, crate::xml::Grammar::Xml)
        .map_err(|e| e.in_phase(DiagnosticPhase::Input))?;
    let root = doc.element(doc.root());
    if root.name != "coverage" {
        return Err(fault(
            "cobertura_root",
            1,
            Some(root.span.start),
            "Cobertura XML root element must be <coverage>",
        )
        .in_phase(DiagnosticPhase::Input));
    }
    let mut by_file: BTreeMap<String, FileCoverage> = BTreeMap::new();
    for idx in 0..doc.elements() {
        crate::source::check_cancel(cancel)?;
        let el = doc.element(idx);
        if el.name != "class" {
            continue;
        }
        let filename = el
            .attributes
            .iter()
            .find(|a| a.name == "filename")
            .map(|a| a.value.as_ref())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                fault(
                    "cobertura_class",
                    1,
                    Some(el.span.start),
                    "<class> requires a non-empty filename attribute",
                )
                .in_phase(DiagnosticPhase::Input)
            })?;
        let entry = by_file
            .entry(filename.to_owned())
            .or_insert_with(|| FileCoverage {
                path: filename.to_owned(),
                span: el.span.clone(),
                ..FileCoverage::default()
            });
        // Inspect direct <lines>/<line> descendants under this <class>.
        for child in &el.children {
            let crate::xml::Child::Element(ci) = child else {
                continue;
            };
            let lines_group = doc.element(*ci);
            if lines_group.name != "lines" {
                continue;
            }
            for lchild in &lines_group.children {
                let crate::xml::Child::Element(li) = lchild else {
                    continue;
                };
                let entry_el = doc.element(*li);
                if entry_el.name != "line" {
                    continue;
                }
                let num = entry_el
                    .attributes
                    .iter()
                    .find(|a| a.name == "number")
                    .and_then(|a| a.value.parse::<usize>().ok())
                    .filter(|&n| n > 0)
                    .ok_or_else(|| {
                        fault(
                            "cobertura_line",
                            1,
                            Some(entry_el.span.start),
                            "<line> requires integer attribute number >= 1",
                        )
                        .in_phase(DiagnosticPhase::Input)
                    })?;
                let hits = entry_el
                    .attributes
                    .iter()
                    .find(|a| a.name == "hits")
                    .and_then(|a| a.value.parse::<u64>().ok())
                    .ok_or_else(|| {
                        fault(
                            "cobertura_line",
                            1,
                            Some(entry_el.span.start),
                            "<line> requires unsigned integer attribute hits",
                        )
                        .in_phase(DiagnosticPhase::Input)
                    })?;
                let prev = entry.lines.entry(num).or_insert(0);
                *prev = prev.saturating_add(hits);
                let is_branch = entry_el
                    .attributes
                    .iter()
                    .find(|a| a.name == "branch")
                    .is_some_and(|a| a.value.eq_ignore_ascii_case("true"));
                if is_branch
                    && let Some(cond) = entry_el
                        .attributes
                        .iter()
                        .find(|a| a.name == "condition-coverage")
                        .and_then(|a| a.value.split('(').nth(1))
                        .and_then(|rest| rest.split(')').next())
                    && let Some((hit_s, tot_s)) = cond.split_once('/')
                    && let (Ok(bh), Ok(bt)) =
                        (hit_s.trim().parse::<usize>(), tot_s.trim().parse::<usize>())
                {
                    for b_idx in 0..bt {
                        entry.branches.push((
                            num,
                            "0".to_owned(),
                            b_idx.to_string(),
                            Some(u64::from(b_idx < bh)),
                        ));
                    }
                }
            }
        }
    }
    Ok(by_file.into_values().collect())
}

fn parse_llvm_cov(
    raw: &[u8],
    limits: &MapLimits,
    cancel: &dyn Cancellation,
) -> Result<Vec<FileCoverage>> {
    check_size(raw, limits)?;
    let bounds = Limits::bounded();
    crate::json::Document::parse_with_cancel(raw, &bounds, cancel)
        .map_err(|e| e.in_phase(DiagnosticPhase::Input))?;
    let val: Value = serde_json::from_slice(raw).map_err(|_err| {
        fault(
            "llvm_cov_json",
            1,
            None,
            "Supply valid llvm-cov export JSON",
        )
        .in_phase(DiagnosticPhase::Input)
    })?;
    if val.get("type").and_then(Value::as_str) != Some("llvm.coverage.json.export") {
        return Err(fault(
            "llvm_cov_type",
            1,
            None,
            "Expected type \"llvm.coverage.json.export\"",
        )
        .in_phase(DiagnosticPhase::Input));
    }
    let data = val.get("data").and_then(Value::as_array).ok_or_else(|| {
        fault(
            "llvm_cov_data",
            1,
            None,
            "llvm-cov JSON requires data array",
        )
        .in_phase(DiagnosticPhase::Input)
    })?;
    let mut out = Vec::new();
    for entry in data {
        let Some(files) = entry.get("files").and_then(Value::as_array) else {
            continue;
        };
        for f in files {
            crate::source::check_cancel(cancel)?;
            if out.len() >= limits.rows {
                return Err(limit(1, None, MapLimit::Rows).in_phase(DiagnosticPhase::Input));
            }
            let path = f
                .get("filename")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    fault(
                        "llvm_cov_file",
                        1,
                        None,
                        "llvm-cov file entry requires filename",
                    )
                    .in_phase(DiagnosticPhase::Input)
                })?;
            let mut fc = FileCoverage {
                path: path.to_owned(),
                span: 0..raw.len(),
                ..FileCoverage::default()
            };
            if let Some(summary) = f.get("summary") {
                if let Some(lines) = summary.get("lines") {
                    fc.declared_lf = lines
                        .get("count")
                        .and_then(Value::as_u64)
                        .and_then(|v| usize::try_from(v).ok());
                    fc.declared_lh = lines
                        .get("covered")
                        .and_then(Value::as_u64)
                        .and_then(|v| usize::try_from(v).ok());
                }
                if let Some(br) = summary.get("branches") {
                    fc.declared_brf = br
                        .get("count")
                        .and_then(Value::as_u64)
                        .and_then(|v| usize::try_from(v).ok());
                    fc.declared_brh = br
                        .get("covered")
                        .and_then(Value::as_u64)
                        .and_then(|v| usize::try_from(v).ok());
                }
            }
            // llvm-cov segments: [line, col, count, hasCount, isRegionEntry, ...]
            if let Some(segments) = f.get("segments").and_then(Value::as_array) {
                for seg in segments {
                    if let Some(arr) = seg.as_array()
                        && arr.len() >= 4
                        && arr.get(3).and_then(Value::as_bool) == Some(true)
                        && let Some(ln) = arr
                            .first()
                            .and_then(Value::as_u64)
                            .and_then(|v| usize::try_from(v).ok())
                            .filter(|&n| n > 0)
                        && let Some(cnt) = arr.get(2).and_then(Value::as_u64)
                    {
                        let slot = fc.lines.entry(ln).or_insert(0);
                        *slot = (*slot).max(cnt);
                    }
                }
            }
            out.push(fc);
        }
    }
    Ok(out)
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: builds both mapped-report rows and critx.coverage-report/1 summary in one pass"
)]
fn build_coverage_outputs(
    producer: BuiltinFormat,
    raw: &[u8],
    files: Vec<FileCoverage>,
    sources: &BTreeMap<String, Vec<u8>>,
    limits: &MapLimits,
) -> Result<(Report, Value)> {
    let mut used = BTreeMap::new();
    let mut lines_total = 0usize;
    let mut lines_covered = 0usize;
    let mut branches_total = 0usize;
    let mut branches_covered = 0usize;
    let mut file_summaries = Vec::with_capacity(files.len());
    let mut rows = Vec::with_capacity(files.len());

    for fc in files {
        let max_line = fc.lines.keys().next_back().copied();
        let src_digest = bind_optional_source(&fc.path, sources, &mut used, max_line)?;
        let lf = fc.declared_lf.unwrap_or(fc.lines.len());
        let lh = fc
            .declared_lh
            .unwrap_or_else(|| fc.lines.values().filter(|&&h| h > 0).count());
        let brf = fc.declared_brf.unwrap_or(fc.branches.len());
        let brh = fc
            .declared_brh
            .unwrap_or_else(|| fc.branches.iter().filter(|b| b.3.unwrap_or(0) > 0).count());
        lines_total += lf;
        lines_covered += lh;
        branches_total += brf;
        branches_covered += brh;

        let uncovered_lines: Vec<usize> = fc
            .lines
            .iter()
            .filter_map(|(&ln, &hits)| (hits == 0).then_some(ln))
            .collect();
        let uncovered_branches: Vec<Value> = fc
            .branches
            .iter()
            .filter(|b| b.3.unwrap_or(0) == 0)
            .map(|(ln, blk, br, _)| json!({"line": ln, "block": blk, "branch": br}))
            .collect();

        let mut fields = Fields::new();
        fields.insert("file".into(), selected(json!(fc.path), fc.span.clone()));
        fields.insert("lines_found".into(), selected(json!(lf), fc.span.clone()));
        fields.insert("lines_hit".into(), selected(json!(lh), fc.span.clone()));
        fields.insert(
            "branches_found".into(),
            selected(json!(brf), fc.span.clone()),
        );
        fields.insert("branches_hit".into(), selected(json!(brh), fc.span.clone()));
        fields.insert(
            "level".into(),
            selected(
                json!(
                    if uncovered_lines.is_empty() && uncovered_branches.is_empty() && lh == lf {
                        "note"
                    } else {
                        "warning"
                    }
                ),
                fc.span.clone(),
            ),
        );
        fields.insert(
            "rule".into(),
            selected(
                json!(format!("coverage.{}", producer.as_str())),
                fc.span.clone(),
            ),
        );
        fields.insert(
            "text".into(),
            selected(
                json!(format!(
                    "{}: {lh}/{lf} lines, {brh}/{brf} branches",
                    fc.path
                )),
                fc.span.clone(),
            ),
        );
        rows.push(Row {
            sarif: true,
            #[cfg(feature = "xml")]
            implicit: None,
            run_index: None,
            non_file_locations: usize::from(src_digest.is_none()),
            bytes: fc.span.clone(),
            fields,
            locations: Vec::new(),
        });

        file_summaries.push(json!({
            "path": fc.path,
            "source_sha256": src_digest,
            "lines_found": lf,
            "lines_hit": lh,
            "branches_found": brf,
            "branches_hit": brh,
            "uncovered_lines": uncovered_lines,
            "uncovered_branches": uncovered_branches,
        }));
    }

    let used_vec: Vec<Source> = used.into_values().collect();
    let coverage_doc = json!({
        "format": COVERAGE_REPORT_FORMAT,
        "producer_format": producer.as_str(),
        "input": { "bytes": raw.len(), "sha256": sha256(raw) },
        "sources": used_vec,
        "summary": {
            "files": file_summaries.len(),
            "lines_found": lines_total,
            "lines_hit": lines_covered,
            "branches_found": branches_total,
            "branches_hit": branches_covered,
        },
        "files": file_summaries,
        "scope": "Offline parsed coverage inventory. No test execution or certification authority.",
    });

    let report = Report {
        format: "regen.mapped-report/1",
        limits: *limits,
        sources: used_vec,
        column_units: Vec::new(),
        newline_rules: Vec::new(),
        failed_invocations: Vec::new(),
        junit_line_base: None,
        junit_implicit_pass: None,
        ignored_case_children: BTreeMap::new(),
        dialect: "sarif@2.1.0".to_owned(),
        rows,
        completion: None,
        completed_subjects: None,
        omissions: None,
    };

    Ok((report, coverage_doc))
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: GCC/Clang JSON diagnostic reader binds locations and maps severity in one pass"
)]
fn map_gcc_json(
    raw: &[u8],
    sources: &BTreeMap<String, Vec<u8>>,
    limits: &MapLimits,
    cancel: &dyn Cancellation,
) -> Result<Report> {
    check_size(raw, limits)?;
    let bounds = Limits::bounded();
    let doc = crate::json::Document::parse_with_cancel(raw, &bounds, cancel)
        .map_err(|e| e.in_phase(DiagnosticPhase::Input))?;
    let crate::json::Kind::Array(entries) = &doc.root().kind else {
        return Err(fault(
            "gcc_json_root",
            1,
            Some(doc.root().span.start),
            "GCC/Clang JSON diagnostic output must be a JSON array",
        )
        .in_phase(DiagnosticPhase::Input));
    };
    let mut rows = Vec::new();
    let mut used: BTreeMap<String, Source> = BTreeMap::new();
    for entry in entries {
        crate::source::check_cancel(cancel)?;
        if rows.len() >= limits.rows {
            return Err(
                limit(1, Some(entry.span.start), MapLimit::Rows).in_phase(DiagnosticPhase::Input)
            );
        }
        let slice = raw.get(entry.span.clone()).ok_or_else(|| {
            fault(
                "gcc_json_entry",
                1,
                Some(entry.span.start),
                "GCC diagnostic span out of bounds",
            )
            .in_phase(DiagnosticPhase::Input)
        })?;
        let val: Value = serde_json::from_slice(slice).map_err(|_err| {
            fault(
                "gcc_json_entry",
                1,
                Some(entry.span.start),
                "Malformed GCC diagnostic object",
            )
            .in_phase(DiagnosticPhase::Input)
        })?;
        let obj = val.as_object().ok_or_else(|| {
            fault(
                "gcc_json_entry",
                1,
                Some(entry.span.start),
                "Diagnostic must be a JSON object",
            )
            .in_phase(DiagnosticPhase::Input)
        })?;
        let kind = obj.get("kind").and_then(Value::as_str).ok_or_else(|| {
            fault(
                "gcc_json_kind",
                1,
                Some(entry.span.start),
                "Diagnostic requires kind",
            )
            .in_phase(DiagnosticPhase::Input)
        })?;
        let level = match kind {
            "error" | "fatal error" | "sorry" | "ice" => "error",
            "warning" => "warning",
            "note" | "remark" => "note",
            _ => "none",
        };
        let message = obj.get("message").and_then(Value::as_str).ok_or_else(|| {
            fault(
                "gcc_json_message",
                1,
                Some(entry.span.start),
                "Diagnostic requires message",
            )
            .in_phase(DiagnosticPhase::Input)
        })?;
        let mut fields = Fields::new();
        fields.insert("level".into(), selected(json!(level), entry.span.clone()));
        fields.insert("text".into(), selected(json!(message), entry.span.clone()));
        if let Some(opt) = obj.get("option").and_then(Value::as_str) {
            fields.insert("rule".into(), selected(json!(opt), entry.span.clone()));
        }
        let mut locations = Vec::new();
        let mut non_file = 0usize;
        if let Some(locs) = obj.get("locations").and_then(Value::as_array) {
            for loc in locs {
                let Some(caret) = loc.get("caret").and_then(Value::as_object) else {
                    non_file += 1;
                    continue;
                };
                let Some(file) = caret.get("file").and_then(Value::as_str) else {
                    non_file += 1;
                    continue;
                };
                let line_num = caret
                    .get("line")
                    .and_then(Value::as_u64)
                    .and_then(|v| usize::try_from(v).ok())
                    .unwrap_or(1);
                let col_num = caret
                    .get("column")
                    .and_then(Value::as_u64)
                    .and_then(|v| usize::try_from(v).ok());
                if let Some(src_bytes) = sources.get(file) {
                    let lines_idx = Lines::new(src_bytes, 1, Some(entry.span.start))?;
                    let work = std::cell::Cell::new(limits.work);
                    let start_byte = lines_idx.position(
                        line_num,
                        col_num,
                        false,
                        (Some("unicodeCodePoints"), super::lines::Newlines::Default),
                        &work,
                        (1, Some(entry.span.start)),
                    )?;
                    let end_byte = if let Some(fin) = loc.get("finish").and_then(Value::as_object)
                        && let Some(fl) = fin
                            .get("line")
                            .and_then(Value::as_u64)
                            .and_then(|v| usize::try_from(v).ok())
                    {
                        let fc = fin
                            .get("column")
                            .and_then(Value::as_u64)
                            .and_then(|v| usize::try_from(v).ok())
                            .map(|c| c.saturating_add(1));
                        lines_idx
                            .position(
                                fl,
                                fc,
                                true,
                                (Some("unicodeCodePoints"), super::lines::Newlines::Default),
                                &work,
                                (1, Some(entry.span.start)),
                            )
                            .unwrap_or(start_byte)
                    } else {
                        start_byte
                    };
                    used.entry(file.to_owned()).or_insert_with(|| Source {
                        uri: file.to_owned(),
                        sha256: sha256(src_bytes),
                        length: src_bytes.len(),
                    });
                    locations.push(Fields::from([
                        ("file".into(), selected(json!(file), entry.span.clone())),
                        ("basis".into(), selected(json!("lines"), entry.span.clone())),
                        (
                            "byte_start".into(),
                            selected(json!(start_byte), entry.span.clone()),
                        ),
                        (
                            "byte_end".into(),
                            selected(json!(end_byte.max(start_byte)), entry.span.clone()),
                        ),
                    ]));
                } else {
                    non_file += 1;
                }
            }
        }
        rows.push(Row {
            sarif: true,
            #[cfg(feature = "xml")]
            implicit: None,
            run_index: None,
            non_file_locations: non_file,
            bytes: entry.span.clone(),
            fields,
            locations,
        });
    }
    Ok(Report {
        format: "regen.mapped-report/1",
        limits: *limits,
        sources: used.into_values().collect(),
        column_units: Vec::new(),
        newline_rules: Vec::new(),
        failed_invocations: Vec::new(),
        junit_line_base: None,
        junit_implicit_pass: None,
        ignored_case_children: BTreeMap::new(),
        dialect: "sarif@2.1.0".to_owned(),
        rows,
        completion: None,
        completed_subjects: None,
        omissions: None,
    })
}

#[cfg(feature = "xml")]
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: Open Test Reporting event stream validation enforces Events.lean forest invariants in one pass"
)]
fn map_otr(raw: &[u8], limits: &MapLimits, cancel: &dyn Cancellation) -> Result<Report> {
    fn xml_local(name: &str) -> &str {
        name.rsplit_once(':').map_or(name, |(_, local)| local)
    }
    struct StartedEvent {
        id: String,
        name: String,
        parent_id: Option<String>,
        span: Range<usize>,
    }

    check_size(raw, limits)?;
    let bounds = Limits::bounded();
    let doc = crate::xml::Document::with_grammar(raw, &bounds, cancel, crate::xml::Grammar::Xml)
        .map_err(|e| e.in_phase(DiagnosticPhase::Input))?;
    let root = doc.element(doc.root());
    if xml_local(root.name) != "events" {
        return Err(fault(
            "otr_root",
            1,
            Some(root.span.start),
            "Open Test Reporting XML root must be <events>",
        )
        .in_phase(DiagnosticPhase::Input));
    }

    let mut started: BTreeMap<String, StartedEvent> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut finished: BTreeMap<String, (String, Range<usize>)> = BTreeMap::new();

    for child in &root.children {
        crate::source::check_cancel(cancel)?;
        let crate::xml::Child::Element(ci) = child else {
            continue;
        };
        let el = doc.element(*ci);
        let attr = |key: &str| {
            el.attributes
                .iter()
                .find(|a| a.name == key)
                .map(|a| a.value.as_ref())
        };
        match xml_local(el.name) {
            "started" => {
                if started.len() >= limits.rows {
                    return Err(limit(1, Some(el.span.start), MapLimit::Rows)
                        .in_phase(DiagnosticPhase::Input));
                }
                let id = attr("id")
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        fault(
                            "otr_id",
                            1,
                            Some(el.span.start),
                            "<started> requires non-empty id",
                        )
                        .in_phase(DiagnosticPhase::Input)
                    })?
                    .to_owned();
                let name = attr("name").unwrap_or(&id).to_owned();
                let parent_id = attr("parentId")
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                if started.contains_key(&id) {
                    return Err(fault(
                        "otr_duplicate_id",
                        1,
                        Some(el.span.start),
                        "Open Test Reporting event IDs must be unique",
                    )
                    .in_phase(DiagnosticPhase::Input));
                }
                order.push(id.clone());
                started.insert(
                    id.clone(),
                    StartedEvent {
                        id,
                        name,
                        parent_id,
                        span: el.span.clone(),
                    },
                );
            }
            "finished" => {
                let id = attr("id")
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        fault(
                            "otr_id",
                            1,
                            Some(el.span.start),
                            "<finished> requires non-empty id",
                        )
                        .in_phase(DiagnosticPhase::Input)
                    })?
                    .to_owned();
                if finished.contains_key(&id) {
                    return Err(fault(
                        "otr_duplicate_finish",
                        1,
                        Some(el.span.start),
                        "Each Open Test Reporting event may finish at most once",
                    )
                    .in_phase(DiagnosticPhase::Input));
                }
                let mut status: Option<&str> = None;
                for fchild in &el.children {
                    if let crate::xml::Child::Element(ri) = fchild {
                        let rel = doc.element(*ri);
                        if xml_local(rel.name) == "result" {
                            status = rel
                                .attributes
                                .iter()
                                .find(|a| a.name == "status")
                                .map(|a| a.value.as_ref());
                        }
                    }
                }
                let status = status.ok_or_else(|| {
                    fault(
                        "otr_invalid_status",
                        1,
                        Some(el.span.start),
                        "<finished> must contain <result status=\"...\"/>",
                    )
                    .in_phase(DiagnosticPhase::Input)
                })?;
                if !matches!(status, "SUCCESSFUL" | "FAILED" | "ABORTED" | "SKIPPED") {
                    return Err(fault(
                        "otr_invalid_status",
                        1,
                        Some(el.span.start),
                        "OTR status must be SUCCESSFUL, FAILED, ABORTED, or SKIPPED",
                    )
                    .in_phase(DiagnosticPhase::Input));
                }
                finished.insert(id, (status.to_owned(), el.span.clone()));
            }
            _ => {}
        }
    }

    // Enforce Events.lean forest invariants: declared parents, acyclic parentId chains,
    // no orphan finishes, and no unclosed started events.
    for ev in started.values() {
        if let Some(pid) = &ev.parent_id
            && !started.contains_key(pid)
        {
            return Err(fault(
                "otr_missing_parent",
                1,
                Some(ev.span.start),
                "parentId references an undeclared event ID",
            )
            .in_phase(DiagnosticPhase::Input));
        }
        let mut cursor = ev.parent_id.as_deref();
        let mut visited = BTreeSet::new();
        visited.insert(ev.id.as_str());
        while let Some(pid) = cursor {
            if !visited.insert(pid) {
                return Err(fault(
                    "otr_parent_cycle",
                    1,
                    Some(ev.span.start),
                    "Open Test Reporting parentId references form a cycle",
                )
                .in_phase(DiagnosticPhase::Input));
            }
            cursor = started.get(pid).and_then(|p| p.parent_id.as_deref());
        }
    }
    for (fid, (_, fspan)) in &finished {
        if !started.contains_key(fid) {
            return Err(fault(
                "otr_orphan_finish",
                1,
                Some(fspan.start),
                "<finished> event has no matching <started> event",
            )
            .in_phase(DiagnosticPhase::Input));
        }
    }
    for id in &order {
        if !finished.contains_key(id) {
            let start_at = started.get(id).map(|ev| ev.span.start);
            return Err(fault(
                "otr_unclosed_event",
                1,
                start_at,
                "<started> event has no matching <finished> event; pass credit withheld",
            )
            .in_phase(DiagnosticPhase::Input));
        }
    }

    let mut rows = Vec::with_capacity(order.len());
    for id in order {
        let Some(ev) = started.get(&id) else {
            continue;
        };
        let Some((raw_status, fin_span)) = finished.get(&id) else {
            continue;
        };
        // Withhold pass credit on FAILED, ABORTED, and SKIPPED.
        let outcome = match raw_status.as_str() {
            "SUCCESSFUL" => "passed",
            "FAILED" => "failed",
            "SKIPPED" => "skipped",
            _ => "error",
        };
        let mut fields = Fields::new();
        fields.insert("id".into(), selected(json!(ev.id), ev.span.clone()));
        fields.insert("case".into(), selected(json!(ev.name), ev.span.clone()));
        if let Some(pid) = &ev.parent_id {
            fields.insert("suite".into(), selected(json!(pid), ev.span.clone()));
        }
        fields.insert("outcome".into(), selected(json!(outcome), fin_span.clone()));
        fields.insert(
            "otr_status".into(),
            selected(json!(raw_status), fin_span.clone()),
        );
        rows.push(Row {
            sarif: false,
            #[cfg(feature = "xml")]
            implicit: None,
            run_index: None,
            non_file_locations: 1,
            bytes: ev.span.start..fin_span.end.max(ev.span.end),
            fields,
            locations: Vec::new(),
        });
    }

    Ok(Report {
        format: "regen.mapped-report/1",
        limits: *limits,
        sources: Vec::new(),
        column_units: Vec::new(),
        newline_rules: Vec::new(),
        failed_invocations: Vec::new(),
        junit_line_base: None,
        junit_implicit_pass: None,
        ignored_case_children: BTreeMap::new(),
        dialect: "junit".to_owned(),
        rows,
        completion: Some(selected(json!(true), root.span.clone())),
        completed_subjects: None,
        omissions: None,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: CycloneDX SBOM validator checks components, bom-refs, dependencies, and compositions in one pass"
)]
fn map_cyclonedx(raw: &[u8], limits: &MapLimits, cancel: &dyn Cancellation) -> Result<Report> {
    check_size(raw, limits)?;
    let bounds = Limits::bounded();
    crate::json::Document::parse_with_cancel(raw, &bounds, cancel)
        .map_err(|e| e.in_phase(DiagnosticPhase::Input))?;
    let val: Value = serde_json::from_slice(raw).map_err(|_err| {
        fault("cyclonedx_json", 1, None, "Supply valid CycloneDX JSON")
            .in_phase(DiagnosticPhase::Input)
    })?;
    if val.get("bomFormat").and_then(Value::as_str) != Some("CycloneDX") {
        return Err(fault(
            "cyclonedx_format",
            1,
            None,
            "Expected bomFormat \"CycloneDX\"",
        )
        .in_phase(DiagnosticPhase::Input));
    }
    let version = val
        .get("specVersion")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            fault(
                "cyclonedx_version",
                1,
                None,
                "CycloneDX requires specVersion",
            )
            .in_phase(DiagnosticPhase::Input)
        })?;
    if !matches!(version, "1.5" | "1.6") {
        return Err(fault(
            "cyclonedx_version",
            1,
            None,
            "Supported CycloneDX specVersion values are 1.5 and 1.6",
        )
        .in_phase(DiagnosticPhase::Input));
    }

    let mut declared_refs: BTreeSet<String> = BTreeSet::new();
    let mut rows = Vec::new();
    let mut register_component = |comp: &Value, is_root: bool| -> Result<()> {
        if rows.len() >= limits.rows {
            return Err(limit(1, None, MapLimit::Rows).in_phase(DiagnosticPhase::Input));
        }
        let name = comp.get("name").and_then(Value::as_str).ok_or_else(|| {
            fault("cyclonedx_component", 1, None, "Component requires name")
                .in_phase(DiagnosticPhase::Input)
        })?;
        let bom_ref = comp.get("bom-ref").and_then(Value::as_str);
        if let Some(r) = bom_ref
            && !declared_refs.insert(r.to_owned())
        {
            return Err(fault(
                "cyclonedx_duplicate_bom_ref",
                1,
                None,
                "CycloneDX bom-ref identifiers must be unique",
            )
            .in_phase(DiagnosticPhase::Input));
        }
        let hash_count = comp
            .get("hashes")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let purl = comp.get("purl").and_then(Value::as_str);
        let comp_ver = comp.get("version").and_then(Value::as_str).unwrap_or("");
        let level = if !is_root && hash_count == 0 {
            "warning"
        } else {
            "note"
        };
        let mut fields = Fields::new();
        fields.insert(
            "rule".into(),
            selected(json!("cyclonedx.component"), 0..raw.len()),
        );
        fields.insert("level".into(), selected(json!(level), 0..raw.len()));
        fields.insert(
            "text".into(),
            selected(
                json!(format!(
                    "{name}@{comp_ver} (hashes={hash_count}{})",
                    purl.map_or_else(String::new, |p| format!(", purl={p}"))
                )),
                0..raw.len(),
            ),
        );
        fields.insert("component".into(), selected(json!(name), 0..raw.len()));
        if let Some(r) = bom_ref {
            fields.insert("bom_ref".into(), selected(json!(r), 0..raw.len()));
        }
        if let Some(p) = purl {
            fields.insert("purl".into(), selected(json!(p), 0..raw.len()));
        }
        fields.insert(
            "hash_count".into(),
            selected(json!(hash_count), 0..raw.len()),
        );
        rows.push(Row {
            sarif: true,
            #[cfg(feature = "xml")]
            implicit: None,
            run_index: None,
            non_file_locations: 1,
            bytes: 0..raw.len(),
            fields,
            locations: Vec::new(),
        });
        Ok(())
    };

    if let Some(root_comp) = val.pointer("/metadata/component") {
        register_component(root_comp, true)?;
    }
    if let Some(comps) = val.get("components").and_then(Value::as_array) {
        for comp in comps {
            crate::source::check_cancel(cancel)?;
            register_component(comp, false)?;
        }
    }

    // Enforce dependency referential integrity: every ref and dependsOn entry must name a declared bom-ref.
    if let Some(deps) = val.get("dependencies").and_then(Value::as_array) {
        for dep in deps {
            let from = dep.get("ref").and_then(Value::as_str).ok_or_else(|| {
                fault(
                    "cyclonedx_dependency",
                    1,
                    None,
                    "Dependency entry requires ref",
                )
                .in_phase(DiagnosticPhase::Input)
            })?;
            if !declared_refs.contains(from) {
                return Err(fault(
                    "cyclonedx_dangling_dependency",
                    1,
                    None,
                    "Dependency ref names an undeclared bom-ref",
                )
                .in_phase(DiagnosticPhase::Input));
            }
            if let Some(targets) = dep.get("dependsOn").and_then(Value::as_array) {
                for t in targets {
                    let target = t.as_str().ok_or_else(|| {
                        fault(
                            "cyclonedx_dependency",
                            1,
                            None,
                            "dependsOn entries must be bom-ref strings",
                        )
                        .in_phase(DiagnosticPhase::Input)
                    })?;
                    if !declared_refs.contains(target) {
                        return Err(fault(
                            "cyclonedx_dangling_dependency",
                            1,
                            None,
                            "dependsOn entry names an undeclared bom-ref",
                        )
                        .in_phase(DiagnosticPhase::Input));
                    }
                }
            }
        }
    }

    // Inspect compositions[].aggregate completeness and record non-complete claims explicitly.
    let mut omissions = Vec::new();
    let mut complete_all = true;
    if let Some(compositions) = val.get("compositions").and_then(Value::as_array) {
        for comp in compositions {
            let agg = comp
                .get("aggregate")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            if agg != "complete" {
                complete_all = false;
                omissions.push(selected(json!(agg), 0..raw.len()));
                let mut fields = Fields::new();
                fields.insert(
                    "rule".into(),
                    selected(json!("cyclonedx.composition.incomplete"), 0..raw.len()),
                );
                fields.insert("level".into(), selected(json!("warning"), 0..raw.len()));
                fields.insert(
                    "text".into(),
                    selected(
                        json!(format!("CycloneDX composition aggregate is {agg}")),
                        0..raw.len(),
                    ),
                );
                rows.push(Row {
                    sarif: true,
                    #[cfg(feature = "xml")]
                    implicit: None,
                    run_index: None,
                    non_file_locations: 1,
                    bytes: 0..raw.len(),
                    fields,
                    locations: Vec::new(),
                });
            }
        }
    }

    Ok(Report {
        format: "regen.mapped-report/1",
        limits: *limits,
        sources: Vec::new(),
        column_units: Vec::new(),
        newline_rules: Vec::new(),
        failed_invocations: Vec::new(),
        junit_line_base: None,
        junit_implicit_pass: None,
        ignored_case_children: BTreeMap::new(),
        dialect: "sarif@2.1.0".to_owned(),
        rows,
        completion: Some(selected(json!(complete_all), 0..raw.len())),
        completed_subjects: None,
        omissions: (!omissions.is_empty()).then_some(omissions),
    })
}

/// Map supplied bytes to `regen.mapped-report/1` using the selected [`BuiltinFormat`].
///
/// # Errors
/// Refuses invalid inputs, exceeded bounds, missing `xml` feature for XML formats, or
/// broken structural invariants (OTR cycles/unclosed events, `CycloneDX` dangling refs, etc.).
pub fn map_builtin(
    format: BuiltinFormat,
    raw: &[u8],
    sources: &BTreeMap<String, Vec<u8>>,
    limits: &MapLimits,
    cancel: &dyn Cancellation,
) -> Result<Report> {
    let report = match format {
        BuiltinFormat::Lcov => {
            let files = parse_lcov(raw, limits, cancel)?;
            build_coverage_outputs(format, raw, files, sources, limits)?.0
        }
        BuiltinFormat::Cobertura => {
            #[cfg(feature = "xml")]
            {
                let files = parse_cobertura(raw, limits, cancel)?;
                build_coverage_outputs(format, raw, files, sources, limits)?.0
            }
            #[cfg(not(feature = "xml"))]
            {
                return Err(Error::new(
                    regen_core::contracts::Disposition::Unsupported,
                    "xml_unavailable",
                    "enable the xml feature to read Cobertura XML",
                ));
            }
        }
        BuiltinFormat::LlvmCov => {
            let files = parse_llvm_cov(raw, limits, cancel)?;
            build_coverage_outputs(format, raw, files, sources, limits)?.0
        }
        BuiltinFormat::GccJson => map_gcc_json(raw, sources, limits, cancel)?,
        BuiltinFormat::CbmcJson => {
            verification::map(raw, sources, limits, cancel, verification::cbmc)?
        }
        BuiltinFormat::KaniJson => {
            verification::map(raw, sources, limits, cancel, verification::kani)?
        }
        BuiltinFormat::TelemetryCsv => {
            verification::map(raw, sources, limits, cancel, verification::telemetry)?
        }
        BuiltinFormat::InstrumentationJsonl => {
            verification::map(raw, sources, limits, cancel, verification::instrumentation)?
        }
        BuiltinFormat::ClangTidy => {
            verification::map(raw, sources, limits, cancel, verification::clang_tidy)?
        }
        BuiltinFormat::CTestXml | BuiltinFormat::CppcheckXml => {
            #[cfg(feature = "xml")]
            {
                let reader = if format == BuiltinFormat::CTestXml {
                    verification::ctest
                } else {
                    verification::cppcheck
                };
                verification::map(raw, sources, limits, cancel, reader)?
            }
            #[cfg(not(feature = "xml"))]
            {
                return Err(Error::new(
                    regen_core::contracts::Disposition::Unsupported,
                    "xml_unavailable",
                    "enable the xml feature to read CTest or Cppcheck XML",
                ));
            }
        }
        BuiltinFormat::Otr => {
            #[cfg(feature = "xml")]
            {
                map_otr(raw, limits, cancel)?
            }
            #[cfg(not(feature = "xml"))]
            {
                return Err(Error::new(
                    regen_core::contracts::Disposition::Unsupported,
                    "xml_unavailable",
                    "enable the xml feature to read Open Test Reporting XML",
                ));
            }
        }
        BuiltinFormat::CycloneDx => map_cyclonedx(raw, limits, cancel)?,
    };
    super::check_encoded_size(1, limits, cancel, &report)?;
    Ok(report)
}

/// Parse a coverage format (`lcov`, `cobertura`, or `llvm-cov`) into `critx.coverage-report/1`
/// bound to any supplied `--source` digests.
///
/// # Errors
/// Refuses non-coverage formats, malformed coverage inputs, out-of-bounds line numbers, or
/// exceeded limits.
pub fn coverage_report(
    format: BuiltinFormat,
    raw: &[u8],
    sources: &BTreeMap<String, Vec<u8>>,
    limits: &MapLimits,
    cancel: &dyn Cancellation,
) -> Result<Value> {
    let files = match format {
        BuiltinFormat::Lcov => parse_lcov(raw, limits, cancel)?,
        BuiltinFormat::Cobertura => {
            #[cfg(feature = "xml")]
            {
                parse_cobertura(raw, limits, cancel)?
            }
            #[cfg(not(feature = "xml"))]
            {
                return Err(Error::new(
                    regen_core::contracts::Disposition::Unsupported,
                    "xml_unavailable",
                    "enable the xml feature to read Cobertura XML",
                ));
            }
        }
        BuiltinFormat::LlvmCov => parse_llvm_cov(raw, limits, cancel)?,
        _ => {
            return Err(Error::invalid(
                "coverage_format",
                "critx.coverage-report/1 requires lcov, cobertura, or llvm-cov",
            ));
        }
    };
    Ok(build_coverage_outputs(format, raw, files, sources, limits)?.1)
}
