// SPDX-License-Identifier: Apache-2.0
//! Closed documentation producer. Markdown selects this case, never paths or commands.
use super::*;
use regen_formats::Profile;
use regen_formats::measure::{
    self, Bound, Refusal, Retained, Run, Subject, laws,
    record::{Evidence, Record},
    trace,
};
use regen_render::template_measure;

#[path = "documentation_deployment.rs"]
mod deployment;
#[path = "documentation_launch.rs"]
mod launch;
#[path = "documentation_requirements.rs"]
mod requirements;

pub(super) struct Case {
    pub model: Value,
    // External payloads move into the ordinary native asset closure once.
    captures: BTreeMap<String, Vec<u8>>,
}
// Keep the original producer identity of the checked-in 2.1 examples.
fn supported_record(version: &Value) -> bool {
    matches!(version.as_str(), Some("2.1.0" | "2.1.1")) || version == env!("CARGO_PKG_VERSION")
}

const PROJECT_RECORD: &str = "examples/documentation/showcase/projects.json";

fn verify_project(
    root: &InputRoot<'_>,
    project: &str,
    model: &[u8],
    limits: &Limits,
) -> Result<()> {
    let stale = |why: &str| {
        Error::invalid(
            "docs_showcase",
            format!(
                "{project}: {why}; restore the measured inputs or run scripts/record_guide_cases.py --binary REGEN"
            ),
        )
    };
    let raw = root
        .capture(PROJECT_RECORD, limits.control_bytes)
        .map_err(|e| stale(&e.to_string()))?;
    regen_formats::json::Document::parse(&raw, limits)?;
    let record: Value = serde_json::from_slice(&raw).map_err(|e| stale(&e.to_string()))?;
    if record["format"] != "regen.documentation-project-cases/1"
        || !record.get("regen_version").is_some_and(supported_record)
        || !record["executable_sha256"]
            .as_str()
            .is_some_and(regen_core::valid_digest)
    {
        return Err(stale("wrong recording version or executable binding"));
    }
    let case = &record["cases"][project];
    if case["model_sha256"] != sha256(model) {
        return Err(stale("the showcase differs from its measured model"));
    }
    let (parent, names): (&str, &[&str]) = match project {
        "documentation/showcase/value-trace" => (project, &["catalog.yaml", "summary.html.tera"]),
        "report-mapping" => (project, &["diagnostics.jsonl", "clippy-jsonl.toml"]),
        "specification" => (project, &["entries.md"]),
        "transformations/showcases/csv" => (
            "transformations",
            &["inputs/test-records.csv", "expected/test-records.jsonl"],
        ),
        "transformations/showcases/html" => (
            "transformations",
            &["inputs/article.md", "expected/article.html"],
        ),
        "transformations/showcases/xml" => (
            "transformations",
            &[
                "inputs/note.xml",
                "expected/note-tree.json",
                "expected/note.xml",
            ],
        ),
        "transformations/inputs/requirements/projects/set-d"
        | "transformations/inputs/requirements/projects/set-c" => (
            project,
            &[
                "records.json",
                "records-mapping.json",
                "mapping.json",
                "loss.json",
                "ubproject.toml",
            ],
        ),
        _ => return Err(stale("unknown project")),
    };
    let pins = case["inputs"]
        .as_object()
        .filter(|pins| pins.len() == names.len())
        .ok_or_else(|| stale("incomplete input bindings"))?;
    for name in names {
        let path = format!("examples/{parent}/{name}");
        let input = root
            .capture(&path, Ceilings::of(limits).attachment)
            .map_err(|e| stale(&format!("{path}: {e}")))?;
        if pins.get(&path).and_then(Value::as_str) != Some(&sha256(&input)) {
            return Err(stale(&format!("input changed: {path}")));
        }
    }
    Ok(())
}
impl Case {
    fn project(
        root: &InputRoot<'_>,
        project: &str,
        excluded: &[String],
        limits: &Limits,
    ) -> Result<Self> {
        let base = format!("examples/{project}");
        let bytes = root
            .capture(&format!("{base}/showcase.json"), limits.control_bytes)
            .map_err(|e| {
                Error::new(
                    e.disposition,
                    e.code,
                    format!("{project}: restore showcase.json or regenerate the example: {e}"),
                )
            })?;
        regen_formats::json::Document::parse(&bytes, limits)?;
        let mut model: Value = serde_json::from_slice(&bytes)
            .map_err(|e| Error::invalid("docs_showcase", e.to_string()))?;
        let mut captures = BTreeMap::new();
        for item in model
            .get_mut("artifacts")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| Error::missing("project artifacts"))?
        {
            let id = item["id"]
                .as_str()
                .ok_or_else(|| Error::missing("project artifact identity"))?;
            let path = item["href"]
                .as_str()
                .ok_or_else(|| Error::missing("project artifact path"))?;
            let full_path = format!("{base}/{path}");
            if full_path.split('/').any(|part| {
                excluded.iter().any(|name| part.eq_ignore_ascii_case(name))
                    || part.to_ascii_lowercase().starts_with(".env")
            }) {
                return Err(Error::invalid(
                    "docs_showcase",
                    format!("{project}: choose a retained file outside excluded paths"),
                ));
            }
            let bytes = root.capture(&full_path, Ceilings::of(limits).attachment).map_err(|mut error| {
                error.message = format!("{project}: {path}: {}; restore the measured download or regenerate the example", error.message);
                error
            })?;
            if !regen_core::valid_id(id)
                || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                || item["sha256"] != sha256(&bytes)
                || item["bytes"] != bytes.len()
            {
                return Err(Error::invalid(
                    "docs_showcase",
                    format!(
                        "regenerate the showcase for {project}: {path} does not match its record"
                    ),
                ));
            }
            captures.insert(id.to_owned(), bytes);
            let destination = json!(format!("{id}.txt"));
            *item
                .get_mut("href")
                .ok_or_else(|| Error::missing("project artifact path"))? = destination;
        }
        verify_project(root, project, &bytes, limits)?;
        Ok(Self { model, captures })
    }
    fn capture(mut model: Value) -> Result<Self> {
        let mut captures = BTreeMap::new();
        for artifact in model["artifacts"]
            .as_array_mut()
            .ok_or_else(|| Error::missing("native showcase artifacts"))?
        {
            let file = format!(
                "{}.{}",
                artifact["id"]
                    .as_str()
                    .ok_or_else(|| Error::missing("native showcase id"))?,
                if artifact["media_type"] == "text/html" {
                    "html"
                } else {
                    "txt"
                }
            );
            if artifact["role"] == "trace"
                || artifact["id"] == "shared-schemas"
                || artifact["id"] == "element-trace"
            {
                let id = artifact["id"]
                    .as_str()
                    .ok_or_else(|| Error::missing("native showcase id"))?
                    .to_owned();
                let content = artifact
                    .as_object_mut()
                    .ok_or_else(|| Error::missing("native showcase artifact"))?
                    .remove("content")
                    .ok_or_else(|| Error::missing("native captured content"))?;
                let Value::String(content) = content else {
                    return Err(Error::invalid("docs_showcase", "nontext native artifact"));
                };
                artifact["bytes"] = json!(content.len());
                captures.insert(id, content.into_bytes());
            }
            // Canonical manifest hrefs resolve beside manifest.json. Page
            // adapters derive their own relative links without changing it.
            artifact["href"] = json!(file);
        }
        Ok(Self { model, captures })
    }
    pub(super) fn presentation(&self, from: &str, asset_root: &str) -> Result<Value> {
        let mut model = self.model.clone();
        for artifact in model["artifacts"]
            .as_array_mut()
            .ok_or_else(|| Error::missing("native showcase artifacts"))?
        {
            let file = artifact["href"]
                .as_str()
                .ok_or_else(|| Error::missing("canonical showcase asset path"))?;
            artifact["href"] = json!(relative(from, &format!("{asset_root}/{file}")));
            // The standalone audit already embeds every projection. Keep the
            // canonical manifest and download intact without embedding the
            // same HTML, inert preview and source a second time on each page.
            if asset_root.ends_with("/deployment-review")
                && artifact["id"] == "report"
                && let Some(Value::String(body)) =
                    artifact.as_object_mut().and_then(|o| o.remove("content"))
            {
                artifact["bytes"] = json!(body.len());
            }
        }
        Ok(model)
    }
    pub(super) fn capture_bytes(&self, id: &str) -> Option<&[u8]> {
        self.captures.get(id).map(Vec::as_slice)
    }
}

