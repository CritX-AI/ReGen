// SPDX-License-Identifier: Apache-2.0
//! `regen rules`, `regen model` and `regen measure`: transformation metrics over
//! the existing format providers, evaluator and installer. Every number these
//! commands print or install is computed by `regen_formats::measure` from the
//! bound bytes and the native records; metrics are development signals, never
//! qualification, acceptance or permission to publish.
use super::*;
use crate::format_cli::{Kept, MeasureProducer, Stage};
use crate::kept_cli::{self, Converted, Recorded};
use regen_core::evidence::ConversionOutcome;
use regen_formats::{
    Profile,
    measure::{
        self, Bound, Measured, Origin, Pair, PairSide, Reading, Refusal, Retained, Run, Subject,
        Supplied, laws,
        record::{Artifact, Metric, Part, Record, Timing},
        trace,
    },
    model, rules,
};
use serde_json::{Value, json};
use std::time::Instant;

/// The evidence roles of the format records a host conversion wrote and the numbers were computed from. In a
/// `/2` product they are run metadata: a complete run record retains those records, and no product names them.
const BACKING_ROLES: [&str; 3] = ["dispositions", "provenance", "inventory"];

/// The `/2` form of a record, set or trace: the transformation as it was measured, identical whatever the run
/// kept beside it. Run identity (`implementation`), the digests of the format records the numbers were computed
/// from (evidence of a [`BACKING_ROLES`] role) and their retained size (`size.record_bytes`) are left out; a
/// set's member digests and embedded records are those of the members' `/2` forms. What a caller supplied
/// (element lists, rule tables and traces, models) stays, as does an explicit timing, which a caller requested.
pub(super) mod product {
    use super::BACKING_ROLES;
    use regen_core::{Error, Result};
    use regen_formats::measure::{Record, Set, trace::Trace};
    /// The products `regen measure`, `regen trace` and the tools deliver from 2.1 on: the same members as `/1`
    /// without what describes the run rather than the transformation (see [`product`]).
    pub(crate) const METRICS_PRODUCT: &str = "regen.transformation-metrics/2";
    pub(crate) const METRICS_SET_PRODUCT: &str = "regen.transformation-metrics-set/2";
    pub(crate) const TRACE_PRODUCT: &str = "regen.element-trace/2";

    use serde_json::Value;

    fn value(document: &impl serde::Serialize) -> Result<Value> {
        serde_json::to_value(document)
            .map_err(|error| Error::invalid("measure_record", error.to_string()))
    }
    fn bytes(value: &Value) -> Result<Vec<u8>> {
        serde_json::to_vec(value)
            .map_err(|error| Error::invalid("measure_record", error.to_string()))
    }
    /// Keep the evidence entries that are not backing records.
    fn supplied(evidence: &mut Value) {
        if let Some(entries) = evidence.as_array_mut() {
            entries.retain(|entry| {
                !entry
                    .get("role")
                    .and_then(Value::as_str)
                    .is_some_and(|role| BACKING_ROLES.contains(&role))
            });
        }
    }
    fn without_retention(metrics: &mut Value) {
        if let Some(metrics) = metrics.as_array_mut() {
            metrics.retain(|metric| metric.get("id") != Some(&Value::from("size.record_bytes")));
        }
    }
    fn record_value(record: &Record) -> Result<Value> {
        let mut value = value(record)?;
        if let Some(members) = value.as_object_mut() {
            members.insert("format".into(), Value::from(METRICS_PRODUCT));
            members.shift_remove("implementation");
            // An explicit timing is its own product (`regen-timing.json`): no clock value in the record.
            members.shift_remove("timing");
            if let Some(evidence) = members.get_mut("evidence") {
                supplied(evidence);
            }
            if let Some(metrics) = members.get_mut("metrics") {
                without_retention(metrics);
            }
        }
        Ok(value)
    }
    /// The `regen.transformation-metrics/2` bytes of a record.
    /// # Errors
    /// The record cannot be encoded.
    pub(crate) fn metrics(record: &Record) -> Result<Vec<u8>> {
        bytes(&record_value(record)?)
    }
    /// The `regen.transformation-metrics-set/2` bytes of a set whose measured members are `members`, by id.
    /// A member the set lists with a record digest is one of them.
    /// # Errors
    /// A member with a digest has no record here, or the set cannot be encoded.
    pub(crate) fn set<'a>(
        set: &Set,
        members: impl IntoIterator<Item = &'a Record>,
    ) -> Result<Vec<u8>> {
        let digests: Vec<(&str, String)> = members
            .into_iter()
            .map(|record| Ok((record.id.as_str(), regen_core::sha256(&metrics(record)?))))
            .collect::<Result<_>>()?;
        let mut value = value(set)?;
        let Some(object) = value.as_object_mut() else {
            return Err(Error::invalid("measure_record", "a set is an object"));
        };
        object.insert("format".into(), Value::from(METRICS_SET_PRODUCT));
        if let Some(listed) = object.get_mut("members").and_then(Value::as_array_mut) {
            for member in listed {
                if member.get("record_sha256").is_some_and(Value::is_string) {
                    let id = member.get("id").and_then(Value::as_str).unwrap_or_default();
                    let (_, digest) = digests
                        .iter()
                        .find(|(known, _)| *known == id)
                        .ok_or_else(|| Error::missing("a measured member's record"))?;
                    if let Some(slot) = member.get_mut("record_sha256") {
                        *slot = Value::from(digest.as_str());
                    }
                }
            }
        }
        if let Some(records) = object.get_mut("records").and_then(Value::as_array_mut) {
            for (slot, record) in records.iter_mut().zip(&set.records) {
                *slot = record_value(record)?;
            }
        }
        if let Some(metrics) = object.get_mut("metrics") {
            without_retention(metrics);
        }
        object.shift_remove("timing");
        bytes(&value)
    }
    /// The `regen.timing/1` product of a timed measurement: each measured transformation's timing by its id,
    /// and the set's where one is stated. `None` where nothing was timed.
    pub(crate) fn timing<'a>(
        records: impl IntoIterator<Item = &'a Record>,
        set: Option<&regen_formats::measure::Timing>,
    ) -> Result<Option<Vec<u8>>> {
        let timings: Vec<Value> = records
            .into_iter()
            .filter_map(|record| {
                let timing = record.timing.as_ref()?;
                let mut entry = value(timing).ok()?;
                if let Some(members) = entry.as_object_mut() {
                    members.shift_insert(0, "id".into(), Value::from(record.id.as_str()));
                }
                Some(entry)
            })
            .collect();
        if timings.is_empty() && set.is_none() {
            return Ok(None);
        }
        let mut document = serde_json::Map::new();
        document.insert("format".into(), Value::from("regen.timing/1"));
        document.insert("timings".into(), Value::Array(timings));
        if let Some(set) = set {
            document.insert("set".into(), value(set)?);
        }
        bytes(&Value::Object(document)).map(Some)
    }
    /// The `regen.element-trace/2` bytes of a trace.
    /// # Errors
    /// The trace cannot be encoded.
    pub(crate) fn trace(trace: &Trace) -> Result<Vec<u8>> {
        let mut value = value(trace)?;
        if let Some(object) = value.as_object_mut() {
            object.insert("format".into(), Value::from(TRACE_PRODUCT));
        }
        if let Some(steps) = value.get_mut("steps").and_then(Value::as_array_mut) {
            for step in steps {
                if let Some(evidence) = step.get_mut("evidence") {
                    supplied(evidence);
                }
            }
        }
        bytes(&value)
    }
}
/// Flags of `regen measure` that take no value.
pub(super) const SWITCHES: [&str; 3] = ["--trace", "--inverse", "--explore"];
const LAW_SOURCES: [&str; 2] = ["source_bytes", "output_bytes"];
/// Failures of the caller's own material. They stop the command; they are never counted as an outcome of the pair.
const MATERIAL: [&str; 5] = [
    "element_list",
    "rule_trace",
    "rule_table",
    "rule_conflict",
    "format_model",
];
const RECONSTRUCTION: &str = "The reconstruction was supplied: the host ran no inverse and cannot tell that it was computed from the output.";

