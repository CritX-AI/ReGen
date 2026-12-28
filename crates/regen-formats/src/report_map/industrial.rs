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
    branches: Vec<(usize, String, String, u64)>,
    aggregate_brf: usize,
    aggregate_brh: usize,
    branch_misses: Vec<Value>,
    last_branch_line: Option<usize>,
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

// Several test runs can cite the same source. Count lines lazily: a summary
// without coordinates can bind arbitrary bytes, but a later line must still resolve.
fn bind_optional_source<'s, 'm>(
    eval: &'m mut super::Eval<'s>,
    lines: &mut BTreeMap<&'s str, usize>,
    file: &FileCoverage,
    max_line: Option<usize>,
) -> Result<Option<&'m str>> {
    let sources = eval.sources;
    let Some((uri, _)) = sources.get_key_value(&file.path) else {
        return Ok(None);
    };
    let bytes = eval
        .bind(uri, 1, Some(file.span.start))
        .map_err(|error| error.in_phase(DiagnosticPhase::Input))?;
    if let Some(line_num) = max_line.filter(|&n| n > 0) {
        let line_count = if let Some(&count) = lines.get(uri.as_str()) {
            count
        } else {
            let text = std::str::from_utf8(bytes).map_err(|_err| {
                fault(
                    "mapping_source_encoding",
                    1,
                    None,
                    "bound coverage source must be UTF-8",
                )
                .in_phase(DiagnosticPhase::Input)
            })?;
            let count = text.lines().count();
            lines.insert(uri.as_str(), count);
            count
        };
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
    Ok(eval.used.get(uri).map(|source| source.sha256.as_str()))
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: single-pass LCOV record parser keeps record state machine cohesive"
)]
fn parse_lcov(raw: &[u8], eval: &super::Eval<'_>) -> Result<Vec<FileCoverage>> {
    let limits = eval.limits;
    check_size(raw, limits)?;
    let text = std::str::from_utf8(raw).map_err(|_err| {
        fault("lcov_utf8", 1, None, "LCOV input must be valid UTF-8")
            .in_phase(DiagnosticPhase::Input)
    })?;
    let mut files = Vec::new();
    let mut current: Option<FileCoverage> = None;
    let mut offset = 0usize;
    for raw_line in text.split_inclusive('\n') {
        crate::source::check_cancel(eval.cancel)?;
        eval.work.set(eval.work.get().checked_sub(1).ok_or_else(|| {
            limit(1, Some(offset), MapLimit::Work).in_phase(DiagnosticPhase::Input)
        })?);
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
                let mut parts = body.split(',');
                let (Some(ln_s), Some(hits_s)) = (parts.next(), parts.next()) else {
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
                let mut parts = body.split(',');
                let (Some(ln_s), Some(blk), Some(br), Some(taken_s)) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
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
                let taken = if taken_s == "-" {
                    0
                } else {
                    taken_s.parse::<u64>().map_err(|_err| {
                        fault(
                            "lcov_syntax",
                            1,
                            Some(line_start),
                            "BRDA taken must be an unsigned integer or '-'",
                        )
                        .in_phase(DiagnosticPhase::Input)
                    })?
                };
                rec.branches
                    .push((ln, blk.to_owned(), br.to_owned(), taken));
            }
            "LF" | "LH" | "BRF" | "BRH" => {
                let rec = current.as_mut().ok_or_else(|| {
                    fault(
                        "lcov_syntax",
                        1,
                        Some(line_start),
                        "Summary outside SF record",
                    )
                    .in_phase(DiagnosticPhase::Input)
                })?;
                let count = body.parse::<usize>().map_err(|_err| {
                    fault(
                        "lcov_syntax",
                        1,
                        Some(line_start),
                        "Summary must be unsigned",
                    )
                    .in_phase(DiagnosticPhase::Input)
                })?;
                let slot = match tag {
                    "LF" => &mut rec.declared_lf,
                    "LH" => &mut rec.declared_lh,
                    "BRF" => &mut rec.declared_brf,
                    _ => &mut rec.declared_brh,
                };
                if slot.replace(count).is_some_and(|prior| prior != count) {
                    return Err(lcov_conflict(line_start));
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

fn lcov_conflict(at: usize) -> Error {
    fault(
        "lcov_summary_conflict",
        1,
        Some(at),
        "LCOV totals conflict with the coverage records",
    )
    .in_phase(DiagnosticPhase::Input)
}

fn coverage_sum(total: usize, n: usize) -> Result<usize> {
    total.checked_add(n).ok_or_else(|| {
        fault(
            "coverage_overflow",
            1,
            None,
            "Coverage total exceeds the supported range",
        )
        .in_phase(DiagnosticPhase::Input)
    })
}

#[cfg(feature = "xml")]
fn condition_coverage(
    entry: &mut FileCoverage,
    line: usize,
    condition: &str,
    at: usize,
) -> Result<()> {
    let invalid = || {
        fault(
            "cobertura_condition",
            1,
            Some(at),
            "Expected condition coverage with (hit/total) and hit <= total",
        )
        .in_phase(DiagnosticPhase::Input)
    };
    let (hits, total) = condition
        .split_once('(')
        .and_then(|(_, counts)| counts.strip_suffix(')'))
        .and_then(|counts| counts.split_once('/'))
        .ok_or_else(invalid)?;
    let hits = hits.trim().parse::<usize>().map_err(|_err| invalid())?;
    let total = total.trim().parse::<usize>().map_err(|_err| invalid())?;
    if hits > total {
        return Err(invalid());
    }
    entry.aggregate_brf = coverage_sum(entry.aggregate_brf, total)?;
    entry.aggregate_brh = coverage_sum(entry.aggregate_brh, hits)?;
    if hits < total {
        entry
            .branch_misses
            .push(json!({"line":line,"branch_detail":"aggregate_only",
            "branches_found":total,"branches_hit":hits,"branches_missed":total-hits}));
    }
    Ok(())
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
    let mut by_file: BTreeMap<&str, FileCoverage> = BTreeMap::new();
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
        if by_file.len() >= limits.rows && !by_file.contains_key(filename) {
            return Err(
                limit(1, Some(el.span.start), MapLimit::Rows).in_phase(DiagnosticPhase::Input)
            );
        }
        let entry = by_file.entry(filename).or_insert_with(|| FileCoverage {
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
                {
                    condition_coverage(entry, num, &cond.value, entry_el.span.start)?;
                }
            }
        }
    }
    Ok(by_file.into_values().collect())
}

// LLVM exports [line, column, end line, end column, true count, false count, ...].
fn llvm_branches(fc: &mut FileCoverage, branches: &Value, limits: &MapLimits) -> Result<()> {
    let invalid = || {
        fault(
            "llvm_cov_branch",
            1,
            None,
            "Expected LLVM branch coordinates and true/false counts",
        )
        .in_phase(DiagnosticPhase::Input)
    };
    for branch in branches.as_array().ok_or_else(invalid)? {
        let [line, column, end_line, end_column, yes, no, ..] =
            branch.as_array().ok_or_else(invalid)?.as_slice()
        else {
            return Err(invalid());
        };
        let coordinate = |v: &Value| {
            v.as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|&n| n > 0)
                .ok_or_else(invalid)
        };
        let (line, column) = (coordinate(line)?, coordinate(column)?);
        let (end_line, end_column) = (coordinate(end_line)?, coordinate(end_column)?);
        if (end_line, end_column) < (line, column) {
            return Err(invalid());
        }
        fc.last_branch_line = Some(fc.last_branch_line.unwrap_or_default().max(end_line));
        for (outcome, count) in [("true", yes), ("false", no)] {
            fc.aggregate_brf += 1;
            if count.as_u64().ok_or_else(invalid)? == 0 {
                if fc.branch_misses.len() >= limits.rows {
                    return Err(limit(1, None, MapLimit::Rows).in_phase(DiagnosticPhase::Input));
                }
                fc.branch_misses
                    .push(json!({"line":line,"column":column,"end_line":end_line,
                    "end_column":end_column,"outcome":outcome}));
            } else {
                fc.aggregate_brh += 1;
            }
        }
    }
    Ok(())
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
                let total = |group: &str, key: &str| {
                    summary
                        .get(group)
                        .and_then(|row| row.get(key))
                        .and_then(Value::as_u64)
                        .and_then(|v| usize::try_from(v).ok())
                };
                fc.declared_lf = total("lines", "count");
                fc.declared_lh = total("lines", "covered");
                fc.declared_brf = total("branches", "count");
                fc.declared_brh = total("branches", "covered");
            }
            if let Some(branches) = f.get("branches") {
                llvm_branches(&mut fc, branches, limits)?;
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

#[derive(Default)]
struct Counts {
    lf: usize,
    lh: usize,
    brf: usize,
    brh: usize,
}

struct CheckedFile<'a> {
    file: FileCoverage,
    digest: Option<&'a str>,
    counts: Counts,
    detail: Option<&'static str>,
    missed: bool,
}

struct Coverage<T> {
    sources: Vec<Source>,
    rows: Vec<T>,
    total: Counts,
}

// Validate all totals for both products, but materialize only the requested one.
fn checked_coverage<T>(
    producer: BuiltinFormat,
    raw: &[u8],
    sources: &BTreeMap<String, Vec<u8>>,
    limits: &MapLimits,
    cancel: &dyn Cancellation,
    mut project: impl FnMut(CheckedFile<'_>) -> T,
) -> Result<Coverage<T>> {
    let mut eval = super::Eval::new(limits, sources, cancel);
    let files = match producer {
        BuiltinFormat::Lcov => parse_lcov(raw, &eval)?,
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
    let mut lines = BTreeMap::new();
    let mut rows = Vec::with_capacity(files.len());
    let mut total = Counts::default();
    for fc in files {
        crate::source::check_cancel(cancel)?;
        let max_line = fc
            .lines
            .keys()
            .next_back()
            .copied()
            .max(fc.branches.iter().map(|b| b.0).max())
            .max(fc.last_branch_line);
        let digest = bind_optional_source(&mut eval, &mut lines, &fc, max_line)?;
        let lf = fc.declared_lf.unwrap_or(fc.lines.len());
        let line_hits = fc.lines.values().filter(|&&h| h > 0).count();
        let branch_hits = fc.branches.iter().filter(|b| b.3 > 0).count();
        let lh = fc.declared_lh.unwrap_or(line_hits);
        let brf = fc
            .declared_brf
            .unwrap_or(fc.aggregate_brf + fc.branches.len());
        let brh = fc.declared_brh.unwrap_or(fc.aggregate_brh + branch_hits);
        if producer == BuiltinFormat::Lcov
            && (lh > lf
                || brh > brf
                || !fc.lines.is_empty() && (lf != fc.lines.len() || lh != line_hits)
                || !fc.branches.is_empty() && (brf != fc.branches.len() || brh != branch_hits))
        {
            return Err(lcov_conflict(fc.span.start));
        }
        if lh > lf || brh > brf {
            return Err(fault(
                "coverage_summary_conflict",
                1,
                Some(fc.span.start),
                "Covered count exceeds total",
            )
            .in_phase(DiagnosticPhase::Input));
        }
        total.lf = coverage_sum(total.lf, lf)?;
        total.lh = coverage_sum(total.lh, lh)?;
        total.brf = coverage_sum(total.brf, brf)?;
        total.brh = coverage_sum(total.brh, brh)?;
        let branch_miss = !fc.branch_misses.is_empty() || branch_hits < fc.branches.len();
        let detail = if producer == BuiltinFormat::Cobertura && brf > 0 {
            Some("aggregate_only")
        } else if brh < brf && !branch_miss {
            Some("unavailable")
        } else {
            None
        };
        let missed = branch_miss || line_hits < fc.lines.len() || lh < lf || brh < brf;
        rows.push(project(CheckedFile {
            file: fc,
            digest,
            counts: Counts { lf, lh, brf, brh },
            detail,
            missed,
        }));
    }
    Ok(Coverage {
        sources: eval.used.into_values().collect(),
        rows,
        total,
    })
}

impl CheckedFile<'_> {
    fn mapped(self, producer: BuiltinFormat) -> Row {
        let fc = self.file;
        let Counts { lf, lh, brf, brh } = self.counts;
        let mut fields = Fields::new();
        if let Some(label) = self.detail {
            fields.insert(
                "branch_detail".into(),
                selected(json!(label), fc.span.clone()),
            );
        }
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
                json!(if self.missed { "warning" } else { "note" }),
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
        Row {
            sarif: true,
            #[cfg(feature = "xml")]
            implicit: None,
            run_index: None,
            non_file_locations: usize::from(self.digest.is_none()),
            bytes: fc.span,
            fields,
            locations: Vec::new(),
        }
    }

    fn summary(self) -> Value {
        let fc = self.file;
        let uncovered_lines = fc
            .lines
            .into_iter()
            .filter(|(_, hits)| *hits == 0)
            .map(|(ln, _)| Value::from(ln))
            .collect();
        let mut uncovered_branches = fc.branch_misses;
        uncovered_branches.extend(
            fc.branches
                .into_iter()
                .filter(|b| b.3 == 0)
                .map(|(ln, blk, br, _)| json!({"line": ln, "block": blk, "branch": br})),
        );
        let mut summary = serde_json::Map::from_iter([
            ("path".to_owned(), Value::String(fc.path)),
            ("source_sha256".to_owned(), json!(self.digest)),
            ("lines_found".to_owned(), self.counts.lf.into()),
            ("lines_hit".to_owned(), self.counts.lh.into()),
            ("branches_found".to_owned(), self.counts.brf.into()),
            ("branches_hit".to_owned(), self.counts.brh.into()),
            ("uncovered_lines".to_owned(), Value::Array(uncovered_lines)),
            (
                "uncovered_branches".to_owned(),
                Value::Array(uncovered_branches),
            ),
        ]);
        if let Some(label) = self.detail {
            summary.insert("branch_detail".into(), json!(label));
        }
        Value::Object(summary)
    }
}

#[derive(Clone, Copy)]
struct GccPoint {
    line: usize,
    column: Option<usize>,
    byte: bool,
}

impl GccPoint {
    fn parse(value: &Value) -> Option<Self> {
        let positive = |n: &Value| {
            n.as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .filter(|&v| v > 0)
        };
        let byte = value.get("byte-column");
        let column = match byte
            .or_else(|| value.get("display-column"))
            .or_else(|| value.get("column"))
        {
            Some(n) => Some(positive(n)?),
            None => None,
        };
        Some(Self {
            line: positive(value.get("line")?)?,
            column,
            byte: byte.is_some(),
        })
    }

    fn basis(self) -> &'static str {
        if self.byte {
            "byte-column"
        } else {
            "display-column"
        }
    }

    fn report(self, fields: &mut Fields, prefix: &str, span: &Range<usize>) {
        fields.insert(
            format!("{prefix}line"),
            selected(json!(self.line), span.clone()),
        );
        if let Some(column) = self.column {
            let key = if self.byte { "byte_column" } else { "column" };
            fields.insert(
                format!("{prefix}{key}"),
                selected(json!(column), span.clone()),
            );
        }
    }

    // GCC finish is inclusive. Convert it to an exclusive byte end while
    // rejecting columns inside a tab stop or beyond the last source byte.
    fn offset(
        self,
        lines: &Lines<'_>,
        source: &[u8],
        finish: bool,
        work: &std::cell::Cell<usize>,
        at: usize,
    ) -> Result<usize> {
        let boundary = |end| {
            lines
                .position(
                    self.line,
                    None,
                    end,
                    (None, super::lines::Newlines::Default),
                    work,
                    (1, Some(at)),
                )
                .map_err(|err| err.in_phase(DiagnosticPhase::Input))
        };
        let start = boundary(false)?;
        let end = boundary(true)?;
        let invalid = || {
            fault(
                "mapping_line_column",
                1,
                Some(at),
                "Use a column within the reported line",
            )
            .in_phase(DiagnosticPhase::Input)
        };
        let Some(column) = self.column else {
            return Ok(if finish { end } else { start });
        };
        let target = column - 1;
        if self.byte {
            let offset = target + usize::from(finish);
            if offset > end - start || source.get(start + offset).is_some_and(|b| b & 0xc0 == 0x80)
            {
                return Err(invalid());
            }
            return Ok(start + offset);
        }
        let mut display = 0;
        for (i, &b) in source
            .get(start..end)
            .ok_or_else(invalid)?
            .iter()
            .enumerate()
        {
            work.set(work.get().checked_sub(1).ok_or_else(|| {
                limit(1, Some(at), MapLimit::Work).in_phase(DiagnosticPhase::Input)
            })?);
            if display > target || !(b.is_ascii_graphic() || matches!(b, b' ' | b'\t')) {
                return Err(fault(
                    "gcc_display_column_ambiguous",
                    1,
                    Some(at),
                    "Supply byte-column for ambiguous display positions",
                )
                .in_phase(DiagnosticPhase::Input));
            }
            if display == target {
                return Ok(start + i + usize::from(finish));
            }
            display += if b == b'\t' { 8 - display % 8 } else { 1 };
        }
        if !finish && display == target {
            Ok(end)
        } else {
            Err(invalid())
        }
    }
}

fn gcc_location(
    eval: &mut super::Eval<'_>,
    loc: &Value,
    file: &str,
    span: &Range<usize>,
) -> Result<Fields> {
    let bad_finish = || {
        fault(
            "gcc_invalid_finish",
            1,
            Some(span.start),
            "Use a finish within the same source at or after the caret",
        )
        .in_phase(DiagnosticPhase::Input)
    };
    let caret = loc.get("caret").and_then(GccPoint::parse).ok_or_else(|| {
        fault(
            "gcc_invalid_caret",
            1,
            Some(span.start),
            "Use positive GCC line and column numbers",
        )
        .in_phase(DiagnosticPhase::Input)
    })?;
    let finish = loc
        .get("finish")
        .map(|v| {
            let point = GccPoint::parse(v).ok_or_else(bad_finish)?;
            if v.get("file").is_some_and(|name| name != file)
                || point.line < caret.line
                || point.line == caret.line
                    && point.byte == caret.byte
                    && point.column.is_some()
                    && point.column < caret.column
            {
                return Err(bad_finish());
            }
            Ok(point)
        })
        .transpose()?;
    let mut fields = Fields::from([("file".into(), selected(json!(file), span.clone()))]);
    if !eval.sources.contains_key(file) {
        fields.insert("basis".into(), selected(json!("reported"), span.clone()));
        caret.report(&mut fields, "", span);
        if let Some(point) = finish {
            point.report(&mut fields, "finish_", span);
        }
        return Ok(fields);
    }
    let source = eval.bind(file, 1, Some(span.start))?;
    let work = std::cell::Cell::new(eval.work.get());
    let lines = eval.index(file, source, 1, Some(span.start))?;
    let start = caret.offset(lines, source, false, &work, span.start)?;
    let end = if let Some(point) = finish {
        let end = point
            .offset(lines, source, true, &work, span.start)
            .map_err(|err| {
                if err.code == "mapping_line_column" || err.code == "gcc_display_column_ambiguous" {
                    bad_finish()
                } else {
                    err
                }
            })?;
        if end <= start {
            return Err(bad_finish());
        }
        fields.insert(
            "finish_column_basis".into(),
            selected(json!(point.basis()), span.clone()),
        );
        end
    } else {
        start
    };
    eval.work.set(work.get());
    for (field, value) in [
        ("basis", json!("lines")),
        ("column_basis", json!(caret.basis())),
        ("byte_start", json!(start)),
        ("byte_end", json!(end)),
    ] {
        fields.insert(field.into(), selected(value, span.clone()));
    }
    Ok(fields)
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
    let mut eval = super::Eval::new(limits, sources, cancel);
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
                locations.push(gcc_location(&mut eval, loc, file, &entry.span)?);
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
        sources: eval.used.into_values().collect(),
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

fn valid_hash(hash: &Value) -> bool {
    let len = match hash.get("alg").and_then(Value::as_str) {
        Some("MD5") => 32,
        Some("SHA-1") => 40,
        Some("SHA-256" | "SHA3-256" | "BLAKE2b-256" | "BLAKE3") => 64,
        Some("SHA-384" | "SHA3-384" | "BLAKE2b-384") => 96,
        Some("SHA-512" | "SHA3-512" | "BLAKE2b-512") => 128,
        _ => return false,
    };
    hash.get("content")
        .and_then(Value::as_str)
        .is_some_and(|s| s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn valid_purl(purl: &str) -> bool {
    let Some((kind, path)) = purl.strip_prefix("pkg:").and_then(|s| s.split_once('/')) else {
        return false;
    };
    let name = path.split(['@', '?', '#']).next().unwrap_or_default();
    purl.bytes().all(|b| b.is_ascii_graphic())
        && kind.starts_with(|c: char| c.is_ascii_alphabetic())
        && kind
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
        && name
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | ".."))
        && !path.ends_with(['@', '?', '#'])
}

fn visit_components(
    parent: &Value,
    depth: usize,
    register: &mut impl FnMut(&Value, bool) -> Result<()>,
) -> Result<()> {
    let Some(children) = parent.get("components") else {
        return Ok(());
    };
    let components = children.as_array().ok_or_else(|| {
        fault(
            "cyclonedx_components",
            1,
            None,
            "Components must be an array",
        )
        .in_phase(DiagnosticPhase::Input)
    })?;
    for child in components {
        if depth > 32 {
            return Err(fault(
                "cyclonedx_depth",
                1,
                None,
                "Component nesting exceeds 32 levels",
            )
            .in_phase(DiagnosticPhase::Input));
        }
        register(child, false)?;
        visit_components(child, depth + 1, register)?;
    }
    Ok(())
}

fn sbom_finding(
    rows: &mut Vec<Row>,
    limits: &MapLimits,
    size: usize,
    rule: &str,
    level: &str,
    text: &str,
) -> Result<()> {
    if rows.len() >= limits.rows {
        return Err(limit(1, None, MapLimit::Rows).in_phase(DiagnosticPhase::Input));
    }
    let fields = [("rule", rule), ("level", level), ("text", text)]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), selected(json!(value), 0..size)))
        .collect();
    rows.push(Row {
        sarif: true,
        #[cfg(feature = "xml")]
        implicit: None,
        run_index: None,
        non_file_locations: 1,
        bytes: 0..size,
        fields,
        locations: Vec::new(),
    });
    Ok(())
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
        crate::source::check_cancel(cancel)?;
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
        let mut hashes = Vec::new();
        let mut invalid_hash = false;
        if let Some(values) = comp.get("hashes") {
            if let Some(items) = values.as_array() {
                for hash in items {
                    if valid_hash(hash) {
                        hashes.push(json!({"alg":hash.get("alg"), "content":hash.get("content")}));
                    } else {
                        invalid_hash = true;
                    }
                }
            } else {
                invalid_hash = true;
            }
        }
        let hash_count = hashes.len();
        let purl = comp
            .get("purl")
            .and_then(Value::as_str)
            .filter(|s| valid_purl(s));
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
        fields.insert(
            "hashes".into(),
            selected(Value::Array(hashes), 0..raw.len()),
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
        if invalid_hash {
            sbom_finding(
                &mut rows,
                limits,
                raw.len(),
                "cyclonedx.hash.invalid",
                "error",
                &format!("{name}: invalid hash algorithm or digest"),
            )?;
        }
        if comp.get("purl").is_some() && purl.is_none() {
            sbom_finding(
                &mut rows,
                limits,
                raw.len(),
                "cyclonedx.purl.invalid",
                "error",
                &format!("{name}: invalid package URL"),
            )?;
        }
        Ok(())
    };

    if let Some(root_comp) = val.pointer("/metadata/component") {
        register_component(root_comp, true)?;
        visit_components(root_comp, 2, &mut register_component)?;
    }
    visit_components(&val, 1, &mut register_component)?;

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
    let compositions = val
        .get("compositions")
        .map(|v| {
            v.as_array().ok_or_else(|| {
                fault(
                    "cyclonedx_compositions",
                    1,
                    None,
                    "Compositions must be an array",
                )
                .in_phase(DiagnosticPhase::Input)
            })
        })
        .transpose()?
        .map_or(&[][..], Vec::as_slice);
    if compositions.is_empty() {
        omissions.push(selected(json!("compositions_absent"), 0..raw.len()));
        sbom_finding(
            &mut rows,
            limits,
            raw.len(),
            "cyclonedx.composition.absent",
            "warning",
            "CycloneDX supplies no composition aggregate",
        )?;
    }
    for comp in compositions {
        let agg = comp
            .get("aggregate")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        if agg != "complete" {
            omissions.push(selected(json!(agg), 0..raw.len()));
            sbom_finding(
                &mut rows,
                limits,
                raw.len(),
                "cyclonedx.composition.incomplete",
                "warning",
                &format!("CycloneDX composition aggregate is {agg}"),
            )?;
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
        completion: Some(selected(json!(omissions.is_empty()), 0..raw.len())),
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
        BuiltinFormat::Lcov | BuiltinFormat::Cobertura | BuiltinFormat::LlvmCov => {
            let coverage = checked_coverage(format, raw, sources, limits, cancel, |file| {
                file.mapped(format)
            })?;
            Report {
                sources: coverage.sources,
                rows: coverage.rows,
                ..Report::empty("sarif@2.1.0".to_owned(), *limits)
            }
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
    let Coverage {
        sources: bound,
        rows: summaries,
        total,
    } = checked_coverage(format, raw, sources, limits, cancel, |file| file.summary())?;
    let summary = json!({
        "files": summaries.len(),
        "lines_found": total.lf,
        "lines_hit": total.lh,
        "branches_found": total.brf,
        "branches_hit": total.brh,
    });
    let report = Value::Object(serde_json::Map::from_iter([
        ("format".to_owned(), json!(COVERAGE_REPORT_FORMAT)),
        ("producer_format".to_owned(), json!(format.as_str())),
        (
            "input".to_owned(),
            json!({"bytes":raw.len(),"sha256":sha256(raw)}),
        ),
        ("sources".to_owned(), json!(bound)),
        ("summary".to_owned(), summary),
        ("files".to_owned(), Value::Array(summaries)),
        (
            "scope".to_owned(),
            json!(
                "Offline parsed coverage inventory. No test execution or certification authority."
            ),
        ),
    ]));
    super::check_encoded_size(1, limits, cancel, &report)?;
    Ok(report)
}