fn artifact(id: &str, label: &str, role: &str, media: &str, bytes: &[u8]) -> Result<Value> {
    let content = std::str::from_utf8(bytes)
        .map_err(|_| Error::invalid("docs_showcase", "showcase requires UTF-8 artifacts"))?;
    Ok(
        json!({"id":id,"label":label,"role":role,"media_type":media,"content":content,"sha256":sha256(bytes)}),
    )
}

/// Count the actual JSON encoding without allocating a second serialized copy.
/// This diagnostic reports sizes only, never source/control contents.
fn size_breakdown(case: &Value, maximum: u64) -> Result<String> {
    struct Counter {
        bytes: u64,
        maximum: u64,
    }
    impl Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.bytes = self
                .bytes
                .checked_add(bytes.len() as u64)
                .filter(|length| *length <= self.maximum)
                .ok_or_else(|| std::io::Error::other("showcase diagnostic byte ceiling"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    fn count(value: &Value, maximum: u64) -> Result<u64> {
        let mut counter = Counter { bytes: 0, maximum };
        serde_json::to_writer(&mut counter, value)
            .map_err(|error| Error::limit(error.to_string()))?;
        Ok(counter.bytes)
    }
    let mut sizes = case["artifacts"]
        .as_array()
        .ok_or_else(|| Error::missing("showcase artifacts"))?
        .iter()
        .map(|artifact| {
            Ok((
                artifact["id"]
                    .as_str()
                    .ok_or_else(|| Error::missing("showcase artifact id"))?,
                match artifact["content"].as_str() {
                    Some(content) => content.len() as u64,
                    None => artifact["bytes"]
                        .as_u64()
                        .ok_or_else(|| Error::missing("showcase external byte count"))?,
                },
                count(artifact, maximum)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    sizes.sort_unstable_by_key(|size| std::cmp::Reverse(size.2));
    let mut text = format!("manifest_json_bytes={}; artifacts [", count(case, maximum)?);
    for (id, raw, encoded) in sizes {
        std::fmt::Write::write_fmt(&mut text, format_args!("{id}:utf8={raw},json={encoded}; "))
            .map_err(|_| Error::limit("showcase size diagnostic text"))?;
    }
    text.push(']');
    Ok(text)
}

/// Keep immutable schema bytes once, not inside both stage reports and their
/// escaped HTML/JSON representations. References retain the original metadata.
fn share_schema_controls(report: &mut Value, shared: &mut BTreeMap<String, Value>) -> Result<()> {
    let controls = report["documentation_inputs"]["controls"]
        .as_array_mut()
        .ok_or_else(|| Error::missing("native documentation control captures"))?;
    for control in controls {
        if control["artifact"]["role"] != "schema" {
            continue;
        }
        let digest = control["artifact"]["sha256"]
            .as_str()
            .ok_or_else(|| Error::missing("native schema digest"))?
            .to_owned();
        let content = control["content_utf8"]
            .as_str()
            .ok_or_else(|| Error::missing("native schema bytes"))?;
        if sha256(content.as_bytes()) != digest {
            return Err(Error::invalid(
                "docs_schema",
                "captured native schema digest mismatch",
            ));
        }
        let mut captured = std::mem::take(control);
        // Keep the historical catalog at its canonical path, with the original digest.
        if digest == sha256(regen_core::PROFILES_BYTES) {
            captured = json!({"artifact":captured.get("artifact"), "source_path":"crates/regen-core/contracts/profiles-v1.json"});
        }
        *control = json!({"artifact":captured["artifact"],
            "content_reference":{"artifact_id":"shared-schemas","pointer":format!("/controls/{digest}")}});
        if let Some(original) = shared.get(&digest) {
            if original.get("content_utf8") != captured.get("content_utf8")
                || original.get("source_path") != captured.get("source_path")
            {
                return Err(Error::invalid(
                    "docs_schema",
                    "conflicting bytes for shared native schema",
                ));
            }
        } else {
            shared.insert(digest, captured);
        }
    }
    Ok(())
}
fn yes(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}
/// Reversibility as computed, never inferred from coverage: byte identity
/// first, then the selected value relation.
fn reversibility(bytes: bool, values: bool) -> &'static str {
    if bytes {
        "bytes"
    } else if values {
        "values"
    } else {
        "none"
    }
}
fn clip(text: &str, maximum: usize) -> String {
    if text.chars().count() <= maximum {
        text.to_owned()
    } else {
        text.chars().take(maximum - 1).chain(['…']).collect()
    }
}
/// The spaces that, removed from `longer`, leave exactly `shorter`; `None`
/// when the two differ in anything else.
fn added_spaces(shorter: &[u8], longer: &[u8]) -> Option<usize> {
    let (mut at, mut spaces) = (0, 0);
    for byte in longer {
        if shorter.get(at) == Some(byte) {
            at += 1;
        } else if *byte == b' ' {
            spaces += 1;
        } else {
            return None;
        }
    }
    (at == shorter.len()).then_some(spaces)
}

/// Retain one native stage. `result` is the identity, role and label of its
/// primary output; the returned counts are its own typed-value dispositions.
/// A staged result: its bytes, its three counts and its report bytes.
type Staged = (Vec<u8>, (u64, u64, u64), Vec<u8>);
fn stage(
    artifacts: &mut Vec<Value>,
    prefix: &str,
    result: [&str; 3],
    evaluation: &regen_build::Evaluation,
    report: &Value,
    limits: &Limits,
) -> Result<Staged> {
    let mut primary = None;
    let mut coverage = None;
    let mut dispositions = Vec::new();
    for (id, destination) in &evaluation.destinations {
        let output = evaluation
            .generation
            .get(id)
            .ok_or_else(|| Error::missing("native showcase stage output"))?;
        let bytes = output.read_bytes(
            limits.output_bytes.min(Ceilings::of(limits).attachment),
            &NeverCancel,
        )?;
        if id == "dispositions" {
            coverage = crate::format_cli::value_coverage(&bytes);
            dispositions = bytes.to_vec();
        }
        if id == "result" {
            primary = Some(bytes.to_vec());
            artifacts.push(artifact(
                result[0],
                result[2],
                result[1],
                output.metadata.media_type(),
                &bytes,
            )?);
        } else {
            artifacts.push(artifact(
                &format!("{prefix}-{id}"),
                &format!("{prefix} {destination}"),
                "trace",
                output.metadata.media_type(),
                &bytes,
            )?);
        }
    }
    let report = encode(report).map_err(|mut error| {
        error.message = format!("{prefix} native evaluation capture: {}", error.message);
        error
    })?;
    artifacts.push(artifact(
        &format!("{prefix}-evaluation"),
        &format!("{prefix} evaluation"),
        "trace",
        "application/json",
        &report,
    )?);
    Ok((
        primary.ok_or_else(|| Error::missing("native showcase primary output"))?,
        coverage.ok_or_else(|| Error::missing("native stage typed-value dispositions"))?,
        dispositions,
    ))
}
/// The media types of the two measurement records this showcase retains inline.
pub(super) const METRICS_MEDIA_TYPE: &str = "application/vnd.regen.transformation-metrics-set+json";
pub(super) const TRACE_MEDIA_TYPE: &str = "application/vnd.regen.element-trace+json";
/// The bytes of one retained record of this run, before captures move out of the manifest.
fn content<'a>(artifacts: &'a [Value], id: &str) -> Result<&'a [u8]> {
    artifacts
        .iter()
        .find(|artifact| artifact["id"] == id)
        .and_then(|artifact| artifact["content"].as_str())
        .map(str::as_bytes)
        .ok_or_else(|| Error::missing("native showcase record"))
}
/// One share of a metrics record, as counted there. Every number a check shows is read through this.
fn share(record: &Record, id: &str) -> (u64, u64) {
    record.metric(id).map_or((0, 0), |metric| {
        (metric.value.unwrap_or(0), metric.of.unwrap_or(0))
    })
}
fn full((value, of): (u64, u64)) -> bool {
    of > 0 && value == of
}
fn of_words((value, of): (u64, u64)) -> String {
    format!("{value} of {of}")
}
fn state<'a>(record: &'a Record, id: &str) -> &'a str {
    record
        .metric(id)
        .and_then(|metric| metric.state.as_deref())
        .unwrap_or("not_run")
}
fn fact(label: &str, value: impl Into<String>) -> Value {
    json!({"label":label,"value":value.into()})
}
/// A conversion's check, read from its metrics record: the row counts scalar values, the unit every row of
/// this lineage shares; names and containers stand beside them in the sentence and the facts.
fn stage_check(
    record: &Record,
    title: &str,
    verb: &str,
    ending: &str,
    evidence: &str,
    facts: Vec<Value>,
) -> Value {
    let (values, names, containers) = (
        share(record, "coverage.scalars"),
        share(record, "coverage.names"),
        share(record, "coverage.containers"),
    );
    let faithful =
        if full(share(record, "fidelity.value")) && full(share(record, "fidelity.structure")) {
            "each the same value in the same place".to_owned()
        } else {
            format!(
                "{} the same value and {} in the same place",
                of_words(share(record, "fidelity.value")),
                of_words(share(record, "fidelity.structure"))
            )
        };
    let mut all = vec![
        fact("Values carried", of_words(values)),
        fact("Names carried", of_words(names)),
        fact("Containers carried", of_words(containers)),
    ];
    all.extend(facts);
    json!({"outcome":if full(values) && full(share(record, "fidelity.value")) { "held" } else { "failed" },"title":title,
        "summary":clip(&format!("{} values, {} names and {} containers {verb}, {faithful}; {ending}.", of_words(values), of_words(names), of_words(containers)), 140),
        "evidence":evidence,"measure":{"covered":values.0,"total":values.1.max(1),"unit":"values"},"facts":all})
}
/// A pointer as the sentence names it: `/service/name` is `service.name`.
fn member_name(pointer: &str) -> String {
    pointer
        .trim_start_matches('/')
        .replace('/', ".")
        .replace("~1", "/")
        .replace("~0", "~")
}
/// The render's check, read from its coverage and its metrics record.
fn render_check(coverage: &template_measure::Coverage, record: &Record) -> Value {
    let (written, lexeme) = (
        share(record, "coverage.scalars"),
        share(record, "fidelity.lexeme"),
    );
    let (exact, bytes) = (
        share(record, "fidelity.value"),
        share(record, "bytes.target_from_source"),
    );
    let context = if coverage.html {
        "HTML text"
    } else {
        "plain text"
    };
    let (mut omitted, mut carried, mut tally, mut ranges) = (Vec::new(), Vec::new(), [0u64; 3], 0);
    for value in &coverage.values {
        let part = clip(&value.pointer, 80);
        ranges += value.outputs.len();
        match value.reason {
            Some(reason) => {
                tally[reason] += 1;
                let detail = if reason == 1 {
                    format!(
                        "{} ({}); {}",
                        if value
                            .read_by
                            .iter()
                            .all(|kind| matches!(*kind, "if" | "for"))
                        {
                            "Read only for control flow"
                        } else {
                            "Read, not written directly"
                        },
                        value.read_by.join(", "),
                        template_measure::REASONS[1].2
                    )
                } else {
                    template_measure::REASONS[reason].2.to_owned()
                };
                omitted.push(json!({"part":part,"state":"omitted","detail":clip(&detail, 160)}));
            }
            None => {
                let sites: Vec<String> = value
                    .outputs
                    .iter()
                    .take(3)
                    .map(|output| {
                        format!(
                            "{}–{}{}",
                            output.start,
                            output.end,
                            output
                                .template
                                .as_ref()
                                .map_or_else(String::new, |span| format!(
                                    " ({})",
                                    span.artifact_id
                                ))
                        )
                    })
                    .collect();
                let mut detail = format!("Report bytes {}", sites.join(", "));
                if value.outputs.len() > 3 {
                    detail.push_str(&format!(", +{} more", value.outputs.len() - 3));
                }
                if !value.outputs.iter().all(|output| output.read_back) {
                    detail.push_str("; the written text is not the value's own text");
                }
                carried.push(json!({"part":part,"state":"carried","detail":clip(&detail, 160)}));
            }
        }
    }
    // One sentence: what was written and read back, what is absent and why, what was respelled.
    let plural = |count: u64| if count == 1 { "is" } else { "are" };
    let mut summary = format!("{} values written", of_words(written));
    if written.0 > 0 {
        summary.push_str(&if exact.0 == written.0 {
            format!(" and all {} read back as their value", written.0)
        } else {
            format!(", {} of them reading back as their value", exact.0)
        });
    }
    let absent: Vec<String> = coverage
        .values
        .iter()
        .filter(|value| value.reason.is_some())
        .map(|value| member_name(&value.pointer))
        .collect();
    if !absent.is_empty() {
        let why = match tally {
            [_, 0, 0] => "not referenced",
            [0, _, 0] => "read but not written",
            [0, 0, _] => "only inside a container",
            _ => "left out",
        };
        summary.push_str(&format!(
            "; {}{} {} {why}",
            absent
                .iter()
                .take(2)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" and "),
            if absent.len() > 2 {
                format!(" and {} more", absent.len() - 2)
            } else {
                String::new()
            },
            plural(absent.len() as u64)
        ));
    }
    let respelled = written.0.saturating_sub(lexeme.0);
    if respelled > 0 {
        summary.push_str(&format!(
            "{} {respelled} {} respelled as {context}",
            if absent.is_empty() { ";" } else { " and" },
            plural(respelled)
        ));
    }
    summary.push('.');
    let mut facts = vec![
        fact("Values written", of_words(written)),
        fact("Read back as their value", of_words(exact)),
        fact("Keep their spelling", of_words(lexeme)),
    ];
    facts.extend(
        template_measure::REASONS
            .iter()
            .zip(tally)
            .filter(|(_, count)| *count > 0)
            .map(|(reason, count)| fact(reason.1, count.to_string())),
    );
    facts.extend([
        fact("Report bytes from values", of_words(bytes)),
        fact("Report byte ranges recorded", ranges.to_string()),
    ]);
    facts.truncate(6);
    json!({"outcome":if full(written) { "held" } else { "failed" },"title":"All values rendered","summary":clip(&summary, 140),"evidence":"render-coverage",
        "measure":{"covered":written.0,"total":written.1.max(1),"unit":"values"},"reversible":coverage.reversible(),"facts":facts,
        "parts":omitted.into_iter().chain(carried).take(64).collect::<Vec<_>>()})
}

