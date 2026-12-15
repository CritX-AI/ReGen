// SPDX-License-Identifier: Apache-2.0
//! Seekable ZIP32 packaging. The collector supplies the declared layout, not a directory walk.
use super::{
    Binding, Member, Record, Run, Stage, bindings, invalid, io_error, options,
    payload::{self, Listed, Payloads},
};
use crate::{
    Error, Result, StreamHasher,
    capacity::{RUN_BYTES, RUN_ENTRIES, SiteCapacity},
};
use serde::Serialize;
use std::{
    cmp::Ordering,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};
use zip::{
    CompressionMethod, DateTime, System, ZipWriter, result::ZipError, write::SimpleFileOptions,
};

// Compare to the canonical spelling, including duplicate-key rejection (a duplicate
// cannot survive reserialization), UTF-16 object-key order and ECMA number layout.
fn canonical_option(text: &str) -> bool {
    fn normalize(v: &mut serde_json::Value) -> Option<()> {
        match v {
            serde_json::Value::Object(o) => {
                if !o
                    .keys()
                    .is_sorted_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()) == Ordering::Less)
                {
                    return None;
                }
                for child in o.values_mut() {
                    normalize(child)?;
                }
            }
            serde_json::Value::Array(a) => {
                for child in a {
                    normalize(child)?;
                }
            }
            serde_json::Value::Number(n) => {
                let f = n.as_f64()?;
                if !f.is_finite() {
                    return None;
                }
                let spelling = serde_json::to_string(&f.abs()).ok()?;
                let (mantissa, exp) = spelling
                    .split_once('e')
                    .map_or((spelling.as_str(), 0), |(m, e)| {
                        (m, e.parse::<i32>().unwrap_or_default())
                    });
                let mut digits = mantissa.replace('.', "");
                let before =
                    i32::try_from(mantissa.find('.').unwrap_or(mantissa.len())).ok()? + exp;
                let nz = digits.len() - digits.trim_start_matches('0').len();
                digits.drain(..nz);
                let digits = digits.trim_end_matches('0');
                let point = before - i32::try_from(nz).ok()?;
                let mut out = String::new();
                if digits.is_empty() {
                    out.push('0');
                } else {
                    if f.is_sign_negative() {
                        out.push('-');
                    }
                    if !(-5..=21).contains(&point) {
                        let (one, tail) = digits.split_at(1);
                        out.push_str(one);
                        if !tail.is_empty() {
                            out.push('.');
                            out.push_str(tail);
                        }
                        out.push('e');
                        std::fmt::Write::write_fmt(&mut out, format_args!("{:+}", point - 1))
                            .ok()?;
                    } else if point <= 0 {
                        out.push_str("0.");
                        out.push_str(&"0".repeat(usize::try_from(-point).ok()?));
                        out.push_str(digits);
                    } else {
                        let p = usize::try_from(point).ok()?;
                        let (head, tail) = digits.split_at(p.min(digits.len()));
                        out.push_str(head);
                        if tail.is_empty() {
                            out.push_str(&"0".repeat(p - digits.len()));
                        } else {
                            out.push('.');
                            out.push_str(tail);
                        }
                    }
                }
                *n = out.parse().ok()?;
            }
            _ => (),
        }
        Some(())
    }
    let Ok(mut v) = serde_json::from_str(text) else {
        return false;
    };
    normalize(&mut v).is_some() && serde_json::to_string(&v).is_ok_and(|s| s == text)
}
fn stage(s: &str) -> bool {
    fn numeric(s: &str) -> bool {
        s == "0" || (!s.is_empty() && !s.starts_with('0') && s.bytes().all(|c| c.is_ascii_digit()))
    }
    let mut parts = s.split('/').peekable();
    for prefix in ["case", "layer"] {
        if parts.peek() == Some(&prefix) {
            parts.next();
            if !parts.next().is_some_and(numeric) {
                return false;
            }
        }
    }
    matches!(
        parts.next(),
        Some("main" | "forward" | "inverse" | "preformat")
    ) && parts.next().is_none()
}
/// The stage a stage-qualified key or path belongs to: its leading complete stage, or bare
/// `main` where it has none.
pub(super) fn key_stage(key: &str) -> &str {
    key.match_indices('/')
        .take(5)
        .map(|(i, _)| key.get(..i).unwrap_or_default())
        .find(|prefix| stage(prefix))
        .unwrap_or("main")
}
pub(super) fn device(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or_default();
    ["con", "prn", "aux", "nul"]
        .iter()
        .any(|d| stem.eq_ignore_ascii_case(d))
        || stem.as_bytes().split_last().is_some_and(|(n, p)| {
            n.is_ascii_digit() && (p.eq_ignore_ascii_case(b"com") || p.eq_ignore_ascii_case(b"lpt"))
        })
}
pub(super) fn components_cmp(a: &str, b: &str) -> Ordering {
    let mut left = a.split('/');
    let mut right = b.split('/');
    loop {
        match (left.next(), right.next()) {
            (Some(l), Some(r)) => {
                let cmp = l
                    .bytes()
                    .map(|c| c.to_ascii_lowercase())
                    .cmp(r.bytes().map(|c| c.to_ascii_lowercase()));
                if cmp != Ordering::Equal {
                    return cmp;
                }
            }
            (l, r) => return l.cmp(&r),
        }
    }
}
fn paths(members: &[Member<'_>]) -> Result<()> {
    let mut paths = Vec::with_capacity(members.len() + 1);
    paths.push("manifest.json");
    for m in members {
        if m.role == "manifest" {
            return Err(invalid(
                "the role manifest belongs to the unlisted manifest.json",
            ));
        }
        if m.role.is_empty() {
            return Err(invalid("supply a nonempty member role"));
        }
        if !stage(m.stage) {
            return Err(invalid("member stage outside the stage grammar"));
        }
        if !crate::portable_path(m.path) || m.path.split('/').any(|p| p.ends_with('.') || device(p))
        {
            return Err(invalid("supply a portable regular-file member path"));
        }
        if m.stage == "main" {
            if m.path
                .match_indices('/')
                .take(5)
                .any(|(i, _)| stage(m.path.get(..i).unwrap_or_default()))
            {
                return Err(invalid("root payload claims a stage-qualified path"));
            }
        } else if !m
            .path
            .strip_prefix(m.stage)
            .is_some_and(|s| s.starts_with('/'))
        {
            return Err(invalid("prefix the member path with its complete stage"));
        }
        paths.push(m.path);
    }
    paths.sort_unstable_by(|a, b| components_cmp(a, b));
    for (a, b) in paths.iter().zip(paths.iter().skip(1)) {
        let mut l = a.split('/');
        let mut r = b.split('/');
        loop {
            match (l.next(), r.next()) {
                (Some(x), Some(y)) if x == y => (),
                (Some(x), Some(y)) if !x.eq_ignore_ascii_case(y) => break,
                _ => {
                    return Err(invalid(
                        "duplicate, case alias or file/directory collision in member paths",
                    ));
                }
            }
        }
    }
    Ok(())
}
const FORMAT_ROLES: [(&str, &str); 5] = [
    ("dispositions", "format-dispositions.json"),
    ("output-inventory", "format-inventory.json"),
    ("output-unit-table", "format-output-units.json"),
    ("provenance", "format-provenance.json"),
    ("source-unit-table", "format-source-units.json"),
];
pub(super) fn generation(op: &str, params: &super::Parameters) -> Result<Option<&'static str>> {
    let option = |key| {
        params
            .options
            .iter()
            .flatten()
            .find(|[k, _]| k == key)
            .map(|[_, v]| v.as_str())
    };
    let kind = option("kind");
    let role = match (op, option("command"), kind) {
        ("regen.site", Some("\"init\""), Some("\"report\"" | "\"site\""))
        | ("regen.serve", Some("\"inspect\""), None) => "",
        ("regen.site", Some("\"run\""), Some("\"document\""))
        | ("regen.serve", Some("\"preview\""), Some("\"document\""))
        | ("regen.serve", Some("\"watch\""), None) => "render-report",
        ("regen.site", Some("\"run\""), Some("\"site\""))
        | ("regen.serve", Some("\"preview\""), Some("\"site\""))
        | ("regen.site", Some("\"site\""), None) => "site-report",
        ("regen.site", Some("\"run\""), Some("\"guide\""))
        | ("regen.serve", Some("\"docs-dev\""), None) => "guide",
        ("regen.site" | "regen.serve", _, _) => {
            return Err(invalid(
                "supply the effective command and its applicable project kind",
            ));
        }
        _ => return Ok(None),
    };
    Ok(Some(role))
}
fn roles(op: &str, params: &super::Parameters, members: &[Member<'_>]) -> Result<()> {
    let variant = generation(op, params)?;
    for group in members.chunk_by(|a, b| a.stage == b.stage) {
        let Some(first) = group.first() else { continue };
        let one = |role: &str| group.iter().filter(|m| m.role == role).count() == 1;
        let main = first.stage == "main";
        if main && !one("run") {
            return Err(invalid("declare exactly one main/run.json"));
        }
        let required = match op {
            "regen.measure" | "regen.measure-time" | "regen.explore" => "metrics",
            "regen.measure-set" => "metrics-set",
            "regen.roundtrip" => "roundtrip",
            "regen.trace" => "trace",
            "regen.render" => "render-report",
            "regen.diagram" => "diagram-report",
            "regen.graph" => "graph-report",
            "regen.site" | "regen.serve" => match variant {
                Some("guide") => "site-report",
                other => other.unwrap_or_default(),
            },
            "regen.documentation" | "regen.documentation-assembly" => "site-report",
            _ => "",
        };
        if let Some(m) = group
            .iter()
            .find(|m| !report_admitted(op, variant, m.role, m.stage))
        {
            return Err(invalid(&format!(
                "a {} report does not belong to this operation and variant at stage {}",
                m.role, m.stage
            )));
        }
        if main && !required.is_empty() && !one(required) {
            return Err(invalid(&format!(
                "declare one {required} for this operation"
            )));
        }
        let conversion = matches!(op, "regen.convert" | "regen.normalize")
            || group.iter().any(|m| {
                m.role == "converted-output" || FORMAT_ROLES.iter().any(|(r, _)| r == &m.role)
            });
        if matches!(op, "regen.convert" | "regen.normalize")
            && group.iter().any(|m| {
                !matches!(m.role, "run" | "native-observation")
                    && !FORMAT_ROLES.iter().any(|(r, _)| *r == m.role)
            })
        {
            return Err(invalid("extra role in a format conversion"));
        }
        if conversion && FORMAT_ROLES.iter().any(|(r, _)| !one(r)) {
            return Err(invalid(
                "completed conversion needs one inventory, both unit tables, dispositions and provenance",
            ));
        }
        if conversion
            && matches!(
                op,
                "regen.measure"
                    | "regen.measure-time"
                    | "regen.explore"
                    | "regen.measure-set"
                    | "regen.trace"
            )
            && !one("converted-output")
        {
            return Err(invalid(
                "retain the converted output for a completed measurement or trace stage",
            ));
        }
        if op == "regen.measure-set"
            && first.stage.starts_with("case/")
            && first.stage.ends_with("/main")
            && !one("member-metrics")
        {
            return Err(invalid("retain metrics for each attempted case"));
        }
        if (op == "regen.documentation" || variant == Some("guide")) && main && !one("adapter") {
            return Err(invalid("retain the guide adapter"));
        }
        if op == "regen.documentation-assembly" && main && !one("assembly") {
            return Err(invalid("retain the documentation assembly"));
        }
        validate_role_paths(group, main)?;
    }
    Ok(())
}
/// Whether an operation and its effective variant admit a report role at a stage. Roles that
/// are not reports (products, controls, observations, format members) are admitted here and
/// checked elsewhere. Decided from the operation, variant and stage alone, before any payload
/// is read.
pub(super) fn report_admitted(op: &str, variant: Option<&str>, role: &str, stage: &str) -> bool {
    let main = stage == "main";
    let site = matches!(op, "regen.documentation" | "regen.documentation-assembly")
        || matches!(variant, Some("site-report" | "guide"));
    let guide = op == "regen.documentation" || variant == Some("guide");
    match role {
        "metrics" => main && matches!(op, "regen.measure" | "regen.measure-time" | "regen.explore"),
        "metrics-set" => main && op == "regen.measure-set",
        "member-metrics" => {
            op == "regen.measure-set"
                && stage
                    .strip_prefix("case/")
                    .and_then(|rest| rest.strip_suffix("/main"))
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        }
        "trace" => main && op == "regen.trace",
        "roundtrip" => main && op == "regen.roundtrip",
        "render-report" => main && (op == "regen.render" || variant == Some("render-report")),
        "diagram-report" => main && op == "regen.diagram",
        "graph-report" => main && op == "regen.graph",
        "site-report" | "page-report" | "offline-packet" => main && site,
        "site-processing" => main && op == "regen.site" && variant == Some("site-report"),
        "adapter" | "native-input" => main && guide,
        "assembly" => main && op == "regen.documentation-assembly",
        _ => true,
    }
}
fn validate_role_paths(group: &[Member<'_>], main: bool) -> Result<()> {
    let mut observations = Vec::new();
    for m in group {
        let path = if main {
            m.path
        } else {
            m.path
                .strip_prefix(m.stage)
                .and_then(|p| p.strip_prefix('/'))
                .unwrap_or_default()
        };
        let fixed = match m.role {
            "run" if !main => return Err(invalid("run.json belongs in bare main")),
            "run" => Some("run.json"),
            "metrics" | "member-metrics" => Some("regen-metrics.json"),
            "metrics-set" => Some("regen-metrics-set.json"),
            "trace" => Some("regen-trace.json"),
            "roundtrip" => Some("regen-roundtrip.json"),
            "site-processing" => Some("site-processing.json"),
            _ => FORMAT_ROLES
                .iter()
                .find(|(r, _)| *r == m.role)
                .map(|(_, p)| *p),
        };
        if fixed.is_some_and(|p| p != path) {
            return Err(invalid("use the required native path for the member role"));
        }
        if m.role == "native-observation" {
            observations.push(path);
        }
    }
    if let [path] = observations.as_slice() {
        if *path != "native-observation.json" {
            return Err(invalid(
                "use native-observation.json for a single observation",
            ));
        }
    } else {
        for i in 0..observations.len() {
            let path = format!("native-observations/{i}.json");
            if observations.binary_search(&path.as_str()).is_err() {
                return Err(invalid(
                    "number native observations in node order from zero",
                ));
            }
        }
    }
    Ok(())
}
pub(super) fn validate(
    record: Record<'_>,
    run: &Run,
    members: &[Member<'_>],
) -> Result<SiteCapacity> {
    record.validate()?;
    if members.len() >= RUN_ENTRIES {
        return Err(limit(
            "entries",
            members.len().saturating_add(1) as u64,
            RUN_ENTRIES as u64,
            None,
        ));
    }
    let s = &run.selection;
    if run.format != "regen.run/1" || s.evidence != "complete" {
        return Err(invalid("run tag or evidence level mismatch"));
    }
    if run.operation != record.operation {
        return Err(invalid("run and manifest operation differ"));
    }
    if !matches!(s.origin.as_str(), "explicit" | "environment" | "project") {
        return Err(invalid("selection origin outside its values"));
    }
    let cap = crate::capacity::run_capacity(&s.capacity)?;
    if let Some(site_id) = &s.site_capacity {
        let site_cap = SiteCapacity::from_id(site_id).map_err(|e| invalid(&e.message))?;
        if site_cap.name() != s.capacity {
            return Err(invalid(
                "selection site_capacity does not match selection capacity",
            ));
        }
    }
    let allowed =
        options(record.operation).ok_or_else(|| invalid("supply a run-record operation ID"))?;
    let memory = working_memory(members);
    charge("working memory", memory, cap.memory_bytes(), Some(cap))?;
    let params = &s.parameters;
    for slot in [
        &params.conversion,
        &params.destination,
        &params.request_id,
        &params.source_format,
        &params.target_format,
    ] {
        if slot.as_ref().is_some_and(String::is_empty)
            || (slot.is_none() && matches!(record.operation, "regen.convert" | "regen.normalize"))
        {
            return Err(invalid("supply the resolved, nonempty operation slots"));
        }
    }
    if params
        .destination
        .as_ref()
        .is_some_and(|s| !crate::portable_path(s))
    {
        return Err(invalid("destination must be a portable logical name"));
    }
    if let Some(opts) = &params.options {
        if opts.is_empty() || !opts.iter().map(|[n, _]| n).is_sorted_by(|a, b| a < b) {
            return Err(invalid(
                "omit empty options and order the rest by unique name",
            ));
        }
        for [name, value] in opts {
            // A parsed option can be a dense array of minimum-size values.
            charge(
                "option working memory",
                memory.saturating_add((value.len() as u64).saturating_mul(256)),
                cap.memory_bytes(),
                Some(cap),
            )?;
            if !allowed.split_ascii_whitespace().any(|n| n == name) {
                return Err(invalid("unknown option name for this operation"));
            }
            if !canonical_option(value) {
                return Err(invalid("noncanonical option value"));
            }
        }
    }
    validate_bindings_and_layout(record, run, members)?;
    Ok(cap)
}
/// Account writer-owned buffers, ZIP names/headers and temporary sorting indexes
/// before allocating them. The caller retains the supplied control fields.
fn working_memory(members: &[Member<'_>]) -> u64 {
    members.iter().fold(4 * 1024 * 1024u64, |n, m| {
        n.saturating_add(2048 + 8 * m.path.len() as u64)
    })
}
fn validate_bindings_and_layout(
    record: Record<'_>,
    run: &Run,
    members: &[Member<'_>],
) -> Result<()> {
    let s = &run.selection;
    bindings(&run.bindings, false)?;
    for binding in run
        .bindings
        .iter()
        .filter(|binding| binding.role == "identity")
    {
        let key = binding.key.rsplit('/').next().unwrap_or(&binding.key);
        if key.starts_with("urn:regen:contract:common:") {
            let (id, version) = key.rsplit_once('@').unwrap_or((key, ""));
            payload::validate_common_binding(id, version, &binding.sha256)?;
        }
    }
    let bound = |k| {
        run.bindings
            .binary_search_by(|b| b.identity().cmp(&k))
            .ok()
            .and_then(|i| run.bindings.get(i))
    };
    for b in record.inputs.iter().chain(record.outputs) {
        if bound(b.identity()) != Some(b) {
            return Err(invalid("manifest file identity differs from run binding"));
        }
    }
    if !members
        .iter()
        .map(|m| (m.stage, m.path))
        .is_sorted_by(|a, b| a < b)
    {
        return Err(invalid("supply members in unique (stage,path) order"));
    }
    let mut runs = members.iter().filter(|m| m.role == "run");
    if !matches!(
        (runs.next(), runs.next()),
        (Some(m), None) if m.stage == "main" && m.path == "run.json"
    ) {
        return Err(invalid("declare exactly one main/run.json"));
    }
    paths(members)?;
    roles(record.operation, &run.selection.parameters, members)?;
    if !s.checks.iter().is_sorted_by(|a, b| a < b) || s.checks.len() != run.checks.len() {
        return Err(invalid("supply one ordered check for every selection"));
    }
    for ([st, id], c) in s.checks.iter().zip(&run.checks) {
        if st != &c.stage || id != &c.id || id.is_empty() {
            return Err(invalid("check differs from its selection"));
        }
        if !stage(st) {
            return Err(invalid("check stage outside the stage grammar"));
        }
        if bound((&c.checker[0], &c.checker[1])).is_none() {
            return Err(invalid("unbound checker"));
        }
        if !matches!(
            c.outcome.as_str(),
            "passed" | "failed" | "refused" | "not_run"
        ) {
            return Err(invalid("check outcome outside its values"));
        }
        if let Some(o) = &c.observation {
            if !(o.pointer.is_empty() || o.pointer.starts_with('/'))
                || o.pointer
                    .match_indices('~')
                    .any(|(i, _)| !matches!(o.pointer.as_bytes().get(i + 1), Some(b'0' | b'1')))
            {
                return Err(invalid("check pointer is not an RFC 6901 JSON pointer"));
            }
            if members
                .binary_search_by_key(&(st.as_str(), o.path.as_str()), |m| (m.stage, m.path))
                .ok()
                .and_then(|i| members.get(i))
                .is_none_or(|m| m.role != "native-observation")
            {
                return Err(invalid(
                    "check observation is not a native observation in its stage",
                ));
            }
        } else if c.outcome != "not_run" {
            return Err(invalid("an executed check requires a native observation"));
        }
    }
    Ok(())
}

fn limit(role: &str, attempted: u64, max: u64, cap: Option<SiteCapacity>) -> Error {
    let large = if max == SiteCapacity::BoundedV1.memory_bytes() {
        SiteCapacity::LargeV1.memory_bytes()
    } else {
        SiteCapacity::LargeV1.report_bytes()
    };
    let next = if cap == Some(SiteCapacity::BoundedV1) && attempted <= large {
        "use --capacity large or --evidence summary"
    } else {
        "use --evidence summary or split the run"
    };
    if role == "entries" {
        return Error::limit(format!(
            "complete/{role} observed {attempted}; limit {max}; {next}. Previous output unchanged."
        ));
    }
    let budget = if cap.is_some_and(|capacity| max == capacity.report_bytes()) {
        "report_bytes"
    } else if max == RUN_BYTES {
        "spool_bytes"
    } else {
        "memory_bytes"
    };
    Error::limit(format!(
        "complete/{role} needs at least {attempted} bytes; {budget} limit {max} bytes; {next}. Previous output unchanged."
    ))
}
pub(super) fn charge(role: &str, n: u64, max: u64, cap: Option<SiteCapacity>) -> Result<()> {
    if n > max {
        Err(limit(role, n, max, cap))
    } else {
        Ok(())
    }
}
fn from_io(e: &io::Error) -> Error {
    e.get_ref()
        .and_then(|x| x.downcast_ref::<Error>())
        .cloned()
        .unwrap_or_else(|| io_error(e))
}
fn zip_err(e: ZipError) -> Error {
    match e {
        ZipError::Io(e) => from_io(&e),
        _ => io_error(e),
    }
}
const CHUNK: usize = 64 * 1024;
#[derive(Serialize)]
struct Row<'a> {
    bytes: u64,
    path: &'a str,
    role: &'a str,
    sha256: String,
    stage: &'a str,
}
#[derive(Serialize)]
struct Manifest<'a> {
    evidence: &'static str,
    format: &'static str,
    inputs: &'a [Binding],
    members: &'a [Row<'a>],
    operation: &'a str,
    outputs: &'a [Binding],
    producer: &'a super::Producer,
}

struct Spool<'a> {
    file: &'a mut File,
    hash: StreamHasher,
    bytes: u64,
    previous: u64,
    declared: Option<u64>,
    role: &'a str,
}
impl Write for Spool<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.bytes + buf.len() as u64;
        if self.declared.is_some_and(|size| n > size) {
            return Err(io::Error::other(length_mismatch()));
        }
        charge(self.role, self.previous.saturating_add(n), RUN_BYTES, None)
            .map_err(io::Error::other)?;
        self.file.write_all(buf)?;
        self.hash.update(buf);
        self.bytes = n;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn length_mismatch() -> Error {
    invalid("member length differs from its declared size")
}

/// Charge the high-water mark, not cumulative writes: ZIP patches CRC and size
/// in place. `set_flush_on_finish_file(true)` delimits members after that patch.
struct Packed<'a> {
    file: File,
    layout: &'a [Member<'a>],
    cap: SiteCapacity,
    pos: u64,
    end: u64,
    start: u64,
    site: u64,
    refused: Option<Error>,
}
impl Packed<'_> {
    fn payload(&self, m: Member<'_>, end: u64) -> u64 {
        end.saturating_sub(self.start + 30 + m.path.len() as u64)
    }
    fn admit(&self, end: u64) -> Result<()> {
        charge("archive", end, RUN_BYTES, None)?;
        if let Some(m) = self.layout.first() {
            // The reader charges the same function with the finished compressed size.
            let mut site = self.site;
            payload::report_charge(m.role, self.payload(*m, end), &mut site, self.cap)?;
        }
        Ok(())
    }
}
fn site(role: &str) -> bool {
    matches!(role, "site-report" | "page-report")
}
impl Write for Packed<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let end = self.pos + b.len() as u64;
        if self.refused.is_some() {
            // ZipWriter retries finalization on drop. Never write those bytes to the stage.
            return Ok(b.len());
        }
        if let Err(e) = self.admit(end) {
            self.refused = Some(e.clone());
            return Err(io::Error::other(e));
        }
        let n = self.file.write(b)?;
        self.pos += n as u64;
        self.end = self.end.max(self.pos);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Some((m, next)) = self.layout.split_first() {
            if site(m.role) {
                self.site += self.payload(*m, self.end);
            }
            self.start = self.end;
            self.layout = next;
        }
        self.file.flush()
    }
}
impl Read for Packed<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(b)?;
        self.pos += n as u64;
        Ok(n)
    }
}
impl Seek for Packed<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.pos = self.file.seek(to)?;
        Ok(self.pos)
    }
    fn stream_position(&mut self) -> io::Result<u64> {
        Ok(self.pos)
    }
}