/// One side's format as the command names it: one this build reads, or the caller's own name for one it cannot.
#[derive(Clone, PartialEq, Eq)]
enum Format {
    Known(Profile),
    Named(String),
}
impl Format {
    /// `paired` says whether a candidate is supplied: a format this build does not know can then be named, and is measured from its element list.
    fn of(name: &str, paired: bool) -> Result<Self> {
        match format_cli::profile(name) {
            Ok(profile) => Ok(Self::Known(profile)),
            Err(error) if paired && error.code == "usage" => {
                if !measure::elements::valid_profile(name) {
                    return Err(Error::invalid(
                        "usage",
                        "a format this build cannot read is named by [a-z0-9][a-z0-9-]{0,31}",
                    ));
                }
                Ok(Self::Named(name.to_owned()))
            }
            Err(error) => Err(error),
        }
    }
    fn known(&self) -> Option<Profile> {
        match self {
            Self::Known(profile) => Some(*profile),
            Self::Named(_) => None,
        }
    }
    fn id(&self) -> &str {
        match self {
            Self::Known(profile) => profile.id(),
            Self::Named(name) => name,
        }
    }
    fn media(&self) -> &'static str {
        match self {
            Self::Known(profile) => format_cli::media(*profile),
            Self::Named(_) => "application/octet-stream",
        }
    }
    fn destination(&self) -> String {
        match self {
            Self::Known(profile) => format_cli::destination(*profile).to_owned(),
            Self::Named(name) => format!("result.{name}"),
        }
    }
}
/// Material the caller supplied as data, under the id its evidence entry bears.
struct Material<T> {
    id: &'static str,
    bytes: Vec<u8>,
    value: T,
}
impl<T> Material<T> {
    fn supplied(&self) -> Supplied<'_, T> {
        Supplied {
            id: self.id,
            bytes: &self.bytes,
            value: &self.value,
        }
    }
}

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    serve(args, limits, None)
}
/// What `regen mcp` puts behind a measuring command: the caller's bytes under the names the server gave
/// them, in place of files under an authorized root; the server's producer and cancellation; and the
/// files the command would install, which it takes back. Served this way a command opens and writes nothing.
pub(super) trait Served {
    fn capture(&self, name: &str, maximum: u64) -> Result<Vec<u8>>;
    fn producer(&self) -> Result<&MeasureProducer>;
    fn cancel(&self) -> &dyn regen_core::Cancellation;
    /// The files the command would install.
    fn keep(&self, files: &[(String, &'static str, Vec<u8>)]);
    /// The record and provider diagnostics from the transformation that stopped.
    fn stopped(&self, record: Vec<u8>, diagnostics: build::ProviderDiagnostics);
    /// The effective level: the explicit selection, else the environment the server read when it started.
    fn level(&self, explicit: Option<&str>) -> Result<regen_core::evidence::Level>;
    /// The companion the command would install beside its products.
    fn companion(&self, kept: Kept);
    /// Whether the call is a trace (`regen trace`, `regen_trace`): the trace is its product and its record's.
    fn traced(&self) -> bool;
}
/// The commands as `run` runs them; with `served`, on supplied bytes and without installation.
pub(super) fn serve(
    args: &Args,
    limits: &Limits,
    served: Option<&dyn Served>,
) -> Result<(Value, u8)> {
    match args.command.as_str() {
        "rules" => rules_command(args, limits, served),
        "model" => model_command(args, limits, served),
        _ => measure_command(args, limits, served, None),
    }
}
/// Where a command reads the bytes it names: under its authorized root, or from what a server supplied.
enum Reader<'a> {
    Root(HostRoot),
    Served(&'a dyn Served),
}
impl<'a> Reader<'a> {
    fn open(args: &Args, served: Option<&'a dyn Served>) -> Result<Self> {
        Ok(match served {
            Some(served) => Self::Served(served),
            None => Self::Root(HostRoot::authorize(Path::new(
                args.values.get("--root").map_or(".", String::as_str),
            ))?),
        })
    }
    fn capture(&self, path: &str, maximum: u64) -> Result<Vec<u8>> {
        match self {
            Self::Root(root) => root.capture(path, maximum),
            Self::Served(served) => served.capture(path, maximum),
        }
    }
}
fn value(document: &impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(document)
        .map_err(|error| Error::invalid("internal_result", error.to_string()))
}
fn rules_command(args: &Args, limits: &Limits, served: Option<&dyn Served>) -> Result<(Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--from",
            "--to",
            "--check",
            "--source-model",
            "--target-model",
        ],
        false,
    )?;
    let models = measure::models();
    let declared = |id: &str, peer: &str| {
        if [id, peer]
            .iter()
            .any(|id| *id == Profile::Html.id() || *id == Profile::Rst.id())
        {
            let profile = |id: &str| {
                format_cli::FORMATS
                    .iter()
                    .find(|(_, p)| p.id() == id)
                    .map(|(_, p)| *p)
            };
            model::declared_beside(profile(id)?, profile(peer))
        } else {
            models.iter().find(|model| model.profile == id).cloned()
        }
    };
    if let Some(path) = args.values.get("--check") {
        if args.values.contains_key("--from") || args.values.contains_key("--to") {
            return Err(Error::invalid(
                "usage",
                "--check reads the conversion from the supplied table; omit --from and --to",
            ));
        }
        let root = Reader::open(args, served)?;
        let maximum = limits.control_bytes.min(limits.input_resource_bytes);
        let table = rules::Table::parse(&root.capture(path, maximum)?)?;
        let supplied = |flag: &str, profile: &str| {
            let Some(path) = args.values.get(flag) else {
                return Ok(None);
            };
            let model = model::Model::parse(&root.capture(path, maximum)?)?;
            if model.profile != profile {
                return Err(Error::invalid(
                    "format_model",
                    format!(
                        "{flag} describes {:?}; supply a model for the table's profile {profile:?}",
                        model.profile
                    ),
                ));
            }
            Ok(Some(model))
        };
        let source = supplied("--source-model", &table.source)?;
        let target = supplied("--target-model", &table.target)?;
        let report = measure::table_report(
            &table,
            source
                .or_else(|| declared(&table.source, &table.target))
                .as_ref(),
            target
                .or_else(|| declared(&table.target, &table.source))
                .as_ref(),
        );
        // A table with conflicting rules is refused: its analysis is printed and the command fails.
        let code = if report.conflicts.is_empty() { 0 } else { 2 };
        if let Some(conflict) = report.conflicts.first()
            && served.is_none()
            && !args.json
        {
            notice!(
                "regen: rule_conflict: {}: {}",
                conflict.code,
                bounded_message(&conflict.message)
            );
        }
        return Ok((
            json!({"format":"regen.rule-tables/1","checked":path,"accepted":code == 0,"tables":[value(&report)?]}),
            code,
        ));
    }
    if ["--source-model", "--target-model"]
        .iter()
        .any(|flag| args.values.contains_key(*flag))
    {
        return Err(Error::invalid(
            "usage",
            "--source-model and --target-model apply to --check",
        ));
    }
    let selected = match (args.values.get("--from"), args.values.get("--to")) {
        (Some(from), Some(to)) => Some((format_cli::profile(from)?, format_cli::profile(to)?)),
        (None, None) => None,
        _ => {
            return Err(Error::invalid(
                "usage",
                "--from and --to select one conversion together",
            ));
        }
    };
    let tables: Vec<&rules::Adapter> = rules::all()
        .iter()
        .copied()
        .filter(|adapter| {
            selected.is_none_or(|(from, to)| adapter.source == from && adapter.target == to)
        })
        .collect();
    // Conversions this build runs without a rule table: their rule metrics are unsupported.
    // The conversions of this CLI, by mode and format names, are the list the format commands read.
    let without: Vec<Value> = format_cli::available_conversions().filter_map(|(route, _, from, to)| {
        let (mode, source, target) = route.key();
        (selected.is_none_or(|chosen| chosen == (source, target)) && rules::adapter(mode, source, target).is_none())
            .then(|| json!({"conversion":mode,"from":from,"to":to,"source":source.id(),"target":target.id(),"rule_metrics":"unsupported","reason":format!("no rule table is declared for the conversion {mode}")}))
    }).collect();
    if tables.is_empty() && selected.is_some() {
        return Err(Error::new(
            Disposition::Unsupported,
            "rule_table_undeclared",
            "no rule table is declared for this conversion; its rule metrics are unsupported",
        ));
    }
    let reports = tables
        .iter()
        .map(|adapter| {
            let table = rules::Table::of(adapter);
            let report = value(&measure::table_report(
                &table,
                declared(&table.source, &table.target).as_ref(),
                declared(&table.target, &table.source).as_ref(),
            ))?;
            #[cfg(feature = "sql")]
            let report = sql::rule_report(report, adapter.source, adapter.target)?;
            Ok(report)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((
        json!({"format":"regen.rule-tables/1","tables":reports,"without_table":without}),
        0,
    ))
}
/// `regen model --check MODEL [--elements LIST --input ARTIFACT]`: a supplied model is read as closed data, and a
/// supplied element list is held to it: which kinds the list witnesses, which it uses that the model does not
/// declare or declares with another class, and which kinds of the model nothing in the list shows.
fn model_check(args: &Args, limits: &Limits, served: Option<&dyn Served>) -> Result<(Value, u8)> {
    args.allowed(&["--root", "--check", "--elements", "--input"], false)?;
    let has = |flag: &str| args.values.contains_key(flag);
    if has("--elements") != has("--input") {
        return Err(Error::invalid(
            "usage",
            "--elements lists the elements of the artifact --input names; supply both",
        ));
    }
    let root = Reader::open(args, served)?;
    let maximum = limits.control_bytes.min(limits.input_resource_bytes);
    let path = args.get("--check")?;
    let bytes = root.capture(path, maximum)?;
    let supplied = model::Model::parse(&bytes)?;
    let mut classes: Vec<(String, u64)> = Vec::new();
    for kind in &supplied.kinds {
        match classes.iter_mut().find(|(class, _)| *class == kind.class) {
            Some((_, count)) => *count += 1,
            None => classes.push((kind.class.clone(), 1)),
        }
    }
    let mut report = json!({"format":"regen.format-model-check/1","checked":path,"accepted":true,"sha256":sha256(&bytes),"model":value(&supplied)?,
        "classes":classes.iter().map(|(class, count)| json!({"class":class,"kinds":count})).collect::<Vec<_>>()});
    if has("--elements") {
        let large = limits
            .stream_bytes
            .min(limits.input_resource_bytes)
            .min(limits.memory_bytes / 16);
        let (artifact, listing) = (
            root.capture(args.get("--input")?, large)?,
            root.capture(args.get("--elements")?, large)?,
        );
        let list = measure::ElementList::parse(&listing, &artifact)?;
        if list.profile != supplied.profile {
            return Err(Error::invalid(
                "element_list",
                format!(
                    "the list describes {} and the model {}",
                    list.profile, supplied.profile
                ),
            ));
        }
        // Kinds in the order the model declares them, then what the list uses beyond it, in the list's order.
        let mut counts = BTreeMap::new();
        let mut seen = Vec::new();
        for element in &list.elements {
            let key = (element.kind.as_str(), element.class.as_str());
            *counts.entry(key).or_insert_with(|| {
                seen.push(key);
                0u64
            }) += 1;
        }
        let mut witnessed = Vec::with_capacity(supplied.kinds.len());
        let mut unwitnessed = Vec::new();
        for kind in &supplied.kinds {
            let key = (kind.kind.as_str(), kind.class.as_str());
            let count = counts.get(&key).copied().unwrap_or_default();
            if count == 0 {
                unwitnessed.push(&kind.kind);
            }
            witnessed.push(json!({"kind":kind.kind,"class":kind.class,"elements":count}));
        }
        let mut undeclared = Vec::new();
        let mut other_class = Vec::new();
        for (kind, class) in seen {
            let count = counts.get(&(kind, class));
            match supplied.class(kind) {
                None => undeclared.push(json!({"kind":kind,"class":class,"elements":count})),
                Some(declared) if declared != class => other_class.push(
                    json!({"kind":kind,"listed_class":class,"model_class":declared,"elements":count}),
                ),
                Some(_) => {}
            }
        }
        report["accepted"] = json!(undeclared.is_empty() && other_class.is_empty());
        report["elements"] = json!({"listed":list.elements.len(),"supplied_by":list.supplied_by,"list_sha256":sha256(&listing),"artifact_sha256":list.artifact_sha256,
            "kinds":witnessed,"unwitnessed":unwitnessed,"undeclared":undeclared,"class_differs":other_class});
    }
    let code = if report["accepted"] == json!(true) {
        0
    } else {
        2
    };
    if code != 0 && served.is_none() && !args.json {
        notice!(
            "regen: format_model: the element list uses kinds the model does not declare as it uses them"
        );
    }
    Ok((report, code))
}
fn model_command(args: &Args, limits: &Limits, served: Option<&dyn Served>) -> Result<(Value, u8)> {
    if args.values.contains_key("--check") {
        if args.values.contains_key("--format") {
            return Err(Error::invalid(
                "usage",
                "--check reads the format from the supplied model; omit --format",
            ));
        }
        return model_check(args, limits, served);
    }
    args.allowed(&["--format"], false)?;
    let profile = format_cli::profile(args.get("--format")?)?;
    let declared = model::declared(profile).ok_or_else(|| {
        Error::new(
            Disposition::Unsupported,
            "format_model_undeclared",
            format!("no format model is declared for {}", profile.id()),
        )
    })?;
    let conversions: Vec<Value> = rules::all().iter().filter(|adapter| adapter.source == profile || adapter.target == profile).map(|adapter| {
        let refusals: Vec<&str> = adapter.rules.iter().filter_map(|rule| match rule.effect { rules::Effect::Refused { code } => Some(code), _ => None }).collect();
        json!({"id":adapter.id,"reads":adapter.source.id(),"writes":adapter.target.id(),"refusals":refusals})
    }).collect();
    Ok((
        json!({"model":value(&declared)?,"conversions":conversions}),
        0,
    ))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Expect {
    outcome: String,
    #[serde(default)]
    code: Option<String>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    #[serde(default)]
    label: Option<String>,
    input: String,
    #[serde(default)]
    candidate: Option<String>,
    #[serde(default)]
    reference: Option<String>,
    #[serde(default)]
    expect: Option<Expect>,
    #[serde(default)]
    hold: Option<String>,
    /// For a pair one side of which this build cannot read: the element lists, the candidate's rule trace and its reconstruction of the input.
    #[serde(default)]
    input_elements: Option<String>,
    #[serde(default)]
    candidate_elements: Option<String>,
    #[serde(default)]
    rule_trace: Option<String>,
    #[serde(default)]
    inverse_candidate: Option<String>,
}
impl Case {
    /// The files a case names beside its input, in the order they are read.
    fn supplied(&self) -> [&Option<String>; 6] {
        [
            &self.candidate,
            &self.reference,
            &self.input_elements,
            &self.candidate_elements,
            &self.rule_trace,
            &self.inverse_candidate,
        ]
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Cases {
    format: String,
    title: String,
    #[serde(default)]
    reference_origin: Option<String>,
    cases: Vec<Case>,
}
impl Cases {
    fn parse(bytes: &[u8]) -> Result<Self> {
        let bad = |message: String| Error::invalid("measure_cases", message);
        let cases: Self = serde_json::from_slice(bytes).map_err(|error| {
            bad(format!(
                "not a closed {} document: {error}",
                measure::CASES_FORMAT
            ))
        })?;
        if !matches!(
            cases.format.as_str(),
            measure::CASES_FORMAT | "regen.measure-cases/1"
        ) || cases.title.is_empty()
            || cases.title.chars().count() > 80
        {
            return Err(bad(format!(
                "a case manifest has format {} and a title of at most 80 characters",
                measure::CASES_FORMAT
            )));
        }
        if cases.cases.is_empty() || cases.cases.len() > 256 {
            return Err(bad("a case manifest holds 1 to 256 cases".to_owned()));
        }
        for (index, case) in cases.cases.iter().enumerate() {
            let id = case.id.as_bytes();
            if id.is_empty()
                || id.len() > 32
                || id[0] == b'-'
                || !id
                    .iter()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
            {
                return Err(bad(format!(
                    "case id {:?} must match [a-z0-9][a-z0-9-]{{0,31}}",
                    case.id
                )));
            }
            if cases.cases[..index].iter().any(|other| other.id == case.id) {
                return Err(bad(format!("case id {} is used twice", case.id)));
            }
            if case
                .label
                .as_ref()
                .is_some_and(|label| label.is_empty() || label.chars().count() > 14)
            {
                return Err(bad(format!(
                    "the label of case {} has 1 to 14 characters",
                    case.id
                )));
            }
            if case.expect.as_ref().is_some_and(|expect| {
                !matches!(expect.outcome.as_str(), "completed" | "refused")
                    || (expect.outcome == "completed" && expect.code.is_some())
            }) {
                return Err(bad(format!(
                    "case {} expects completed, or refused with an optional code",
                    case.id
                )));
            }
            if case.candidate.is_none()
                && (case.input_elements.is_some()
                    || case.candidate_elements.is_some()
                    || case.rule_trace.is_some()
                    || case.inverse_candidate.is_some())
            {
                return Err(bad(format!(
                    "case {} supplies element lists, a rule trace or a reconstruction without the candidate they belong to",
                    case.id
                )));
            }
        }
        Ok(cases)
    }
}
/// Only a complete run needs a native plan and the executable identity it binds.
#[derive(Clone, Copy)]
pub(super) struct Producer<'a> {
    pub complete: Option<&'a MeasureProducer>,
    pub summary: bool,
    pub trace: bool,
    pub cancel: &'a dyn regen_core::Cancellation,
}
#[expect(
    clippy::large_enum_variant,
    reason = "J-PERFORMANCE: keep the common direct observation inline instead of allocating it for every measurement"
)]
pub(super) enum Conversion {
    Direct(measure::Observation),
    Retained(Box<Stage>),
}
impl Conversion {
    pub fn result(&self) -> &[u8] {
        match self {
            Self::Direct(rows) => &rows.output,
            Self::Retained(stage) => &stage.result,
        }
    }
    pub fn record(&self) -> Option<&Stage> {
        match self {
            Self::Direct(_) => None,
            Self::Retained(stage) => Some(stage),
        }
    }
    pub fn tally(&self) -> Option<&regen_formats::records::Tally> {
        match self {
            Self::Direct(rows) => rows.tally.as_ref(),
            Self::Retained(_) => None,
        }
    }
    pub fn measure(
        &self,
        subject: &Subject<'_>,
        context: &regen_formats::Context<'_>,
        limits: &Limits,
        cancel: &dyn regen_core::Cancellation,
    ) -> Result<Measured> {
        match self {
            Self::Direct(observation) => {
                measure::observed(subject, observation, context, limits, cancel)
            }
            Self::Retained(stage) => {
                let run = Run {
                    dispositions: Retained {
                        id: "format-dispositions.json",
                        bytes: &stage.dispositions,
                    },
                    provenance: Retained {
                        id: "format-provenance.json",
                        bytes: &stage.provenance,
                    },
                    inventory: None,
                };
                let units = stage.units.as_ref().map(|(a, b)| {
                    [
                        Retained {
                            id: "format-source-units.json",
                            bytes: a,
                        },
                        Retained {
                            id: "format-output-units.json",
                            bytes: b,
                        },
                    ]
                });
                measure::conversion_with(
                    subject,
                    Some(&run),
                    units.as_ref(),
                    context,
                    limits,
                    cancel,
                )
            }
        }
    }
}
impl Producer<'_> {
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: both producers take the same resolved conversion and resource bindings"
    )]
    pub fn transform(
        self,
        args: &Args,
        input: &[u8],
        source: Profile,
        target: Profile,
        mode: Option<&'static str>,
        bound: &regen_formats::Context<'_>,
        limits: &Limits,
        named: Option<&str>,
    ) -> std::result::Result<Conversion, build::EvaluationFailure> {
        if let Some(native) = self.complete {
            return native
                .transform_as(
                    args, input, source, target, mode, bound, limits, true, named,
                )
                .map(|stage| Conversion::Retained(Box::new(stage)));
        }
        let mode = match mode {
            Some(mode) => mode,
            None => format_cli::conversion_mode(source, target)?,
        };
        #[cfg(test)]
        format_cli::EVALUATIONS.set(format_cli::EVALUATIONS.get() + 1);
        let mut rows = measure::Observation::convert(
            mode,
            named.map(|_| self.trace),
            source,
            target,
            input,
            bound,
            limits,
            self.cancel,
        )
        .map_err(|error| measurement_failure(error, input, mode, limits))?;
        rows.tally = self.summary.then(regen_formats::records::Tally::default);
        Ok(Conversion::Direct(rows))
    }
    pub fn companion(
        self,
        level: &regen_core::evidence::Level,
        recorded: &Recorded<'_>,
        limits: &Limits,
    ) -> Result<Option<Kept>> {
        if let Some(producer) = self.complete {
            kept_cli::companion(
                level,
                recorded,
                producer.renderer().package_sha256(),
                limits,
            )
        } else {
            kept_cli::measurement_summary(level, recorded)
        }
    }
}
fn measurement_failure(
    error: Error,
    input: &[u8],
    mode: &str,
    limits: &Limits,
) -> build::EvaluationFailure {
    // Metrics quote the provider's raw diagnostic. Capacity advice belongs to the outer error.
    let mut failure = direct_failure(error, input, mode);
    format_cli::capacity_hint(&mut failure.error, limits, false);
    failure
}
fn direct_failure(mut error: Error, input: &[u8], mode: &str) -> build::EvaluationFailure {
    let digest = sha256(input);
    let observation = (|| {
        let mut document = failure_document(&error, bounded_message(&error.message), None);
        let diagnostic = document.pointer_mut("/diagnostics/0")?;
        if let Some(start) = error.offset.and_then(|n| usize::try_from(n).ok())
            && let Some(tail) = input.get(start..)
        {
            let width = (1..=4.min(tail.len()))
                .find(|n| {
                    tail.get(..*n)
                        .is_some_and(|bytes| std::str::from_utf8(bytes).is_ok())
                })
                .unwrap_or(tail.len());
            *diagnostic.get_mut("spans")? =
                json!([{"artifact_id":"input","sha256":digest,"start":start,"end":start+width}]);
        }
        Some(build::ProviderDiagnosticObservation {
            request_id: format!("measure-{digest}"),
            node_id: "serialize".into(),
            operation: serde_json::value::to_raw_value(
                &json!({"operation":"serialize","conversion":mode}),
            )
            .ok()?,
            invocation_sha256: None,
            invocation_identity: "not_recorded",
            stage: "provider_operation",
            phase: error.phase,
            disposition: error.disposition,
            effective_disposition: error.disposition,
            sink_rejection: None,
            diagnostics: vec![serde_json::value::to_raw_value(diagnostic).ok()?],
        })
    })();
    // The operation is the failed stage. The nested diagnostic identifies
    // the reader or writer that refused, exactly as in a native evaluation.
    error.code = "provider_operation";
    build::EvaluationFailure {
        error,
        provider_diagnostics: observation
            .map(build::ProviderDiagnostics::from)
            .unwrap_or_default(),
    }
}

