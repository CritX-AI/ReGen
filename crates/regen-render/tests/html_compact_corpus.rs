// SPDX-License-Identifier: Apache-2.0
//! Measure page compaction on built sites a person names, outside the
//! repository: `REGEN_COMPACT_CORPUS` lists site output directories separated
//! by `:`, `REGEN_COMPACT_OUT` names a new directory for the compacted pages
//! and `measure.tsv`, `REGEN_COMPACT_RUNS` sets the timing passes (7) and
//! `REGEN_COMPACT_STYLES` lists further directories whose stylesheets are
//! only scanned by the whitespace guard.
//! Without `REGEN_COMPACT_CORPUS` the test does nothing. Run it with
//! `--release` for timings.
#![cfg(feature = "html")]
#![expect(
    clippy::unwrap_used,
    reason = "a measurement run stops at the first file it cannot read or write"
)]
use regen_core::{NeverCancel, contracts::Limits};
use regen_render::compact::css::stylesheet_guard;
use regen_render::html::{
    self, ParsePolicy, Recovery,
    compact::{self, Compaction, Options},
};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn files(root: &Path, extension: &str, found: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files(&path, extension, found);
        } else if path.extension().is_some_and(|value| value == extension) {
            found.push(path);
        }
    }
}
fn median(values: &mut [Duration]) -> Duration {
    values.sort();
    values.get(values.len() / 2).copied().unwrap_or_default()
}
fn micros(value: Duration) -> String {
    format!("{:.1}", value.as_secs_f64() * 1e6)
}

struct Page {
    site: String,
    relative: String,
    bytes: Vec<u8>,
    options: Options,
}

/// Every page under the named site outputs, each with its site's guard.
fn load(corpus: &std::ffi::OsStr, report: &mut String) -> Vec<Page> {
    let mut pages = Vec::new();
    for root in std::env::split_paths(corpus) {
        let site = root.file_name().unwrap().to_string_lossy().into_owned();
        let parent = root
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy();
        let site = format!("{parent}/{site}");
        let mut stylesheets = Vec::new();
        files(&root, "css", &mut stylesheets);
        let mut options = Options::default();
        for stylesheet in stylesheets {
            let bytes = std::fs::read(&stylesheet).unwrap();
            if let Some(range) = stylesheet_guard(&bytes) {
                options.text_whitespace = false;
                writeln!(
                    report,
                    "guard\t{site}\t{}\t{}..{}",
                    stylesheet.strip_prefix(&root).unwrap().display(),
                    range.start,
                    range.end
                )
                .unwrap();
            }
        }
        let mut found = Vec::new();
        files(&root, "html", &mut found);
        for path in found {
            pages.push(Page {
                site: site.clone(),
                relative: path.strip_prefix(&root).unwrap().display().to_string(),
                bytes: std::fs::read(&path).unwrap(),
                options,
            });
        }
    }
    pages
}
/// The guard's answer for every stylesheet under further directories.
fn styles(report: &mut String) {
    let roots = std::env::var_os("REGEN_COMPACT_STYLES")
        .map_or_else(Vec::new, |value| std::env::split_paths(&value).collect());
    for root in roots {
        let mut stylesheets = Vec::new();
        files(&root, "css", &mut stylesheets);
        for stylesheet in stylesheets {
            let bytes = std::fs::read(&stylesheet).unwrap();
            let found = stylesheet_guard(&bytes).map_or_else(
                || "-".to_owned(),
                |range| {
                    let text = bytes.get(range.clone()).unwrap_or_default();
                    format!(
                        "{}..{} {}",
                        range.start,
                        range.end,
                        String::from_utf8_lossy(text)
                    )
                },
            );
            writeln!(report, "styles\t{}\t{found}", stylesheet.display()).unwrap();
        }
    }
}
/// Compact one page, check it, time it over every pass and write its output;
/// whether the relation rejected it.
fn measure(page: &Page, passes: &mut [Duration], out: &Path, report: &mut String) -> bool {
    let limits = Limits::bounded();
    let recovery = ParsePolicy::document_recovery();
    let mut strict = ParsePolicy::document_recovery();
    strict.recovery = Recovery::Strict;
    let options = page.options;
    let input = html::parse(&page.bytes, "page", &recovery, &limits, &NeverCancel).unwrap();
    let first = compact::compact(&input, options, &limits);
    let output = match &first {
        Compaction::Compacted(compacted) => compacted.bytes.clone(),
        Compaction::Unchanged(_) => page.bytes.clone(),
    };
    let delivered = html::parse(&output, "page", &recovery, &limits, &NeverCancel).unwrap();
    let relation = compact::relation(&input, &delivered, options);
    let (mut compact_times, mut parse_times, mut validate_times) =
        (Vec::new(), Vec::new(), Vec::new());
    for pass in passes.iter_mut() {
        let started = Instant::now();
        let result = compact::compact(&input, options, &limits);
        let checked = compact::relation(&input, &delivered, options);
        let elapsed = started.elapsed();
        assert_eq!(checked, relation);
        drop(result);
        *pass += elapsed;
        compact_times.push(elapsed);
        let started = Instant::now();
        let parsed = html::parse(&output, "page", &strict, &limits, &NeverCancel);
        parse_times.push(started.elapsed());
        assert!(parsed.is_ok());
        let started = Instant::now();
        let valid = html::validate(&output, "page", &strict, &limits, &NeverCancel);
        validate_times.push(started.elapsed());
        assert!(valid.is_ok());
    }
    let target = out.join(&page.site).join(&page.relative);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, &output).unwrap();
    let (outcome, reason, edits, comments, text) = match &first {
        Compaction::Compacted(compacted) => (
            "compacted",
            "-",
            compacted.edits.as_slice(),
            compacted.comments,
            compacted.text_whitespace.clone(),
        ),
        Compaction::Unchanged(unchanged) => (
            "unchanged",
            unchanged.reason.name(),
            &[][..],
            unchanged.comments,
            unchanged.text_whitespace.clone(),
        ),
    };
    let count = |kind| edits.iter().filter(|edit| edit.kind == kind).count();
    let minimum = compact_times.iter().min().copied().unwrap_or_default();
    let maximum = compact_times.iter().max().copied().unwrap_or_default();
    writeln!(
        report,
        "page\t{}\t{}\t{}\t{}\t{outcome}\t{reason}\t{}\t{}\t{}\t{}\t{comments:?}\t{text:?}\t{relation:?}\t{}\t{}\t{}\t{}\t{}",
        page.site,
        page.relative,
        page.bytes.len(),
        output.len(),
        edits.len(),
        count(compact::EditKind::Comment),
        count(compact::EditKind::TagWhitespace),
        count(compact::EditKind::TextWhitespace),
        micros(median(&mut compact_times)),
        micros(minimum),
        micros(maximum),
        micros(median(&mut parse_times)),
        micros(median(&mut validate_times)),
    )
    .unwrap();
    relation.is_err()
}