pub(super) fn produce(
    root: &InputRoot<'_>,
    producer: &str,
    excluded: &[String],
    limits: &Limits,
) -> Result<Case> {
    let project = |directory: &str| Case::project(root, directory, excluded, limits);
    match producer {
        "specification-to-model" => project("transformations/inputs/requirements/projects/set-c"),
        "supplier-export" => project("transformations/inputs/requirements/projects/set-d"),
        "csv-round-trip" => project("transformations/showcases/csv"),
        "xml-round-trip" => project("transformations/showcases/xml"),
        "markdown-round-trip" => project("transformations/showcases/html"),
        "mapped-findings" => project("report-mapping"),
        "specification-import" => project("specification"),
        "value-trace" => project("documentation/showcase/value-trace"),
        "document-engine" => DOCUMENT.recorded(root, limits),
        "deployment-review" => DEPLOYMENT.recorded(root, limits),
        _ => Err(Error::invalid("docs_showcase", "unknown closed producer")),
    }
}

/// All paths and producers are fixed by the checkout, never supplied by a guide fence.
pub(super) struct Native {
    pub(super) name: &'static str,
    pub(super) path: &'static str,
    pub(super) captures: &'static str,
    pub(super) inputs: &'static [&'static str],
    measure: fn(&Limits, &mut Reader<'_>) -> Result<Case>,
}
type Reader<'a> = dyn FnMut(&str) -> Result<Vec<u8>> + 'a;

pub(super) const DOCUMENT: Native = Native {
    name: "document-engine",
    path: "examples/documentation/showcase/document-engine.json",
    captures: "examples/documentation/showcase/document-engine",
    inputs: &CASE_INPUTS,
    measure: |limits, read| measure_inputs(limits, read),
};
pub(super) const DEPLOYMENT: Native = Native {
    name: "deployment-review",
    path: "examples/documentation/showcase/deployment-review.json",
    captures: "examples/documentation/showcase/deployment-review",
    inputs: &deployment::INPUTS,
    measure: deployment::measure,
};
/// Format of the kept case.
const CASE_FORMAT: &str = "regen.documentation-showcase-case/1";
/// The example's input documents, bound by digest in its record, as the other
/// kept cases bind theirs. The code that measures them is bound by the version.
const CASE_INPUTS: [&str; 8] = [
    "examples/documentation/showcase/deployment.json",
    "examples/documentation/showcase/report.html",
    "examples/documentation/showcase/summary.html",
    "examples/documentation/showcase/render-policy.json",
    "examples/transformations/inputs/null.json",
    launch::INPUTS[0],
    launch::INPUTS[1],
    launch::INPUTS[2],
];
/// A kept case and its captured records, as the record job writes them.
pub(super) type Kept = (Vec<u8>, Vec<(String, Vec<u8>)>);
/// The command that measures the case again.
const CASE_JOB: &str = "regen documentation --record-showcase SOURCE_ROOT";