/// What one measurement needs beside its bytes.
struct Plan<'a> {
    /// The resources a requirements format reads beside its artifact; every artifact of the run is read under them.
    bound: regen_formats::Context<'a>,
    args: &'a Args,
    limits: &'a Limits,
    producer: Producer<'a>,
    cancel: &'a dyn regen_core::Cancellation,
    source: Format,
    target: Format,
    /// The conversion of this build between the two formats, where it has one.
    mode: Option<&'static str>,
    inverse: Option<&'static rules::Adapter>,
    repeats: Option<u64>,
    trace: bool,
    max_elements: usize,

    /// The candidate's own rule table and the models it is read against, for a supplied pair.
    rules: Option<Material<rules::Table>>,
    source_model: Option<Material<model::Model>>,
    target_model: Option<Material<model::Model>>,
}
#[derive(Default)]
struct Subjected<'a> {
    id: &'a str,
    label: &'a str,
    input_id: &'a str,
    input: &'a [u8],
    candidate: Option<&'a [u8]>,
    reference: Option<(&'a str, &'a [u8], &'a Origin)>,
    destination: &'a str,
    /// The destination the conversion is evaluated under, which its record retains the converted output by.
    native: &'a str,
    input_elements: Option<&'a [u8]>,
    candidate_elements: Option<&'a [u8]>,
    rule_trace: Option<&'a [u8]>,
    inverse_candidate: Option<&'a [u8]>,
}
/// One measured case: its record, the conversions it completed (each with its phase and the name of its
/// converted output) and, for a trace, its steps and layers.
struct Outcome {
    sampled: bool,
    measured: Measured,
    stages: Vec<(&'static str, Conversion, String)>,
    inverse_results: [ConversionOutcome; 2],
    steps: Vec<(trace::Step, trace::Layer)>,
    #[cfg(feature = "diagram")]
    inverse_check: Option<regen_render::explorer::Check>,
    /// The failure of a transformation that did not complete.
    failure: Option<(Error, build::ProviderDiagnostics)>,
    code: Option<String>,
    value_sha256: Option<String>,
}
/// The specific cause of a failed evaluation, from the provider's own diagnostics where it reported one.
pub(super) fn cause(
    failure: &build::EvaluationFailure,
    maximum: u64,
) -> (String, String, Option<u64>) {
    let found = failure
        .provider_diagnostics
        .report_json(maximum)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|records| {
            records
                .as_array()?
                .iter()
                .flat_map(|record| record["diagnostics"].as_array().into_iter().flatten())
                .find(|diagnostic| diagnostic["severity"] == "error")
                .map(|diagnostic| {
                    (
                        diagnostic["code"]
                            .as_str()
                            .unwrap_or("provider_operation")
                            .to_owned(),
                        diagnostic["message"].as_str().unwrap_or("").to_owned(),
                        diagnostic["spans"][0]["start"].as_u64(),
                    )
                })
        });
    let (code, message, offset) = found.unwrap_or_else(|| {
        (
            failure.error.code.to_owned(),
            failure.error.message.clone(),
            failure.error.offset,
        )
    });
    let text = format!(
        "{code}: {message}{}",
        offset.map_or_else(String::new, |offset| format!(" (byte {offset})"))
    );
    (code, text, offset)
}
/// A supplied element list, read and held to its artifact. A list is for a format this build cannot read, and such a format needs one.
fn listed(
    supplied: Option<&[u8]>,
    artifact: &[u8],
    format: &Format,
    flag: &str,
) -> Result<Option<measure::ElementList>> {
    match (supplied, format) {
        (Some(bytes), Format::Named(name)) => {
            let list = measure::ElementList::parse(bytes, artifact)?;
            if list.profile != *name {
                return Err(Error::invalid(
                    "element_list",
                    format!(
                        "the list describes {}, and the command names the format {name}",
                        list.profile
                    ),
                ));
            }
            Ok(Some(list))
        }
        (Some(_), Format::Known(profile)) => Err(Error::invalid(
            "usage",
            format!(
                "this build reads {} itself; {flag} is for a format it cannot read",
                profile.id()
            ),
        )),
        (None, Format::Named(name)) => Err(Error::new(
            Disposition::Unsupported,
            "format_unreadable",
            format!(
                "this build cannot read {name}; supply {flag} (regen.element-list/1) to measure a candidate for it"
            ),
        )),
        (None, Format::Known(_)) => Ok(None),
    }
}
/// How a side is known: read by this build, or as the caller's list of it.
fn reading<'a>(
    format: &Format,
    id: &'static str,
    list: &'a Option<measure::ElementList>,
    bytes: Option<&'a [u8]>,
) -> Option<Reading<'a>> {
    match (format, list, bytes) {
        (Format::Known(profile), ..) => Some(Reading::Host(*profile)),
        (_, Some(list), Some(bytes)) => Some(Reading::Listed(Supplied {
            id,
            bytes,
            value: list,
        })),
        _ => None,
    }
}
fn measure_one(plan: &Plan<'_>, subject: &Subjected<'_>) -> Result<Outcome> {
    let (limits, cancel) = (plan.limits, plan.cancel);
    let maximum = limits.report_bytes.min(limits.memory_bytes / 8);

    let stopped = |measured: Measured,
                   disposition: Disposition,
                   code: String,
                   text: String,
                   failure: Option<(Error, build::ProviderDiagnostics)>| {
        let failure = failure.unwrap_or_else(|| {
            (
                Error::new(disposition, "measure_candidate", text),
                build::ProviderDiagnostics::default(),
            )
        });
        Outcome {
            sampled: false,
            measured,
            stages: Vec::new(),
            inverse_results: Default::default(),
            steps: Vec::new(),
            #[cfg(feature = "diagram")]
            inverse_check: None,
            failure: Some(failure),
            code: Some(code),
            value_sha256: None,
        }
    };
    let (mut nanos, mut identical) = (Vec::new(), true);
    let mut sampled = false;
    let (stage, mut measured): (Option<Conversion>, Measured) = match subject.candidate {
        // The supplied pair: nothing runs. Each side is read by this build or is the caller's list of it.
        Some(candidate) => {
            let (input_list, output_list) = (
                listed(
                    subject.input_elements,
                    subject.input,
                    &plan.source,
                    "--input-elements",
                )?,
                listed(
                    subject.candidate_elements,
                    candidate,
                    &plan.target,
                    "--candidate-elements",
                )?,
            );
            let claims = subject
                .rule_trace
                .map(measure::RuleTrace::parse)
                .transpose()?;
            let unread = || {
                Error::invalid(
                    "usage",
                    "a side this build cannot read needs its element list",
                )
            };
            let pair = Pair {
                id: subject.id,
                label: subject.label,
                operation: if plan.mode.is_some() {
                    "serialize"
                } else {
                    "transform"
                },
                conversion: plan.mode,
                source: PairSide {
                    layer: "input",
                    artifact: subject.input_id,
                    label: "Input",
                    role: "source",
                    rank: 0,
                    lane: 0,
                    media_type: plan.source.media(),
                    bytes: subject.input,
                    reading: reading(
                        &plan.source,
                        "source-elements",
                        &input_list,
                        subject.input_elements,
                    )
                    .ok_or_else(unread)?,
                },
                target: PairSide {
                    layer: "output",
                    artifact: subject.destination,
                    label: "Output",
                    role: "target",
                    rank: 1,
                    lane: 0,
                    media_type: plan.target.media(),
                    bytes: candidate,
                    reading: reading(
                        &plan.target,
                        "output-elements",
                        &output_list,
                        subject.candidate_elements,
                    )
                    .ok_or_else(unread)?,
                },
                table: plan.rules.as_ref().map(Material::supplied),
                claims: claims
                    .as_ref()
                    .zip(subject.rule_trace)
                    .map(|(value, bytes)| Supplied {
                        id: "rule-trace",
                        bytes,
                        value,
                    }),
                source_model: plan.source_model.as_ref().map(Material::supplied),
                target_model: plan.target_model.as_ref().map(Material::supplied),
            };
            match measure::pair_in(&pair, &plan.bound, limits, cancel) {
                Ok(measured) => (None, measured),
                // A supplied pair one side of which its own format rejects is a counted outcome, not a measurement.
                Err(error)
                    if error.disposition == Disposition::InvalidInput
                        && !MATERIAL.contains(&error.code) =>
                {
                    let text = error.to_string();
                    let measured = measure::pair_refusal_in(
                        &pair,
                        &Refusal {
                            disposition: disposition_name(Disposition::InvalidInput),
                            code: error.code,
                            message: &text,
                            offset: error.offset,
                            evidence: None,
                        },
                        &plan.bound,
                        limits,
                        cancel,
                    )?;
                    return Ok(stopped(
                        measured,
                        Disposition::InvalidInput,
                        error.code.to_owned(),
                        text,
                        None,
                    ));
                }
                Err(error) => return Err(error),
            }
        }
        // The compiled conversion, timed where asked.
        None => {
            let (Some(from), Some(to), Some(mode)) =
                (plan.source.known(), plan.target.known(), plan.mode)
            else {
                return Err(Error::invalid(
                    "usage",
                    "a conversion this build does not run is measured from a supplied candidate",
                ));
            };
            let source = Bound {
                layer: "input",
                artifact: subject.input_id,
                label: "Input",
                role: "source",
                rank: 0,
                lane: 0,
                profile: from,
                media_type: format_cli::media(from),
                bytes: subject.input,
            };
            let refused = Subject {
                id: subject.id,
                label: subject.label,
                conversion: mode,
                operation: "serialize",
                source,
                target: None,
                target_profile: Some(to),
            };
            let stopped_run = |failure: build::EvaluationFailure| -> Result<Outcome> {
                let (code, text, offset) = cause(&failure, maximum);
                let measured = measure::refusal_in(
                    &refused,
                    &Refusal {
                        disposition: disposition_name(failure.error.disposition),
                        code: &code,
                        message: &text,
                        offset,
                        evidence: None,
                    },
                    &plan.bound,
                    limits,
                    cancel,
                )?;
                Ok(stopped(
                    measured,
                    failure.error.disposition,
                    code,
                    text,
                    Some((failure.error, failure.provider_diagnostics)),
                ))
            };
            let mut first: Option<Conversion> = None;
            for _ in 0..plan.repeats.unwrap_or(1) {
                let started = Instant::now();
                regen_formats::source::check_cancel(cancel)?;
                let stage = match plan.producer.transform(
                    plan.args,
                    subject.input,
                    from,
                    to,
                    Some(mode),
                    &plan.bound,
                    limits,
                    Some(subject.native),
                ) {
                    Ok(stage) => stage,
                    Err(failure) => return stopped_run(failure),
                };
                nanos.push(u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX));
                match &first {
                    Some(first) => identical &= first.result() == stage.result(),
                    None => first = Some(stage),
                }
            }
            let stage = first
                .ok_or_else(|| Error::invalid("internal_result", "the conversion did not run"))?;
            let target = Bound {
                layer: "output",
                artifact: subject.destination,
                label: "Output",
                role: "target",
                rank: 1,
                lane: 0,
                profile: to,
                media_type: format_cli::media(to),
                bytes: stage.result(),
            };
            let completed = Subject {
                target: Some(target),
                ..refused
            };
            let measured = if from == Profile::Json && to == Profile::Json && mode == "same-profile"
            {
                measure::normalized_json(
                    &completed,
                    match &stage {
                        Conversion::Direct(rows) => Some(rows),
                        Conversion::Retained(_) => None,
                    },
                    plan.trace.then_some(plan.max_elements),
                    limits,
                    cancel,
                )
            } else {
                stage
                    .measure(&completed, &plan.bound, limits, cancel)
                    .map(|step| (step, false))
            };
            match measured {
                Ok((measured, reduced)) => {
                    sampled = reduced;
                    (Some(stage), measured)
                }
                Err(error) if error.disposition == Disposition::LimitExceeded => {
                    return stopped_run(measurement_failure(error, subject.input, mode, limits));
                }
                Err(error) => return Err(error),
            }
        }
    };
    let output: &[u8] = match (&stage, subject.candidate) {
        (Some(stage), _) => stage.result(),
        (None, Some(candidate)) => candidate,
        (None, None) => unreachable!("a run or a candidate"),
    };
    let record = &mut measured.record;
    let mut stages: Vec<(&'static str, Conversion, String)> = Vec::new();
    let mut inverse_results = [
        ConversionOutcome::NotAttempted,
        ConversionOutcome::NotAttempted,
    ];
    let mut steps = Vec::new();
    #[cfg(feature = "diagram")]
    let mut inverse_check = None;
    if let (Some(from), true) = (plan.source.known(), plan.source == plan.target) {
        let laws = if stage.is_some() && from == Profile::Json && plan.mode == Some("same-profile")
        {
            // The streamed result already is the canonical spelling of the source.
            let exact = subject.input == output;
            let idempotent =
                exact || regen_formats::serialize(from, output, limits, cancel, true)? == output;
            laws::normalization_results(
                exact,
                idempotent,
                idempotent,
                subject.id,
                ["input", "output"],
                &LAW_SOURCES,
            )
        } else {
            laws::normalization_in(
                from,
                subject.input,
                output,
                subject.id,
                ["input", "output"],
                &LAW_SOURCES,
                &plan.bound,
                limits,
                cancel,
            )?
        };
        record.insert_laws(laws);
        record.measured.relation = Some(laws::value_relation(from).to_owned());
    }
    if let (Some(inverse), Some(from), Some(to)) =
        (plan.inverse, plan.source.known(), plan.target.known())
    {
        // The declared inverse on the actual output, then the forward conversion on what came back.
        let step = subject.id;
        let restored_path = format!("inverse/{}", format_cli::destination(from));
        let mut found = Vec::new();
        match plan.producer.transform(
            plan.args,
            output,
            to,
            from,
            Some(inverse.id),
            &plan.bound,
            limits,
            None,
        ) {
            Ok(back) => {
                inverse_results[0] = ConversionOutcome::Completed;
                let (restored, grade) = laws::source_restored_in(
                    &laws::Trip {
                        profile: from,
                        name: "input",
                        source: subject.input,
                        back: back.result(),
                        original: None,
                    },
                    step,
                    &["input", "rebuilt"],
                    &LAW_SOURCES,
                    &plan.bound,
                    limits,
                    cancel,
                )?;
                found.push(restored);
                if stage.is_some() {
                    found.push(
                        match plan.producer.transform(
                            plan.args,
                            back.result(),
                            from,
                            to,
                            plan.mode,
                            &plan.bound,
                            limits,
                            None,
                        ) {
                            Ok(again) => {
                                inverse_results[1] = ConversionOutcome::Completed;
                                let restored = laws::target_restored(
                                    output,
                                    again.result(),
                                    step,
                                    &["output"],
                                    &LAW_SOURCES,
                                );
                                stages.push((
                                    "layer/1/forward",
                                    again,
                                    format_cli::destination(to).to_owned(),
                                ));
                                restored
                            }
                            Err(failure) => {
                                let code = cause(&failure, maximum).0;
                                let metric = Metric::verdict("roundtrip.target_restored", "fail")
                                    .by("comparator")
                                    .from(&LAW_SOURCES)
                                    .step(step)
                                    .layers(&["output"])
                                    .reason(&format!(
                                        "the conversion refused its own reconstruction: {code}"
                                    ));
                                inverse_results[1] = ConversionOutcome::Refused(code);
                                metric
                            }
                        },
                    );
                }
                found.push(laws::grade(grade, step, &LAW_SOURCES));
                if plan.trace {
                    let target = Bound {
                        layer: "output",
                        artifact: subject.destination,
                        label: "Output",
                        role: "intermediate",
                        rank: 1,
                        lane: 0,
                        profile: to,
                        media_type: format_cli::media(to),
                        bytes: output,
                    };
                    let rebuilt = Bound {
                        layer: "rebuilt",
                        artifact: &restored_path,
                        label: "Reconstruction",
                        role: "target",
                        rank: 2,
                        lane: 0,
                        profile: from,
                        media_type: format_cli::media(from),
                        bytes: back.result(),
                    };
                    let reverse = back.measure(
                        &Subject {
                            id: "inverse",
                            label: "Reconstruct",
                            conversion: inverse.id,
                            operation: "serialize",
                            source: target,
                            target: Some(rebuilt),
                            target_profile: None,
                        },
                        &plan.bound,
                        limits,
                        cancel,
                    )?;
                    if let Some(layer) = reverse.target {
                        #[cfg(feature = "diagram")]
                        if plan.args.values.contains_key("--explore") {
                            let mut check = value_check(&reverse.record, headline(&reverse.record));
                            // Reconstruct is reversed by applying the forward conversion again.
                            // A supplied pair has no such run; forward coverage cannot establish it.
                            if let Some(metric) =
                                found.iter().find(|m| m.id == "roundtrip.target_restored")
                            {
                                if metric.state.as_deref() == Some("pass") {
                                    check.reversible =
                                        Some(regen_render::explorer::Reversible::Bytes);
                                } else {
                                    check.summary.push(' ');
                                    check.summary.push_str(metric.reason.as_deref().unwrap_or(
                                        "Converting the reconstruction again produced different bytes.",
                                    ));
                                }
                            } else {
                                check
                                    .summary
                                    .push_str(" No forward run was made for the supplied output.");
                            }
                            inverse_check = Some(check);
                        }
                        steps.push((reverse.step, layer));
                    }
                }
                stages.push(("inverse", back, format_cli::destination(from).to_owned()));
            }
            Err(failure) => {
                let code = cause(&failure, maximum).0;
                found.extend([
                    Metric::verdict("roundtrip.source_restored", "fail")
                        .by("comparator")
                        .from(&LAW_SOURCES)
                        .step(step)
                        .layers(&["input"])
                        .reason(&format!(
                            "the declared inverse {} refused the output: {code}",
                            inverse.id
                        )),
                    laws::grade("none", step, &LAW_SOURCES),
                ]);
                inverse_results[0] = ConversionOutcome::Refused(code);
            }
        }
        if from != to {
            found.push(laws::canonical_output_in(
                to,
                output,
                step,
                &["output"],
                &LAW_SOURCES,
                &plan.bound,
                limits,
                cancel,
            )?);
        }
        record.insert_laws(found);
        record.measured.relation = Some(laws::value_relation(from).to_owned());
    }
    if let Some(back) = subject.inverse_candidate {
        // The candidate's own reconstruction of the input from its output. The host ran nothing: it compares what it was given.
        let (step, seen) = (subject.id, ["source_bytes"]);
        let mut found = Vec::new();
        match plan.source.known() {
            Some(from) => match laws::source_restored_in(
                &laws::Trip {
                    profile: from,
                    name: "input",
                    source: subject.input,
                    back,
                    original: None,
                },
                step,
                &["input"],
                &seen,
                &plan.bound,
                limits,
                cancel,
            ) {
                Ok((restored, grade)) => found.extend([
                    restored.reason(RECONSTRUCTION),
                    laws::grade(grade, step, &seen),
                ]),
                Err(error) if error.disposition == Disposition::InvalidInput => found.extend([
                    Metric::verdict("roundtrip.source_restored", "fail")
                        .by("comparator")
                        .from(&seen)
                        .step(step)
                        .layers(&["input"])
                        .reason(&format!(
                            "{} rejects the supplied reconstruction: {}",
                            from.id(),
                            error.code
                        )),
                    laws::grade("none", step, &seen),
                ]),
                Err(error) => return Err(error),
            },
            // A format this build cannot read is restored where the bytes are; where they differ no value relation can be evaluated.
            None => {
                let same = subject.input == back;
                let restored = Metric::verdict(
                    "roundtrip.source_restored",
                    if same { "pass" } else { "unknown" },
                )
                .relation("bytes")
                .by("comparator")
                .from(&seen)
                .step(step)
                .layers(&["input"])
                .parts([Part::state("input: bytes", measure::record::verdict(same))]);
                found.push(restored.reason(&if same { RECONSTRUCTION.to_owned() } else { format!("The supplied reconstruction differs in bytes, and this build cannot read {} to compare values.", plan.source.id()) }));
                if same {
                    found.push(laws::grade("bytes", step, &seen));
                }
            }
        }
        if let Some(to) = plan
            .target
            .known()
            .filter(|to| Some(*to) != plan.source.known())
        {
            found.push(laws::canonical_output_in(
                to,
                output,
                step,
                &["output"],
                &["output_bytes"],
                &plan.bound,
                limits,
                cancel,
            )?);
        }
        record.insert_laws(found);
        record.inputs.push(Artifact {
            id: "reconstruction".to_owned(),
            label: Some("Reconstruction (supplied)".to_owned()),
            role: "side_input".to_owned(),
            profile: Some(plan.source.id().to_owned()),
            media_type: plan.source.media().to_owned(),
            bytes: back.len() as u64,
            sha256: sha256(back),
        });
        if let Some(from) = plan.source.known() {
            record.measured.relation = Some(laws::value_relation(from).to_owned());
        }
    }
    if nanos.len() > 1 {
        let mut repeat = Metric::verdict("determinism.repeat", measure::record::verdict(identical))
            .relation("bytes")
            .from(&["output_bytes"])
            .step(subject.id);
        (repeat.value, repeat.unit) = (
            Some(nanos.len() as u64),
            Some("runs on identical bytes".to_owned()),
        );
        record.insert_laws(vec![repeat]);
    }
    if plan.repeats.is_some() {
        record.timing = Timing::of("evaluation", nanos);
    }
    if let Some((id, bytes, origin)) = subject.reference {
        match plan.target.known() {
            Some(to) => {
                let target = Bound {
                    layer: "output",
                    artifact: subject.destination,
                    label: "Output",
                    role: "target",
                    rank: 1,
                    lane: 0,
                    profile: to,
                    media_type: format_cli::media(to),
                    bytes: output,
                };
                let reference = Bound {
                    layer: "reference",
                    artifact: id,
                    label: "Reference",
                    role: "target",
                    rank: 1,
                    lane: 1,
                    profile: to,
                    media_type: format_cli::media(to),
                    bytes,
                };
                measure::agreement_in(
                    record,
                    &target,
                    &reference,
                    origin,
                    &plan.bound,
                    limits,
                    cancel,
                )?;
            }
            None => measure::agree::agreement_in_bytes(
                record,
                output,
                id,
                bytes,
                plan.target.media(),
                plan.target.id(),
                origin,
            ),
        }
    }
    let value_sha256 = if plan.args.values.contains_key("--cases") {
        if stage.is_some()
            && plan.source.known() == Some(Profile::Json)
            && plan.mode == Some("same-profile")
        {
            // Value identity omits only the writer's terminal newline.
            Some(sha256(output.strip_suffix(b"\n").unwrap_or(output)))
        } else {
            plan.source
                .known()
                .and_then(|profile| laws::value_sha256(profile, subject.input, limits, cancel))
        }
    } else {
        None
    };
    if plan.producer.complete.is_none() && !plan.producer.summary {
        stages.clear();
    } else if let Some(stage) = stage {
        stages.insert(0, ("forward", stage, subject.native.to_owned()));
    }
    Ok(Outcome {
        sampled,
        measured,
        stages,
        inverse_results,
        steps,
        #[cfg(feature = "diagram")]
        inverse_check,
        failure: None,
        code: None,
        value_sha256,
    })
}
/// The result line: comparable parts as counts, never one number.
fn headline(record: &Record) -> String {
    let share = |id: &str, word: &str| {
        record
            .metric(id)
            .and_then(|metric| Some(format!("{} of {} {word}", metric.value?, metric.of?)))
    };
    let mut parts = Vec::new();
    let carried: Vec<String> = [
        ("coverage.scalars", "values"),
        ("coverage.names", "names"),
        ("coverage.containers", "containers"),
    ]
    .iter()
    .filter_map(|(id, word)| share(id, word))
    .collect();
    if !carried.is_empty() {
        parts.push(format!("{} carried", carried.join(", ")));
    }
    let same: Vec<String> = [
        ("fidelity.value", "same value"),
        ("fidelity.type", "same class"),
        ("fidelity.structure", "same place"),
        ("fidelity.order", "in order"),
        ("fidelity.lexeme", "same spelling"),
    ]
    .iter()
    .filter_map(|(id, word)| share(id, word))
    .collect();
    if !same.is_empty() {
        parts.push(same.join(", "));
    }
    if let Some(lost) = record.metric("loss.units").and_then(|metric| metric.value) {
        parts.push(format!("{lost} units not carried"));
    }
    if let Some(grade) = record
        .metric("roundtrip.grade")
        .and_then(|metric| metric.grade.as_deref())
    {
        parts.push(format!("restored: {grade}"));
    }
    match record.metric("exercise.rules") {
        Some(metric) if metric.state.as_deref() == Some("unsupported") => parts.push(
            if record.rules.is_empty() {
                "rule metrics unsupported: no rule table"
            } else {
                "rule exercise unsupported: no rule trace"
            }
            .to_owned(),
        ),
        Some(metric) => parts.extend(
            metric
                .value
                .zip(metric.of)
                .map(|(value, of)| format!("{value} of {of} rules exercised")),
        ),
        None => {}
    }
    // A number that rests on the caller's own list is said to.
    if let Some(list) = record
        .evidence
        .iter()
        .find(|entry| entry.role == "source_elements" || entry.role == "output_elements")
    {
        parts.push(format!(
            "elements as listed by {}, not read by this build",
            list.supplied_by.as_deref().unwrap_or("the caller")
        ));
    }
    format!("{}: {}.", record.label, parts.join("; "))
}
// Check each direction against its own measured population, before reducing the trace.
#[cfg(feature = "diagram")]
fn value_check(record: &Record, summary: String) -> regen_render::explorer::Check {
    use regen_render::explorer::{Check, Outcome, Reversible};
    let complete = |id: &str| {
        record
            .metric(id)
            .and_then(|metric| metric.value.zip(metric.of))
            .is_some_and(|(value, of)| value == of)
    };
    let held = complete("coverage.scalars") && complete("fidelity.value");
    let listed = record
        .evidence
        .iter()
        .any(|entry| entry.role == "source_elements" || entry.role == "output_elements");
    Check {
        view: record.id.clone(),
        outcome: if held { Outcome::Held } else { Outcome::Failed },
        title: if listed {
            "Values carried, as listed"
        } else {
            "Values carried"
        }
        .to_owned(),
        summary,
        reversible: record
            .metric("roundtrip.grade")
            .and_then(|metric| metric.grade.as_deref())
            .map(|grade| match grade {
                "bytes" => Reversible::Bytes,
                "values" => Reversible::Values,
                _ => Reversible::None,
            }),
    }
}
/// A self-contained page with the coverage explorer over the supplied records: the explorer's own scene,
/// static tables, style and script, nothing fetched. With a trace every listed element can be followed;
/// with metrics alone it shows one ribbon per rule and the metric tables. The page computes nothing.
#[cfg(feature = "diagram")]
fn explore_page(
    title: &str,
    summary: &str,
    trace: Option<&[u8]>,
    metrics: &[u8],
    checks: &[regen_render::explorer::Check],
) -> Result<Vec<u8>> {
    use regen_render::{diagram, explorer, showcase};
    let scene = explorer::from_records(trace, Some(metrics), checks)?.ok_or_else(|| {
        Error::invalid("explore", "the records hold nothing the explorer can draw")
    })?;
    if explorer::COMPONENT_JS.contains("</script") {
        return Err(Error::invalid(
            "explore",
            "the explorer script cannot be inlined",
        ));
    }
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let mut page = String::from(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; font-src data:; img-src data:; base-uri 'none'; form-action 'none'\"><title>",
    );
    page.push_str(&format!(
        "{}: ReGen chain explorer</title><style>",
        escape(title)
    ));
    for style in [
        diagram::COMPONENT_CSS,
        showcase::COMPONENT_CSS,
        explorer::COMPONENT_CSS,
    ] {
        page.push_str(style);
    }
    page.push_str(&format!("main{{max-width:72rem;margin:0 auto;padding:1.5rem 1rem}}</style></head><body class=\"rgd-document\"><main><section class=\"regen-showcase\" data-regen-showcase id=\"explore\" aria-label=\"{}\"><header><h2>{}</h2><p>{}</p></header><div class=\"rgs-viewport rgs-standalone\"></div><p class=\"rgs-switch\">{}</p>",
        escape(title), escape(title), escape(summary), explorer::ENTRY));
    page.push_str(&scene.embedded()?);
    page.push_str(&scene.tables());
    // The page opens on the explorer; the tables below it are the same records without script.
    page.push_str("</section></main><script>if(!location.hash)history.replaceState(null,'','#explore~explore');</script><script>");
    page.push_str(explorer::COMPONENT_JS);
    page.push_str("</script></body></html>\n");
    Ok(page.into_bytes())
}
/// What a measuring command delivers: its products in installation order, its result and message, and the
/// companion of its level, built before anything is installed or returned.
struct Delivery<'a> {
    request: String,
    files: Vec<(String, &'static str, Vec<u8>)>,
    report: Value,
    message: String,
    level: &'a regen_core::evidence::Level,
    companion: Option<Kept>,
    /// The root the command was given, for the recovery command of an installation that did not complete.
    root_path: &'a str,
}
/// Install the products and the companion as one generation, or give them back to a server; the result names
/// the level, and the companion only once installation succeeds.
fn install(
    root: &Reader<'_>,
    output: &str,
    delivery: Delivery<'_>,
    limits: &Limits,
    view: Option<(&views::View, &mut Vec<u8>)>,
) -> Result<(Value, u8)> {
    let Delivery {
        request,
        files,
        mut report,
        message,
        level,
        companion,
        root_path,
    } = delivery;
    // A view the products cannot answer is refused before anything is staged or installed.
    if let Some((view, bytes)) = view {
        *bytes = served::measure_view(&files, view, limits)?;
    }
    // A server takes the files back: nothing is staged or installed.
    let root = match root {
        Reader::Root(root) => root,
        Reader::Served(served) => {
            served.keep(&files);
            kept_cli::put(&mut report, "evidence", kept_cli::stated(level, None));
            if let Some(kept) = companion {
                served.companion(kept);
            }
            return Ok((report, 0));
        }
    };
    let staged: Vec<project_cli::File<'_>> = files
        .iter()
        .map(|(path, media, bytes)| project_cli::File {
            path: path.clone(),
            media,
            bytes,
        })
        .collect();
    let (generation, destinations) = project_cli::stage(&staged, &request, limits)?;
    report["request_id"] = json!(request);
    report["files"] = json!(files.iter().map(|(path, _, _)| path).collect::<Vec<_>>());
    report["inventory"] = parse_json(&generation.inventory_json()?)?;
    report["capture_limitations"] = json!(build::host::CAPTURE_LIMITATION);
    report["qualification"] = json!("not_claimed");
    let initial = installation(kept_cli::install(
        root,
        &generation,
        &destinations,
        output,
        limits,
        companion.as_ref(),
    ));
    let code = report_installation(&mut report, root, output, initial, limits, true);
    if code != 0 {
        return Ok((
            format_cli::failed_installation(&report, root_path, output),
            code,
        ));
    }
    let path = companion
        .as_ref()
        .map(|kept| format!("{output}/{}", kept.name));
    let named = path.as_deref().zip(companion.as_ref());
    kept_cli::put(&mut report, "evidence", kept_cli::stated(level, named));
    kept_cli::put(&mut report, "run", kept_cli::run_metadata(level));
    kept_cli::put(
        &mut report,
        "message",
        json!(format!("{message}{}", kept_cli::sentence(level, named))),
    );
    Ok((report, code))
}
/// The bindings and options of what a measurement was given: each file-valued option once, under the role and
/// key its binding has in the record.
const SUPPLIED: [(&str, &str, &str); 11] = [
    ("--candidate", "source", "candidate"),
    ("--reference", "source", "reference"),
    ("--input-elements", "source", "source_elements"),
    ("--candidate-elements", "source", "candidate_elements"),
    ("--rule-trace", "source", "rule_trace"),
    ("--inverse-candidate", "source", "inverse_candidate"),
    ("--rules", "policy", "rules"),
    ("--source-model", "configuration", "source_model"),
    ("--target-model", "configuration", "target_model"),
    ("--needs-config", "configuration", "needs_config"),
    ("--mapping", "configuration", "mapping"),
];
/// The operation a measurement records: a set first, then a timed run, then an explored one, then a plain one;
/// a trace where the call is one.
fn operation(args: &Args, served: Option<&dyn Served>) -> &'static str {
    let has = |flag: &str| args.values.contains_key(flag);
    if served.is_some_and(|served| served.traced()) {
        "regen.trace"
    } else if has("--cases") {
        "regen.measure-set"
    } else if has("--time") {
        "regen.measure-time"
    } else if has("--explore") {
        "regen.explore"
    } else {
        "regen.measure"
    }
}
pub(super) fn measure_command(
    args: &Args,
    limits: &Limits,
    served: Option<&dyn Served>,
    view: Option<(&views::View, &mut Vec<u8>)>,
) -> Result<(Value, u8)> {
    if served.is_none()
        && let Some(refused) = kept_cli::refuse_removed(args)
    {
        return refused;
    }
    args.allowed(
        &[
            "--root",
            "--from",
            "--to",
            "--input",
            "--output",
            "--candidate",
            "--inverse",
            "--reference",
            "--reference-origin",
            "--cases",
            "--expect-population",
            "--trace",
            "--max-elements",
            "--explore",
            "--time",
            "--destination",
            "--input-elements",
            "--candidate-elements",
            "--rules",
            "--rule-trace",
            "--source-model",
            "--target-model",
            "--inverse-candidate",
            "--conversion",
            "--needs-config",
            "--mapping",
            "--loss",
            "--capacity",
            "--evidence",
        ],
        false,
    )?;
    let level = match served {
        Some(served) => served.level(args.values.get("--evidence").map(String::as_str))?,
        None => format_cli::evidence_level(args)?,
    };
    format_cli::preflight::temporary(&level, format_cli::command_formats(args))?;
    let physical = served.is_none().then(|| args.root_path());
    args.protect_inputs(args.get("--output")?, physical)?;
    let has = |flag: &str| args.values.contains_key(flag);
    let cases = has("--cases");
    // A format this build cannot read is measured from a supplied candidate with its element list; a case manifest names both itself.
    let paired = cases || has("--candidate");
    let (source, target) = (
        Format::of(args.get("--from")?, paired)?,
        Format::of(args.get("--to")?, paired)?,
    );
    // `--conversion MODE` names the conversion where the two formats do not select one, as on `convert`.
    let mode = match (
        args.values.get("--conversion"),
        source.known(),
        target.known(),
    ) {
        (Some(named), Some(from), Some(to)) => Some(format_cli::named_conversion(named, from, to)?),
        (Some(_), ..) => {
            return Err(Error::invalid(
                "usage",
                "--conversion names a conversion of this build between two formats it reads",
            ));
        }
        (None, Some(from), Some(to)) if paired => format_cli::conversion_mode(from, to).ok(),
        (None, Some(from), Some(to)) => Some(format_cli::conversion_mode(from, to)?),
        _ => None,
    };
    #[cfg(not(feature = "diagram"))]
    if has("--explore") {
        return Err(Error::new(
            Disposition::Unsupported,
            "explore_unavailable",
            "this build has no chain explorer; install --trace and the metrics record, which hold everything the page shows",
        ));
    }
    if cases
        && [
            "--input",
            "--candidate",
            "--reference",
            "--destination",
            "--trace",
            "--input-elements",
            "--candidate-elements",
            "--rule-trace",
            "--inverse-candidate",
        ]
        .iter()
        .any(|flag| has(flag))
    {
        return Err(Error::invalid(
            "usage",
            "--cases names inputs, candidates, references, element lists and rule traces itself; measure one case alone to trace it",
        ));
    }
    if !cases && has("--expect-population") {
        return Err(Error::invalid(
            "usage",
            "--expect-population applies to --cases",
        ));
    }
    if has("--max-elements") && !has("--trace") {
        return Err(Error::invalid("usage", "--max-elements applies to --trace"));
    }
    if has("--reference-origin") && !has("--reference") && !cases {
        return Err(Error::invalid(
            "usage",
            "--reference-origin applies to --reference",
        ));
    }
    if !paired
        && let Some(flag) = [
            "--input-elements",
            "--candidate-elements",
            "--rules",
            "--rule-trace",
            "--source-model",
            "--target-model",
            "--inverse-candidate",
        ]
        .iter()
        .find(|flag| has(flag))
    {
        return Err(Error::invalid(
            "usage",
            format!(
                "{flag} belongs to a supplied --candidate: the compiled conversion is measured from its own records"
            ),
        ));
    }
    if has("--rule-trace") && !has("--rules") {
        return Err(Error::invalid(
            "usage",
            "--rule-trace names rules of the table --rules supplies",
        ));
    }
    if has("--inverse") && has("--inverse-candidate") {
        return Err(Error::invalid(
            "usage",
            "--inverse runs the declared inverse and --inverse-candidate supplies a reconstruction; use one",
        ));
    }
    let number = |flag: &str, minimum: u64, maximum: u64| {
        args.values
            .get(flag)
            .map(|text| {
                text.parse::<u64>()
                    .ok()
                    .filter(|number| (minimum..=maximum).contains(number))
                    .ok_or_else(|| {
                        Error::invalid(
                            "usage",
                            format!("{flag} requires a whole number from {minimum} to {maximum}"),
                        )
                    })
            })
            .transpose()
    };
    let (repeats, max_elements) = (
        number("--time", 1, 1000)?,
        number("--max-elements", 16, trace::MAX_LISTED_ELEMENTS as u64)?
            .map_or(trace::DEFAULT_MAX_ELEMENTS, |number| number as usize),
    );
    if repeats.is_some() && has("--candidate") {
        return Err(Error::invalid(
            "usage",
            "--time measures the compiled conversion; a supplied --candidate is not run",
        ));
    }
    let inverse = if has("--inverse") {
        let declared =
            mode.zip(source.known())
                .zip(target.known())
                .and_then(|((mode, from), to)| {
                    rules::adapter(mode, from, to)
                        .and_then(|table| table.round_trip)
                        .and_then(|trip| rules::adapter(trip.inverse, to, from))
                });
        Some(declared.ok_or_else(|| Error::new(Disposition::Unsupported, "inverse_undeclared", match mode {
            Some(mode) => format!("no inverse is declared for the conversion {mode}; its round-trip laws are unsupported"),
            None => "this build declares no inverse between these formats; supply the candidate's own reconstruction with --inverse-candidate".to_owned(),
        }))?)
    } else {
        None
    };
    let output = args.get("--output")?;
    let root_path = args.values.get("--root").map_or(".", String::as_str);
    let root = Reader::open(args, served)?;
    let capture = |path: &str| {
        root.capture(
            path,
            limits
                .stream_bytes
                .min(limits.input_resource_bytes)
                .min(limits.memory_bytes / 16),
        )
    };
    let capture_for = |profile: Option<Profile>, path: &str| {
        #[cfg(not(feature = "reqif"))]
        let _ = profile;
        #[cfg(feature = "reqif")]
        if let Reader::Root(root) = &root
            && profile == Some(Profile::Reqif)
            && format_cli::packed_path(path)
        {
            return format_cli::packed::capture(root, path, None, limits, &NeverCancel);
        }
        capture(path)
    };
    // The candidate's own table and models, as data. A table whose rules conflict measures nothing.
    let small = |flag: &str| {
        args.values
            .get(flag)
            .map(|path| root.capture(path, limits.control_bytes.min(limits.input_resource_bytes)))
            .transpose()
    };
    let rules = small("--rules")?
        .map(|bytes| {
            Ok::<_, Error>(Material {
                id: "rule-table",
                value: rules::Table::parse(&bytes)?,
                bytes,
            })
        })
        .transpose()?;
    if let Some(table) = &rules {
        table.value.check()?;
    }
    let supplied_model = |flag: &str, id: &'static str| {
        small(flag)?
            .map(|bytes| {
                Ok::<_, Error>(Material {
                    id,
                    value: model::Model::parse(&bytes)?,
                    bytes,
                })
            })
            .transpose()
    };
    let (source_model, target_model) = (
        supplied_model("--source-model", "source-model")?,
        supplied_model("--target-model", "target-model")?,
    );
    let own;
    let cancel: &dyn regen_core::Cancellation = served.map_or(
        &NeverCancel as &dyn regen_core::Cancellation,
        Served::cancel,
    );
    let complete = if matches!(
        level.recording,
        Some(regen_core::evidence::Recording::Complete(_))
    ) {
        Some(match served {
            Some(served) => served.producer()?,
            None => {
                own = MeasureProducer::new(limits)?;
                &own
            }
        })
    } else {
        None
    };
    let producer = Producer {
        complete,
        summary: level.name == "summary" && !has("--cases"),
        trace: has("--trace"),
        cancel,
    };
    let resources = format_cli::BoundResources::capture(args, limits, |path, maximum| {
        root.capture(path, maximum)
    })?;
    let context = resources.context([source.known(), target.known()]);
    let plan = Plan {
        bound: context,
        args,
        limits,
        producer,
        cancel,
        source: source.clone(),
        target: target.clone(),
        mode,
        inverse,
        repeats,
        trace: has("--trace"),
        max_elements,

        rules,
        source_model,
        target_model,
    };
    let operation = operation(args, served);
    // What every record of the run binds beside its inputs: the supplied rules, models and resources.
    let mut recorded = Recorded {
        operation,
        parameters: regen_core::evidence::Parameters {
            conversion: mode.map(str::to_owned),
            source_format: Some(source.id().to_owned()),
            target_format: Some(target.id().to_owned()),
            ..Default::default()
        },
        ..Recorded::default()
    };
    let supplied_resources = resources.supplied();
    let shared = [
        ("--rules", plan.rules.as_ref().map(|table| &table.bytes[..])),
        (
            "--source-model",
            plan.source_model.as_ref().map(|model| &model.bytes[..]),
        ),
        (
            "--target-model",
            plan.target_model.as_ref().map(|model| &model.bytes[..]),
        ),
        (
            "--needs-config",
            supplied_resources.first().copied().flatten(),
        ),
        ("--mapping", supplied_resources.get(1).copied().flatten()),
        ("--loss", supplied_resources.get(2).copied().flatten()),
    ];
    for (flag, bytes) in shared {
        if let Some(bytes) = bytes {
            let (role, name) = SUPPLIED
                .iter()
                .find(|(known, ..)| *known == flag)
                .map_or(("policy", "loss"), |(_, role, name)| (*role, *name));
            let name: &'static str = name;
            recorded.input(role, name, bytes);
            recorded.file(name, role, name);
        }
    }
    if has("--inverse") {
        recorded.options.push(("inverse", json!(true)));
    }
    if let Some(repeats) = repeats {
        recorded.options.push(("time", json!(repeats)));
    }
    if has("--explore") {
        recorded.options.push(("explore", json!(true)));
    }
    // What the pair is measured against, in the words of a message: a conversion of this build, the candidate's table, or neither.
    let against = plan
        .rules
        .as_ref()
        .map(|table| table.value.id.clone())
        .or(mode.map(str::to_owned));
    let named = against
        .clone()
        .unwrap_or_else(|| format!("a supplied pair, {} to {}", source.id(), target.id()));
    if cases {
        let manifest_path = args.get("--cases")?;
        let manifest_bytes = capture(manifest_path)?;
        let manifest = Cases::parse(&manifest_bytes)?;
        if let Some(case) = manifest
            .cases
            .iter()
            .find(|case| case.candidate.is_none())
            .filter(|_| mode.is_none())
        {
            return Err(Error::invalid(
                "measure_cases",
                format!(
                    "case {} names no candidate, and this build runs no conversion from {} to {}",
                    case.id,
                    source.id(),
                    target.id()
                ),
            ));
        }
        let stated = args
            .values
            .get("--reference-origin")
            .or(manifest.reference_origin.as_ref())
            .map(String::as_str);
        let origin = Origin::parse(stated)?;
        simple::protect_sources(
            physical,
            output,
            std::iter::once(manifest_path).chain(manifest.cases.iter().flat_map(|case| {
                std::iter::once(case.input.as_str()).chain(
                    case.supplied()
                        .into_iter()
                        .filter_map(|path| path.as_deref()),
                )
            })),
        )?;
        // Freeze the population before anything runs: every input and reference by digest, and the element list a source is supplied as.
        let mut loaded = Vec::new();
        for case in &manifest.cases {
            let read = |profile, path: &Option<String>| {
                path.as_deref()
                    .map(|path| capture_for(profile, path))
                    .transpose()
            };
            loaded.push((
                capture_for(source.known(), &case.input).ok(),
                [
                    read(target.known(), &case.candidate)?,
                    read(target.known(), &case.reference)?,
                    read(None, &case.input_elements)?,
                    read(None, &case.candidate_elements)?,
                    read(None, &case.rule_trace)?,
                    read(source.known(), &case.inverse_candidate)?,
                ],
            ));
        }
        // An unread case is frozen as missing, whatever else it names.
        let digests: Vec<[Option<String>; 3]> = loaded
            .iter()
            .map(|(input, [_, reference, elements, ..])| match input {
                Some(input) => [
                    Some(sha256(input)),
                    reference.as_deref().map(sha256),
                    elements.as_deref().map(sha256),
                ],
                None => [None, None, None],
            })
            .collect();
        let population = measure::manifest_sha256(manifest.cases.iter().zip(&digests).map(
            |(case, [input, reference, elements])| {
                (
                    case.id.as_str(),
                    input.as_deref(),
                    reference.as_deref(),
                    elements.as_deref(),
                )
            },
        ));
        if let Some(expected) = args.values.get("--expect-population")
            && *expected != population
        {
            return Err(Error::invalid(
                "population_changed",
                format!(
                    "the case manifest and its inputs have the population digest {population}, not the expected {expected}; nothing was measured"
                ),
            ));
        }
        let (mut members, mut missing, mut outcomes) = (Vec::new(), Vec::new(), Vec::new());
        for (
            position,
            (
                case,
                (
                    input,
                    [
                        candidate,
                        reference,
                        input_elements,
                        candidate_elements,
                        rule_trace,
                        inverse_candidate,
                    ],
                ),
            ),
        ) in manifest.cases.iter().zip(&loaded).enumerate()
        {
            let label = case
                .label
                .clone()
                .unwrap_or_else(|| case.id.chars().take(14).collect());
            let Some(input) = input else {
                missing.push(measure::MissingCase {
                    id: case.id.clone(),
                    label,
                    position,
                    expected: case.expect.is_some(),
                });
                continue;
            };
            let destination = format!("members/{}/{}", case.id, target.destination());
            let native = target.destination();
            let outcome = measure_one(
                &plan,
                &Subjected {
                    id: &case.id,
                    label: &label,
                    input_id: &case.input,
                    input,
                    candidate: candidate.as_deref(),
                    reference: reference
                        .as_deref()
                        .zip(case.reference.as_deref())
                        .map(|(bytes, path)| (path, bytes, &origin)),
                    destination: &destination,
                    native: &native,
                    input_elements: input_elements.as_deref(),
                    candidate_elements: candidate_elements.as_deref(),
                    rule_trace: rule_trace.as_deref(),
                    inverse_candidate: inverse_candidate.as_deref(),
                },
            )?;
            outcomes.push((case, outcome));
        }
        // A reference that equals the output is only flagged where that holds for every case and no origin was stated.
        let referenced: Vec<&Record> = outcomes
            .iter()
            .map(|(_, outcome)| &outcome.measured.record)
            .filter(|record| record.reference.is_some())
            .collect();
        let copied = !referenced.is_empty()
            && referenced.iter().all(|record| {
                record
                    .caveats
                    .iter()
                    .any(|caveat| caveat == "reference_origin_not_stated")
            });
        let with_reference = referenced.len() as u64;
        // The set says what its members say: correlated only where every referenced member is.
        let correlated = !referenced.is_empty()
            && referenced.iter().all(|record| {
                record
                    .reference
                    .as_ref()
                    .is_some_and(|reference| reference.independence == measure::agree::CORRELATED)
            });
        let mut kept_records = Vec::new();
        let mut converted = Vec::new();
        for (case, mut outcome) in outcomes {
            if !copied {
                outcome
                    .measured
                    .record
                    .caveats
                    .retain(|caveat| caveat != "reference_origin_not_stated");
            }
            let expectation = case.expect.as_ref().map(|expect| measure::Expectation {
                completed: expect.outcome == "completed",
                code: expect.code.clone(),
            });
            kept_records.push(outcome.measured.record.clone());
            converted.push((case, outcome.stages, outcome.inverse_results));
            members.push(
                outcome
                    .measured
                    .member(
                        expectation,
                        case.hold.is_some(),
                        outcome.code,
                        outcome.value_sha256,
                    )
                    .0,
            );
        }
        // The models a table is read against: this build's own, and the caller's for a format it declares none for.
        let mut models = measure::models();
        let pair = [plan.source.known(), plan.target.known()];
        if pair.contains(&Some(Profile::Html)) || pair.contains(&Some(Profile::Rst)) {
            for (side, peer) in [(pair[0], pair[1]), (pair[1], pair[0])] {
                if let Some(model) = side.and_then(|profile| model::declared_beside(profile, peer))
                    && !models.iter().any(|known| known.profile == model.profile)
                {
                    models.push(model);
                }
            }
        }
        models.extend(
            [&plan.source_model, &plan.target_model]
                .into_iter()
                .flatten()
                .map(|model| model.value.clone())
                .filter(|model| {
                    !measure::models()
                        .iter()
                        .any(|known| known.profile == model.profile)
                }),
        );
        let predicates_held = members.iter().zip(&converted).all(|(member, (case, ..))| {
            (case.hold.is_none() || member.held)
                && member
                    .expectation
                    .as_ref()
                    .is_none_or(|expect| expect.matches(member))
        });
        let set = measure::set(measure::SetInput {
            title: manifest.title.clone(),
            members,
            missing,
            models,
            adapters: Vec::new(),
            chain: None,
            reference: (with_reference > 0).then(|| {
                let mut reference = origin.reference(with_reference);
                if correlated {
                    reference.independence = measure::agree::CORRELATED.to_owned();
                }
                reference
            }),
            caveats: Vec::new(),
        })?;
        let bytes = product::set(&set, &kept_records)?;
        let request = format!(
            "measure-{}",
            sha256(
                format!(
                    "regen.measure-cases/2\n{}\n{population}\n{}",
                    against.as_deref().unwrap_or("supplied-pair"),
                    sha256(&bytes)
                )
                .as_bytes()
            )
        );
        let population = &set.population;
        let expectations_held =
            predicates_held && population.missing == 0 && population.failed == 0;
        let message = format!(
            "Measured {} cases with {named}: {} completed, {} refused, {} invalid, {} failed, {} held, {} missing. Installed {output}/regen-metrics-set.json and one record per measured case.",
            population.cases,
            population.completed,
            population.refused,
            population.invalid,
            population.failed,
            population.held,
            population.missing
        );
        let mut files = vec![(
            "regen-metrics-set.json".to_owned(),
            "application/json",
            bytes.clone(),
        )];
        let mut member_bytes = Vec::new();
        for record in &kept_records {
            member_bytes.push(product::metrics(record)?);
        }
        for (record, member) in kept_records.iter().zip(&member_bytes) {
            files.push((
                format!("members/{}.metrics.json", record.id),
                "application/json",
                member.clone(),
            ));
        }
        if let Some(timing) = product::timing(&kept_records, set.timing.as_ref())? {
            files.push(("regen-timing.json".to_owned(), "application/json", timing));
        }
        #[cfg(feature = "diagram")]
        if has("--explore") {
            files.push((
                "explore.html".to_owned(),
                "text/html",
                explore_page(&manifest.title, &message, None, &bytes, &[])?,
            ));
        }
        let report = json!({"format":"regen.measure/2","transformation":"completed","conversion":against,"expectations_held":expectations_held,"population":value(population)?,"metrics_set_sha256":sha256(&bytes),"metrics_set":serde_json::from_slice::<Value>(&bytes).map_err(|e| Error::invalid("internal_result", e.to_string()))?});
        // The record of the set: each measured case at its place in the set, its conversions in its own stages.
        if served.is_none() {
            recorded.input("configuration", "cases", &manifest_bytes);
        }
        let mut listed = Vec::new();
        let mut attempted = converted.iter();
        for (case, (input, supplied)) in manifest.cases.iter().zip(&loaded) {
            let mut entry = json!({"id":case.id});
            if let Some(input) = input {
                if plan.inverse.is_some() && level.name == "complete" {
                    let (_, _, results) = attempted
                        .next()
                        .ok_or_else(|| Error::missing("case outcome"))?;
                    kept_cli::put(&mut entry, "inverse_results", json!(results));
                }
                let key = format!("cases/{}/source", case.id);
                recorded.inputs.push(("source".into(), key.clone(), input));
                kept_cli::put(&mut entry, "source", json!(["source", key]));
            }
            for (bytes, name) in supplied.iter().zip([
                "candidate",
                "reference",
                "source_elements",
                "candidate_elements",
                "rule_trace",
                "inverse_candidate",
            ]) {
                if let (Some(bytes), Some(_)) = (bytes, input) {
                    let key = format!("cases/{}/{name}", case.id);
                    recorded.inputs.push(("source".into(), key.clone(), bytes));
                    kept_cli::put(&mut entry, name, json!(["source", key]));
                }
            }
            for (name, stated) in [
                ("label", case.label.as_ref().map(|label| json!(label))),
                (
                    "expect",
                    case.expect
                        .as_ref()
                        .map(|expect| json!({"outcome":expect.outcome,"code":expect.code})),
                ),
                ("hold", case.hold.as_ref().map(|hold| json!(hold))),
            ] {
                if let Some(stated) = stated {
                    kept_cli::put(&mut entry, name, stated);
                }
            }
            listed.push(entry);
        }
        recorded.options.push(("cases", Value::Array(listed)));
        recorded.options.push(("title", json!(manifest.title)));
        if let Some(expected) = args.values.get("--expect-population") {
            recorded
                .options
                .push(("expect_population", json!(expected)));
        }
        if let Some(stated) = stated {
            recorded.options.push(("reference_origin", json!(stated)));
        }
        recorded.parameters.request_id = Some(request.clone());
        let set_bytes: &[u8] = files
            .first()
            .map(|(.., bytes)| &bytes[..])
            .unwrap_or_default();
        recorded.output("metrics-set", "regen-metrics-set.json", set_bytes);
        recorded.retained.push(kept_cli::Retained {
            stage: "main".into(),
            path: "regen-metrics-set.json".into(),
            role: "metrics-set",
            key: "regen-metrics-set.json".into(),
            bytes: set_bytes,
        });
        for (record, member) in kept_records.iter().zip(&member_bytes) {
            recorded.output(
                "member-metrics",
                &format!("members/{}.metrics.json", record.id),
                member,
            );
        }
        for (at, member) in set.members.iter().enumerate() {
            if member.record_sha256.is_none() {
                continue;
            }
            let (Some(bytes), Some((_, stages, _))) = (
                kept_records
                    .iter()
                    .position(|record| record.id == member.id)
                    .and_then(|index| member_bytes.get(index)),
                converted.iter().find(|(case, ..)| case.id == member.id),
            ) else {
                return Err(Error::missing("a measured member's record"));
            };
            let stage = format!("case/{at}/main");
            recorded.retained.push(kept_cli::Retained {
                path: format!("{stage}/regen-metrics.json"),
                key: format!("{stage}/regen-metrics.json"),
                stage,
                role: "member-metrics",
                bytes,
            });
            for (phase, run, name) in stages {
                let Some(run) = run.record() else { continue };
                recorded.stages.push(Converted {
                    stage: format!("case/{at}/{phase}"),
                    run,
                    output: Some(name.clone()),
                });
            }
        }
        #[cfg(feature = "diagram")]
        if let Some((_, _, page)) = files.iter().find(|(path, ..)| path == "explore.html") {
            recorded.output("primary", "explore.html", page);
        }
        if let Some((_, _, timing)) = files.iter().find(|(path, ..)| path == "regen-timing.json") {
            recorded.output("timing", "regen-timing.json", timing);
        }
        let companion = producer.companion(&level, &recorded, limits)?;
        drop(recorded);
        let (report, code) = install(
            &root,
            output,
            Delivery {
                request,
                files,
                report,
                message,
                level: &level,
                companion,
                root_path,
            },
            limits,
            view,
        )?;
        // Installation failures take precedence. A failed expectation still delivers every measured record.
        return Ok((
            report,
            if code == 0 && !expectations_held {
                4
            } else {
                code
            },
        ));
    }
    let input_path = args.get("--input")?;
    let default_destination = target.destination();
    let destination = args
        .values
        .get("--destination")
        .map_or(default_destination.as_str(), String::as_str);
    let reserved = format_cli::RECORD_FILES
        .into_iter()
        .chain(format_cli::COMPANION_FILES)
        .chain([
            "regen-metrics.json",
            "regen-trace.json",
            "native-observation.json",
            "explore.html",
        ])
        .collect::<Vec<_>>();
    let leading = destination.split('/').next().unwrap_or(destination);
    if !regen_core::portable_path(destination)
        || reserved
            .iter()
            .any(|name| leading.eq_ignore_ascii_case(name))
        || leading.eq_ignore_ascii_case("inverse")
    {
        return Err(Error::invalid(
            "usage",
            "destination must be a portable path distinct from the format and measurement records and the evidence companions, also in its first directory",
        ));
    }
    let origin = Origin::parse(args.values.get("--reference-origin").map(String::as_str))?;
    let read = |profile, flag: &str| {
        args.values
            .get(flag)
            .map(|path| capture_for(profile, path))
            .transpose()
    };
    let (input, candidate, reference) = (
        capture_for(source.known(), input_path)?,
        read(target.known(), "--candidate")?,
        read(target.known(), "--reference")?,
    );
    let (input_elements, candidate_elements, rule_trace, inverse_candidate) = (
        read(None, "--input-elements")?,
        read(None, "--candidate-elements")?,
        read(None, "--rule-trace")?,
        read(source.known(), "--inverse-candidate")?,
    );
    // A conversion between two formats, or one named between documents of one format (the record conversions of JSON), converts;
    // only a format's own normalization normalizes. The conversion itself is named by the record's `conversion`.
    let converts = source != target || mode.is_some_and(|mode| mode != "same-profile");
    let (subject_id, label) = if converts {
        ("convert", "Convert")
    } else {
        ("normalize", "Normalize")
    };
    let outcome = measure_one(
        &plan,
        &Subjected {
            id: subject_id,
            label,
            input_id: "input",
            input: &input,
            candidate: candidate.as_deref(),
            reference: reference
                .as_deref()
                .zip(args.values.get("--reference"))
                .map(|(bytes, path)| (path.as_str(), bytes, &origin)),
            destination,
            native: destination,
            input_elements: input_elements.as_deref(),
            candidate_elements: candidate_elements.as_deref(),
            rule_trace: rule_trace.as_deref(),
            inverse_candidate: inverse_candidate.as_deref(),
        },
    )?;
    let Outcome {
        sampled,
        measured,
        stages,
        inverse_results,
        steps,
        #[cfg(feature = "diagram")]
        inverse_check,
        failure,
        ..
    } = outcome;
    let Measured {
        mut record,
        step,
        source: source_layer,
        target: target_layer,
        ..
    } = measured;
    if let Some((error, diagnostics)) = failure {
        // As convert: nothing is installed and prior output stays. The failure document carries the refusal's record.
        let metrics = product::metrics(&record)?;
        if let Some(served) = served {
            served.stopped(metrics, diagnostics);
            return Err(error);
        }
        if !args.json {
            print_provider_diagnostics(&diagnostics);
            return Err(error);
        }
        let (mut result, code) = provider_failure_result(
            error,
            &diagnostics,
            limits.report_bytes.min(limits.memory_bytes / 8),
            true,
        )?;
        kept_cli::put(&mut result, "metrics", parse_json(&metrics)?);
        return Ok((result, code));
    }
    let traced_only = served.is_some_and(|served| served.traced());
    let mut report = json!({"format":"regen.measure/2","transformation":"completed","conversion":against,"mode":if candidate.is_some() { "pair" } else { "run" }});
    let mut traced: Option<Vec<u8>> = None;
    if plan.trace {
        let (mut layers, mut trace_steps) = (vec![source_layer], vec![step]);
        layers.extend(target_layer);
        for (step, layer) in steps {
            trace_steps.push(step);
            layers.push(layer);
        }
        let title = format!("{} to {}", source.id(), target.id());
        let summary = match (&source, mode) {
            (Format::Named(_), _) => format!(
                "Every element the supplied list names in the input, followed into the candidate ({named})."
            ),
            (_, None) => {
                format!("Every typed value of the input followed into the candidate ({named}).")
            }
            (_, Some(mode)) => format!(
                "Every typed value of the input followed through {mode}{}.",
                if trace_steps.len() > 1 {
                    " and its declared inverse"
                } else {
                    ""
                }
            ),
        };
        let complete = trace::Trace::assemble(&title, &summary, None, layers, trace_steps)?;
        let reduced = if sampled {
            let mut sampled = complete;
            sampled.listing.mode = "sampled".into();
            sampled.listing.method = Some("first_per_group_and_rule".into());
            sampled.listing.per_stratum = Some(trace::DEFAULT_PER_STRATUM);
            sampled
        } else {
            trace::reduce(&complete, max_elements, trace::DEFAULT_PER_STRATUM)?
        };
        let bytes = product::trace(&reduced)?;
        if bytes.len() > 4 << 20 {
            return Err(format_cli::trace_size_error(bytes.len(), limits));
        }
        match reduced.listing.mode.as_str() {
            "sampled" => record.caveat("listing_sampled"),
            "grouped" => record.caveat("listing_grouped"),
            _ => {}
        }
        report["trace"] = json!({"listing":value(&reduced.listing)?,"sha256":sha256(&bytes)});
        traced = Some(bytes);
    }
    let bytes = product::metrics(&record)?;
    let request = format!(
        "measure-{}",
        sha256(
            format!(
                "regen.measure/2\n{}\n{}\n{}",
                against.as_deref().unwrap_or("supplied-pair"),
                sha256(&input),
                sha256(&bytes)
            )
            .as_bytes()
        )
    );
    report["metrics_sha256"] = json!(sha256(&bytes));
    kept_cli::put(&mut report, "metrics", parse_json(&bytes)?);
    report["convenience"] = json!({"input":input_path,"root":root_path,"output":output,"source_format":source.id(),"target_format":target.id()});
    let summary = headline(&record);
    let message = format!(
        "{summary} Installed {output}/regen-metrics.json{}{}{}.",
        if plan.trace {
            " and regen-trace.json"
        } else {
            ""
        },
        if repeats.is_some() {
            " and regen-timing.json"
        } else {
            ""
        },
        if has("--explore") {
            " and explore.html"
        } else {
            ""
        }
    );
    let mut files = Vec::new();
    #[cfg(feature = "diagram")]
    if has("--explore") {
        let forward = value_check(&record, summary);
        let pair;
        let (header, checks): (_, &[_]) = if let Some(inverse) = inverse_check {
            pair = [forward, inverse];
            (&pair[0].summary, &pair)
        } else {
            (&forward.summary, std::slice::from_ref(&forward))
        };
        files.push((
            "explore.html".to_owned(),
            "text/html",
            explore_page(
                &format!("{} to {}", source.id(), target.id()),
                header,
                traced.as_deref(),
                &bytes,
                checks,
            )?,
        ));
    }
    if let Some(trace) = traced {
        files.push(("regen-trace.json".to_owned(), "application/json", trace));
    }
    if let Some(timing) = product::timing([&record], None)? {
        files.push(("regen-timing.json".to_owned(), "application/json", timing));
    }
    files.push(("regen-metrics.json".to_owned(), "application/json", bytes));
    // The record of one measurement: its product in bare `main`, each conversion it ran in its own stage.
    recorded.input("source", "input", &input);
    recorded.file("source", "source", "input");
    for (flag, data) in [
        ("--candidate", candidate.as_deref()),
        ("--reference", reference.as_deref()),
        ("--input-elements", input_elements.as_deref()),
        ("--candidate-elements", candidate_elements.as_deref()),
        ("--rule-trace", rule_trace.as_deref()),
        ("--inverse-candidate", inverse_candidate.as_deref()),
    ] {
        if let (Some(data), Some((_, role, name))) =
            (data, SUPPLIED.iter().find(|(known, ..)| *known == flag))
        {
            recorded.input(role, name, data);
            recorded.file(name, role, name);
        }
    }
    if plan.trace {
        recorded.options.push(("max_elements", json!(max_elements)));
    }
    if plan.inverse.is_some() && level.name == "complete" {
        recorded
            .options
            .push(("inverse_results", json!(inverse_results)));
    }
    if traced_only {
        // A trace states the trace alone: the options of a measurement it does not take are left out.
        recorded.options.retain(|(name, _)| {
            !matches!(*name, "reference" | "reference_origin" | "time" | "explore")
        });
    } else {
        recorded.parameters.destination = Some(destination.to_owned());
        recorded.parameters.request_id = Some(request.clone());
        if plan.trace {
            recorded.options.push(("trace", json!(true)));
        }
        if let Some(stated) = args.values.get("--reference-origin") {
            recorded.options.push(("reference_origin", json!(stated)));
        }
    }
    for (path, _, data) in &files {
        let (role, retained) = match path.as_str() {
            "regen-timing.json" => ("timing", false),
            "regen-metrics.json" if !traced_only => ("metrics", true),
            "regen-trace.json" if traced_only => ("trace", true),
            "regen-metrics.json" => continue,
            _ => ("primary", false),
        };
        recorded.output(role, path, data);
        if retained {
            recorded.retained.push(kept_cli::Retained {
                stage: "main".into(),
                path: path.clone(),
                role,
                key: path.clone(),
                bytes: data,
            });
        }
    }
    for (phase, run, name) in &stages {
        if *phase == "forward" {
            recorded.tally = run.tally();
        }
        let Some(run) = run.record() else { continue };
        if *phase == "forward" {
            recorded.counted = Some(recorded.stages.len());
        }
        recorded.stages.push(Converted {
            stage: (*phase).to_owned(),
            run,
            output: Some(name.clone()),
        });
    }
    let companion = producer.companion(&level, &recorded, limits)?;
    drop(recorded);
    install(
        &root,
        output,
        Delivery {
            request,
            files,
            report,
            message,
            level: &level,
            companion,
            root_path,
        },
        limits,
        view,
    )
}

#[cfg(all(test, feature = "site"))]
#[path = "measure_cli_tests.rs"]
pub(crate) mod tests;