#[test]
fn corpus_measurement_when_requested() {
    let Some(corpus) = std::env::var_os("REGEN_COMPACT_CORPUS") else {
        return;
    };
    let out = PathBuf::from(std::env::var_os("REGEN_COMPACT_OUT").unwrap());
    let runs: usize = std::env::var("REGEN_COMPACT_RUNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(7);
    std::fs::create_dir(&out).unwrap();
    let mut report = String::from("# guard\tsite\tstylesheet\tdeclaration\n");
    let pages = load(&corpus, &mut report);
    styles(&mut report);
    report.push_str("# page\tsite\tfile\tinput\toutput\toutcome\treason\tedits\tcomment_edits\ttag_edits\ttext_edits\tcomments\ttext_whitespace\trelation\tcompact_us_median\tcompact_us_min\tcompact_us_max\tstrict_parse_us_median\tstrict_validate_us_median\n");
    let mut passes = vec![Duration::ZERO; runs];
    let mut rejected = 0usize;
    for page in &pages {
        rejected += usize::from(measure(page, &mut passes, &out, &mut report));
    }
    let total: usize = pages.iter().map(|page| page.bytes.len()).sum();
    report.push_str("# pass\tindex\tpages\tbytes\tcompact_and_relation_us\tus_per_25000_bytes\n");
    for (index, pass) in passes.iter().enumerate() {
        let per =
            pass.as_secs_f64() * 1e6 * 25_000.0 / f64::from(u32::try_from(total.max(1)).unwrap());
        writeln!(
            report,
            "pass\t{index}\t{}\t{total}\t{}\t{per:.1}",
            pages.len(),
            micros(*pass)
        )
        .unwrap();
    }
    std::fs::write(out.join("measure.tsv"), report).unwrap();
    assert_eq!(rejected, 0, "outputs rejected by the relation");
}
