// SPDX-License-Identifier: Apache-2.0
//! The evidence levels of the measuring operations: `regen measure` (with `--cases`, `--time`, `--explore`,
//! `--inverse`, `--trace`), `regen roundtrip`, `regen trace` with its chains, and the tools `regen_measure`,
//! `regen_measure_set` and `regen_trace`. Each delivers its product at every level; at `summary` or `complete`
//! this module builds the companion of the run from what the run did: the products it delivered, the inputs it
//! read and, for each conversion it completed, the stage that conversion fills in a complete record.
//!
//! A stage holds the conversion's five format records, its native receipt as the stage's observation and, for a
//! measurement or a trace, the converted output, which no level installs. Stage-local keys carry the stage as
//! their prefix; the checks are each conversion's format validators.
use super::*;
use crate::format_cli::{self, COMPANION_FILES, Kept, Stage};
use regen_core::evidence::{
    self, Binding, Check, Counts, Member, Observation, Outcomes, Parameters,
};
use serde_json::{Value, json};
use std::borrow::Cow;

/// The format records of a stage in path order: member path, role and plan output.
const FORMAT_MEMBERS: [(&str, &str); 5] = [
    ("format-dispositions.json", "dispositions"),
    ("format-inventory.json", "output-inventory"),
    (
        "format-output-units.json",
        regen_formats::records::OUTPUT_UNITS_ROLE,
    ),
    ("format-provenance.json", "provenance"),
    (
        "format-source-units.json",
        regen_formats::records::SOURCE_UNITS_ROLE,
    ),
];
/// The value a format receipt states for a node whose actual inputs and outputs its registered parsers read.
const VALIDATED: &str = "actual_inputs_and_outputs_checked_by_registered_parser";

/// The 2.0 selections these commands no longer take, each refused with the choice that replaces it: the error
/// and the `next` of its failure document. `member` names the tool argument instead of the option.
pub(super) fn removed(
    command: &str,
    stated: impl Fn(&str) -> Option<String>,
    tool: bool,
) -> Option<(Error, Value)> {
    let (option, value) = ["mode", "records"]
        .into_iter()
        .find_map(|name| Some((name, stated(name)?)))?;
    let replacement = match (option, value.as_str()) {
        ("mode", "quick") => "none",
        _ => "complete",
    };
    let why = match (option, replacement) {
        ("mode", "none") => {
            "the product is delivered alone by default; choose summary to keep a digest of it"
        }
        ("mode", _) => {
            "the product is delivered alone by default; complete keeps every record of the run in regen-evidence.zip"
        }
        _ => {
            "complete keeps every record row in regen-evidence.zip; there is no separate storage choice"
        }
    };
    let (named, replacing) = if tool {
        (option.to_owned(), format!("evidence {replacement}"))
    } else {
        (format!("--{option}"), format!("--evidence {replacement}"))
    };
    Some((
        Error::invalid(
            "removed_option",
            format!("{named} was removed in 2.1: {why}. Use {replacing}."),
        ),
        if tool {
            json!({"action":"replace_option","option":named,"replacement":replacing})
        } else {
            json!({"action":"replace_option","option":named,"replacement":replacing,
                "command":format!("regen {command} {replacing}")})
        },
    ))
}
/// A refusal of a removed selection as the command reports it: the error, or with `--json` its failure document
/// with `next` on standard output.
pub(super) fn refuse_removed(args: &Args) -> Option<Result<(Value, u8)>> {
    let (error, next) = removed(
        &args.command,
        |name| args.values.get(&format!("--{name}")).cloned(),
        false,
    )?;
    if !args.json {
        return Some(Err(error));
    }
    let mut document = error_value(&error);
    if let Some(members) = document.as_object_mut() {
        members.insert("next".into(), next);
    }
    Some(Ok((document, error_code(&error))))
}

/// Set one member of a result document.
pub(super) fn put(document: &mut Value, name: &str, value: Value) {
    if let Some(members) = document.as_object_mut() {
        members.insert(name.to_owned(), value);
    }
}
/// The members of a result that state the level: its name and origin, and the companion only once it is
/// installed or returned, with its verified length and digest.
pub(super) fn stated(level: &evidence::Level, companion: Option<(&str, &Kept)>) -> Value {
    let mut stated = json!({"level":level.name,"origin":level.origin.as_str()});
    if let Some((path, kept)) = companion {
        put(
            &mut stated,
            "companion",
            json!({"path":path,"bytes":kept.length,"sha256":kept.digest}),
        );
    }
    stated
}
/// Where the run's identity, the digests of the records behind the product and the bytes a record retains are
/// found: in the companion, or nowhere (`not_recorded`). A product never carries them.
pub(super) fn run_metadata(level: &evidence::Level) -> Value {
    match level.name {
        "complete" => {
            json!({"producer":"regen-evidence.zip","backing_records":"regen-evidence.zip","retained_bytes":"regen-evidence.zip"})
        }
        "summary" => {
            json!({"producer":"regen-summary.json","backing_records":"not_recorded","retained_bytes":"not_recorded"})
        }
        _ => {
            json!({"producer":"not_recorded","backing_records":"not_recorded","retained_bytes":"not_recorded"})
        }
    }
}
/// The text a result's message ends with: the level, where it came from and the companion, if any.
pub(super) fn sentence(level: &evidence::Level, companion: Option<(&str, &Kept)>) -> String {
    let origin = match level.origin {
        evidence::Origin::Explicit => "--evidence",
        evidence::Origin::Environment => evidence::ENVIRONMENT,
        evidence::Origin::Project => "the project",
        evidence::Origin::Default => "the default",
    };
    match companion {
        Some((path, kept)) => format!(
            " Evidence {} from {origin}: {path} ({} bytes, SHA-256 {}).",
            level.name, kept.length, kept.digest
        ),
        None => format!(" Evidence {} from {origin}: no record kept.", level.name),
    }
}