/// The spooled members, before packaging, as the payload checks read them.
struct Spooled<'a> {
    file: &'a mut File,
    rows: &'a [Row<'a>],
    offsets: Vec<u64>,
    by_name: Vec<usize>,
    working: u64,
    cap: SiteCapacity,
}
impl<'a> Spooled<'a> {
    fn new(file: &'a mut File, rows: &'a [Row<'a>], working: u64, cap: SiteCapacity) -> Self {
        let mut offsets = Vec::with_capacity(rows.len());
        let mut at = 0;
        for r in rows {
            offsets.push(at);
            at += r.bytes;
        }
        let mut by_name: Vec<usize> = (0..rows.len()).collect();
        by_name.sort_unstable_by_key(|&i| rows.get(i).map(|r| r.path));
        Self {
            file,
            rows,
            offsets,
            by_name,
            working,
            cap,
        }
    }
    fn verify(mut self, run: &Run, record: Record<'_>) -> Result<()> {
        payload::verify(&mut self, run, record).map(drop)
    }
}
impl Payloads for Spooled<'_> {
    fn count(&self) -> usize {
        self.rows.len()
    }
    fn listed(&self, i: usize) -> Listed<'_> {
        let r = self.rows.get(i);
        Listed {
            stage: r.map_or("", |r| r.stage),
            role: r.map_or("", |r| r.role),
            path: r.map_or("", |r| r.path),
            bytes: r.map_or(0, |r| r.bytes),
            sha256: r.map_or("", |r| &r.sha256),
        }
    }
    fn find(&self, path: &str) -> Option<usize> {
        let at = self
            .by_name
            .binary_search_by(|&i| self.rows.get(i).map_or("", |r| r.path).cmp(path))
            .ok()?;
        self.by_name.get(at).copied()
    }
    fn load(&mut self, i: usize) -> Result<Vec<u8>> {
        let (Some(&at), Some(r)) = (self.offsets.get(i), self.rows.get(i)) else {
            return Err(invalid("no member with that exact path"));
        };
        self.file.seek(SeekFrom::Start(at)).map_err(io_error)?;
        let mut bytes = vec![0; usize::try_from(r.bytes).map_err(io_error)?];
        self.file.read_exact(&mut bytes).map_err(io_error)?;
        Ok(bytes)
    }
    fn working(&self) -> u64 {
        self.working
    }
    fn capacity(&self) -> SiteCapacity {
        self.cap
    }
}