impl Native {
    fn recorded(&self, root: &InputRoot<'_>, limits: &Limits) -> Result<Case> {
        let stale = |why: String| {
            Error::invalid(
                "docs_showcase",
                format!(
                    "the {} showcase {} {why}; measure it again with `{CASE_JOB}`",
                    self.name, self.path
                ),
            )
        };
        let bytes = root
            .capture(self.path, Ceilings::of(limits).attachment)
            .map_err(|error| stale(format!("cannot be read ({error})")))?;
        regen_formats::json::Document::parse(&bytes, limits)?;
        let record: Value = serde_json::from_slice(&bytes)
            .map_err(|e| stale(format!("is not a case record ({e})")))?;
        let field = |name: &str| record.get(name).unwrap_or(&Value::Null);
        if field("format") != CASE_FORMAT || field("producer") != self.name {
            return Err(stale(format!("is not a {CASE_FORMAT} record")));
        }
        if !supported_record(field("regen_version")) {
            return Err(stale(format!(
                "was measured by ReGen {}, not {}",
                field("regen_version"),
                env!("CARGO_PKG_VERSION")
            )));
        }
        let inputs = field("inputs")
            .as_array()
            .ok_or_else(|| stale("names no inputs".into()))?;
        if inputs.len() != self.inputs.len()
            || inputs
                .iter()
                .zip(self.inputs.iter().copied())
                .any(|(row, path)| row.get("path").is_none_or(|p| p != path))
        {
            return Err(stale(format!(
                "does not bind exactly {}",
                self.inputs.join(", ")
            )));
        }
        for row in inputs {
            let path = row.get("path").and_then(Value::as_str).unwrap_or_default();
            let current = root
                .capture(path, Ceilings::of(limits).attachment)
                .map_err(|error| stale(format!("misses {path} ({error})")))?;
            if row.get("sha256").is_none_or(|d| d != &sha256(&current))
                || row.get("bytes").is_none_or(|n| n != current.len())
            {
                return Err(stale(format!(
                    "is stale: {path} changed since it was measured"
                )));
            }
        }
        let mut captures = BTreeMap::new();
        for (id, row) in field("captures")
            .as_object()
            .ok_or_else(|| stale("has no captures".into()))?
        {
            let path = format!("{}/{id}.txt", self.captures);
            if !regen_core::valid_id(id) || row.get("path").is_none_or(|p| p != path.as_str()) {
                return Err(stale(format!("names an unexpected capture {id}")));
            }
            let bytes = root
                .capture(&path, Ceilings::of(limits).attachment)
                .map_err(|error| stale(format!("misses {path} ({error})")))?;
            if row.get("sha256").is_none_or(|d| d != &sha256(&bytes))
                || row.get("bytes").is_none_or(|n| n != bytes.len())
            {
                return Err(stale(format!("does not match {path}")));
            }
            captures.insert(id.clone(), bytes);
        }
        let model = field("model").clone();
        if !model.is_object() {
            return Err(stale("has no showcase".into()));
        }
        Ok(Case { model, captures })
    }

    /// The explicit record job measures the case. A guide build only reads it.
    pub(super) fn record(&self, root: &InputRoot<'_>, limits: &Limits) -> Result<Kept> {
        let mut inputs = Vec::with_capacity(self.inputs.len());
        let case = (self.measure)(limits, &mut |path| {
            if self.inputs.get(inputs.len()) != Some(&path) {
                return Err(Error::invalid("docs_showcase", "unexpected showcase input"));
            }
            let bytes = root
                .capture(path, Ceilings::of(limits).attachment)
                .map_err(|error| {
                    Error::new(
                        error.disposition,
                        error.code,
                        format!(
                            "{}: {path}: {error}; restore the input and run `{CASE_JOB}`",
                            self.name
                        ),
                    )
                })?;
            inputs.push(json!({"path":path,"bytes":bytes.len(),"sha256":sha256(&bytes)}));
            Ok(bytes)
        })?;
        if inputs.len() != self.inputs.len() {
            return Err(Error::missing("declared showcase input"));
        }
        let mut files = Vec::new();
        let mut captures = serde_json::Map::new();
        for (id, bytes) in case.captures {
            let path = format!("{}/{id}.txt", self.captures);
            captures.insert(
                id,
                json!({"path":path,"bytes":bytes.len(),"sha256":sha256(&bytes)}),
            );
            files.push((path, bytes));
        }
        let mut bytes = serde_json::to_vec(&json!({"format":CASE_FORMAT,"producer":self.name,
        "regen_version":env!("CARGO_PKG_VERSION"),"inputs":inputs,"captures":captures,"model":case.model}))
    .map_err(|e| Error::invalid("docs_showcase", e.to_string()))?;
        bytes.push(b'\n');
        Ok((bytes, files))
    }
}

/// The document-engine case as the producer computes it from its inputs.
#[cfg(test)]
pub(super) fn measure_case(root: &InputRoot<'_>, limits: &Limits) -> Result<Case> {
    measure_inputs(limits, |path| {
        root.capture(path, Ceilings::of(limits).attachment)
    })
}