/// One conversion a measuring run completed: the stage it fills and, for a measurement or a trace, the name of
/// its converted output inside that stage.
pub(super) struct Converted<'a> {
    pub(super) stage: String,
    pub(super) run: &'a Stage,
    pub(super) output: Option<String>,
}
/// A payload a record retains beside the conversions, bound under its role and key in its stage.
pub(super) struct Retained<'a> {
    pub(super) stage: String,
    pub(super) path: String,
    pub(super) role: &'static str,
    pub(super) key: String,
    pub(super) bytes: &'a [u8],
}
/// What the companion of a measuring run states: the operation and selection, the external inputs, the products
/// delivered for the user, the payloads retained beside them and the conversions.
#[derive(Default)]
pub(super) struct Recorded<'a> {
    pub(super) operation: &'static str,
    pub(super) parameters: Parameters,
    /// Option names and values; file-valued options are the `[role, key]` of their binding.
    pub(super) options: Vec<(&'static str, Value)>,
    pub(super) inputs: Vec<(String, String, &'a [u8])>,
    pub(super) outputs: Vec<(String, String, &'a [u8])>,
    pub(super) retained: Vec<Retained<'a>>,
    pub(super) stages: Vec<Converted<'a>>,
    /// The conversion a summary counts: the one that read the run's input, where one did.
    pub(super) counted: Option<usize>,
    /// The outcomes that conversion counted where it decided them, for a summary that keeps no stage.
    pub(super) tally: Option<&'a regen_formats::records::Tally>,
}
impl<'a> Recorded<'a> {
    pub(super) fn input(&mut self, role: &str, key: &str, bytes: &'a [u8]) {
        self.inputs.push((role.to_owned(), key.to_owned(), bytes));
    }
    pub(super) fn output(&mut self, role: &str, key: &str, bytes: &'a [u8]) {
        self.outputs.push((role.to_owned(), key.to_owned(), bytes));
    }
    /// A file-valued option, recorded as the canonical `[role, key]` of its binding.
    pub(super) fn file(&mut self, name: &'static str, role: &str, key: &str) {
        self.options.push((name, json!([role, key])));
    }
}

/// The run's bindings by `(role, key)`, each identity once.
#[derive(Default)]
struct Bound(BTreeMap<(String, String), (Option<u64>, String)>);
impl Bound {
    fn add(&mut self, role: &str, key: &str, bytes: Option<u64>, sha256: &str) -> Result<()> {
        use std::collections::btree_map::Entry;
        match self.0.entry((role.into(), key.into())) {
            Entry::Vacant(entry) => {
                entry.insert((bytes, sha256.into()));
                Ok(())
            }
            Entry::Occupied(entry) if entry.get().0 == bytes && entry.get().1 == sha256 => Ok(()),
            Entry::Occupied(_) => Err(Error::invalid(
                "run_record",
                format!("the run binds {role} {key} to two identities"),
            )),
        }
    }
    fn bytes(&mut self, role: &str, key: &str, bytes: &[u8]) -> Result<()> {
        self.add(role, key, Some(bytes.len() as u64), &sha256(bytes))
    }
    /// A native artifact `{role, id, bytes, sha256}` of a stage.
    fn artifact(&mut self, value: &Value, stage: &str) -> Result<(u64, String)> {
        let text = |name: &str| {
            value
                .get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| Error::missing(format!("native artifact {name}")))
        };
        let bytes = value
            .get("bytes")
            .and_then(Value::as_u64)
            .ok_or_else(|| Error::missing("native artifact length"))?;
        let digest = text("sha256")?;
        self.add(
            text("role")?,
            &qualify(stage, text("id")?),
            Some(bytes),
            digest,
        )?;
        Ok((bytes, digest.to_owned()))
    }
    /// Every artifact, versioned identity and implementation a stage's receipt names, under the stage's keys.
    fn visit(&mut self, value: &Value, stage: &str, sizes: &BTreeMap<String, u64>) -> Result<()> {
        match value {
            Value::Array(items) => items
                .iter()
                .try_for_each(|item| self.visit(item, stage, sizes)),
            Value::Object(object) => {
                let has = |names: &[&str]| names.iter().all(|name| object.contains_key(*name));
                if has(&["role", "id", "bytes", "sha256"]) {
                    self.artifact(value, stage)?;
                }
                let text = |name: &str| object.get(name).and_then(Value::as_str);
                if has(&["id", "version", "sha256"]) {
                    let (Some(id), Some(version), Some(digest)) =
                        (text("id"), text("version"), text("sha256"))
                    else {
                        return Err(Error::missing("native identity field"));
                    };
                    self.add(
                        "identity",
                        &qualify(stage, &format!("{id}@{version}")),
                        sizes.get(digest).copied(),
                        digest,
                    )?;
                }
                if has(&["adapter_id"]) {
                    let (Some(adapter), Some(version), Some(package), Some(descriptor)) = (
                        text("adapter_id"),
                        text("version"),
                        text("package_sha256"),
                        text("descriptor_sha256"),
                    ) else {
                        return Err(Error::missing("native implementation field"));
                    };
                    let key = qualify(stage, &format!("{adapter}@{version}"));
                    self.add("implementation", &key, None, package)?;
                    self.add("descriptor", &key, None, descriptor)?;
                    if let Some(closure) = object.get("runtime_closure") {
                        let (Some(bytes), Some(digest)) = (
                            closure.get("bytes").and_then(Value::as_u64),
                            closure.get("sha256").and_then(Value::as_str),
                        ) else {
                            return Err(Error::missing("native runtime closure field"));
                        };
                        self.add("runtime-closure", &key, Some(bytes), digest)?;
                    }
                }
                object
                    .values()
                    .try_for_each(|child| self.visit(child, stage, sizes))
            }
            _ => Ok(()),
        }
    }
    fn binding(&self, inputs: &evidence::Inputs, role: &str, key: &str) -> Result<Binding> {
        let (bytes, sha256) = self
            .0
            .get(&(role.to_owned(), key.to_owned()))
            .ok_or_else(|| Error::missing("bound artifact"))?;
        Ok(Binding::new(
            inputs,
            role.into(),
            key.into(),
            *bytes,
            sha256.clone(),
        ))
    }
}
/// A stage-local key: bare `main` keeps the key, any other stage prefixes it.
pub(super) fn qualify(stage: &str, key: &str) -> String {
    if stage == "main" {
        key.to_owned()
    } else {
        format!("{stage}/{key}")
    }
}
fn items<'v>(receipt: &'v Value, at: &str) -> Result<&'v [Value]> {
    receipt
        .pointer(at)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| Error::missing(format!("native receipt {at}")))
}
/// One payload of a record: stage, path, role and exact bytes.
pub(super) type Body<'a> = (String, String, &'static str, Cow<'a, [u8]>);
/// Bind one completed conversion at its stage and list its payloads and checks: every identity its receipt
/// names, its node's invocation and resource closure, its five format records, the receipt as the stage's
/// observation, the converted output where one is retained, and one passed check per format validator.
fn stage<'a>(
    bound: &mut Bound,
    converted: &'a Converted<'_>,
    checks: &mut Vec<(String, String, String, String)>,
    bodies: &mut Vec<Body<'a>>,
) -> Result<()> {
    let (name, run) = (converted.stage.as_str(), converted.run);
    let receipt = &run.receipt;
    let mut sizes = BTreeMap::new();
    for artifact in items(receipt, "/plan/inputs")?
        .iter()
        .chain(
            items(receipt, "/inventory/entries")?
                .iter()
                .map(|entry| &entry["artifact"]),
        )
        .chain(items(receipt, "/closure")?)
    {
        let (bytes, digest) = bound.artifact(artifact, name)?;
        sizes.insert(digest, bytes);
    }
    bound.visit(receipt, name, &sizes)?;
    let [node] = items(receipt, "/nodes")? else {
        return Err(Error::invalid(
            "run_record",
            "a conversion's receipt has one node",
        ));
    };
    let node_id = node["node_id"]
        .as_str()
        .ok_or_else(|| Error::missing("native node ID"))?;
    let header: Vec<&serde_json::value::RawValue> = serde_json::from_slice(&run.provenance)
        .map_err(|e| Error::invalid("run_record", format!("provenance record: {e}")))?;
    let invocation: String = header
        .get(2)
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()
        .map_err(|e| Error::invalid("run_record", format!("provenance invocation: {e}")))?
        .ok_or_else(|| Error::missing("compact provenance invocation"))?;
    bound.add("invocation", &qualify(name, node_id), None, &invocation)?;
    for plan_node in items(receipt, "/plan/nodes")? {
        let (Some(id), Some(closure)) = (
            plan_node["id"].as_str(),
            plan_node
                .pointer("/resources/closure_sha256")
                .and_then(Value::as_str),
        ) else {
            return Err(Error::missing("native plan node resources"));
        };
        bound.add("resource-set", &qualify(name, id), None, closure)?;
    }
    if node["format_validity"].as_str() != Some(VALIDATED) {
        return Err(Error::invalid(
            "run_record",
            "the native receipt states no format validation of the actual input and output",
        ));
    }
    let observation = qualify(name, "native-observation.json");
    for validator in node["format_validators"]
        .as_array()
        .ok_or_else(|| Error::missing("native format validators"))?
    {
        let (Some(id), Some(role)) = (validator["id"].as_str(), validator["role"].as_str()) else {
            return Err(Error::missing("native format validator identity"));
        };
        checks.push((
            name.to_owned(),
            id.to_owned(),
            role.to_owned(),
            observation.clone(),
        ));
    }
    let (source_units, output_units) = run
        .units
        .as_ref()
        .ok_or_else(|| Error::missing("the compact unit tables of a kept stage"))?;
    let inventory = run
        .inventory
        .as_deref()
        .ok_or_else(|| Error::missing("the output inventory of a kept stage"))?;
    for ((path, role), body) in FORMAT_MEMBERS.iter().zip([
        &run.dispositions[..],
        inventory,
        output_units,
        &run.provenance,
        source_units,
    ]) {
        bodies.push((
            name.to_owned(),
            qualify(name, path),
            role,
            Cow::Borrowed(body),
        ));
    }
    bodies.push((
        name.to_owned(),
        observation,
        "native-observation",
        Cow::Owned(
            serde_json::to_vec(receipt).map_err(|e| Error::invalid("run_record", e.to_string()))?,
        ),
    ));
    if let Some(output) = &converted.output {
        bodies.push((
            name.to_owned(),
            qualify(name, output),
            "converted-output",
            Cow::Borrowed(&run.result),
        ));
    }
    Ok(())
}
/// The summary's counts: each universe with a disposition row of the counted conversion, by outcome, counting
/// the source units a row stands for; the others, and every universe of a run that counts no conversion, not
/// measured.
fn counts(inputs: &evidence::Inputs, run: Option<&Stage>, limits: &Limits) -> Result<Counts> {
    use regen_core::contracts::Universe;
    let mut counts = Counts::unmeasured(inputs);
    let Some(run) = run else {
        return Ok(counts);
    };
    let (source, output) = run
        .units
        .as_ref()
        .ok_or_else(|| Error::missing("the compact unit tables of a counted stage"))?;
    let tables = regen_formats::records::Tables::parse(source, output, limits)?;
    let mut found: [Option<Outcomes>; 6] = [None; 6];
    regen_formats::records::dispositions(&run.dispositions, Some(&tables), limits, |row| {
        let universe = match row.unit.universe {
            Universe::SourceBytes => 0,
            Universe::LexicalTrivia => 1,
            Universe::Syntax => 2,
            Universe::TypedValues => 3,
            Universe::DomainObligations => 4,
            Universe::ProgramBranches => 5,
        };
        let Some(outcomes) = found.get_mut(universe) else {
            return Ok(());
        };
        let outcomes = outcomes.get_or_insert_default();
        let count = match row.disposition.as_str() {
            "mapped" => &mut outcomes.mapped,
            "consumed" => &mut outcomes.consumed,
            "passthrough" => &mut outcomes.passthrough,
            "excluded" => &mut outcomes.excluded,
            "failed" => &mut outcomes.failed,
            _ => &mut outcomes.unknown,
        };
        let path: Vec<&str> = row.unit.path.iter().map(String::as_str).collect();
        *count = count
            .checked_add(regen_formats::records::represented(
                row.unit.universe,
                &path,
            ))
            .ok_or_else(|| Error::limit("summary count"))?;
        Ok(())
    })?;
    [
        counts.source_bytes,
        counts.lexical_trivia,
        counts.syntax,
        counts.typed_values,
        counts.domain_obligations,
        counts.program_branches,
    ] = found;
    Ok(counts)
}