fn copy_source(mut input: impl Read, out: &mut Spool<'_>, buf: &mut [u8]) -> Result<()> {
    loop {
        let n = match input.read(buf) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            r => r.map_err(io_error)?,
        };
        if n == 0 {
            return Ok(());
        }
        out.write_all(
            buf.get(..n)
                .ok_or_else(|| invalid("source returned an invalid read length"))?,
        )
        .map_err(|e| from_io(&e))?;
    }
}
fn zip_options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .system(System::Unix)
        .external_attributes(0o100_644 << 16)
        .last_modified_time(DateTime::default())
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(9))
}
impl<'a> Manifest<'a> {
    fn new(record: Record<'a>, members: &'a [Row<'a>]) -> Self {
        Self {
            evidence: "complete",
            format: "regen.run-evidence/1",
            inputs: record.inputs,
            members,
            operation: record.operation,
            outputs: record.outputs,
            producer: record.producer,
        }
    }
}
/// Check member paths against a component, a depth and a directory limit: at most
/// `read::UNPACK_COMPONENT_BYTES` a component, `depth` components a path, and `directories` distinct
/// directories over all of them, a shared ancestor counted once. The writer applies the unpack limits to the records it writes, so that unpack
/// accepts whatever it writes; unpack applies them to a listing before it creates anything.
pub(super) fn path_bounds<'a>(
    paths: impl IntoIterator<Item = &'a str>,
    what: &str,
    directories: u64,
    depth: u64,
) -> Result<()> {
    let mut made = std::collections::BTreeSet::new();
    for path in paths {
        for component in path.split('/') {
            charge(
                &format!("{what} path component"),
                component.len() as u64,
                super::read::UNPACK_COMPONENT_BYTES,
                None,
            )?;
        }
        charge(
            &format!("{what} path depth"),
            path.split('/').count() as u64,
            depth,
            None,
        )?;
        for (at, _) in path.match_indices('/') {
            if made.insert(path.get(..at).unwrap_or_default()) {
                charge(
                    &format!("{what} directories"),
                    made.len() as u64,
                    directories,
                    None,
                )?;
            }
        }
    }
    Ok(())
}
/// Where the writer puts a record: renamed over a path once complete, or kept in an unnamed temporary file of a
/// directory, which has no name while it is written or afterwards.
pub(super) enum Target<'a> {
    Path(&'a Path),
    Unnamed(&'a Path),
}
impl Target<'_> {
    /// A new file for the spool (`private`) or the archive: a sibling stage of the path, or an unnamed file.
    fn file(&self, private: bool) -> Result<(Option<Stage>, File)> {
        match self {
            Target::Path(dest) => {
                let (stage, file) = Stage::create(dest, private)?;
                Ok((Some(stage), file))
            }
            Target::Unnamed(dir) => super::read::anonymous_file(dir)
                .ok_or_else(|| io_error("this platform has no unnamed temporary file"))?
                .map(|file| (None, file))
                .map_err(io_error),
        }
    }
    /// Close the archive: renamed over the path, or kept and read from its start.
    fn finish(self, stage: Option<Stage>, file: File) -> Result<Option<File>> {
        if let (Target::Path(dest), Some(stage)) = (self, stage) {
            return stage.install(file, dest).map(|()| None);
        }
        let mut file = file;
        file.sync_all().map_err(io_error)?;
        file.rewind().map_err(io_error)?;
        Ok(Some(file))
    }
}
fn append_manifest(
    spool: &mut File,
    record: Record<'_>,
    rows: &[Row<'_>],
    used: u64,
) -> Result<u64> {
    let manifest = Manifest::new(record, rows);
    let mut out = Spool {
        file: spool,
        bytes: 0,
        hash: StreamHasher::new(),
        previous: used,
        declared: None,
        role: "manifest",
    };
    write_json(&mut out, &manifest)?;
    Ok(out.bytes)
}

/// Before opening any payload, reject a compact stage that cannot fit even
/// with zero bytes for the still-unknown sizes. `admit` later uses measured sizes.
fn preflight_compact(members: &[Member<'_>], cap: SiteCapacity) -> Result<()> {
    for group in members.chunk_by(|a, b| a.stage == b.stage) {
        if !group
            .iter()
            .any(|m| m.role == crate::compact::SOURCE_UNITS_ROLE)
        {
            continue;
        }
        let compact = group.iter().filter(|m| {
            matches!(
                m.role,
                crate::compact::SOURCE_UNITS_ROLE
                    | crate::compact::OUTPUT_UNITS_ROLE
                    | "dispositions"
                    | "provenance"
            )
        });
        let advertised = compact.fold(0u64, |sum, m| sum.saturating_add(m.bytes.unwrap_or(0)));
        payload::compact_admission(0, advertised, cap)?;
    }
    Ok(())
}

pub(super) fn write<R: Read>(
    target: Target<'_>,
    record: Record<'_>,
    run: &Run,
    members: &[Member<'_>],
    mut open: impl FnMut(Member<'_>) -> Result<R>,
) -> Result<Option<File>> {
    let cap = validate(record, run, members)?;
    path_bounds(
        members.iter().map(|m| m.path),
        "member",
        super::read::UNPACK_DIRECTORIES,
        super::read::UNPACK_DEPTH,
    )?;
    let advertised = members
        .iter()
        .fold(0u64, |n, m| n.saturating_add(m.bytes.unwrap_or(0)));
    charge("expanded", advertised, RUN_BYTES, None)?;
    preflight_compact(members, cap)?;
    let (_scratch, mut spool) = target.file(true)?;
    let mut rows = Vec::with_capacity(members.len());
    let mut used = 0u64;
    let mut buf = vec![0; CHUNK];
    for &m in members {
        // Earlier streams with unknown sizes may have consumed the advertised budget.
        charge(
            m.role,
            used.saturating_add(m.bytes.unwrap_or(0)),
            RUN_BYTES,
            None,
        )?;
        let mut out = Spool {
            file: &mut spool,
            bytes: 0,
            hash: StreamHasher::new(),
            previous: used,
            declared: m.bytes,
            role: m.role,
        };
        if m.role == "run" {
            write_json(&mut out, run)?;
        } else {
            copy_source(open(m)?, &mut out, &mut buf)?;
        }
        if m.bytes.is_some_and(|n| n != out.bytes) {
            return Err(length_mismatch());
        }
        rows.push(Row {
            bytes: out.bytes,
            path: m.path,
            role: m.role,
            sha256: out.hash.finish(),
            stage: m.stage,
        });
        used += out.bytes;
    }
    let manifest_bytes = append_manifest(&mut spool, record, &rows, used)?;
    admit(&mut spool, &rows, manifest_bytes, cap, run, record)?;
    let manifest = Member {
        stage: "main",
        role: "manifest",
        path: "manifest.json",
        bytes: Some(manifest_bytes),
    };
    let layout: Vec<_> = std::iter::once(manifest)
        .chain(members.iter().copied())
        .collect();
    let (stage, file) = target.file(false)?;
    let mut zip = ZipWriter::new(Packed {
        file,
        layout: &layout,
        cap,
        pos: 0,
        end: 0,
        start: 0,
        site: 0,
        refused: None,
    });
    zip.set_flush_on_finish_file(true);
    spool.seek(SeekFrom::Start(used)).map_err(io_error)?;
    write_member(
        &mut spool,
        &mut zip,
        &mut buf,
        manifest.path,
        manifest_bytes,
    )?;
    spool.rewind().map_err(io_error)?;
    let mut remaining = rows.as_slice();
    let budget = cap.memory_bytes().saturating_sub(working_memory(members));
    while let Some((first, rest)) = remaining.split_first() {
        if let Some((group,tail)) = remaining.split_first_chunk::<5>()
            && group.iter().zip(FORMAT_ROLES).all(|(r,(role,_))|r.stage==first.stage && r.role==role)
            && group.iter().filter(|r|r.bytes>=CHUNK as u64).count()>=2
            // Allow the raw buffers and up to three times their length for
            // growing DEFLATE output, plus each worker's stack and codec.
            && group.iter().map(|r|4*r.bytes+4*1024*1024).sum::<u64>()<=budget
        {
            compress_stage(&mut spool, &mut zip, group)?;
            remaining = tail;
        } else {
            write_member(&mut spool, &mut zip, &mut buf, first.path, first.bytes)?;
            remaining = rest;
        }
    }
    let out = zip.finish().map_err(zip_err)?;
    if let Some(e) = out.refused {
        return Err(e);
    }
    target.finish(stage, out.file)
}
fn write_member(
    spool: &mut File,
    zip: &mut ZipWriter<Packed<'_>>,
    buf: &mut [u8],
    path: &str,
    mut n: u64,
) -> Result<()> {
    zip.start_file(path, zip_options()).map_err(zip_err)?;
    while n != 0 {
        let take = usize::try_from(n.min(CHUNK as u64)).map_err(io_error)?;
        let (chunk, _) = buf.split_at_mut(take);
        spool.read_exact(chunk).map_err(io_error)?;
        zip.write_all(chunk).map_err(|e| from_io(&e))?;
        n -= take as u64;
    }
    Ok(())
}

/// The five validated format members are independent DEFLATE streams. The
/// writer still charges and appends them in manifest order, with exactly the
/// same encoder settings and chunk boundaries as the streaming path.
fn compress_stage(
    spool: &mut File,
    zip: &mut ZipWriter<Packed<'_>>,
    rows: &[Row<'_>; 5],
) -> Result<()> {
    std::thread::scope(|scope| {
        let mut jobs = Vec::with_capacity(rows.len());
        for row in rows {
            let mut input = vec![0; usize::try_from(row.bytes).map_err(io_error)?];
            spool.read_exact(&mut input).map_err(io_error)?;
            jobs.push(
                std::thread::Builder::new()
                    .spawn_scoped(scope, move || {
                        let mut builder = zip::write::ZipFileBuilder::new(row.path, zip_options())
                            .map_err(zip_err)?;
                        for chunk in input.chunks(CHUNK) {
                            builder.write_all(chunk).map_err(io_error)?;
                        }
                        builder.finish().map_err(zip_err)
                    })
                    .map_err(io_error)?,
            );
        }
        for job in jobs {
            let entry = job
                .join()
                .map_err(|_panic| io_error("format record compression stopped"))??;
            zip.add_prepared_file(entry).map_err(zip_err)?;
        }
        Ok(())
    })
}
/// Admit by the reader's charges and refuse any payload the reader would refuse, before a
/// byte of the archive is written.
fn admit(
    spool: &mut File,
    rows: &[Row<'_>],
    manifest_bytes: u64,
    cap: SiteCapacity,
    run: &Run,
    record: Record<'_>,
) -> Result<()> {
    let working = payload::control_admission(
        cap,
        rows.len() as u64 + 1,
        rows.iter().map(|r| r.path.len() as u64).sum::<u64>() + "manifest.json".len() as u64,
        rows.iter().find(|r| r.role == "run").map_or(0, |r| r.bytes),
        manifest_bytes,
    )?;
    Spooled::new(spool, rows, working, cap).verify(run, record)
}
fn write_json(out: &mut Spool<'_>, doc: &impl Serialize) -> Result<()> {
    let mut buf = io::BufWriter::with_capacity(CHUNK, out);
    serde_json::to_writer(&mut buf, doc).map_err(|e| from_io(&e.into()))?;
    buf.into_inner().map_err(|e| from_io(e.error()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{Parameters, Selection};
    use super::*;

    #[test]
    fn operations_refuse_missing_required_roles() -> Result<()> {
        let run = Member {
            stage: "main",
            path: "run.json",
            role: "run",
            bytes: None,
        };
        for (op, required) in [
            ("regen.measure", &[("metrics", "regen-metrics.json")][..]),
            ("regen.measure-time", &[("metrics", "regen-metrics.json")]),
            ("regen.explore", &[("metrics", "regen-metrics.json")]),
            (
                "regen.measure-set",
                &[("metrics-set", "regen-metrics-set.json")],
            ),
            ("regen.trace", &[("trace", "regen-trace.json")]),
            ("regen.roundtrip", &[("roundtrip", "regen-roundtrip.json")]),
            ("regen.render", &[("render-report", "render.json")]),
            ("regen.diagram", &[("diagram-report", "diagram.json")]),
            ("regen.graph", &[("graph-report", "graph.json")]),
            (
                "regen.documentation",
                &[("site-report", "site.json"), ("adapter", "adapter.json")],
            ),
            (
                "regen.documentation-assembly",
                &[("site-report", "site.json"), ("assembly", "assembly.json")],
            ),
            ("regen.convert", &FORMAT_ROLES),
            ("regen.normalize", &FORMAT_ROLES),
        ] {
            let members: Vec<_> = std::iter::once(run)
                .chain(
                    required
                        .iter()
                        .map(|&(role, path)| Member { path, role, ..run }),
                )
                .collect();
            roles(op, &Parameters::default(), &members)?;
            for &(missing, _) in required {
                let incomplete: Vec<_> = members
                    .iter()
                    .copied()
                    .filter(|m| m.role != missing)
                    .collect();
                let e = roles(op, &Parameters::default(), &incomplete)
                    .err()
                    .ok_or_else(|| invalid("accepted missing role"))?;
                assert_eq!(
                    e.disposition,
                    crate::contracts::Disposition::InvalidInput,
                    "{op}: {missing}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn project_and_live_roles_follow_the_resolved_variant() -> Result<()> {
        let run = Member {
            stage: "main",
            path: "run.json",
            role: "run",
            bytes: None,
        };
        for (op, command, kind, expected) in [
            ("regen.site", "init", "report", ""),
            ("regen.site", "init", "site", ""),
            ("regen.site", "site", "", "site-report"),
            ("regen.site", "run", "site", "site-report"),
            ("regen.site", "run", "document", "render-report"),
            ("regen.site", "run", "guide", "guide"),
            ("regen.serve", "preview", "site", "site-report"),
            ("regen.serve", "preview", "document", "render-report"),
            ("regen.serve", "watch", "", "render-report"),
            ("regen.serve", "docs-dev", "", "guide"),
            ("regen.serve", "inspect", "", ""),
        ] {
            let mut opts = vec![["command".into(), format!("\"{command}\"")]];
            if !kind.is_empty() {
                opts.push(["kind".into(), format!("\"{kind}\"")]);
            }
            let params = Parameters {
                options: Some(opts),
                ..Parameters::default()
            };
            let report = |role| Member {
                role,
                path: role,
                ..run
            };
            let mut layout = vec![run];
            if expected == "guide" {
                layout.extend([report("site-report"), report("adapter")]);
            } else if !expected.is_empty() {
                layout.push(report(expected));
            }
            roles(op, &params, &layout)?;
            layout.push(Member {
                path: "site-processing.json",
                ..report("site-processing")
            });
            if op == "regen.site" && expected == "site-report" {
                roles(op, &params, &layout)?;
                layout
                    .last_mut()
                    .ok_or_else(|| invalid("missing processing member"))?
                    .path = "guide/site-processing.json";
            }
            assert!(roles(op, &params, &layout).is_err(), "{command}/{kind}");
            layout.pop();
            if layout.len() == 1 {
                layout.push(report("site-report"));
            } else {
                layout.pop();
            }
            assert!(roles(op, &params, &layout).is_err(), "{command}/{kind}");
        }
        Ok(())
    }

    #[test]
    fn canonical_options_compare_the_original_text() {
        for value in [
            "true",
            "0",
            "1e-7",
            "0.000001",
            "100000000000000000000",
            "1e+21",
            r#"{"a":[null,false],"b":"\n"}"#,
            r#"{"𐀀":0,"":1}"#,
        ] {
            assert!(canonical_option(value), "{value}");
        }
        for value in [
            "-0",
            "1.0",
            "1e21",
            "1e-6",
            "0.0000001",
            "9007199254740993",
            r#"{"b":0,"a":0}"#,
            r#"{"a":0,"a":0}"#,
            r#""\u0061""#,
            " true",
        ] {
            assert!(!canonical_option(value), "{value}");
        }
    }

    #[test]
    fn inclusive_byte_limits_before_write() -> Result<()> {
        let dest = std::env::temp_dir().join("regen-budget-test.zip");
        let (_stage, file) = Stage::create(&dest, true)?;
        let members = [Member {
            path: "site.json",
            role: "site-report",
            stage: "main",
            bytes: None,
        }];
        for cap in SiteCapacity::ALL {
            for site_bytes in [0, 17] {
                let mut sink = Packed {
                    file: file.try_clone().map_err(io_error)?,
                    layout: &members,
                    cap,
                    pos: 0,
                    end: 0,
                    start: 0,
                    site: site_bytes,
                    refused: None,
                };
                let end = 30 + 9 + cap.report_bytes() - site_bytes;
                // Seed the already-accounted prefix; write only the boundary byte.
                sink.pos = end - 1;
                sink.write_all(b"x").map_err(io_error)?;
                assert!(sink.write_all(b"x").is_err());
                assert_eq!(sink.pos, end);
                sink.flush().map_err(io_error)?;
                assert_eq!(sink.site, cap.report_bytes());
            }
        }
        let mut archive = Packed {
            file,
            layout: &[],
            cap: SiteCapacity::BoundedV1,
            pos: 0,
            end: 0,
            start: 0,
            site: 0,
            refused: None,
        };
        archive.pos = RUN_BYTES - 1;
        archive.write_all(b"x").map_err(io_error)?;
        assert!(archive.write_all(b"x").is_err());
        assert_eq!(archive.pos, RUN_BYTES);
        archive.file.rewind().map_err(io_error)?;
        let mut spool = Spool {
            file: &mut archive.file,
            hash: StreamHasher::new(),
            bytes: RUN_BYTES - 1,
            previous: 0,
            declared: None,
            role: "run",
        };
        spool.write_all(b"x").map_err(io_error)?;
        assert!(spool.write_all(b"x").is_err());
        Ok(())
    }

    #[test]
    fn declared_population_bounds() -> Result<()> {
        let producer = super::super::Producer {
            sha256: crate::sha256(b"producer"),
            version: "2.0.0".into(),
        };
        let inputs = &super::super::Inputs(());
        let r = Record::new(inputs, &producer, "regen.build", &[], &[]);
        let run = Run::new(
            inputs,
            r.operation.into(),
            Selection {
                capacity: "bounded".into(),
                checks: vec![],
                evidence: "complete".into(),
                origin: "project".into(),
                parameters: Parameters::default(),
                site_capacity: None,
            },
            vec![],
            vec![],
        );
        let names: Vec<_> = (0..RUN_ENTRIES - 2).map(|i| format!("{i:05}")).collect();
        let mut members: Vec<_> = names
            .iter()
            .map(|p| Member {
                stage: "main",
                role: "primary",
                path: p,
                bytes: None,
            })
            .collect();
        let run_member = Member {
            stage: "main",
            role: "run",
            path: "run.json",
            bytes: None,
        };
        members.push(run_member);
        validate(r, &run, &members)?;
        members.push(Member {
            path: "z",
            role: "primary",
            ..run_member
        });
        assert_eq!(
            super::super::Complete(())
                .write(
                    &std::env::temp_dir().join("regen-entry-limit"),
                    r,
                    &run,
                    &members,
                    |_| Ok(io::empty())
                )
                .err()
                .map(|e| e.code),
            Some("limit_exceeded")
        );
        let long = "a".repeat(4096);
        paths(&[Member {
            path: &long,
            ..run_member
        }])?;
        assert!(
            paths(&[Member {
                path: &format!("{long}b"),
                ..run_member
            }])
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn selection_site_capacity_must_be_known_and_match_capacity() {
        let producer = super::super::Producer {
            version: "2.1.0".into(),
            sha256: crate::sha256(b"producer"),
        };
        let inputs = &super::super::Inputs(());
        let record = Record::new(inputs, &producer, "regen.build", &[], &[]);
        let members = [Member {
            stage: "main",
            role: "run",
            path: "run.json",
            bytes: None,
        }];
        for (capacity, site_capacity, expected_ok) in [
            ("bounded", Some("regen.site-capacity.bounded/1"), true),
            ("bounded", Some("regen.site-capacity.bounded/2"), true),
            ("large", Some("regen.site-capacity.large/1"), true),
            ("large", Some("regen.site-capacity.large/2"), true),
            ("bounded", Some("regen.site-capacity.large/2"), false),
            ("large", Some("regen.site-capacity.bounded/2"), false),
            ("bounded", Some("regen.site-capacity.bounded/3"), false),
            ("bounded", Some("bounded"), false),
        ] {
            let run = Run::new(
                inputs,
                record.operation.into(),
                Selection {
                    capacity: capacity.into(),
                    checks: vec![],
                    evidence: "complete".into(),
                    origin: "explicit".into(),
                    parameters: Parameters::default(),
                    site_capacity: site_capacity.map(str::to_owned),
                },
                vec![],
                vec![],
            );
            let res = validate(record, &run, &members);
            assert_eq!(res.is_ok(), expected_ok, "{capacity:?} / {site_capacity:?}");
        }
    }
}