fn measure_inputs(limits: &Limits, mut read: impl FnMut(&str) -> Result<Vec<u8>>) -> Result<Case> {
    let [source, template, summary, policy, rejected, ..] = CASE_INPUTS;
    let source = read(source)?;
    let template = read(template)?;
    let summary = read(summary)?;
    let policy_bytes = read(policy)?;
    let rejected_input = read(rejected)?;
    let mut artifacts = vec![artifact(
        "input",
        "Original JSON",
        "input",
        "application/json",
        &source,
    )?];
    let native = crate::format_cli::DocumentationProducer::new(limits)?;
    let mut shared = BTreeMap::new();
    // Pre-formatting is the ordinary same-profile stage: the JSON format's own
    // writer. The original stays retained as `input`; the round trip starts
    // from, and is compared with, the formatted bytes.
    let (format, mut format_report) =
        native.transform(&source, Profile::Json, Profile::Json, limits)?;
    share_schema_controls(&mut format_report, &mut shared)?;
    let (formatted, _, format_records) = stage(
        &mut artifacts,
        "preformat",
        ["formatted", "output", "Normalized JSON"],
        &format,
        &format_report,
        limits,
    )?;
    let (forward, mut forward_report) =
        native.transform(&formatted, Profile::Json, Profile::Toml, limits)?;
    share_schema_controls(&mut forward_report, &mut shared)?;
    let (toml, _, forward_records) = stage(
        &mut artifacts,
        "forward",
        ["forward-result", "output", "TOML"],
        &forward,
        &forward_report,
        limits,
    )?;
    let (inverse, mut inverse_report) =
        native.transform(&toml, Profile::Toml, Profile::Json, limits)?;
    share_schema_controls(&mut inverse_report, &mut shared)?;
    let (reconstructed, _, inverse_records) = stage(
        &mut artifacts,
        "inverse",
        ["inverse-result", "reconstruction", "Rebuilt JSON"],
        &inverse,
        &inverse_report,
        limits,
    )?;
    artifacts.push(artifact(
        "shared-schemas",
        "Native schema controls",
        "configuration",
        "application/json",
        &encode(&json!({"format":"regen.documentation-shared-controls/1","controls":shared}))?,
    )?);
    let equal = |left: &[u8], right: &[u8], relation| {
        crate::format_cli::reconstruction_equal(left, right, relation, limits)
    };
    let (values_equal, bytes_equal) = (
        equal(&formatted, &reconstructed, "json-values")?,
        equal(&formatted, &reconstructed, "bytes")?,
    );
    let (original_values, original_bytes) = (
        equal(&source, &reconstructed, "json-values")?,
        equal(&source, &reconstructed, "bytes")?,
    );
    let (format_values, format_bytes) = (
        equal(&source, &formatted, "json-values")?,
        equal(&source, &formatted, "bytes")?,
    );
    let stable = regen_formats::serialize(Profile::Json, &formatted, limits, &NeverCancel, true)?
        == formatted;
    let spaces = added_spaces(&formatted, &reconstructed);
    // The reverse of Reconstruct is Convert: run it on the reconstruction and compare the TOML bytes.
    let (again, _) = native.transform(&reconstructed, Profile::Json, Profile::Toml, limits)?;
    let reconversion = again
        .generation
        .get("result")
        .ok_or_else(|| Error::missing("native reconversion output"))?
        .read_bytes(
            limits.output_bytes.min(Ceilings::of(limits).attachment),
            &NeverCancel,
        )?
        .to_vec();
    let again = sha256(&reconversion);
    let reconverted = again == sha256(&toml);
    let checks = json!({"format":"regen.documentation-reconstruction/1",
        "input_sha256":sha256(&source),"formatted_sha256":sha256(&formatted),"forward_sha256":sha256(&toml),"reconstruction_sha256":sha256(&reconstructed),
        "compared_input":"formatted",
        "selected_relation":{"id":"json-values","equal":values_equal,"object_order":"significant","number":"exact_lexeme",
            "normalization":"JSON syntax/trivia and string escape spelling only"},
        "byte_identity":{"equal":bytes_equal,"reconstruction_only_adds_spaces":spaces},
        "assessed_reversibility":reversibility(bytes_equal, values_equal),
        "original_input":{"selected_relation_equal":original_values,"byte_identity_equal":original_bytes},
        "preformat":{"selected_relation_equal":format_values,"byte_identity_equal":format_bytes,"stable_when_formatted_again":stable},
        "reconversion":{"input":"inverse-result","sha256":again,"byte_identity_with_forward":reconverted},
        "native_owner":"format_cli::reconstruction_equal (shared with regen roundtrip)",
        "domain_validation":"not_run","independent_implementation_equivalence":"not_run","universal_reversibility":"not_claimed"});
    let checks_bytes = encode(&checks)?;
    artifacts.push(artifact(
        "checks",
        "Comparison",
        "evidence",
        "application/json",
        &checks_bytes,
    )?);
    // The refusal is an executed negative example, not a manufactured target value.
    let rejected_document = regen_formats::json::Document::parse(&rejected_input, limits)?;
    let rejection = match regen_formats::toml::from_json_checked(
        &rejected_document,
        limits,
        &NeverCancel,
    ) {
        Ok(_) => {
            return Err(Error::invalid(
                "docs_showcase",
                "null example unexpectedly converted to TOML",
            ));
        }
        Err(error) if error.code == "json_toml_null" => {
            json!({"format":"regen.documentation-refusal/1","input_sha256":sha256(&rejected_input),
            "disposition":error.disposition,"code":error.code,"message":error.to_string(),"offset":error.offset,
            "native_owner":"regen_formats::toml::from_json_checked","target_produced":false})
        }
        Err(error) => return Err(error),
    };
    artifacts.push(artifact(
        "unsupported-input",
        "JSON with null",
        "input",
        "application/json",
        &rejected_input,
    )?);
    let refusal_bytes = encode(&rejection)?;
    artifacts.push(artifact(
        "refusal",
        "Refusal",
        "evidence",
        "application/json",
        &refusal_bytes,
    )?);
    let policy_record: regen_render::template::Policy = serde_json::from_slice(&policy_bytes)
        .map_err(|e| Error::invalid("docs_showcase", e.to_string()))?;
    let rendered = regen_render::template::render(
        &[
            regen_render::template::Resource {
                name: "report.html",
                artifact: "report-template",
                bytes: &template,
            },
            regen_render::template::Resource {
                name: "summary.html",
                artifact: "report-summary",
                bytes: &summary,
            },
        ],
        "report.html",
        regen_render::template::ContextInput {
            bytes: &reconstructed,
            artifact: "inverse-result",
        },
        &policy_record,
        Some(regen_render::template::Resource {
            name: "render-policy.json",
            artifact: "render-policy",
            bytes: &policy_bytes,
        }),
        limits,
        &NeverCancel,
    )?;
    artifacts.push(artifact(
        "report",
        "Report",
        "output",
        "text/html",
        &rendered.bytes,
    )?);
    let observations = encode(&rendered)?;
    artifacts.push(artifact(
        "report-observations",
        "Report source observations",
        "trace",
        "application/json",
        &observations,
    )?);
    // One measurement of the retained records gives every number this showcase states: a metrics record per
    // transformation and an element trace of the chain (regen_formats::measure, the library behind regen measure).
    // The checks, the views and the coverage explorer below read those records; none counts on its own.
    let cancel = NeverCancel;
    let layer = |layer: &'static str,
                 artifact: &'static str,
                 label: &'static str,
                 role: &'static str,
                 rank: u64,
                 profile: Profile| Bound {
        layer,
        artifact,
        label,
        role,
        rank,
        lane: 0,
        profile,
        media_type: if profile == Profile::Toml {
            "application/toml"
        } else {
            "application/json"
        },
        bytes: &[],
    };
    let layers = [
        Bound {
            bytes: &source,
            ..layer(
                "input",
                "input",
                "Original JSON",
                "source",
                0,
                Profile::Json,
            )
        },
        Bound {
            bytes: &formatted,
            ..layer(
                "formatted",
                "formatted",
                "Formatted JSON",
                "intermediate",
                1,
                Profile::Json,
            )
        },
        Bound {
            bytes: &toml,
            ..layer(
                "toml",
                "forward-result",
                "TOML",
                "intermediate",
                2,
                Profile::Toml,
            )
        },
        Bound {
            bytes: &reconstructed,
            ..layer(
                "rebuilt",
                "inverse-result",
                "Rebuilt JSON",
                "intermediate",
                3,
                Profile::Json,
            )
        },
    ];
    let mut conversions = Vec::new();
    for (index, (id, label, conversion, prefix)) in [
        ("format", "Format", "same-profile", "preformat"),
        ("convert", "Convert", "json-to-toml-checked", "forward"),
        (
            "reconstruct",
            "Reconstruct",
            "toml-to-json-checked",
            "inverse",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let ids = [
            format!("{prefix}-dispositions"),
            format!("{prefix}-provenance"),
            format!("{prefix}-output-inventory"),
        ];
        let run = Run {
            dispositions: Retained {
                id: &ids[0],
                bytes: content(&artifacts, &ids[0])?,
            },
            provenance: Retained {
                id: &ids[1],
                bytes: content(&artifacts, &ids[1])?,
            },
            inventory: Some(Retained {
                id: &ids[2],
                bytes: content(&artifacts, &ids[2])?,
            }),
        };
        conversions.push(measure::conversion(
            &Subject {
                id,
                label,
                conversion,
                operation: "serialize",
                source: layers[index],
                target: Some(layers[index + 1]),
                target_profile: None,
            },
            Some(&run),
            limits,
            &cancel,
        )?);
    }
    let [mut formatting, mut converting, mut rebuilding]: [measure::Measured; 3] = conversions
        .try_into()
        .map_err(|_| Error::missing("three measured conversions"))?;
    // The laws, evaluated on the same bytes the comparison record above describes; that record is their evidence.
    let (compared, by_comparison) = (
        Evidence::of("comparison", "checks", &checks_bytes),
        ["comparison"],
    );
    formatting.record.insert_laws(laws::normalization(
        Profile::Json,
        &source,
        &formatted,
        "format",
        ["input", "formatted"],
        &by_comparison,
        limits,
        &cancel,
    )?);
    let trip = laws::Trip {
        profile: Profile::Json,
        name: "formatted input",
        source: &formatted,
        back: &reconstructed,
        original: Some(("original input", &source)),
    };
    let (restored, grade) = laws::source_restored(
        &trip,
        "convert",
        &["formatted", "rebuilt"],
        &by_comparison,
        limits,
        &cancel,
    )?;
    converting.record.insert_laws(vec![
        restored,
        laws::target_restored(&toml, &reconversion, "convert", &["toml"], &by_comparison),
        laws::grade(grade, "convert", &by_comparison),
    ]);
    let back = laws::Trip {
        profile: Profile::Toml,
        name: "TOML",
        source: &toml,
        back: &reconversion,
        original: None,
    };
    let (restored, back_grade) = laws::source_restored(
        &back,
        "reconstruct",
        &["toml"],
        &by_comparison,
        limits,
        &cancel,
    )?;
    rebuilding.record.insert_laws(vec![
        restored,
        laws::grade(back_grade, "reconstruct", &by_comparison),
    ]);
    for record in [&mut formatting.record, &mut converting.record] {
        record.measured.relation = Some(laws::value_relation(Profile::Json).to_owned());
    }
    for record in [
        &mut formatting.record,
        &mut converting.record,
        &mut rebuilding.record,
    ] {
        record.evidence.push(compared.clone());
    }
    // The comparison record and the laws are two statements of the same comparisons; a build in which they differ stops here.
    if grade != reversibility(bytes_equal, values_equal)
        || (back_grade == "bytes") != reconverted
        || state(&formatting.record, "normalize.idempotent") != if stable { "pass" } else { "fail" }
        || formatting
            .record
            .metric("roundtrip.grade")
            .and_then(|metric| metric.grade.as_deref())
            != Some(reversibility(format_bytes, format_values))
    {
        return Err(Error::invalid(
            "docs_showcase",
            "the comparison record and the round-trip laws disagree",
        ));
    }
    let html = policy_record.context == regen_render::template::OutputContext::HtmlText;
    let sides = [
        template_measure::SideInput {
            artifact: "report-template",
            label: "Template",
            media_type: "text/x-tera",
            bytes: &template,
        },
        template_measure::SideInput {
            artifact: "report-summary",
            label: "Summary template",
            media_type: "text/x-tera",
            bytes: &summary,
        },
    ];
    let render = template_measure::measure(
        &template_measure::RenderInput {
            id: "render",
            label: "Render",
            context: layers[3],
            templates: &sides,
            side_inputs: &[template_measure::SideInput {
                artifact: "render-policy",
                label: "Report rendering policy",
                media_type: "application/json",
                bytes: &policy_bytes,
            }],
            report: template_measure::Report {
                layer: "report",
                artifact: "report",
                label: "Report",
                rank: 4,
                lane: 0,
                media_type: "text/html",
                bytes: &rendered.bytes,
            },
            rendered: &rendered,
            html,
            coverage_id: "render-coverage",
            observations: Retained {
                id: "report-observations",
                bytes: &observations,
            },
        },
        limits,
        &cancel,
    )?;
    let coverage = render.coverage.record.clone();
    artifacts.push(artifact(
        "render-coverage",
        "Coverage map",
        "evidence",
        "application/json",
        &render.coverage_bytes,
    )?);
    // The executed refusal: no disposition record exists, so the refused unit counts as failed and the others as unknown.
    let refused = measure::refusal(
        &Subject {
            id: "refuse-null",
            label: "Refuse null",
            conversion: "json-to-toml-checked",
            operation: "serialize",
            source: Bound {
                lane: 1,
                bytes: &rejected_input,
                ..layer(
                    "unsupported-input",
                    "unsupported-input",
                    "JSON with null",
                    "source",
                    0,
                    Profile::Json,
                )
            },
            target: None,
            target_profile: Some(Profile::Toml),
        },
        &Refusal {
            disposition: rejection["disposition"].as_str().unwrap_or("unsupported"),
            code: rejection["code"].as_str().unwrap_or_default(),
            message: rejection["message"].as_str().unwrap_or_default(),
            offset: rejection["offset"].as_u64(),
            evidence: Some(Retained {
                id: "refusal",
                bytes: &refusal_bytes,
            }),
        },
        limits,
        &cancel,
    )?;
    artifacts.push(artifact(
        "report-template",
        "Template",
        "source",
        "text/x-tera",
        &template,
    )?);
    artifacts.push(artifact(
        "report-summary",
        "Summary template",
        "source",
        "text/x-tera",
        &summary,
    )?);
    artifacts.push(artifact(
        "render-policy",
        "Report rendering policy",
        "configuration",
        "application/json",
        &policy_bytes,
    )?);
    // The producer's own sources are bound by digest in the kept record, not embedded.
    // Each check restates the metrics record of its transformation; nothing else is claimed. The row counts
    // scalar values, the one unit every measured row shares. Each summary is one sentence.
    let (loss, rules) = (
        |record: &Record| {
            record
                .metric("loss.units")
                .and_then(|metric| metric.value)
                .unwrap_or(0)
                .to_string()
        },
        |record: &Record| of_words(share(record, "exercise.rules")),
    );
    let mut format_check = stage_check(
        &formatting.record,
        "Normalization keeps values unchanged",
        "kept",
        if format_bytes {
            "no byte changed"
        } else if format_values {
            "only spacing and spelling changed"
        } else {
            "a value changed"
        },
        "preformat-dispositions",
        vec![
            fact(
                "Original and normalized bytes",
                format!("{} and {}", source.len(), formatted.len()),
            ),
            fact("Spelling units excluded", loss(&formatting.record)),
            fact("Stable when normalized again", yes(stable)),
        ],
    );
    if !format_values {
        format_check["outcome"] = json!("failed");
    }
    format_check["reversible"] = json!(reversibility(format_bytes, format_values));
    // Convert is reversed by Reconstruct, so it carries the comparison's assessment.
    let mut convert = stage_check(
        &converting.record,
        "All values carried to TOML",
        "carried",
        match (
            grade,
            state(&converting.record, "roundtrip.target_restored"),
        ) {
            ("bytes", "pass") => "restored to the byte both ways",
            ("bytes", _) => "restored to the byte",
            ("values", _) => "restored in values, not in bytes",
            _ => "not restored by the inverse",
        },
        "forward-dispositions",
        vec![
            fact(
                "Same value and spelling",
                of_words(share(&converting.record, "fidelity.lexeme")),
            ),
            fact("Spelling units excluded", loss(&converting.record)),
            fact("Rules exercised", rules(&converting.record)),
        ],
    );
    convert["reversible"] = json!(grade);
    // Reconstruct is reversed by Convert: assessed by converting its output again.
    let mut reconstruct = stage_check(
        &rebuilding.record,
        "All values carried back",
        "returned",
        if reconverted {
            "converting again reproduces the TOML"
        } else {
            "converting again gives other bytes"
        },
        "inverse-dispositions",
        vec![
            fact(
                "Same value and spelling",
                of_words(share(&rebuilding.record, "fidelity.lexeme")),
            ),
            fact("Rules exercised", rules(&rebuilding.record)),
            fact("Converting again reproduces the TOML", yes(reconverted)),
        ],
    );
    if reconverted {
        reconstruct["reversible"] = json!("bytes");
    }
    let mut render_check = render_check(&render.coverage, &render.measured.record);
    // Compare decides reversibility from the actual bytes and values; full coverage alone does not.
    let mut compare = json!({"outcome":if values_equal { "held" } else { "failed" },"title":"Round trip reversible",
        "summary":if bytes_equal { format!("The rebuilt JSON equals the normalized input byte for byte; the original {}.",
                if original_bytes { "does too" } else if original_values { "differs only in the spelling that normalization rewrote" } else { "holds different values" }) }
            else if !values_equal { "The rebuilt JSON holds different values than the normalized input, so this round trip is one-way.".to_owned() }
            else { format!("Every value returns in order, but the bytes differ: {}.", spaces.map_or_else(|| "JSON spelling beyond added spaces".to_owned(), |count| format!("{count} added spaces and nothing else"))) },
        "evidence":"checks","reversible":reversibility(bytes_equal, values_equal),
        "facts":[{"label":"Relation","value":"json-values"},{"label":"Values equal","value":yes(values_equal)},{"label":"Bytes identical","value":yes(bytes_equal)},
            {"label":"Byte difference","value":if bytes_equal { "none".to_owned() } else { spaces.map_or_else(|| "more than added spaces".to_owned(), |count| format!("{count} added spaces, nothing else")) }},
            {"label":"Values equal to original","value":yes(original_values)},{"label":"Bytes identical to original","value":yes(original_bytes)}]});
    // The refusal, under the refused-run convention: the unit the refusal addresses failed, the others are unknown.
    let stopped = refused
        .step
        .ends
        .first()
        .and_then(|end| end.element)
        .and_then(|element| refused.source.elements.get(element as usize))
        .map_or("the input", |element| element.label.as_str());
    let (declared, unwritten) = (
        share(&refused.record, "refusal.declared"),
        refused
            .record
            .metric("refusal.unwritten")
            .and_then(|metric| metric.value)
            .unwrap_or(0),
    );
    let refuse = json!({"from":"unsupported-input","to":"refusal","label":"Refuse null","check":{"outcome":"refused","title":if full(declared) { "Refused as declared" } else { "Refused, not declared" },
        "summary":clip(&format!("TOML has no null value, so the conversion stops at {stopped} and writes nothing; the {unwritten} units around it are not examined."), 140),"evidence":"refusal",
        "facts":[{"label":"Refusal code","value":rejection["code"]},{"label":"Output produced","value":yes(rejection["target_produced"] == true)},
            fact("Declared by the rule table", of_words(declared)), fact("Addresses a source element", of_words(share(&refused.record, "refusal.located"))), fact("Units failed and unknown", format!("1 and {unwritten}"))],"view":"refuse-null"}});
    // Each stage opens into its parts and rules, computed from its own dispositions, and from there
    // into its adapter's table. Views are declared before the views they lead to: adapters come last.
    let table = |mode: &str, from: Profile, to: Profile| {
        regen_formats::rules::adapter(mode, from, to)
            .ok_or_else(|| Error::missing("native adapter rule table"))
    };
    let (same, forward_rules, inverse_rules) = (
        table("same-profile", Profile::Json, Profile::Json)?,
        table("json-to-toml-checked", Profile::Json, Profile::Toml)?,
        table("toml-to-json-checked", Profile::Toml, Profile::Json)?,
    );
    let mut drill = Vec::new();
    for stage in [
        views::Stage {
            id: "format",
            verb: "Normalize",
            adapter: same,
            names: ["Original JSON", "Normalized JSON"],
            dispositions: &format_records,
            json: &source,
            json_is_source: true,
            rules_view: "rules-json-format",
            record: &formatting.record,
        },
        views::Stage {
            id: "convert",
            verb: "Convert",
            adapter: forward_rules,
            names: ["Normalized JSON", "TOML"],
            dispositions: &forward_records,
            json: &formatted,
            json_is_source: true,
            rules_view: "rules-json-to-toml",
            record: &converting.record,
        },
        views::Stage {
            id: "reconstruct",
            verb: "Reconstruct",
            adapter: inverse_rules,
            names: ["TOML", "Rebuilt JSON"],
            dispositions: &inverse_records,
            json: &reconstructed,
            json_is_source: false,
            rules_view: "rules-toml-to-json",
            record: &rebuilding.record,
        },
    ] {
        drill.extend(views::stage_views(&stage, limits)?);
    }
    drill.push(views::render_view(
        ["render", "Render", "rules-template"],
        ["Rebuilt JSON", "Report"],
        &coverage,
        &[
            ("report-template", "Template", &template[..]),
            ("report-summary", "Summary template", &summary[..]),
        ],
        &rendered,
    )?);
    drill.push(views::compare_view(
        ["compare", "Compare", "rules-comparison"],
        ["Normalized JSON", "Rebuilt JSON"],
        &formatted,
        &reconstructed,
        limits,
    )?);
    drill.push(views::refusal_view(
        ["refuse-null", "Refuse null", "rules-json-to-toml"],
        &rejected_input,
        ["JSON with null", "No output"],
        &rejection,
        forward_rules,
        &refused.record,
        limits,
    )?);
    // Every stage of this run excludes spelling under one recorded policy; the adapter views name it.
    let policy = serde_json::from_slice::<Vec<Value>>(&forward_records)
        .ok()
        .and_then(|records| {
            records
                .iter()
                .find_map(|record| record["policy"]["id"].as_str().map(str::to_owned))
        })
        .ok_or_else(|| Error::missing("native loss policy identity"))?;
    drill.extend([
        views::adapter_view("rules-json-format", same, ["JSON", "JSON"], &policy),
        views::adapter_view(
            "rules-json-to-toml",
            forward_rules,
            ["JSON", "TOML"],
            &policy,
        ),
        views::adapter_view(
            "rules-toml-to-json",
            inverse_rules,
            ["TOML", "JSON"],
            &policy,
        ),
        views::template_rules_view(
            "rules-template",
            ["Context and templates", "Report"],
            &policy_record,
            coverage["reasons"]["not_referenced"]
                .as_str()
                .unwrap_or_default(),
        ),
        views::relation_rules_view("rules-comparison", limits)?,
    ]);
    for (check, view) in [
        (&mut format_check, "format"),
        (&mut convert, "convert"),
        (&mut reconstruct, "reconstruct"),
        (&mut render_check, "render"),
        (&mut compare, "compare"),
    ] {
        check["view"] = json!(view);
    }
    // The set and the trace of the whole chain, as two retained records the explorer opens on.
    const TITLE: &str = "JSON to TOML, back to JSON, then a report";
    let (first, value_of) = (formatting.source.clone(), |bytes: &[u8]| {
        laws::value_sha256(Profile::Json, bytes, limits, &cancel)
    });
    let (format_member, format_step, _, formatted_layer) =
        formatting.member(None, false, None, value_of(&source));
    let (convert_member, convert_step, _, toml_layer) =
        converting.member(None, false, None, value_of(&formatted));
    let (rebuilt_member, rebuilt_step, _, rebuilt_layer) =
        rebuilding.member(None, false, None, None);
    let template_measure::RenderMeasured {
        measured: rendering,
        templates: template_layers,
        adapter: renderer,
        ..
    } = render;
    let render_member = measure::MemberInput {
        adapter: Some(regen_render::template::IMPLEMENTATION.to_owned()),
        record: rendering.record,
        table: None,
        fired: rendering.fired,
        code: None,
        expectation: None,
        held: false,
        value_sha256: None,
    };
    let code = rejection["code"].as_str().map(str::to_owned);
    let (refusal_member, refusal_step, refusal_layer, _) = refused.member(
        Some(measure::Expectation {
            completed: false,
            code: code.clone(),
        }),
        false,
        code,
        None,
    );
    let mut all_layers = vec![first];
    all_layers.extend(
        [formatted_layer, toml_layer, rebuilt_layer]
            .into_iter()
            .flatten(),
    );
    all_layers.extend(template_layers);
    all_layers.extend(rendering.target);
    all_layers.push(refusal_layer);
    let steps = vec![
        format_step,
        convert_step,
        rebuilt_step,
        rendering.step,
        refusal_step,
    ];
    let summary_of_trace = "Every typed value of the original JSON, followed through formatting, conversion to TOML and reconstruction, and every scalar value from there into the report; one value ends at the template, and a null stops a second conversion.";
    let mut draft = trace::Trace::assemble(TITLE, summary_of_trace, None, all_layers, steps)?;
    let set = measure::set(measure::SetInput {
        title: TITLE.to_owned(),
        members: vec![
            format_member,
            convert_member,
            rebuilt_member,
            render_member,
            refusal_member,
        ],
        missing: Vec::new(),
        models: measure::models(),
        adapters: vec![renderer],
        chain: measure::chain_survival(&draft, "input", "report"),
        reference: None,
        caveats: if draft.listing.mode == "complete" {
            Vec::new()
        } else {
            vec!["listing_grouped".to_owned()]
        },
    })?;
    let set_bytes = set.to_bytes()?;
    draft.metrics_sha256 = Some(sha256(&set_bytes));
    let traced = trace::reduce(
        &draft,
        trace::DEFAULT_MAX_ELEMENTS,
        trace::DEFAULT_PER_STRATUM,
    )?;
    // The full trace is a bound download. The explorer reads those same bytes
    // during assembly, so each page needs only the interactive scene.
    artifacts.push(artifact(
        "metrics",
        "Transformation metrics",
        "evidence",
        METRICS_MEDIA_TYPE,
        &set_bytes,
    )?);
    artifacts.push(artifact(
        "element-trace",
        "Element trace",
        "evidence",
        TRACE_MEDIA_TYPE,
        &traced.to_bytes()?,
    )?);
    // Branch from the actual inverse product. Keep the four-field launch checks
    // separate from the document trace and its scalar-value denominators.
    let launch = launch::project(&reconstructed, limits, &mut read)?;
    let [prepare, nixos, quadlet] = views::launch_reviews(&launch, &mut drill, "inverse-result")?;
    append_launch(&launch, &mut artifacts)?;
    // Relations sharing a target and a label are one transformation; its check sits on the first.
    Case::capture(
        json!({"format":"regen.static-showcase/1","title":"JSON to TOML, then a report and a deployment review",
        "summary":"Follow a release plan through TOML and back. The rebuilt JSON supplies both the HTML report and a routing check for the ledger service. Compare the NixOS and Podman Quadlet candidates, or open Render to see which value the template omits. Explore follows the document values through the report.",
        "artifacts":artifacts,"views":drill,"explore":{"trace":"element-trace","metrics":"metrics"},"relations":[
            {"from":"input","to":"formatted","label":"Normalize","check":format_check},
            {"from":"formatted","to":"forward-result","label":"Convert","check":convert},
            {"from":"forward-result","to":"inverse-result","label":"Reconstruct","check":reconstruct},
            {"from":"inverse-result","to":"report","label":"Render","check":render_check},
            {"from":"report-template","to":"report","label":"Render"},
            {"from":"report-summary","to":"report","label":"Render"},
            prepare, nixos, quadlet,
            refuse,
            {"from":"formatted","to":"checks","label":"Compare","check":compare},
            {"from":"inverse-result","to":"checks","label":"Compare"}
        ],"notes":[
            "The normalization, conversion and reconstruction stages use the same native providers, evaluator and captured configurations as regen normalize, convert and roundtrip. Every count here is read from one metrics record and one element trace, computed from the retained records by the library behind regen measure: each row counts the scalar values a step carried, with names and containers beside them in its sentence. A count is an observation about these inputs, not a property of the adapter. Their evaluation records retain the build plan, controls, output inventory, loss dispositions and provenance. Schema controls reference the shared-schemas record by content digest and JSON pointer. For the frozen profile catalog, source_path identifies the original file in the source tree.",
            "Normalizing first makes the round trip reproducible to the byte: the JSON format's own writer rewrites the input, and the stage records what it normalized. Conversions into JSON write through that same writer, so a reconstruction with the same values has the same bytes. The original bytes stay retained under their own digest. regen roundtrip offers the same step as --preformat native.",
            "The comparison decides reversibility, which coverage alone cannot. It checks the reconstruction against the normalized input: byte identity first, then the selected JSON relation, where exact numeric lexemes and member order matter and JSON syntax, spacing and escape spelling do not. The same two results against the original input are kept as facts. A false comparison remains a visible result, not a claim of reversibility.",
            "TOML cannot represent JSON null. The separate negative example retains its actual unsupported disposition and produces no substitute target. Other format support depends on implemented adapters and the selected build features.",
            "The report is another A-to-B application: reconstructed JSON plus an explicit template closure produces HTML. Its coverage comes from the template engine's own observations: a scalar value is carried when an output expression that read it wrote report bytes. The coverage map lists every value with its report byte ranges, or the reason it is absent. Each range is read back and compared with the value; the report counts as reversible only when every value passes. Member names and JSON syntax are outside this measure because the template supplies labels and markup. The report has no declared inverse or domain-validation result. The native text-only reading projection retains its own source lineage and losses.",
            "Prepare Pod selects the service name, port, revision and first region for a one-shot check. The image pin comes from launch-settings.json. The two workload readers compare the declared launch fields and reproduce the Pod bytes. These checks do not extend the document trace, evaluate the Nix fragment or start a service.",
            "SHA-256 values identify retained bytes. Native format-validity observations and the selected comparison do not establish independent semantic qualification, domain acceptance or permission to deploy. Browser switches only show generated artifacts."
        ]}),
    )
}

fn append_launch(launch: &launch::Launch, artifacts: &mut Vec<Value>) -> Result<()> {
    for (id, label, media, bytes) in [
        (
            "launch-pod",
            "Pod JSON",
            "application/json",
            launch.pod.as_slice(),
        ),
        (
            "nixos-options",
            "NixOS options",
            "application/json",
            &launch.nixos.candidate,
        ),
        (
            "nixos-module",
            "candidate.nix",
            "text/plain",
            launch
                .nixos
                .supplement
                .as_deref()
                .ok_or_else(|| Error::missing("NixOS review fragment"))?,
        ),
        (
            "podman-quadlet",
            "Podman Quadlet",
            "text/plain",
            &launch.quadlet.candidate,
        ),
    ] {
        artifacts.push(artifact(id, label, "output", media, bytes)?);
    }
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Layout {
    #[default]
    Auto,
    Stack,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    producer: String,
    #[serde(default)]
    pub(super) layout: Layout,
}

impl Request {
    pub(super) fn parse(source: &[u8], limits: &Limits) -> Result<Self> {
        regen_formats::json::Document::parse(source, limits)?;
        serde_json::from_slice(source).map_err(|e| Error::invalid("docs_showcase", e.to_string()))
    }
}

impl Adapter<'_> {
    pub(super) fn showcase_fragment(
        &mut self,
        page: &Page,
        request: &Request,
        scope: &str,
    ) -> Result<Vec<u8>> {
        if !self.showcases.contains_key(&request.producer) {
            self.showcases.insert(
                request.producer.clone(),
                produce(
                    self.root,
                    &request.producer,
                    self.excluded_components,
                    self.limits,
                )?,
            );
        }
        let generated = self
            .showcases
            .get_mut(&request.producer)
            .ok_or_else(|| Error::missing("native showcase case"))?;
        for item in generated.model["artifacts"]
            .as_array()
            .ok_or_else(|| Error::missing("showcase artifacts"))?
        {
            let id = item["id"]
                .as_str()
                .ok_or_else(|| Error::missing("showcase identity"))?;
            let name = format!("showcase/{}/{id}", request.producer);
            let destination = format!(
                "assets/showcase/{}/{}",
                request.producer,
                item["href"]
                    .as_str()
                    .ok_or_else(|| Error::missing("canonical showcase asset path"))?
            );
            if !self.assets.contains_key(&name) {
                let bytes = if let Some(content) = item["content"].as_str() {
                    content.as_bytes().to_vec()
                } else {
                    generated
                        .captures
                        .remove(id)
                        .ok_or_else(|| Error::missing("native external artifact capture"))?
                };
                // Keep the renderer's type in the manifest, not in the download response.
                let media = item["media_type"].as_str().unwrap_or("text/plain");
                self.closure.add(
                    &name,
                    ResourceKind::Asset,
                    match media {
                        ty if ty.ends_with("+json") => "application/json",
                        ty if matches!(
                            request.producer.as_str(),
                            "document-engine" | "deployment-review"
                        ) =>
                        {
                            ty
                        }
                        "text/csv"
                        | "text/tab-separated-values"
                        | "application/x-ndjson"
                        | "application/jsonl"
                        | "application/json"
                        | "application/toml"
                        | "text/markdown" => media,
                        _ => "text/plain",
                    },
                    bytes,
                    self.limits,
                )?;
                self.assets.insert(name, destination);
            }
        }
        let manifest_name = format!("showcase/{}/manifest", request.producer);
        let manifest_destination = format!("assets/showcase/{}/manifest.json", request.producer);
        let manifest_sha256 = if let Some(blob) = self
            .closure
            .blobs
            .iter()
            .find(|blob| blob.name == manifest_name)
        {
            blob.artifact.digest().to_owned()
        } else {
            let manifest = encode(&generated.model).map_err(|mut error| {
                let breakdown = size_breakdown(&generated.model, self.limits.memory_bytes)
                    .unwrap_or_else(|diagnostic| format!("size diagnostic: {diagnostic}"));
                error.message = format!("native showcase manifest: {}; {breakdown}", error.message);
                error
            })?;
            let digest = sha256(&manifest);
            self.closure.add(
                &manifest_name,
                ResourceKind::Asset,
                "application/json",
                manifest,
                self.limits,
            )?;
            self.assets
                .insert(manifest_name, manifest_destination.clone());
            digest
        };
        self.rewrites.push(json!({"source":page.source,"relation":"closed_native_documentation_producer","producer":request.producer,
            "manifest":manifest_destination,"manifest_sha256":manifest_sha256,"browser_execution":false}));
        let case = generated.presentation(
            &route(page),
            &format!("assets/showcase/{}", request.producer),
        )?;
        let source = encode(&case).map_err(|mut error| {
            error.message = format!("routed native showcase input: {}", error.message);
            error
        })?;
        if let Some(id) = generated
            .model
            .pointer("/explore/trace")
            .and_then(Value::as_str)
        {
            let name = format!("showcase/{}/{id}", request.producer);
            let trace = self
                .closure
                .blobs
                .iter()
                .find(|blob| blob.name == name)
                .ok_or_else(|| Error::missing("project element trace"))?;
            return regen_render::showcase::render_fragment_with_trace(
                &source,
                scope,
                &trace.bytes,
                self.limits,
                &NeverCancel,
            );
        }
        regen_render::showcase::render_fragment(&source, scope, self.limits, &NeverCancel)
    }
}

#[cfg(test)]
#[path = "documentation_showcase_tests.rs"]
mod tests;
#[path = "documentation_showcase_views.rs"]
mod views;