/// A value with every object's members in key order, as RFC 8785 writes them (the keys here are ASCII).
fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(members) => {
            let mut sorted: Vec<(&String, &Value)> = members.iter().collect();
            sorted.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(
                sorted
                    .into_iter()
                    .map(|(key, member)| (key.clone(), canonical(member)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}
/// A measuring run's record before the writer packages it: the manifest lists, the run document and every
/// payload but `run.json`, in `(stage, path)` order.
pub(super) struct Parts<'a> {
    pub(super) producer: evidence::Producer,
    pub(super) operation: &'static str,
    pub(super) inputs: Vec<Binding>,
    pub(super) outputs: Vec<Binding>,
    pub(super) run: evidence::Run,
    pub(super) bodies: Vec<Body<'a>>,
}
/// Assemble the record of a measuring run from what it did.
pub(super) fn parts<'a>(
    inputs: &evidence::Inputs,
    origin: evidence::Origin,
    recorded: &'a Recorded<'_>,
    package_sha256: &str,
    limits: &Limits,
) -> Result<Parts<'a>> {
    let mut bound = Bound::default();
    let (mut manifest_inputs, mut manifest_outputs) = (Vec::new(), Vec::new());
    for (role, key, bytes) in &recorded.inputs {
        bound.bytes(role, key, bytes)?;
        manifest_inputs.push((role.clone(), key.clone()));
    }
    for (role, key, bytes) in &recorded.outputs {
        bound.bytes(role, key, bytes)?;
        manifest_outputs.push((role.clone(), key.clone()));
    }
    let mut bodies: Vec<Body<'a>> = Vec::new();
    for retained in &recorded.retained {
        bound.bytes(retained.role, &retained.key, retained.bytes)?;
        bodies.push((
            retained.stage.clone(),
            retained.path.clone(),
            retained.role,
            Cow::Borrowed(retained.bytes),
        ));
    }
    let mut found = Vec::new();
    for converted in &recorded.stages {
        stage(&mut bound, converted, &mut found, &mut bodies)?;
    }
    let ordered = |list: &mut Vec<(String, String)>| -> Result<Vec<Binding>> {
        list.sort();
        list.dedup();
        list.iter()
            .map(|(role, key)| bound.binding(inputs, role, key))
            .collect()
    };
    let (manifest_inputs, manifest_outputs) = (
        ordered(&mut manifest_inputs)?,
        ordered(&mut manifest_outputs)?,
    );
    found.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let checks: Vec<Check> = found
        .iter()
        .map(|(stage, id, role, observation)| Check {
            checker: [role.clone(), qualify(stage, id)],
            id: id.clone(),
            observation: Some(Observation {
                path: observation.clone(),
                pointer: "/nodes/0/format_validity".into(),
            }),
            outcome: "passed".into(),
            stage: stage.clone(),
        })
        .collect();
    let mut options = recorded
        .options
        .iter()
        .map(|(name, value)| {
            serde_json::to_string(&canonical(value))
                .map(|text| [(*name).to_owned(), text])
                .map_err(|e| Error::invalid("run_record", e.to_string()))
        })
        .collect::<Result<Vec<_>>>()?;
    options.sort();
    let site_cap = regen_core::capacity::SiteCapacity::of(limits)
        .or_else(|| regen_core::capacity::SiteCapacity::of_format_limits(limits))
        .ok_or_else(|| {
            Error::invalid(
                "evidence_capacity",
                "a run record names its capacity; select --capacity bounded or large",
            )
        })?;
    let site_capacity = matches!(
        recorded.operation,
        "regen.site" | "regen.serve" | "regen.documentation" | "regen.documentation-assembly"
    )
    .then(|| site_cap.id().into());
    let Parameters {
        conversion,
        destination,
        request_id,
        source_format,
        target_format,
        ..
    } = &recorded.parameters;
    let selection = evidence::Selection {
        capacity: site_cap.name().into(),
        checks: found
            .iter()
            .map(|(stage, id, ..)| [stage.clone(), id.clone()])
            .collect(),
        evidence: "complete".into(),
        origin: origin.as_str().into(),
        parameters: Parameters {
            conversion: conversion.clone(),
            destination: destination.clone(),
            options: (!options.is_empty()).then_some(options),
            request_id: request_id.clone(),
            source_format: source_format.clone(),
            target_format: target_format.clone(),
        },
        site_capacity,
    };
    let bindings = bound
        .0
        .keys()
        .map(|(role, key)| bound.binding(inputs, role, key))
        .collect::<Result<Vec<_>>>()?;
    bodies.sort_by(|a, b| (a.0.as_bytes(), a.1.as_bytes()).cmp(&(b.0.as_bytes(), b.1.as_bytes())));
    Ok(Parts {
        producer: evidence::Producer {
            sha256: package_sha256.into(),
            version: env!("CARGO_PKG_VERSION").into(),
        },
        operation: recorded.operation,
        inputs: manifest_inputs,
        outputs: manifest_outputs,
        run: evidence::Run::new(
            inputs,
            recorded.operation.into(),
            selection,
            bindings,
            checks,
        ),
        bodies,
    })
}
impl Parts<'_> {
    /// The declared members, `run.json` at its place in `(stage, path)` order.
    pub(super) fn members(&self) -> Vec<Member<'_>> {
        let mut members: Vec<Member<'_>> = self
            .bodies
            .iter()
            .map(|(stage, path, role, body)| Member {
                path,
                role,
                stage,
                bytes: Some(body.len() as u64),
            })
            .collect();
        let at = members.partition_point(|m| (m.stage, m.path) < ("main", "run.json"));
        members.insert(
            at,
            Member {
                path: "run.json",
                role: "run",
                stage: "main",
                bytes: None,
            },
        );
        members
    }
    /// Keep a complete record on disk until the caller consumes it.
    fn write(&self, writer: evidence::Complete, inputs: &evidence::Inputs) -> Result<Kept> {
        let record = evidence::Record::new(
            inputs,
            &self.producer,
            self.operation,
            &self.inputs,
            &self.outputs,
        );
        let members = self.members();
        let open = |member: Member<'_>| {
            self.bodies
                .iter()
                .find(|(stage, path, ..)| path == member.path && stage == member.stage)
                .map(|(.., body)| io::Cursor::new(&body[..]))
                .ok_or_else(|| Error::missing("declared record member"))
        };
        Kept::archive(writer, record, &self.run, &members, open)
    }
}

pub(super) enum Payload {
    Summary(Vec<u8>),
    #[cfg(feature = "evidence-zip")]
    Archive {
        // Close the file before removing its directory on hosts without unnamed files.
        file: std::fs::File,
        _scratch: Option<format_cli::Scratch>,
    },
}

fn record_io(e: io::Error) -> Error {
    Error::new(
        Disposition::ProtocolError,
        "run_record_io",
        format!("run record: {e}; check the temporary directory"),
    )
}

impl Kept {
    pub(super) fn summary(bytes: Vec<u8>) -> Self {
        Self {
            name: COMPANION_FILES[0],
            media: "application/json",
            length: bytes.len() as u64,
            digest: sha256(&bytes),
            payload: Payload::Summary(bytes),
        }
    }

    pub(super) fn archive<R: io::Read>(
        writer: evidence::Complete,
        record: evidence::Record<'_>,
        run: &evidence::Run,
        members: &[Member<'_>],
        open: impl Fn(Member<'_>) -> Result<R>,
    ) -> Result<Self> {
        #[cfg(not(feature = "evidence-zip"))]
        {
            let _ = (writer, record, run, members, open);
            Err(Error::new(
                Disposition::Unsupported,
                "evidence_zip_unavailable",
                "choose --evidence summary or rebuild with --features evidence-zip",
            ))
        }
        #[cfg(feature = "evidence-zip")]
        {
            use regen_core::capacity::RUN_BYTES;
            use std::io::Seek;
            let (mut file, scratch) =
                match writer.write_unnamed(&std::env::temp_dir(), record, run, members, &open)? {
                    Some(file) => (file, None),
                    None => {
                        let scratch = format_cli::Scratch::new()?;
                        let dest = scratch.0.join(COMPANION_FILES[1]);
                        writer.write(&dest, record, run, members, open)?;
                        (std::fs::File::open(dest).map_err(record_io)?, Some(scratch))
                    }
                };
            let length = file.metadata().map_err(record_io)?.len();
            if length > RUN_BYTES {
                return Err(Error::limit(format!(
                    "complete/archive: spool_bytes: observed {length} bytes, ceiling {RUN_BYTES} bytes; use --evidence summary or split the run"
                )));
            }
            let identity =
                build::PackageIdentity::from_reader(&mut file, length, RUN_BYTES, &NeverCancel)?;
            file.rewind().map_err(record_io)?;
            Ok(Self {
                name: COMPANION_FILES[1],
                media: "application/zip",
                length,
                digest: identity.sha256().to_owned(),
                payload: Payload::Archive {
                    file,
                    _scratch: scratch,
                },
            })
        }
    }

    fn copy_to(&self, out: &mut dyn Write) -> io::Result<()> {
        match &self.payload {
            Payload::Summary(bytes) => out.write_all(bytes),
            #[cfg(feature = "evidence-zip")]
            Payload::Archive { file, .. } => {
                let mut file = file;
                if io::copy(&mut file, out)? != self.length {
                    return Err(io::Error::other(
                        "complete record length changed during staging",
                    ));
                }
                Ok(())
            }
        }
    }

    pub(super) fn stage(
        &self,
        stage: &mut build::host::CopyStage<'_>,
        cancel: &dyn regen_core::Cancellation,
    ) -> Result<regen_core::CopyBinding> {
        let binding =
            stage.stage_stream(self.name, self.name, Some(self.length), cancel, |out| {
                self.copy_to(out).map_err(record_io)
            })?;
        if binding.sha256 != self.digest {
            return Err(Error::invalid(
                "run_record_io",
                "companion changed during staging; repeat the run",
            ));
        }
        Ok(binding)
    }
}

/// Keep evidence outside the product's artifact and output budgets, in the same install transaction.
pub(super) fn install(
    root: &HostRoot,
    generation: &build::AcceptedGeneration,
    destinations: &[(String, String)],
    output: &str,
    limits: &Limits,
    companion: Option<&Kept>,
) -> Result<build::host::InstallObservation> {
    let Some(kept) = companion else {
        return root.install_with(
            generation,
            destinations,
            output,
            limits,
            &format_cli::Interruption,
        );
    };
    let mut copies = root.stage_copies(output, limits)?;
    kept.stage(&mut copies, &NeverCancel)?;
    copies.install(
        generation,
        destinations,
        &[],
        &NeverCancel,
        &format_cli::Interruption,
    )
}

/// The summary's counts as a conversion counted them where it decided each outcome.
fn tallied(inputs: &evidence::Inputs, tally: &regen_formats::records::Tally) -> Counts {
    let mut counts = Counts::unmeasured(inputs);
    [
        counts.source_bytes,
        counts.lexical_trivia,
        counts.syntax,
        counts.typed_values,
        counts.domain_obligations,
        counts.program_branches,
    ] = tally.outcomes().map(|cell| {
        cell.map(
            |[mapped, consumed, passthrough, excluded, failed, unknown]| Outcomes {
                mapped,
                consumed,
                passthrough,
                excluded,
                failed,
                unknown,
            },
        )
    });
    counts
}
/// Summaries aggregate only the supplied files and delivered products. There is no stage inventory.
pub(super) fn measurement_summary(
    level: &evidence::Level,
    recorded: &Recorded<'_>,
) -> Result<Option<Kept>> {
    evidence::record_if_requested(level.recording, |recording, inputs| {
        let evidence::Recording::Summary(summary) = recording else {
            return Err(Error::missing("complete measurement producer"));
        };
        let files = |items: &[(String, String, &[u8])]| -> Result<Vec<Binding>> {
            let mut bound = Bound::default();
            for (role, key, bytes) in items {
                bound.bytes(role, key, bytes)?;
            }
            Ok(bound
                .0
                .into_iter()
                .map(|((role, key), (size, digest))| Binding::new(inputs, role, key, size, digest))
                .collect())
        };
        let counts = recorded.tally.map_or_else(
            || Counts::unmeasured(inputs),
            |tally| tallied(inputs, tally),
        );
        Ok(Kept::summary(summary.measurement(
            recorded.operation,
            env!("CARGO_PKG_VERSION"),
            &files(&recorded.inputs)?,
            &files(&recorded.outputs)?,
            &counts,
        )?))
    })
    .transpose()
}
/// Build the companion of a measuring run at `summary` or `complete`, before anything is installed or
/// returned; `None` at `none`, where nothing of this is computed.
pub(super) fn companion(
    level: &evidence::Level,
    recorded: &Recorded<'_>,
    package_sha256: &str,
    limits: &Limits,
) -> Result<Option<Kept>> {
    evidence::record_if_requested(level.recording, |recording, inputs| {
        #[cfg(test)]
        format_cli::AUDIT.with(|count| count.set((count.get().0 + 1, count.get().1)));
        let parts = parts(inputs, level.origin, recorded, package_sha256, limits)?;
        match recording {
            evidence::Recording::Summary(summary) => {
                let counted = recorded
                    .counted
                    .and_then(|at| recorded.stages.get(at))
                    .map(|converted| converted.run);
                let record = evidence::Record::new(
                    inputs,
                    &parts.producer,
                    parts.operation,
                    &parts.inputs,
                    &parts.outputs,
                );
                Ok(Kept::summary(summary.encode(
                    record,
                    &match recorded.tally {
                        Some(tally) => tallied(inputs, tally),
                        None => counts(inputs, counted, limits)?,
                    },
                )?))
            }
            evidence::Recording::Complete(writer) => parts.write(writer, inputs),
        }
    })
    .transpose()
}

/// Whether a file of a companion's name under the output directory is a companion of `operation`, which a
/// later run of that operation may replace: a run summary, or a record that opens, of that operation.
pub(super) fn own(path: &Path, operation: &str) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    if path.extension().is_some_and(|ext| ext == "json") {
        return metadata.len() <= regen_core::capacity::SUMMARY_BYTES
            && std::fs::read(path)
                .ok()
                .and_then(|bytes| evidence::Summary::operation(&bytes).ok())
                .as_deref()
                == Some(operation);
    }
    #[cfg(feature = "evidence-zip")]
    {
        if metadata.len() > regen_core::capacity::RUN_BYTES {
            return false;
        }
        let mut manifest = Vec::new();
        std::fs::File::open(path)
            .ok()
            .and_then(|file| evidence::read::Archive::open(io::BufReader::new(file)).ok())
            .and_then(|mut archive| archive.read("manifest.json", &mut manifest).ok())
            .is_some()
            && serde_json::from_slice::<Value>(&manifest)
                .is_ok_and(|manifest| manifest.get("operation") == Some(&Value::from(operation)))
    }
    #[cfg(not(feature = "evidence-zip"))]
    false
}
/// The companion of a trace whose product is printed, installed only once that product is formed.
pub(super) struct Pending {
    pub(super) directory: std::path::PathBuf,
    pub(super) companion: Option<Kept>,
    pub(super) level: evidence::Level,
}
impl Pending {
    /// No companion and nothing to say: a command refused before it ran.
    pub(super) fn nothing() -> Self {
        Self {
            directory: std::path::PathBuf::new(),
            companion: None,
            level: evidence::Level {
                name: "none",
                origin: evidence::Origin::Default,
                recording: None,
            },
        }
    }
    /// Install the companion before the product is emitted, and say on standard error which level and companion
    /// the run has; a companion that cannot be installed refuses the command, and nothing is printed.
    pub(super) fn finish(self) -> Result<()> {
        let kept = self.companion.as_ref();
        let installed = install_beside(&self.directory, kept, "regen.trace")?;
        if self.level.recording.is_some() || self.level.origin != evidence::Origin::Default {
            notice!(
                "regen:{}",
                bounded_message(&sentence(&self.level, installed.as_deref().zip(kept)))
            );
        }
        Ok(())
    }
}
/// Install the companion of a run whose product went to standard output under `--output DIR` (the current
/// directory by default), before the product is emitted: written beside its name and renamed over it. Only the
/// companion's own file is replaced, and the other companion of the same operation is removed; a file of
/// either name that is not one is a conflict, named with the directory to choose instead.
pub(super) fn install_beside(
    directory: &Path,
    kept: Option<&Kept>,
    operation: &str,
) -> Result<Option<String>> {
    let Some(kept) = kept else {
        return Ok(None);
    };
    let name = kept.name;
    let dir = directory;
    if !std::fs::symlink_metadata(dir).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(Error::invalid(
            "usage",
            format!(
                "--output {} is not an existing directory",
                directory.display()
            ),
        ));
    }
    let mut previous = None;
    for candidate in COMPANION_FILES {
        let path = dir.join(candidate);
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Ok(_) if own(&path, operation) => {
                if candidate != name {
                    previous = Some(path);
                }
                continue;
            }
            _ => {}
        }
        return Err(Error::invalid(
            "companion_conflict",
            format!(
                "{} exists and is not a record of {operation}; it is left as it is. Choose another directory with --output",
                path.display()
            ),
        ));
    }
    let dest = dir.join(name);
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let staged = dir.join(format!(
        ".regen-companion-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if let Some((old, error)) = replace_companion(&staged, &dest, kept, previous.as_deref())? {
        notice!(
            "regen: warning: installed {}; could not remove {}: {error}. Remove the old companion before using it again.",
            bounded_message(&dest.to_string_lossy()),
            bounded_message(&old.to_string_lossy())
        );
    }
    Ok(Some(dest.to_string_lossy().into_owned()))
}

/// A pre-commit error leaves the destination alone. After rename, only cleanup can remain.
fn replace_companion<'a>(
    staged: &Path,
    dest: &Path,
    source: &Kept,
    previous: Option<&'a Path>,
) -> Result<Option<(&'a Path, io::Error)>> {
    let io = |path: &Path, e: io::Error| {
        Error::new(
            Disposition::ProtocolError,
            "companion_io",
            format!(
                "{}: {e}; check the output directory and available space",
                path.display()
            ),
        )
    };
    let mut file = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(staged)
        .map_err(|e| io(staged, e))?;
    let written = (|| {
        source.copy_to(&mut file)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(staged, dest)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(staged);
        return Err(io(dest, e));
    }
    #[cfg(all(test, feature = "evidence-zip", feature = "toml"))]
    if let Some(old) = previous
        && tests::REPLACE_OLD.take()
    {
        std::fs::remove_file(old).map_err(|e| io(old, e))?;
        std::fs::create_dir(old).map_err(|e| io(old, e))?;
    }
    Ok(previous.and_then(|old| {
        std::fs::remove_file(old)
            .err()
            .filter(|e| e.kind() != io::ErrorKind::NotFound)
            .map(|e| (old, e))
    }))
}

#[cfg(all(test, feature = "evidence-zip", feature = "toml"))]
mod tests {
    //! The writer refuses each rule the contract words for the records of the measuring operations, on records
    //! built from real conversions: each case changes one thing of a record the writer accepts.
    use super::*;
    use regen_formats::Profile;

    type Fallible<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    type Mutation = Box<dyn Fn(&mut Parts<'_>)>;

    thread_local! { pub(super) static REPLACE_OLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

    #[test]
    fn a_staging_collision_is_preserved() -> Fallible<()> {
        let dir = format_cli::Scratch::new()?;
        let staged = dir.0.join(".regen-companion-collision");
        let dest = dir.0.join("regen-evidence.zip");
        std::fs::write(&staged, b"not ours")?;
        let error = replace_companion(&staged, &dest, &Kept::summary(b"new".to_vec()), None)
            .err()
            .ok_or("staging conflict not reported")?;
        assert!(error.message.contains(".regen-companion-collision"));
        assert_eq!(std::fs::read(&staged)?, b"not ours");
        assert!(!dest.exists());
        Ok(())
    }

    #[test]
    fn trace_succeeds_and_reports_both_paths_after_cleanup_failure() -> Fallible<()> {
        const CHILD: &str = "REGEN_TEST_TRACE_CLEANUP_ROOT";
        if let Some(dir) = std::env::var_os(CHILD) {
            std::env::set_current_dir(dir)?;
            let trace = |level: &str| {
                let args = Args::parse(
                    [
                        "trace",
                        "--from",
                        "json",
                        "--to",
                        "toml",
                        "--input",
                        "input.json",
                        "--output",
                        "kept",
                        "--evidence",
                        level,
                    ]
                    .map(str::to_owned)
                    .into(),
                )?;
                dispatch(&args)
            };
            assert_eq!(trace("summary")?.1, 0);
            // Replace the verified old file after the rename, independent of OS permissions.
            REPLACE_OLD.set(true);
            let (product, code) = trace("complete")?;
            product.write()?;
            std::process::exit(i32::from(code));
        }
        let dir = format_cli::Scratch::new()?;
        std::fs::create_dir(dir.0.join("kept"))?;
        std::fs::write(dir.0.join("input.json"), br#"{"rate":42}"#)?;
        let result = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "kept_cli::tests::trace_succeeds_and_reports_both_paths_after_cleanup_failure",
                "--nocapture",
            ])
            .env(CHILD, &dir.0)
            .output()?;
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(0), "{stderr}");
        assert!(
            stderr.lines().any(|line| line.contains("could not remove")
                && COMPANION_FILES
                    .iter()
                    .all(|name| line
                        .contains(Path::new("kept").join(name).to_string_lossy().as_ref()))),
            "{stderr}"
        );
        assert!(dir.0.join("kept/regen-evidence.zip").is_file());
        Ok(())
    }
    fn stage(input: &[u8], from: Profile, to: Profile) -> Fallible<Stage> {
        let limits = Limits::bounded();
        let producer = format_cli::MeasureProducer::new(&limits)?;
        let args = Args::parse(vec!["measure".into()])?;
        producer
            .transform_as(
                &args,
                input,
                from,
                to,
                None,
                &regen_formats::Context::default(),
                &limits,
                true,
                None,
            )
            .map_err(|failure| failure.error.into())
    }
    /// Remove every payload of a stage, and its checks.
    fn drop_stage(parts: &mut Parts<'_>, stage: &str) {
        parts.bodies.retain(|(at, ..)| at != stage);
        parts.run.checks.retain(|check| check.stage != stage);
        parts.run.selection.checks.retain(|[at, _]| at != stage);
    }
    fn body<'p, 'a>(parts: &'p mut Parts<'a>, path: &str) -> Option<&'p mut Cow<'a, [u8]>> {
        parts
            .bodies
            .iter_mut()
            .find(|(_, at, ..)| at == path)
            .map(|(.., body)| body)
    }
    fn unbind(parts: &mut Parts<'_>, role: &str, key: &str) {
        parts
            .run
            .bindings
            .retain(|b| !(b.role == role && b.key == key));
        parts.outputs.retain(|b| !(b.role == role && b.key == key));
    }
    fn bind(parts: &mut Parts<'_>, inputs: &evidence::Inputs, role: &str, key: &str, bytes: &[u8]) {
        parts.run.bindings.push(Binding::new(
            inputs,
            role.into(),
            key.into(),
            Some(bytes.len() as u64),
            sha256(bytes),
        ));
        parts
            .run
            .bindings
            .sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
    }
    fn m(f: impl Fn(&mut Parts<'_>) + 'static) -> Mutation {
        Box::new(f)
    }

    #[test]
    fn the_writer_refuses_each_rule_of_a_measuring_record() -> Fallible<()> {
        let limits = Limits::bounded();
        let input = br#"{"pump":{"rate":42,"name":"p"}}"#;
        let forward = stage(input, Profile::Json, Profile::Toml)?;
        let inverse = stage(&forward.result, Profile::Toml, Profile::Json)?;
        let again = stage(&inverse.result, Profile::Json, Profile::Toml)?;
        let metrics =
            br#"{"format":"regen.transformation-metrics/2","disposition":"completed"}"#.to_vec();
        let member =
            br#"{"format":"regen.transformation-metrics/2","id":"one","disposition":"completed"}"#
                .to_vec();
        let set = serde_json::to_vec(&json!({"format":"regen.transformation-metrics-set/2",
            "population":{"cases":2},"members":[{"id":"one","disposition":"completed","record_sha256":sha256(&member)},
            {"id":"gone","disposition":"dependency_incomplete","record_sha256":null}]}))?;
        let trace = br#"{"format":"regen.element-trace/2"}"#.to_vec();
        let comparison = br#"{"format":"regen.roundtrip/2"}"#.to_vec();
        let main = |role: &'static str, path: &str, bytes: &'static [u8]| Retained {
            stage: "main".into(),
            path: path.into(),
            role,
            key: path.into(),
            bytes,
        };
        let leak = |bytes: Vec<u8>| -> &'static [u8] { Vec::leak(bytes) };
        let (metrics, member, set, trace, comparison) = (
            leak(metrics),
            leak(member),
            leak(set),
            leak(trace),
            leak(comparison),
        );
        let converted = |stage: &str, run, output: Option<&str>| Converted {
            stage: stage.into(),
            run,
            output: output.map(str::to_owned),
        };
        let mut measured = Recorded {
            operation: "regen.measure",
            ..Recorded::default()
        };
        measured.input("source", "input", input);
        measured.file("source", "source", "input");
        measured.options.push(("inverse", json!(true)));
        measured.parameters.destination = Some("result.toml".into());
        measured
            .options
            .push(("inverse_results", json!(["completed", "completed"])));
        measured.output("metrics", "regen-metrics.json", metrics);
        measured
            .retained
            .push(main("metrics", "regen-metrics.json", metrics));
        measured.stages = vec![
            converted("forward", &forward, Some("result.toml")),
            converted("inverse", &inverse, Some("result.json")),
            converted("layer/1/forward", &again, Some("result.toml")),
        ];
        let mut cases = Recorded {
            operation: "regen.measure-set",
            ..Recorded::default()
        };
        cases.input("source", "cases/one/source", input);
        cases.options.push((
            "cases",
            json!([{"id":"one","inverse_results":["completed","completed"],"source":["source","cases/one/source"]},{"id":"gone"}]),
        ));
        cases.options.push(("inverse", json!(true)));
        cases.output("metrics-set", "regen-metrics-set.json", set);
        cases.output("member-metrics", "members/one.metrics.json", member);
        cases
            .retained
            .push(main("metrics-set", "regen-metrics-set.json", set));
        cases.retained.push(Retained {
            stage: "case/0/main".into(),
            path: "case/0/main/regen-metrics.json".into(),
            role: "member-metrics",
            key: "case/0/main/regen-metrics.json".into(),
            bytes: member,
        });
        cases.stages = vec![
            converted("case/0/forward", &forward, Some("result.toml")),
            converted("case/0/inverse", &inverse, Some("result.json")),
            converted("case/0/layer/1/forward", &again, Some("result.toml")),
        ];
        let mut chain = Recorded {
            operation: "regen.trace",
            ..Recorded::default()
        };
        chain.input("source", "steps/0/source", input);
        chain.options.push((
            "steps",
            json!([{"from":"json","to":"toml"},{"from":"toml","to":"json"}]),
        ));
        chain.output("trace", "regen-trace.json", trace);
        chain
            .retained
            .push(main("trace", "regen-trace.json", trace));
        chain.stages = vec![
            converted("layer/0/forward", &forward, Some("result.toml")),
            converted("layer/1/forward", &inverse, Some("result.json")),
        ];
        let mut single = Recorded {
            operation: "regen.trace",
            ..Recorded::default()
        };
        single.input("source", "input", input);
        single.file("source", "source", "input");
        single.output("trace", "regen-trace.json", trace);
        single
            .retained
            .push(main("trace", "regen-trace.json", trace));
        single
            .stages
            .push(converted("forward", &forward, Some("result.toml")));
        let mut trip = Recorded {
            operation: "regen.roundtrip",
            ..Recorded::default()
        };
        trip.input("source", "input", input);
        trip.options.push(("preformat", json!("none")));
        trip.output("roundtrip", "regen-roundtrip.json", comparison);
        trip.output("primary", "forward.toml", &forward.result);
        trip.retained
            .push(main("roundtrip", "regen-roundtrip.json", comparison));
        trip.stages = vec![
            converted("forward", &forward, None),
            converted("inverse", &inverse, None),
        ];
        let records = [
            ("single trace", &single),
            ("measure", &measured),
            ("set", &cases),
            ("trace", &chain),
            ("roundtrip", &trip),
        ];
        // (record, rule, mutation, what the refusal says)
        let rules: Vec<(&str, &str, Mutation, &str)> = vec![
            (
                "single trace",
                "forward stage",
                m(|p| drop_stage(p, "forward")),
                "keeps its conversion's forward stage",
            ),
            (
                "measure",
                "one metrics report in bare main",
                m(|p| p.bodies.retain(|b| b.2 != "metrics")),
                "declare one metrics for this operation",
            ),
            (
                "measure",
                "the metrics report at its fixed path",
                m(|p| {
                    if let Some(b) = p.bodies.iter_mut().find(|b| b.2 == "metrics") {
                        b.1 = "metrics.json".into()
                    }
                }),
                "use the required native path for the member role",
            ),
            (
                "measure",
                "a report role only in its operation's stage",
                m(|p| {
                    if let Some(b) = p.bodies.iter_mut().find(|b| b.2 == "metrics") {
                        b.0 = "forward".into();
                        b.1 = "forward/regen-metrics.json".into()
                    }
                }),
                "does not belong to this operation",
            ),
            (
                "measure",
                "a completed conversion keeps its five format roles",
                m(|p| p.bodies.retain(|b| b.1 != "forward/format-provenance.json")),
                "completed conversion needs one inventory",
            ),
            (
                "measure",
                "a measurement stage keeps its converted output",
                m(|p| {
                    p.bodies
                        .retain(|b| !(b.0 == "inverse" && b.2 == "converted-output"))
                }),
                "retain the converted output for a completed measurement or trace stage",
            ),
            (
                "measure",
                "the converted output is the stage's primary output",
                m(|p| {
                    if let Some(b) = body(p, "forward/result.toml") {
                        *b = Cow::Owned(b"changed = 1\n".to_vec())
                    }
                }),
                "differs from its stage's binding",
            ),
            (
                "measure",
                "a retained format record is the one its stage binds",
                m(|p| {
                    if let Some(b) = body(p, "layer/1/forward/format-inventory.json") {
                        let mut v = b.to_vec();
                        v.push(b' ');
                        *b = Cow::Owned(v)
                    }
                }),
                "differ",
            ),
            (
                "measure",
                "each check's observation resolves in its stage",
                m(|p| {
                    p.bodies
                        .retain(|b| b.1 != "inverse/native-observation.json")
                }),
                "",
            ),
            (
                "measure",
                "a stage's compact rows name its own invocation",
                m(|p| {
                    p.run
                        .bindings
                        .retain(|b| !(b.role == "invocation" && b.key == "forward/serialize"))
                }),
                "",
            ),
            (
                "measure",
                "every retained member is bound in its stage",
                m(|p| unbind(p, "metrics", "regen-metrics.json")),
                "has no binding of its role in its stage",
            ),
            (
                "set",
                "a member per attempted case, its digest the case record's",
                m(|p| {
                    if let Some(b) = body(p, "case/0/main/regen-metrics.json") {
                        *b = Cow::Owned(b"{}".to_vec())
                    }
                }),
                "case metrics role or digest mismatch",
            ),
            (
                "set",
                "the population counts every case",
                m(|p| {
                    if let Some(b) = body(p, "regen-metrics-set.json") {
                        *b = Cow::Owned(
                            String::from_utf8_lossy(b)
                                .replace("\"cases\":2", "\"cases\":3")
                                .into_bytes(),
                        )
                    }
                }),
                "measurement case population mismatch",
            ),
            (
                "set",
                "a member without a record digest is an unread case",
                m(|p| {
                    if let Some(b) = body(p, "regen-metrics-set.json") {
                        *b = Cow::Owned(
                            String::from_utf8_lossy(b)
                                .replace("dependency_incomplete", "completed")
                                .into_bytes(),
                        )
                    }
                }),
                "a set member without a record digest is an unread case",
            ),
            (
                "set",
                "a measured case keeps its metrics in its stage",
                m(|p| p.bodies.retain(|b| b.2 != "member-metrics")),
                "measurement case population mismatch",
            ),
            (
                "set",
                "a set's report only in a set",
                m(|p| {
                    if let Some(b) = p.bodies.iter_mut().find(|b| b.2 == "member-metrics") {
                        b.2 = "metrics"
                    }
                }),
                "does not belong to this operation",
            ),
            (
                "trace",
                "one trace report in bare main",
                m(|p| p.bodies.retain(|b| b.2 != "trace")),
                "declare one trace for this operation",
            ),
            (
                "trace",
                "a chain's stage keeps its five format roles",
                m(|p| {
                    p.bodies
                        .retain(|b| b.1 != "layer/1/forward/format-source-units.json")
                }),
                "completed conversion needs one inventory",
            ),
            (
                "measure",
                "a converted output is at its stage's native destination",
                m(|p| {
                    if let Some(b) = p.bodies.iter_mut().find(|b| b.1 == "forward/result.toml") {
                        b.1 = "forward/chosen.toml".into();
                    }
                }),
                "a converted output is not at its stage's native destination",
            ),
            (
                "set",
                "an unread case has no stage",
                m(|p| {
                    p.bodies.retain(|b| b.2 != "member-metrics");
                    if let Some(b) = body(p, "regen-metrics-set.json") {
                        *b = Cow::Owned(
                            String::from_utf8_lossy(b)
                                .replacen(
                                    r#"{"id":"one","disposition":"completed","record_sha256":"#,
                                    r#"{"id":"one","disposition":"dependency_incomplete","was":"#,
                                    1,
                                )
                                .into_bytes(),
                        );
                    }
                }),
                "a set member without a record digest is an unread case",
            ),
            (
                "measure",
                "a completed measurement keeps its forward stage",
                m(|p| drop_stage(p, "forward")),
                "a completed measurement keeps its conversion's forward stage",
            ),
            (
                "measure",
                "inverse stage",
                m(|p| drop_stage(p, "inverse")),
                "missing completed conversion stage inverse",
            ),
            (
                "measure",
                "reconstruction stage",
                m(|p| drop_stage(p, "layer/1/forward")),
                "missing completed conversion stage layer/1/forward",
            ),
            (
                "trace",
                "first chain step",
                m(|p| drop_stage(p, "layer/0/forward")),
                "missing completed conversion stage layer/0/forward",
            ),
            (
                "trace",
                "second chain step",
                m(|p| drop_stage(p, "layer/1/forward")),
                "missing completed conversion stage layer/1/forward",
            ),
            (
                "measure",
                "selected destination",
                m(|p| p.run.selection.parameters.destination = Some("other.toml".into())),
                "selected destination differs",
            ),
            (
                "set",
                "read case marked unread",
                m(|p| {
                    if let Some(b) = body(p, "regen-metrics-set.json") {
                        *b = Cow::Owned(
                            String::from_utf8_lossy(b)
                                .replace("\"completed\"", "\"dependency_incomplete\"")
                                .into_bytes(),
                        );
                    }
                }),
                "attempted case selection, row and retained metrics disagree",
            ),
            (
                "set",
                "a completed case keeps its forward stage",
                m(|p| drop_stage(p, "case/0/forward")),
                "a completed case keeps its conversion's forward stage",
            ),
            (
                "set",
                "a completed case inverse is retained",
                m(|p| drop_stage(p, "case/0/inverse")),
                "missing completed conversion stage case/0/inverse",
            ),
            (
                "set",
                "a completed case reconstruction conversion is retained",
                m(|p| drop_stage(p, "case/0/layer/1/forward")),
                "missing completed conversion stage case/0/layer/1/forward",
            ),
            (
                "roundtrip",
                "a round trip's stages are the selected ones",
                m(|p| {
                    p.bodies.push((
                        "preformat".into(),
                        "preformat/extra.json".into(),
                        "metrics-extra",
                        Cow::Borrowed(b"{}"),
                    ));
                    p.bodies.sort_by(|a, b| {
                        (a.0.as_bytes(), a.1.as_bytes()).cmp(&(b.0.as_bytes(), b.1.as_bytes()))
                    });
                }),
                "a roundtrip stage that was not selected",
            ),
            (
                "roundtrip",
                "a round trip's stages keep no converted output",
                m(|p| {
                    p.bodies.push((
                        "forward".into(),
                        "forward/result.toml".into(),
                        "converted-output",
                        Cow::Borrowed(b"x"),
                    ));
                    p.bodies.sort_by(|a, b| {
                        (a.0.as_bytes(), a.1.as_bytes()).cmp(&(b.0.as_bytes(), b.1.as_bytes()))
                    });
                }),
                "a roundtrip delivers its outputs and keeps no converted output",
            ),
            (
                "measure",
                "a supplied pair has no stage beside main",
                m(|p| {
                    if let Some(options) = p.run.selection.parameters.options.as_mut() {
                        options.push(["candidate".into(), "[\"source\",\"candidate\"]".into()]);
                        options.sort();
                    }
                }),
                "inverse_results must name the actual inverse and reconstruction outcomes",
            ),
            (
                "trace",
                "a trace's stage keeps its converted output",
                m(|p| {
                    p.bodies
                        .retain(|b| !(b.0 == "layer/1/forward" && b.2 == "converted-output"))
                }),
                "retain the converted output for a completed measurement or trace stage",
            ),
            (
                "roundtrip",
                "one comparison report in bare main",
                m(|p| p.bodies.retain(|b| b.2 != "roundtrip")),
                "declare one roundtrip for this operation",
            ),
            (
                "roundtrip",
                "the forward and inverse stages, each with its inventory",
                m(|p| drop_stage(p, "inverse")),
                "missing selected roundtrip stage",
            ),
            (
                "roundtrip",
                "the selected preformat stage",
                m(|p| {
                    if let Some(o) = p
                        .run
                        .selection
                        .parameters
                        .options
                        .as_mut()
                        .and_then(|o| o.iter_mut().find(|[n, _]| n == "preformat"))
                    {
                        o[1] = "\"native\"".into()
                    }
                }),
                "missing selected roundtrip stage",
            ),
        ];
        record_if_requested_complete(|writer, inputs| {
            let mut opened = 0;
            for (name, recorded) in &records {
                let parts = parts(
                    inputs,
                    evidence::Origin::Explicit,
                    recorded,
                    &sha256(b"producer"),
                    &limits,
                )?;
                let archive = parts.write(writer, inputs)?;
                let Payload::Archive { file, .. } = &archive.payload else {
                    return Err("expected a file-backed archive".into());
                };
                evidence::read::Archive::open(io::BufReader::new(file))
                    .map_err(|e| format!("{name}: {e}"))?;
                opened += 1;
            }
            assert_eq!(opened, records.len());
            for (name, rule, mutation, refusal) in &rules {
                let recorded = records
                    .iter()
                    .find(|(known, _)| known == name)
                    .map(|(_, r)| *r)
                    .ok_or("record")?;
                let mut parts = parts(
                    inputs,
                    evidence::Origin::Explicit,
                    recorded,
                    &sha256(b"producer"),
                    &limits,
                )?;
                mutation(&mut parts);
                parts.bodies.sort_by(|a, b| {
                    (a.0.as_bytes(), a.1.as_bytes()).cmp(&(b.0.as_bytes(), b.1.as_bytes()))
                });
                let refused = parts
                    .write(writer, inputs)
                    .err()
                    .ok_or_else(|| format!("{name}: {rule}: the writer accepted it"))?;
                assert!(
                    refused.message.contains(refusal),
                    "{name}: {rule}: {}",
                    refused.message
                );
            }
            // A retained member whose role the run binds nowhere in its stage, beside a measurement's conversion.
            let mut parts = parts(
                inputs,
                evidence::Origin::Explicit,
                &measured,
                &sha256(b"producer"),
                &limits,
            )?;
            parts.bodies.push((
                "forward".into(),
                "forward/extra.json".into(),
                "metrics-extra",
                Cow::Borrowed(b"{}"),
            ));
            parts.bodies.sort_by(|a, b| {
                (a.0.as_bytes(), a.1.as_bytes()).cmp(&(b.0.as_bytes(), b.1.as_bytes()))
            });
            let refused = parts
                .write(writer, inputs)
                .err()
                .ok_or("an unbound member was accepted")?;
            assert!(
                refused
                    .message
                    .contains("has no binding of its role in its stage"),
                "{}",
                refused.message
            );
            // A case recorded as not read whose source the run binds.
            let mut parts = super::parts(
                inputs,
                evidence::Origin::Explicit,
                &cases,
                &sha256(b"producer"),
                &limits,
            )?;
            bind(&mut parts, inputs, "source", "cases/gone/source", b"{}");
            let refused = parts
                .write(writer, inputs)
                .err()
                .ok_or("an unread case with a bound source was accepted")?;
            assert!(
                refused
                    .message
                    .contains("a set member without a record digest is an unread case"),
                "{}",
                refused.message
            );
            // Two primary rows in the stage of a converted output.
            let mut parts = super::parts(
                inputs,
                evidence::Origin::Explicit,
                &measured,
                &sha256(b"producer"),
                &limits,
            )?;
            bind(&mut parts, inputs, "primary", "forward/other", b"x");
            let refused = parts
                .write(writer, inputs)
                .err()
                .ok_or("two primary rows were accepted")?;
            assert!(
                refused.message.contains("exactly one primary binding"),
                "{}",
                refused.message
            );
            Ok(())
        })
    }
    /// A measurement counts decisions without opening any backing record stream.
    #[test]
    fn only_a_complete_measurement_opens_backing_record_streams() -> Fallible<()> {
        let directory =
            std::env::temp_dir().join(format!("regen-kept-audit-{}", std::process::id()));
        std::fs::create_dir(&directory)?;
        std::fs::write(
            directory.join("input.json"),
            br#"{"pump":{"rate":42,"name":"p"}}"#,
        )?;
        let root = directory.to_str().ok_or("path")?.to_owned();
        let begun = |command: &[&str], level: &str, out: &str| -> Fallible<u64> {
            let mut words: Vec<String> = command.iter().map(|w| (*w).to_owned()).collect();
            words.extend(
                [
                    "--root",
                    &root,
                    "--output",
                    out,
                    "--evidence",
                    level,
                    "--json",
                ]
                .map(str::to_owned),
            );
            let args = Args::parse(words)?;
            format_cli::AUDIT.set((0, 0));
            let (result, code) = match command.first().copied().unwrap_or_default() {
                "roundtrip" => format_cli::roundtrip(&args, &Limits::bounded())?,
                _ => measure_cli::run(&args, &Limits::bounded())?,
            };
            assert_eq!(code, 0, "{result}");
            Ok(format_cli::AUDIT.get().0)
        };
        let trip = [
            "roundtrip",
            "--from",
            "json",
            "--via",
            "toml",
            "--input",
            "input.json",
        ];
        assert_eq!(begun(&trip, "none", "trip-none")?, 0);
        assert!(
            begun(&trip, "complete", "trip-complete")? > 1,
            "a kept round trip records both stages"
        );
        let measure = [
            "measure",
            "--from",
            "json",
            "--to",
            "toml",
            "--input",
            "input.json",
            "--inverse",
        ];
        assert_eq!(begun(&measure, "none", "measure-none")?, 0);
        assert_eq!(begun(&measure, "summary", "measure-summary")?, 0);
        assert!(begun(&measure, "complete", "measure-complete")? > 1);
        std::fs::remove_dir_all(&directory)?;
        Ok(())
    }
    /// A measurement and a round trip interrupted between the installer's two renames: the output is absent and
    /// the previous generation retained, the next run is refused naming the recovery, and the documented recovery
    /// puts one whole generation back.
    #[test]
    fn an_interruption_between_the_renames_is_recovered_whole() -> Fallible<()> {
        use build::host::{InstallPoint, RecoveryAction};
        let commands: [&[&str]; 2] = [
            &[
                "measure",
                "--from",
                "json",
                "--to",
                "toml",
                "--input",
                "input.json",
                "--inverse",
            ],
            &[
                "roundtrip",
                "--from",
                "json",
                "--via",
                "toml",
                "--input",
                "input.json",
            ],
        ];
        for (at, command) in commands.into_iter().enumerate() {
            for level in ["none", "complete"] {
                let directory = std::env::temp_dir().join(format!(
                    "regen-kept-interrupt-{}-{at}-{level}",
                    std::process::id()
                ));
                std::fs::create_dir(&directory)?;
                std::fs::write(directory.join("input.json"), br#"{"a":[1,2,3]}"#)?;
                let root = directory.to_str().ok_or("path")?.to_owned();
                let run = || -> Fallible<(Value, u8)> {
                    let mut words: Vec<String> = command.iter().map(|w| (*w).to_owned()).collect();
                    words.extend(
                        [
                            "--root",
                            &root,
                            "--output",
                            "out",
                            "--evidence",
                            level,
                            "--json",
                        ]
                        .map(str::to_owned),
                    );
                    let args = Args::parse(words)?;
                    Ok(match command.first().copied().unwrap_or_default() {
                        "roundtrip" => format_cli::roundtrip(&args, &Limits::bounded())?,
                        _ => measure_cli::run(&args, &Limits::bounded())?,
                    })
                };
                let tree = |name: &str| -> Fallible<Vec<(String, Vec<u8>)>> {
                    let mut found = Vec::new();
                    let base = directory.join(name);
                    let mut pending = vec![base.clone()];
                    while let Some(at) = pending.pop() {
                        for entry in std::fs::read_dir(&at)? {
                            let path = entry?.path();
                            if path.is_dir() {
                                pending.push(path);
                            } else {
                                let name = path.strip_prefix(&base)?.to_string_lossy().into_owned();
                                found.push((name, std::fs::read(&path)?));
                            }
                        }
                    }
                    found.sort();
                    Ok(found)
                };
                assert_eq!(run()?.1, 0);
                let previous = tree("out")?;
                std::fs::write(directory.join("input.json"), br#"{"a":[4]}"#)?;
                format_cli::INTERRUPT.set(Some(InstallPoint::AfterOldRename));
                let interrupted = run();
                format_cli::INTERRUPT.set(None);
                let (report, code) = interrupted?;
                assert_ne!(code, 0, "{report}");
                assert!(report.get("evidence").is_none(), "{report}");
                assert!(!directory.join("out").exists());
                assert_eq!(tree(".regen-old-out")?, previous);
                let (report, code) = run()?;
                assert_ne!(code, 0, "{report}");
                assert!(report.to_string().contains("recovery_required"), "{report}");
                let host = HostRoot::authorize(&directory)?;
                host.recover("out", RecoveryAction::RestoreOld, &Limits::bounded())?;
                assert_eq!(tree("out")?, previous);
                host.recover("out", RecoveryAction::Cleanup, &Limits::bounded())?;
                assert_eq!(run()?.1, 0);
                println!(
                    "{}, {level}: interrupted after the old rename, refused next with recovery_required, restored whole",
                    command.first().copied().unwrap_or_default()
                );
                std::fs::remove_dir_all(&directory)?;
            }
        }
        Ok(())
    }
    fn record_if_requested_complete(
        f: impl FnOnce(evidence::Complete, &evidence::Inputs) -> Fallible<()>,
    ) -> Fallible<()> {
        evidence::record_if_requested(evidence::Recording::parse("complete")?, |level, inputs| {
            let evidence::Recording::Complete(writer) = level else {
                return Err("not complete".into());
            };
            f(writer, inputs)
        })
        .ok_or("no level")?
    }
}
