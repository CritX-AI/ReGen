// SPDX-License-Identifier: Apache-2.0
//! One format transformation, measured: its record and its trace step. In run
//! mode the links are the adapter's own disposition records, located in the
//! host's reading of both artifacts; in pair mode there are no records and the
//! links are the elements found at the same complete semantic address. A pair
//! needs no conversion of this build: either side may be any format it reads,
//! or a format it cannot read whose elements the caller lists. A number that
//! rests on such a list is stated as declared, never as the host's finding.
use super::elements;
use super::layer::{self, Side};
use super::record::*;
use super::table;
use super::trace::{self, Link, Terminal, Units};
use super::{Bound, Measured, Pair, PairSide, Reading, Refusal, Retained, Run, Subject, clip};
use crate::rules::{Table, TableEffect};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{
        Binding, Digest, Disposition, EquivalencePolicy, EquivalencePolicyAbsence,
        EquivalencePolicyDatetime, EquivalencePolicyMultiplicity, EquivalencePolicyNan,
        EquivalencePolicyNegativeZero, EquivalencePolicyNumber, EquivalencePolicyObjectOrder,
        EquivalencePolicyRecordOrder, EquivalencePolicyTrivia, EquivalencePolicyUnicode, Id,
        Limits, Version,
    },
};
use std::collections::{BTreeMap, BTreeSet};

struct RecordedSpan {
    start: u64,
    end: u64,
}
struct RecordedUnit {
    universe: String,
    span: Option<RecordedSpan>,
    occurrence: u64,
    path: Vec<String>,
}
struct RecordedPolicy {
    id: String,
}
/// One row of a dispositions record, as either form states it (`records::dispositions`).
struct Disposed {
    unit: RecordedUnit,
    disposition: String,
    outputs: Vec<RecordedUnit>,
    policy: Option<RecordedPolicy>,
    reason: String,
}
impl From<crate::records::Unit> for RecordedUnit {
    fn from(unit: crate::records::Unit) -> Self {
        Self {
            universe: layer::universe_name(unit.universe).to_owned(),
            span: unit.span.map(|(start, end)| RecordedSpan { start, end }),
            occurrence: unit.occurrence,
            path: unit.path,
        }
    }
}
impl From<crate::records::Disposed> for Disposed {
    fn from(row: crate::records::Disposed) -> Self {
        Self {
            unit: row.unit.into(),
            disposition: row.disposition,
            outputs: row.outputs.into_iter().map(RecordedUnit::from).collect(),
            policy: row.policy.map(|id| RecordedPolicy { id }),
            reason: row.reason,
        }
    }
}

/// The relation value fidelity is checked under: decoded scalars, numbers by their exact lexeme.
pub(crate) const VALUE_RELATION: &str = "decoded-exact-number";
/// The relation between two sides no native comparison joins, or one of which is a supplied list: the
/// same class and the same canonical text (decoded strings and names, exact lexemes of numbers and datetimes).
pub(crate) const CANON_RELATION: &str = "canonical-text";
const UNLISTED: &str = "The elements of a format this build cannot read are a supplied list; that it is complete cannot be checked. The parts are what the host checked of it against the bytes.";
/// The caveat of a record whose ReqIF side has `LOCAL-REF`s naming no element of it, followed by their number.
pub(crate) const UNRESOLVED: &str = "unresolved_references:";
pub(crate) fn exact_policy() -> EquivalencePolicy<'static> {
    EquivalencePolicy {
        id: &Binding {
            id: &Id("regen-measure-exact-values"),
            version: &Version("1.0.0"),
            sha256: &Digest("6d6561737572652d65786163742d76616c7565732d706f6c6963792d76312e30"),
        },
        object_order: EquivalencePolicyObjectOrder::Significant,
        number: EquivalencePolicyNumber::ExactSpelling,
        negative_zero: EquivalencePolicyNegativeZero::Distinct,
        nan: EquivalencePolicyNan::KindEqual,
        unicode: EquivalencePolicyUnicode,
        absence: EquivalencePolicyAbsence,
        record_order: EquivalencePolicyRecordOrder,
        multiplicity: EquivalencePolicyMultiplicity,
        trivia: EquivalencePolicyTrivia::Ignored,
        datetime: EquivalencePolicyDatetime::TypedComponents,
        allowed_losses: &[],
    }
}
fn artifact(side: &PairSide<'_>, role: &str) -> Artifact {
    Artifact {
        id: side.artifact.to_owned(),
        label: Some(clip(side.label, 80)),
        role: role.to_owned(),
        profile: Some(side.profile().to_owned()),
        media_type: side.media_type.to_owned(),
        bytes: side.bytes.len() as u64,
        sha256: regen_core::sha256(side.bytes),
    }
}
/// A measured step, however its sides came to be read.
struct Frame<'a> {
    id: &'a str,
    label: &'a str,
    operation: &'a str,
    /// The conversion mode, or the id of the candidate's own table; a supplied pair may name neither.
    conversion: Option<&'a str>,
    source: PairSide<'a>,
    target: Option<PairSide<'a>>,
    table: Option<&'a Table>,
    /// The supplied pair, where no adapter of this build ran.
    pair: Option<&'a Pair<'a>>,
}
impl Frame<'_> {
    fn adapter(&self) -> &str {
        self.conversion.unwrap_or("supplied-pair")
    }
    fn no_table(&self) -> String {
        match (self.conversion, self.pair) {
            (Some(conversion), None) => table::no_table(conversion),
            (Some(conversion), Some(_)) => format!("{}; supply the candidate's own table to measure its rules", table::no_table(conversion)),
            (None, _) => "this build declares no conversion between the two formats and no rule table was supplied".to_owned(),
        }
    }
    /// The evidence a supplied pair rests on beside the two artifacts.
    fn supplied(&self) -> Vec<Evidence> {
        let Some(pair) = self.pair else {
            return Vec::new();
        };
        let mut evidence: Vec<Evidence> = Vec::new();
        for (role, side) in [
            ("source_elements", &pair.source),
            ("output_elements", &pair.target),
        ] {
            if let Reading::Listed(list) = side.reading {
                evidence.push(Evidence::supplied(
                    role,
                    list.id,
                    list.bytes,
                    &list.value.supplied_by,
                ));
            }
        }
        if let Some(table) = pair.table {
            evidence.push(Evidence::of("rule_table", table.id, table.bytes));
        }
        if let Some(claims) = pair.claims {
            evidence.push(Evidence::supplied(
                "rule_trace",
                claims.id,
                claims.bytes,
                &claims.value.supplied_by,
            ));
        }
        for model in [pair.source_model, pair.target_model].into_iter().flatten() {
            evidence.push(Evidence::of("format_model", model.id, model.bytes));
        }
        let mut seen = BTreeSet::new();
        evidence.retain(|entry| seen.insert(entry.id.clone()));
        evidence
    }
}
/// Read one side: with the format's own parser, or as the caller's list of it.
fn reading<T>(
    side: &PairSide<'_>,
    context: &crate::Context<'_>,
    grouped: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
    visit: impl FnOnce(&Side<'_>) -> Result<T>,
) -> Result<T> {
    match side.reading {
        Reading::Host(profile) => layer::read(
            &Bound {
                layer: side.layer,
                artifact: side.artifact,
                label: side.label,
                role: side.role,
                rank: side.rank,
                lane: side.lane,
                profile,
                media_type: side.media_type,
                bytes: side.bytes,
            },
            context,
            grouped,
            limits,
            cancel,
            visit,
        ),
        Reading::Listed(list) => elements::side(side, list.value, visit),
    }
}
/// A metric that rests on a supplied list says so: it names the list where it named the bytes, and it is declared, not checked.
fn rest_on_lists(metrics: &mut [Metric], source: bool, output: bool) {
    for metric in metrics.iter_mut().filter(|metric| {
        !matches!(
            metric.id.as_str(),
            "accounting.reconciled" | "size.source_bytes" | "size.target_bytes"
        )
    }) {
        let mut rests = false;
        for entry in &mut metric.from {
            if (source && entry == "source_bytes") || (output && entry == "output_bytes") {
                *entry = entry.replace("_bytes", "_elements");
                rests = true;
            }
        }
        if rests && metric.checked_by == "host" {
            metric.checked_by = "declared".to_owned();
        }
    }
}
/// Whether two linked leaves hold the same value; `None` where this build has no relation to decide it. The value
/// alone: whether the address is the same is stated apart, and a value its conversion moved is linked across two.
fn same_value(
    a: &Side<'_>,
    from: usize,
    b: &Side<'_>,
    to: usize,
    policy: &EquivalencePolicy<'_>,
    cancel: &dyn Cancellation,
) -> Option<bool> {
    // A member name linked with a value, or a value with a name: the same where their text is.
    if (a.class(from) == "name") != (b.class(to) == "name") {
        let text = a.canonical(from);
        return Some(text.is_some() && text == b.canonical(to));
    }
    match (&a.index, &b.index) {
        (Some(left), Some(right)) if left.comparable(right) => left
            .compare_anywhere(from, right, to, policy, true, cancel)
            .ok(),
        _ => {
            let value = a.canonical(from);
            Some(a.class(from) == b.class(to) && value.is_some() && value == b.canonical(to))
        }
    }
}
/// The models a candidate's table is read against: supplied, or this build's own for a side it reads.
fn models(pair: &Pair<'_>) -> (Option<crate::model::Model>, Option<crate::model::Model>) {
    let of = |supplied: Option<super::Supplied<'_, crate::model::Model>>,
              side: &PairSide<'_>,
              peer: &PairSide<'_>| {
        supplied.map(|model| model.value.clone()).or_else(|| {
            side.host()
                .and_then(|profile| crate::model::declared_beside(profile, peer.host()))
        })
    };
    (
        of(pair.source_model, &pair.source, &pair.target),
        of(pair.target_model, &pair.target, &pair.source),
    )
}
/// What a supplied pair must agree on before anything is counted.
fn consistent(pair: &Pair<'_>) -> Result<()> {
    if let Some(table) = pair.table {
        let table = table.value;
        table.check()?;
        if table.source != pair.source.profile() || table.target != pair.target.profile() {
            return Err(Error::invalid(
                "rule_table",
                format!(
                    "the table converts {} to {}, the pair is {} to {}",
                    table.source,
                    table.target,
                    pair.source.profile(),
                    pair.target.profile()
                ),
            ));
        }
        if let Some(claims) = pair.claims {
            // A trace names its table by the digest of the bytes it was supplied as, or of its canonical serialization as `regen rules --check` prints it.
            if claims.value.table_sha256 != table.sha256()
                && claims.value.table_sha256
                    != regen_core::sha256(pair.table.map_or(&[][..], |table| table.bytes))
            {
                return Err(Error::invalid(
                    "rule_trace",
                    "the rule trace names another table: table_sha256 is not the digest of the supplied table",
                ));
            }
            if let Some(claim) = claims
                .value
                .claims
                .iter()
                .find(|claim| claim.rule as usize >= table.rules.len())
            {
                return Err(Error::invalid(
                    "rule_trace",
                    format!(
                        "a claim names rule {}, and the table holds {}",
                        claim.rule,
                        table.rules.len()
                    ),
                ));
            }
        }
    } else if pair.claims.is_some() {
        return Err(Error::invalid(
            "rule_trace",
            "a rule trace refers to a supplied rule table; supply the table it names",
        ));
    }
    for (model, side, peer, name) in [
        (pair.source_model, &pair.source, &pair.target, "source"),
        (pair.target_model, &pair.target, &pair.source, "target"),
    ] {
        let Some(model) = model else { continue };
        match side.reading {
            Reading::Listed(list) => list.value.conforms(model.value)?,
            Reading::Host(profile)
                if crate::model::declared_beside(profile, peer.host()).is_some() =>
            {
                return Err(Error::invalid(
                    "format_model",
                    format!(
                        "this build declares the model of {}; a supplied {name} model is for a format it declares none for",
                        profile.id()
                    ),
                ));
            }
            Reading::Host(profile) if model.value.profile != profile.id() => {
                return Err(Error::invalid(
                    "format_model",
                    format!(
                        "the supplied {name} model describes {}, the {name} is {}",
                        model.value.profile,
                        profile.id()
                    ),
                ));
            }
            Reading::Host(_) => {}
        }
    }
    Ok(())
}
/// The total length of a set of byte ranges, counting shared bytes once.
fn union(mut spans: Vec<(usize, usize)>) -> u64 {
    spans.sort_unstable();
    let (mut total, mut last) = (0, 0);
    for (start, end) in spans {
        let start = start.max(last);
        if end > start {
            total += end - start;
            last = end;
        }
    }
    total as u64
}
/// How many bytes lie inside exactly one of the ranges.
fn exactly_once(spans: &[(usize, usize)]) -> u64 {
    let mut edges: Vec<(usize, i64)> = spans
        .iter()
        .flat_map(|(start, end)| [(*start, 1), (*end, -1)])
        .collect();
    edges.sort_unstable();
    let (mut total, mut depth, mut last) = (0, 0i64, 0);
    for (at, change) in edges {
        if depth == 1 {
            total += at - last;
        }
        (depth, last) = (depth + change, at);
    }
    total as u64
}
/// Units that are not elements and were not carried, counted together.
struct Lost {
    universe: String,
    label: String,
    state: &'static str,
    rule: Option<usize>,
    count: u64,
    bytes: Option<u64>,
    reason: String,
    policy: Option<String>,
}
fn end_state(disposition: &str) -> &'static str {
    match disposition {
        "excluded" => "excluded",
        "consumed" => "consumed",
        "failed" => "failed",
        _ => "unknown",
    }
}
fn universe_words(universe: &str) -> String {
    universe.replace('_', " ")
}
const PAIR_REASON: &str = "Pair mode: no disposition record states what became of these units.";

/// Measure one completed conversion.
pub fn conversion(
    subject: &Subject<'_>,
    run: Option<&Run<'_>>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    conversion_in(subject, run, &crate::Context::default(), limits, cancel)
}
/// [`conversion`] under the resources of the run: both artifacts are read under them.
pub fn conversion_in(
    subject: &Subject<'_>,
    run: Option<&Run<'_>>,
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    conversion_with(subject, run, None, context, limits, cancel)
}
/// [`conversion_in`] for a run whose records are compact: `units` are the unit tables its dispositions and its
/// provenance refer to, the source's and then the output's. Either form of the records gives the same numbers.
pub fn conversion_with(
    subject: &Subject<'_>,
    run: Option<&Run<'_>>,
    units: Option<&[Retained<'_>; 2]>,
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    let target = subject
        .target
        .as_ref()
        .ok_or_else(|| Error::invalid("measure_subject", "a completed conversion has an output"))?;
    let table = crate::rules::adapter(subject.conversion, subject.source.profile, target.profile)
        .map(Table::of);
    let frame = Frame {
        id: subject.id,
        label: subject.label,
        operation: subject.operation,
        conversion: Some(subject.conversion),
        source: PairSide::of(&subject.source),
        target: Some(PairSide::of(target)),
        table: table.as_ref(),
        pair: None,
    };
    // A conversion with a requirements format records every artifact with grouped leaves and syntax; read both as recorded.
    // A compact run above the size of per-unit records records every format so (`records::PER_UNIT_SOURCE_BYTES`).
    let grouped = crate::is_requirements(subject.source.profile)
        || crate::is_requirements(target.profile)
        || (run.is_some_and(|run| crate::records::is_compact(run.dispositions.bytes))
            && subject.source.bytes.len() > crate::records::PER_UNIT_SOURCE_BYTES);
    reading(&frame.source, context, grouped, limits, cancel, |a| {
        reading(
            &PairSide::of(target),
            context,
            grouped,
            limits,
            cancel,
            |b| measure(&frame, a, b, run, units, limits, cancel),
        )
    })
}
/// The table a supplied pair is read against: the candidate's own, or this build's where the pair is one of its conversions.
fn pair_table(pair: &Pair<'_>) -> Option<Table> {
    match (
        pair.table,
        pair.conversion,
        pair.source.host(),
        pair.target.host(),
    ) {
        (Some(table), ..) => Some(table.value.clone()),
        (None, Some(mode), Some(source), Some(target)) => {
            crate::rules::adapter(mode, source, target).map(Table::of)
        }
        _ => None,
    }
}
fn pair_frame<'a>(pair: &'a Pair<'a>, table: Option<&'a Table>) -> Frame<'a> {
    Frame {
        id: pair.id,
        label: pair.label,
        operation: pair.operation,
        conversion: pair
            .table
            .map(|table| table.value.id.as_str())
            .or(pair.conversion),
        source: pair.source,
        target: Some(pair.target),
        table,
        pair: Some(pair),
    }
}
/// Measure a supplied pair: a source and a candidate output, each read by this build or listed by the caller.
pub fn pair(pair: &Pair<'_>, limits: &Limits, cancel: &dyn Cancellation) -> Result<Measured> {
    pair_in(pair, &crate::Context::default(), limits, cancel)
}
/// [`pair`] under the resources the two artifacts are read with.
pub fn pair_in(
    pair: &Pair<'_>,
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    consistent(pair)?;
    let table = pair_table(pair);
    let frame = pair_frame(pair, table.as_ref());
    let grouped = [pair.source.host(), pair.target.host()]
        .into_iter()
        .flatten()
        .any(crate::is_requirements);
    reading(&pair.source, context, grouped, limits, cancel, |a| {
        reading(&pair.target, context, grouped, limits, cancel, |b| {
            measure(&frame, a, b, None, None, limits, cancel)
        })
    })
}
fn measure(
    frame: &Frame<'_>,
    a: &Side<'_>,
    b: &Side<'_>,
    run: Option<&Run<'_>>,
    units: Option<&[Retained<'_>; 2]>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    let (table, target) = (
        frame.table,
        frame.target.as_ref().expect("checked by the caller"),
    );
    let step_id = frame.id;
    // The candidate's own table and its own account of the rules it followed.
    let own = frame.pair.is_some_and(|pair| pair.table.is_some());
    let claims = frame.pair.and_then(|pair| pair.claims);
    let (mut claimed, mut misfits): (BTreeMap<usize, usize>, Vec<String>) =
        (BTreeMap::new(), Vec::new());
    let rule_count = table.map_or(0, |table| table.rules.len());
    let mut fired = vec![0u64; rule_count];
    // What the run did with each source element, and with the units that are not elements.
    // A link with the rule its record names by reason (a value the conversion moved, or one its rule rewrites), where it names one.
    let (mut pairs, mut ended) = (
        Vec::<(usize, usize, &'static str, Option<usize>)>::new(),
        Vec::<(usize, String, Option<String>, String)>::new(),
    );
    let by_carrying: BTreeMap<String, usize> = table
        .map(|table| {
            table
                .rules
                .iter()
                .enumerate()
                .filter(|(_, rule)| matches!(rule.effect, TableEffect::Mapped { .. }))
                .flat_map(|(index, _)| {
                    [
                        crate::moved_reason,
                        crate::renamed_reason,
                        crate::rewritten_reason,
                    ]
                    .map(|reason| {
                        (
                            reason(&table.id, &table.source, &table.target, index),
                            index,
                        )
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let (mut lost, mut kinds, mut universes): (Vec<Lost>, Vec<KindRow>, Vec<(String, u64)>) =
        (Vec::new(), Vec::new(), Vec::new());
    let (mut recorded, mut reconciled): (BTreeMap<&'static str, u64>, BTreeMap<&'static str, u64>) =
        (BTreeMap::new(), BTreeMap::new());
    let (mut lexical, mut records, mut implementation, mut started, mut evidence) =
        (Vec::new(), 0u64, None, BTreeMap::new(), Vec::new());
    let kind_row = |kinds: &mut Vec<KindRow>, element: usize, disposition: &str| {
        let kind = a.kind(element);
        let at = kinds
            .iter()
            .position(|row| row.kind == kind)
            .unwrap_or_else(|| {
                kinds.push(KindRow {
                    kind: kind.clone(),
                    class: a.class(element).to_owned(),
                    universe: "typed_values".to_owned(),
                    status: table.map(|table| table::status(table, &kind).to_owned()),
                    ..KindRow::default()
                });
                kinds.len() - 1
            });
        kinds[at].add(disposition);
    };
    if let Some(run) = run {
        // Either form of the records is read one row at a time; a compact record with the unit tables beside it.
        let unreadable = |what: &str, id: &str, error: Error| {
            if error.code == "compact_record" {
                Error::invalid(
                    "measure_record",
                    format!("{what} record {id} is not readable: {}", error.message),
                )
            } else {
                error
            }
        };
        let tables = units
            .map(|[source, output]| {
                crate::records::Tables::parse(source.bytes, output.bytes, limits)
            })
            .transpose()
            .map_err(|error| unreadable("the unit table", "of the run", error))?;
        records =
            crate::records::dispositions(run.dispositions.bytes, tables.as_ref(), limits, |row| {
                crate::source::check_cancel(cancel)?;
                let record = &Disposed::from(row);
                let unit = &record.unit;
                match universes
                    .iter_mut()
                    .find(|(universe, _)| *universe == unit.universe)
                {
                    Some((_, count)) => *count += 1,
                    None => universes.push((unit.universe.clone(), 1)),
                }
                let host = a.units.get(&unit.occurrence).filter(|host| {
                    host.universe == unit.universe
                        && host.span == unit.span.as_ref().map(|span| (span.start, span.end))
                        && host.path == unit.path
                });
                if let Some(host) = host {
                    *recorded.entry(host.universe).or_default() += 1;
                    *reconciled.entry(host.universe).or_default() += 1;
                } else if let Some(name) =
                    ["typed_values", "syntax", "lexical_trivia", "source_bytes"]
                        .into_iter()
                        .find(|name| *name == unit.universe)
                {
                    *recorded.entry(name).or_default() += 1;
                }
                if unit.universe == "lexical_trivia"
                    && let Some(span) = &unit.span
                {
                    lexical.push((span.start as usize, span.end as usize));
                }
                let carried = matches!(record.disposition.as_str(), "mapped" | "passthrough");
                if unit.universe != "typed_values" {
                    if carried {
                        return Ok(());
                    }
                    let rule = if record.disposition == "excluded" {
                        table.and_then(|table| {
                            table.observed(&unit.universe, unit.path.as_slice(), None)
                        })
                    } else {
                        None
                    };
                    if let Some(rule) = rule {
                        fired[rule] += 1;
                    }
                    let label = clip(
                        &match unit.universe.as_str() {
                            "lexical_trivia" => format!(
                                "lexical: {}",
                                unit.path
                                    .last()
                                    .map_or("unit", String::as_str)
                                    .replace('-', " ")
                            ),
                            other => universe_words(other),
                        },
                        48,
                    );
                    let state = end_state(&record.disposition);
                    let bytes = match unit.universe.as_str() {
                        "syntax" => None,
                        _ => unit.span.as_ref().map(|span| span.end - span.start),
                    };
                    match lost.iter_mut().find(|entry| {
                        entry.universe == unit.universe
                            && entry.label == label
                            && entry.state == state
                    }) {
                        Some(entry) => {
                            entry.count += 1;
                            if let (Some(sum), Some(bytes)) = (entry.bytes.as_mut(), bytes) {
                                *sum += bytes;
                            }
                        }
                        None => lost.push(Lost {
                            universe: unit.universe.clone(),
                            label,
                            state,
                            rule,
                            count: 1,
                            bytes,
                            reason: record.reason.clone(),
                            policy: record.policy.as_ref().map(|policy| policy.id.clone()),
                        }),
                    }
                    return Ok(());
                }
                // A typed-value record is located by its occurrence in the host's own reading.
                let Some(element) = host.and_then(|_| a.elements.get(&unit.occurrence)).copied()
                else {
                    return Ok(());
                };
                kind_row(&mut kinds, element, &record.disposition);
                let outputs: Vec<usize> = if carried {
                    record
                        .outputs
                        .iter()
                        .filter_map(|output| {
                            b.elements.get(&output.occurrence).copied().filter(|found| {
                                output.universe == "typed_values"
                                    && b.paths[*found] == output.path
                                    && b.layer.elements[*found]
                                        .span
                                        .map(|span| (span.start, span.end))
                                        == output.span.as_ref().map(|span| (span.start, span.end))
                            })
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                if outputs.is_empty() {
                    ended.push((
                        element,
                        if carried {
                            "unknown".to_owned()
                        } else {
                            record.disposition.clone()
                        },
                        record.policy.as_ref().map(|policy| policy.id.clone()),
                        record.reason.clone(),
                    ));
                }
                let named = by_carrying.get(record.reason.as_str()).copied();
                for output in outputs {
                    pairs.push((
                        element,
                        output,
                        if record.disposition == "passthrough" {
                            "passthrough"
                        } else {
                            "mapped"
                        },
                        named,
                    ));
                }
                Ok(())
            })
            .map_err(|error| unreadable("the dispositions", run.dispositions.id, error))?;
        implementation =
            crate::records::provenance(run.provenance.bytes, tables.as_ref(), limits, |universe| {
                if let Some(universe) = universe
                    .filter(|universe| *universe != regen_core::contracts::Universe::TypedValues)
                {
                    *started
                        .entry(layer::universe_name(universe).to_owned())
                        .or_insert(0u64) += 1;
                }
                Ok(())
            })
            .map_err(|error| unreadable("the provenance", run.provenance.id, error))?
            .map(|found| Implementation {
                adapter_id: found.adapter_id,
                version: found.version,
                package_sha256: found.package_sha256,
            });
        evidence = vec![
            Evidence::of("dispositions", run.dispositions.id, run.dispositions.bytes),
            Evidence::of("provenance", run.provenance.id, run.provenance.bytes),
        ];
        // The unit tables a compact record refers to are part of what the numbers were computed from.
        if let Some(units) = units {
            evidence.extend(
                units
                    .iter()
                    .map(|table| Evidence::of("inventory", table.id, table.bytes)),
            );
        }
    } else {
        // A side without an index is a supplied list: its elements are found by address and role.
        let located = (a.index.is_none() || b.index.is_none()).then(|| b.located());
        let mut found: Vec<Option<usize>> = Vec::with_capacity(a.layer.elements.len());
        for element in 0..a.layer.elements.len() {
            crate::source::check_cancel(cancel)?;
            found.push(match (&a.index, &b.index, &located) {
                (Some(left), Some(right), _) => left.corresponding(element, right),
                (_, _, Some(located)) => {
                    let entry = &a.layer.elements[element];
                    located
                        .get(&(entry.address.as_str(), entry.role.as_str()))
                        .copied()
                }
                _ => None,
            });
        }
        // A claim counts where the table's rule fits what is seen: its source kind is the element's, and it
        // carries to the kind found at the element's address, or excludes an element that has no counterpart.
        if let (Some(table), Some(claims)) = (table, claims) {
            let places = a.located();
            for claim in &claims.value.claims {
                crate::source::check_cancel(cancel)?;
                let rule = &table.rules[claim.rule as usize];
                let fits = places
                    .get(&(claim.address.as_str(), claim.role.as_str()))
                    .copied()
                    .filter(|element| !claimed.contains_key(element))
                    .filter(|element| {
                        rule.universe == "typed_values"
                            && rule
                                .source
                                .as_deref()
                                .is_none_or(|source| source == a.paths[*element].as_slice())
                            && match (&rule.effect, found[*element]) {
                                (TableEffect::Mapped { target }, Some(to)) => {
                                    *target == b.paths[to]
                                }
                                (TableEffect::Excluded, None) => true,
                                _ => false,
                            }
                    });
                match fits {
                    Some(element) => {
                        claimed.insert(element, claim.rule as usize);
                    }
                    None => misfits.push(format!(
                        "does not fit: rule {} for {} {}",
                        claim.rule,
                        claim.role,
                        if claim.address.is_empty() {
                            "(root)"
                        } else {
                            claim.address.as_str()
                        }
                    )),
                }
            }
        }
        for (element, found) in found.into_iter().enumerate() {
            match found {
                Some(found) => {
                    kind_row(&mut kinds, element, "mapped");
                    pairs.push((element, found, "mapped", None));
                }
                None if claimed.contains_key(&element) => {
                    kind_row(&mut kinds, element, "excluded");
                    ended.push((element, "excluded".to_owned(), None, "The candidate's rule trace names an excluding rule; no element of the candidate sits at this address.".to_owned()));
                }
                None => {
                    kind_row(&mut kinds, element, "unknown");
                    ended.push((
                        element,
                        "unknown".to_owned(),
                        None,
                        "No element of the candidate sits at this address.".to_owned(),
                    ));
                }
            }
        }
        // The spelling units of both sides are counted by the host; nothing recorded says what became of them.
        for (side, counts) in [(a, None), (b, Some(&mut started))] {
            let mut seen: Vec<(String, u64)> = Vec::new();
            for unit in side
                .units
                .values()
                .filter(|unit| unit.universe != "typed_values")
            {
                match seen
                    .iter_mut()
                    .find(|(universe, _)| universe.as_str() == unit.universe)
                {
                    Some((_, count)) => *count += 1,
                    None => seen.push((unit.universe.to_owned(), 1)),
                }
            }
            match counts {
                Some(counts) => counts.extend(seen),
                None => lost.extend(seen.into_iter().map(|(universe, count)| Lost {
                    label: clip(&universe_words(&universe), 48),
                    universe,
                    state: "unknown",
                    rule: None,
                    count,
                    bytes: None,
                    reason: PAIR_REASON.to_owned(),
                    policy: None,
                })),
            }
        }
        for unit in a.units.values() {
            match universes
                .iter_mut()
                .find(|(universe, _)| universe.as_str() == unit.universe)
            {
                Some((_, count)) => *count += 1,
                None => universes.push((unit.universe.to_owned(), 1)),
            }
        }
        if a.supplied.is_some() {
            universes.push(("typed_values".to_owned(), a.layer.elements.len() as u64));
        }
    }
    pairs.sort_by_key(|pair| (pair.0, pair.1));
    // What the host finds unchanged across each link, and the rule each link followed.
    let policy = exact_policy();
    let (mut links, mut unchecked, mut undeclared, mut extra) = (
        Vec::<Link>::new(),
        0u64,
        BTreeSet::<(String, String)>::new(),
        Vec::<(String, String)>::new(),
    );
    for (from, to, _, named) in &pairs {
        crate::source::check_cancel(cancel)?;
        let (ea, eb) = (&a.layer.elements[*from], &b.layer.elements[*to]);
        let mut same = Vec::new();
        if a.leaf(*from) {
            match same_value(a, *from, b, *to, &policy, cancel) {
                Some(true) => same.push("value".to_owned()),
                Some(false) => {}
                None => unchecked += 1,
            }
        }
        if ea.class == eb.class {
            same.push("class".to_owned());
        }
        if ea.address == eb.address && ea.role == eb.role {
            same.push("address".to_owned());
        }
        if a.leaf(*from) && a.text(*from).is_some() && a.text(*from) == b.text(*to) {
            same.push("lexeme".to_owned());
        }
        // The rule a link followed: the one its record names by reason (a move, a rewrite), else the one the table
        // declares for the kind pair, or, for a candidate's own table, the one its rule trace names for the element.
        // What none covers is listed as observed.
        let declared = table.and_then(|table| {
            table.observed(
                "typed_values",
                a.paths[*from].as_slice(),
                Some(b.paths[*to].as_slice()),
            )
        });
        let rule = match if own {
            claimed.get(from).copied()
        } else {
            named.or(declared)
        } {
            Some(rule) => {
                fired[rule] += 1;
                rule
            }
            None => {
                // No rule declares this pair: it is listed with the run's own observation as its rule.
                let pair = (a.kind(*from), b.kind(*to));
                if table.is_some() && declared.is_none() {
                    undeclared.insert(pair.clone());
                }
                let at = match extra.iter().position(|known| *known == pair) {
                    Some(at) => at,
                    // A step holds 64 rules; further undeclared pairs share the last place.
                    None if rule_count + extra.len() < 64 => {
                        extra.push(pair);
                        extra.len() - 1
                    }
                    None if !extra.is_empty() => extra.len() - 1,
                    None => {
                        return Err(Error::limit(
                            "a trace step holds 64 rules and this table leaves none for an undeclared kind pair",
                        ));
                    }
                };
                rule_count + at
            }
        };
        links.push(Link {
            source: None,
            from: *from as u64,
            to: *to as u64,
            rule: rule as u64,
            same,
        });
    }
    // Elements that end here, with the excluding rule where the table has one for typed values.
    // An exclusion that states the reason of a rule (`exclusion_reason`) followed exactly that rule, the value itself or
    // a value above it; one that states none is attributed to the first excluding rule of its kind, as before.
    let by_reason: BTreeMap<String, usize> = table
        .map(|table| {
            table
                .rules
                .iter()
                .enumerate()
                .filter(|(_, rule)| matches!(rule.effect, TableEffect::Excluded))
                .map(|(index, _)| {
                    (
                        crate::exclusion_reason(&table.id, &table.source, &table.target, index),
                        index,
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let mut ends: Vec<Terminal> = ended
        .iter()
        .map(|(element, disposition, policy, reason)| Terminal {
            element: Some(*element as u64),
            state: if run.is_some() || disposition == "excluded" {
                end_state(disposition)
            } else {
                "omitted"
            }
            .to_owned(),
            rule: if run.is_some() {
                table
                    .filter(|_| disposition == "excluded")
                    .and_then(|table| {
                        by_reason.get(reason.as_str()).copied().or_else(|| {
                            table.observed("typed_values", a.paths[*element].as_slice(), None)
                        })
                    })
            } else {
                claimed.get(element).copied()
            }
            .map(|rule| rule as u64),
            count: 1,
            reason: Some(clip(reason, 200)).filter(|reason| !reason.is_empty()),
            policy: policy.clone(),
            ..Terminal::default()
        })
        .collect();
    for terminal in &ends {
        if let Some(rule) = terminal.rule {
            fired[rule as usize] += 1;
        }
    }
    let has = |link: &Link, flag: &str| link.same.iter().any(|found| found == flag);
    let count =
        |links: &[&Link], flag: &str| links.iter().filter(|link| has(link, flag)).count() as u64;
    let all: Vec<&Link> = links.iter().collect();
    let leaves: Vec<&Link> = links
        .iter()
        .filter(|link| a.leaf(link.from as usize))
        .collect();
    let of_class = |classes: &[&str]| -> Vec<&Link> {
        links
            .iter()
            .filter(|link| classes.contains(&a.class(link.from as usize)))
            .collect()
    };
    let (scalars, names, holders) = (
        of_class(&["string", "number", "boolean", "null", "datetime"]),
        of_class(&["name"]),
        of_class(&["map", "sequence"]),
    );
    let carried: BTreeSet<u64> = links.iter().map(|link| link.from).collect();
    let carried_of = |group: &[&Link]| {
        group
            .iter()
            .map(|link| link.from)
            .collect::<BTreeSet<_>>()
            .len() as u64
    };
    // Denominators: in run mode the units the producer recorded and the host located; in pair mode the host's own reading.
    let measured: BTreeSet<usize> = pairs
        .iter()
        .map(|pair| pair.0)
        .chain(ended.iter().map(|end| end.0))
        .collect();
    let total_of = |classes: &[&str]| {
        measured
            .iter()
            .filter(|element| classes.contains(&a.class(**element)))
            .count() as u64
    };
    let typed_total = if run.is_some() {
        recorded.get("typed_values").copied().unwrap_or(0)
    } else {
        a.layer.elements.len() as u64
    };
    // Sibling order: the members of each carried container appear in the target in the source's order.
    let to_of: BTreeMap<u64, u64> = links.iter().map(|link| (link.from, link.to)).collect();
    let mut members: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for (element, entry) in a.layer.elements.iter().enumerate() {
        if let Some(group) = entry.group {
            members.entry(group).or_default().push(element as u64);
        }
    }
    let ordered = a
        .layer
        .groups
        .iter()
        .enumerate()
        .filter(|(group, entry)| {
            let Some(container) = entry
                .element
                .filter(|element| *element != 0 && carried.contains(element))
            else {
                return false;
            };
            let _ = container;
            let starts: Vec<u64> = members
                .get(&(*group as u64))
                .into_iter()
                .flatten()
                .filter_map(|member| to_of.get(member))
                .filter_map(|to| b.position(*to as usize))
                .collect();
            starts.windows(2).all(|pair| pair[0] <= pair[1])
        })
        .count() as u64;
    let lexeme_spans = |side: &Side<'_>, target: bool| {
        union(
            leaves
                .iter()
                .filter(|link| has(link, "lexeme"))
                .filter_map(|link| side.span(if target { link.to } else { link.from } as usize))
                .collect(),
        )
    };
    // Kind pairs, in the order the source presents them.
    let mut kind_pairs: Vec<Part> = Vec::new();
    for link in &links {
        let (from, to) = (link.from as usize, link.to as usize);
        let key = clip(&format!("{} → {}", a.kind(from), b.kind(to)), 96);
        if let Some(part) = kind_pairs.iter_mut().find(|part| part.key == key) {
            *part.value.get_or_insert(0) += 1;
            continue;
        }
        let merged = table.is_some_and(|table| table::sources_of(table, &b.paths[to]).len() > 1);
        let note = if a.class(from) != b.class(to) {
            "class_changed"
        } else if merged {
            "collapsed"
        } else if a.paths[from].last() == b.paths[to].last() {
            "same"
        } else {
            "refined"
        };
        kind_pairs.push(
            Part::count(key, 1)
                .with_rule(((link.rule as usize) < rule_count).then_some(link.rule as usize))
                .with_note(note),
        );
    }
    let (source, output) = (&frame.source, target);
    let by = if run.is_some() { "producer" } else { "host" };
    let seen: &[&str] = if run.is_some() {
        &["dispositions"]
    } else {
        &["source_bytes", "output_bytes"]
    };
    let mut metrics = vec![
        Metric::share(
            "coverage.typed_values",
            carried.len() as u64,
            typed_total,
            "typed values",
        )
        .by(by)
        .from(seen),
        Metric::share(
            "coverage.scalars",
            carried_of(&scalars),
            total_of(&["string", "number", "boolean", "null", "datetime"]),
            "scalar values",
        )
        .by(by)
        .from(seen),
        Metric::share(
            "coverage.names",
            carried_of(&names),
            total_of(&["name"]),
            "member names",
        )
        .by(by)
        .from(seen),
        Metric::share(
            "coverage.containers",
            carried_of(&holders),
            total_of(&["map", "sequence"]),
            "containers",
        )
        .by(by)
        .from(seen),
    ];
    if run.is_some() {
        // Every source byte lies inside exactly one recorded lexical leaf.
        let exact = exactly_once(&lexical);
        let host_count = |universe: &str| {
            a.units
                .values()
                .filter(|unit| unit.universe == universe)
                .count() as u64
        };
        let part = |universe: &'static str, key: &str| {
            let (value, of) = (
                reconciled.get(universe).copied().unwrap_or(0),
                host_count(universe),
            );
            Part::share(key, value, of).with_state(verdict(
                value == of && recorded.get(universe).copied().unwrap_or(0) == of,
            ))
        };
        let parts = vec![
            part(
                "typed_values",
                "typed_values: recorded units found by a second reading of the source",
            ),
            Part::share(
                "lexical_trivia: source bytes inside exactly one leaf",
                exact,
                source.bytes.len() as u64,
            )
            .with_state(verdict(exact == source.bytes.len() as u64)),
            part("syntax", "syntax: units re-extracted"),
        ];
        let holds = parts
            .iter()
            .all(|part| part.state.as_deref() == Some("pass"));
        metrics.push(
            Metric::verdict("accounting.reconciled", verdict(holds))
                .from(&["dispositions", "source_bytes"])
                .parts(parts),
        );
        let spelling = |universe: &str| {
            lost.iter()
                .filter(|entry| entry.universe == universe)
                .map(|entry| entry.count)
                .sum::<u64>()
        };
        let rule_of = |universe: &str| {
            lost.iter()
                .find(|entry| entry.universe == universe)
                .and_then(|entry| entry.rule)
        };
        let other: u64 = lost
            .iter()
            .filter(|entry| {
                !["syntax", "lexical_trivia", "source_bytes"].contains(&entry.universe.as_str())
            })
            .map(|entry| entry.count)
            .sum();
        let mut parts = vec![
            Part::count("spelling: syntax", spelling("syntax")).with_rule(rule_of("syntax")),
            Part::count("spelling: lexical trivia", spelling("lexical_trivia"))
                .with_rule(rule_of("lexical_trivia")),
            Part::count("spelling: source bytes", spelling("source_bytes"))
                .with_rule(rule_of("source_bytes")),
            Part::count("typed values", ended.len() as u64),
        ];
        if other > 0 {
            parts.push(Part::count("other units", other));
        }
        metrics.push(
            Metric::count(
                "loss.units",
                lost.iter().map(|entry| entry.count).sum::<u64>() + ended.len() as u64,
                "units",
            )
            .by("producer")
            .from(&["dispositions"])
            .parts(parts),
        );
    }
    if a.supplied.is_some() || b.supplied.is_some() {
        // What the host could check of each supplied list, and what the other side holds beyond it.
        let (mut parts, mut seen) = (Vec::new(), Vec::new());
        for (name, side) in [("source", source), ("output", output)] {
            let Reading::Listed(list) = side.reading else {
                continue;
            };
            let checked = list.value.checked(side.bytes);
            seen.extend([format!("{name}_elements"), format!("{name}_bytes")]);
            parts.extend([
                Part::share(
                    format!("{name} list: leaves that state a span"),
                    checked.spans,
                    checked.leaves,
                ),
                Part::share(
                    format!(
                        "{name} list: numbers and datetimes whose bytes are their stated value"
                    ),
                    checked.lexemes.0,
                    checked.lexemes.1,
                ),
                Part::share(
                    format!(
                        "{name} list: other leaves whose stated value stands verbatim at their span"
                    ),
                    checked.texts.0,
                    checked.texts.1,
                ),
                Part::share(
                    format!("{name} list: artifact bytes inside a listed leaf"),
                    checked.bytes,
                    side.bytes.len() as u64,
                ),
                Part::count(
                    format!("{name} list: runs of bytes outside every listed leaf"),
                    checked.unlisted.len() as u64,
                ),
            ]);
            // The longest of those runs as they stand in the artifact: what the list does not name.
            let mut runs = checked.unlisted.clone();
            runs.sort_by_key(|(start, end)| (std::cmp::Reverse(end - start), *start));
            for (start, end) in runs.into_iter().take(6) {
                let text: String =
                    String::from_utf8_lossy(&side.bytes[start as usize..end as usize])
                        .chars()
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect();
                parts.push(Part::count(
                    format!("{name} list: unlisted at byte {start}: {text}"),
                    end - start,
                ));
            }
        }
        let reached: BTreeSet<u64> = links.iter().map(|link| link.to).collect();
        parts.push(Part::count(
            "output: typed values no source element corresponds to",
            b.layer.elements.len() as u64 - reached.len() as u64,
        ));
        let seen: Vec<&str> = seen.iter().map(String::as_str).collect();
        metrics.push(
            Metric::verdict("accounting.reconciled", "unknown")
                .reason(UNLISTED)
                .from(&seen)
                .parts(parts),
        );
    }
    let both = ["source_bytes", "output_bytes"];
    let native =
        matches!((&a.index, &b.index), (Some(left), Some(right)) if left.comparable(right));
    let mut value = Metric::share(
        "fidelity.value",
        count(&leaves, "value"),
        leaves.len() as u64,
        "names and scalars",
    )
    .from(&both)
    .relation(if native {
        VALUE_RELATION
    } else {
        CANON_RELATION
    })
    .parts([
        Part::share(
            "scalar values",
            count(&scalars, "value"),
            scalars.len() as u64,
        ),
        Part::share("member names", count(&names, "value"), names.len() as u64),
    ]);
    if unchecked > 0 {
        value = value.state("unknown").reason(&format!(
            "{unchecked} carried values have no comparison between these two profiles in this build"
        ));
    }
    let typed_from: &[&str] = if run.is_some() {
        &["dispositions", "format_model"]
    } else {
        &["source_bytes", "output_bytes", "format_model"]
    };
    let placed_from: &[&str] = if run.is_some() {
        &["dispositions", "source_bytes", "output_bytes"]
    } else {
        &both
    };
    let order_from: &[&str] = if run.is_some() {
        &["dispositions", "output_bytes"]
    } else {
        &both
    };
    metrics.extend([
        value,
        Metric::share(
            "fidelity.type",
            count(&all, "class"),
            links.len() as u64,
            "typed values",
        )
        .from(typed_from)
        .parts(kind_pairs),
        Metric::share(
            "fidelity.structure",
            count(&all, "address"),
            links.len() as u64,
            "typed values",
        )
        .from(placed_from),
        Metric::share(
            "fidelity.order",
            ordered,
            carried_of(&holders),
            "containers",
        )
        .from(order_from),
        Metric::share(
            "fidelity.lexeme",
            count(&leaves, "lexeme"),
            leaves.len() as u64,
            "names and scalars",
        )
        .from(&both),
        Metric::share(
            "bytes.source_carried",
            lexeme_spans(a, false),
            source.bytes.len() as u64,
            "bytes",
        )
        .from(&both),
        Metric::share(
            "bytes.target_from_source",
            lexeme_spans(b, true),
            output.bytes.len() as u64,
            "bytes",
        )
        .from(&both),
    ]);
    let ruled: &[&str] = if run.is_some() {
        &["dispositions", "rule_table"]
    } else {
        &["source_bytes", "output_bytes", "rule_table"]
    };
    let mut table_caveats = Vec::new();
    if let (Some(table), Some(pair)) = (table.filter(|_| own), frame.pair) {
        // What the candidate's table says by itself, read against the models of the two formats.
        let (source_model, target_model) = models(pair);
        let (declared, undeclared) =
            table::table_metrics(table, source_model.as_ref(), target_model.as_ref());
        metrics.extend(declared);
        table_caveats = undeclared;
    }
    match table {
        Some(table) => {
            let unseen =
                Metric::count("exercise.undeclared", undeclared.len() as u64, "kind pairs")
                    .from(ruled)
                    .parts(undeclared.iter().map(|(from, to)| {
                        Part::count(
                            format!("{from} → {to}"),
                            links
                                .iter()
                                .filter(|link| {
                                    a.kind(link.from as usize) == *from
                                        && b.kind(link.to as usize) == *to
                                })
                                .count() as u64,
                        )
                    }));
            let exercised = match (own, claims) {
                (false, _) => table::exercise(table, &fired, "input", ruled),
                // The candidate says which rule each element followed; the host counted only the claims that fit what it sees.
                (true, Some(_)) => {
                    let mut exercised = table::exercise(table, &fired, "input", &["rule_trace", "rule_table"]).by("producer");
                    let unclaimed = a.layer.elements.len() - claimed.len();
                    exercised.parts.truncate(54);
                    exercised.parts.push(Part::count("source elements the rule trace names no rule for", unclaimed as u64));
                    exercised.parts.push(Part::count("claims that do not fit what the table and the pair show", misfits.len() as u64).with_state(verdict(misfits.is_empty())));
                    exercised.parts.extend(misfits.iter().take(8).map(|misfit| Part::state(misfit.clone(), "fail")));
                    exercised
                }
                (true, None) => Metric::unsupported("exercise.rules", "the candidate supplied no rule trace: which rule each element followed is not recorded, and the host does not guess it").from(&["rule_table"]),
            };
            metrics.extend([exercised.step(step_id).adapter(&table.id), unseen]);
        }
        None => {
            let reason = frame.no_table();
            metrics.extend([
                Metric::unsupported("exercise.rules", &reason).from(&["rule_table"]),
                Metric::unsupported("exercise.undeclared", &reason).from(&["rule_table"]),
            ]);
        }
    }
    metrics.extend([
        Metric::count("size.source_bytes", source.bytes.len() as u64, "bytes")
            .from(&["source_bytes"]),
        Metric::count("size.target_bytes", output.bytes.len() as u64, "bytes")
            .from(&["output_bytes"]),
    ]);
    if let Some(run) = run {
        if let Some(inventory) = &run.inventory {
            evidence.push(Evidence::of("inventory", inventory.id, inventory.bytes));
        }
        let roles: Vec<&str> = evidence.iter().map(|entry| entry.role.as_str()).collect();
        metrics.push(
            Metric::count(
                "size.record_bytes",
                evidence.iter().map(|entry| entry.bytes).sum(),
                "bytes",
            )
            .from(&roles)
            .parts(
                evidence
                    .iter()
                    .map(|entry| Part::count(entry.role.clone(), entry.bytes)),
            ),
        );
        metrics.push(
            Metric::count("size.units", records, "units")
                .by("producer")
                .from(&["dispositions"])
                .parts(
                    universes
                        .iter()
                        .map(|(universe, count)| Part::count(universe.clone(), *count)),
                ),
        );
    } else {
        metrics.push(
            Metric::count(
                "size.units",
                universes.iter().map(|(_, count)| count).sum(),
                "units",
            )
            .from(&["source_bytes"])
            .parts(
                universes
                    .iter()
                    .map(|(universe, count)| Part::count(universe.clone(), *count)),
            ),
        );
    }
    rest_on_lists(&mut metrics, a.supplied.is_some(), b.supplied.is_some());
    let metrics: Vec<Metric> = metrics
        .into_iter()
        .map(|metric| {
            if metric.anchor.is_some() {
                metric
            } else {
                metric.step(step_id)
            }
        })
        .collect();
    // The trace step: table rules in table order, then what this run did outside any rule.
    let mut rules = table.map_or_else(Vec::new, |table| table::trace_rules(table, &fired));
    for (from, to) in &extra {
        let count = links
            .iter()
            .filter(|link| {
                link.rule as usize >= rule_count
                    && a.kind(link.from as usize) == *from
                    && b.kind(link.to as usize) == *to
            })
            .count() as u64;
        rules.push(trace::Rule {
            label: clip(&format!("{from} → {to}"), 48),
            effect: "mapped".to_owned(),
            basis: "run".to_owned(),
            source_kind: Some(from.clone()),
            target_kind: Some(to.clone()),
            general: Some(clip(
                if undeclared.contains(&(from.clone(), to.clone())) {
                    "undeclared: no rule of the table covers this pair"
                } else if table.is_some() {
                    "observed: no claim of the rule trace covers it"
                } else {
                    "observed: no rule table is declared"
                },
                48,
            )),
            count,
            ..trace::Rule::default()
        });
    }
    if rules.is_empty() {
        rules.push(trace::Rule {
            label: "no element carried".to_owned(),
            effect: "mapped".to_owned(),
            basis: "run".to_owned(),
            ..trace::Rule::default()
        });
    }
    let order = |universe: &str| {
        ["syntax", "lexical_trivia", "source_bytes"]
            .iter()
            .position(|known| *known == universe)
            .unwrap_or(3)
    };
    lost.sort_by_key(|entry| order(&entry.universe));
    ends.extend(lost.iter().map(|entry| Terminal {
        units: Some(Units {
            universe: entry.universe.clone(),
            label: entry.label.clone(),
        }),
        state: entry.state.to_owned(),
        rule: entry.rule.map(|rule| rule as u64),
        count: entry.count,
        bytes: if entry.universe == "source_bytes" && run.is_some() {
            Some(source.bytes.len() as u64)
        } else {
            entry.bytes
        },
        reason: Some(clip(&entry.reason, 200)).filter(|reason| !reason.is_empty()),
        policy: entry.policy.clone(),
        ..Terminal::default()
    }));
    let starts: Vec<Terminal> = started.iter().map(|(universe, count)| Terminal { units: Some(Units { universe: universe.clone(), label: match universe.as_str() { "syntax" => "syntax".to_owned(), "lexical_trivia" => "lexical units".to_owned(), "source_bytes" => "target bytes".to_owned(), other => clip(&universe_words(other), 48) } }),
        state: if run.is_some() { "normalized" } else { "generated" }.to_owned(), rule: None, count: *count,
        reason: Some(if run.is_some() { "Written by the target format's writer; the provenance record attributes it to the whole source, not to one element." } else { "Units of the target outside its typed values, counted by the host; pair mode has no provenance record." }.to_owned()), ..Terminal::default() }).collect();
    let listed = a.supplied.as_ref().map(|who| clip(&format!("The source elements are a list supplied by {who}; no parser of this build read the artifact."), 200));
    let step = trace::Step {
        id: step_id.to_owned(),
        label: clip(frame.label, 14),
        disposition: "completed".to_owned(),
        sources: vec![source.layer.to_owned()],
        target: Some(output.layer.to_owned()),
        adapter: frame.adapter().to_owned(),
        scope: trace::Scope {
            universe: "typed_values".to_owned(),
            measured: carried.len() as u64 + ended.len() as u64,
            outside: a.layer.elements.len() as u64 - carried.len() as u64 - ended.len() as u64,
            reason: listed,
        },
        totals: trace::StepTotals {
            links: links.len() as u64,
            carried: carried.len() as u64,
            ended: ends.iter().map(|end| end.count).sum(),
            started: starts.iter().map(|start| start.count).sum(),
        },
        rules,
        links,
        bundles: None,
        ends,
        starts,
        evidence: evidence
            .iter()
            .filter(|entry| entry.role != "inventory")
            .cloned()
            .collect(),
    };
    // A host reading uses this build's parser, which what produced the pair may share; a list is the caller's own.
    let mut caveats = vec!["single_input"];
    if run.is_some() || claims.is_some() {
        caveats.push("producer_asserted_mapping");
    }
    if a.index.is_some() || b.index.is_some() {
        caveats.push("correlated_parser");
    }
    caveats.push("no_independent_oracle");
    // Without the conversion's own records a link is the element at the same address: a value its conversion moved to
    // another address reads as ended there and another as carried in its place.
    if run.is_none()
        && [frame.source.host(), target.host()]
            .into_iter()
            .flatten()
            .any(|p| {
                crate::is_requirements(p)
                    || matches!(p, crate::Profile::Xml | crate::Profile::Xhtml)
            })
    {
        caveats.push("pairs_by_address");
    }
    // A profile that delimits units it does not check against its grammar says so in every record it reads or writes.
    #[cfg(feature = "requirements")]
    if [frame.source.host(), target.host()]
        .into_iter()
        .flatten()
        .any(|profile| crate::requirements::validity(profile).is_some())
    {
        caveats.push("opaque_not_validated");
    }
    // A ReqIF side that is a fragment of a tool's model says how many of its references name nothing it holds: the
    // source's count, or where the source states none, the target's (a written fragment holds the source's references).
    #[cfg(feature = "reqif")]
    let unresolved: usize = [(frame.source.host(), a.bytes), (target.host(), b.bytes)]
        .into_iter()
        .filter(|(profile, _)| *profile == Some(crate::Profile::Reqif))
        .map(|(_, bytes)| crate::reqif::unresolved_references(bytes, limits, cancel).unwrap_or(0))
        .find(|count| *count > 0)
        .unwrap_or(0);
    #[cfg(not(feature = "reqif"))]
    let unresolved = 0usize;
    let counted = (unresolved > 0).then(|| format!("{UNRESOLVED}{unresolved}"));
    if let Some(counted) = &counted {
        caveats.push(counted.as_str());
    }
    // An RST side carries its include directives as written and does not expand them: the document is one file of several,
    // and the needs of the included files are not in it. The units the host read, the source's count first.
    #[cfg(feature = "rst")]
    let unexpanded: usize = [(frame.source.host(), a), (target.host(), b)]
        .into_iter()
        .filter(|(profile, _)| {
            matches!(
                profile,
                Some(crate::Profile::Rst | crate::Profile::RstNeeds)
            )
        })
        .map(|(_, side)| {
            side.paths
                .iter()
                .zip(&side.layer.elements)
                .filter(|(path, element)| {
                    path.last().is_some_and(|kind| kind == "opaque")
                        && element.text.as_deref().is_some_and(crate::rst::is_include)
                })
                .count()
        })
        .find(|count| *count > 0)
        .unwrap_or(0);
    #[cfg(not(feature = "rst"))]
    let unexpanded = 0usize;
    let includes = (unexpanded > 0).then(|| format!("unexpanded_includes:{unexpanded}"));
    if let Some(includes) = &includes {
        caveats.push(includes.as_str());
    }
    caveats.extend(table_caveats);
    if a.supplied.is_some() || b.supplied.is_some() {
        caveats.push("supplied_elements");
    }
    evidence.extend(frame.supplied());
    let record = Record {
        format: super::METRICS_FORMAT.to_owned(),
        id: step_id.to_owned(),
        label: clip(frame.label, 14),
        operation: frame.operation.to_owned(),
        disposition: "completed".to_owned(),
        conversion: frame.conversion.map(str::to_owned),
        implementation,
        inputs: vec![artifact(source, "source")],
        output: Some(artifact(output, "output")),
        evidence,
        measured: MeasuredOver {
            universe: "typed_values".to_owned(),
            unit: "typed values".to_owned(),
            relation: None,
            denominators: if a.supplied.is_some() || b.supplied.is_some() {
                "supplied"
            } else {
                "independent"
            }
            .to_owned(),
            oracle: "none".to_owned(),
        },
        reference: None,
        metrics,
        kinds,
        rules: table.map_or_else(Vec::new, |table| table::rule_rows(table, &fired, None)),
        timing: None,
        caveats: caveats.into_iter().map(str::to_owned).collect(),
    };
    Ok(Measured {
        record,
        step,
        source: a.layer.clone(),
        target: Some(b.layer.clone()),
        fired,
        table: frame
            .pair
            .and_then(|pair| pair.table)
            .map(|table| table.value.clone()),
    })
}

const NOT_WRITTEN: &str =
    "The conversion stops at the first refusal, so nothing is written for the values around it.";
/// Measure a transformation that stopped without output. No disposition record
/// exists for it: the unit the refusal addresses counts as failed and every
/// other unit as unknown; nothing is counted excluded without a recorded policy.
pub fn refusal(
    subject: &Subject<'_>,
    refused: &Refusal<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    refusal_in(subject, refused, &crate::Context::default(), limits, cancel)
}
/// [`refusal`] under the resources of the run.
pub fn refusal_in(
    subject: &Subject<'_>,
    refused: &Refusal<'_>,
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    let table = subject
        .target_profile
        .and_then(|target| {
            crate::rules::adapter(subject.conversion, subject.source.profile, target)
        })
        .map(Table::of);
    refuse(
        &Frame {
            id: subject.id,
            label: subject.label,
            operation: subject.operation,
            conversion: Some(subject.conversion),
            source: PairSide::of(&subject.source),
            target: None,
            table: table.as_ref(),
            pair: None,
        },
        refused,
        context,
        crate::is_requirements(subject.source.profile)
            || subject.target_profile.is_some_and(crate::is_requirements),
        limits,
        cancel,
    )
}
/// A supplied pair that is no measurement, for example one side of which its own format rejects: the
/// outcome is counted over the source's elements and nothing is said about the candidate.
pub fn pair_refusal(
    pair: &Pair<'_>,
    refused: &Refusal<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    pair_refusal_in(pair, refused, &crate::Context::default(), limits, cancel)
}
/// [`pair_refusal`] under the resources the source is read with.
pub fn pair_refusal_in(
    pair: &Pair<'_>,
    refused: &Refusal<'_>,
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    consistent(pair)?;
    let table = pair_table(pair);
    refuse(
        &pair_frame(pair, table.as_ref()),
        refused,
        context,
        [pair.source.host(), pair.target.host()]
            .into_iter()
            .flatten()
            .any(crate::is_requirements),
        limits,
        cancel,
    )
}
fn refuse(
    subject: &Frame<'_>,
    refused: &Refusal<'_>,
    context: &crate::Context<'_>,
    grouped: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    let table = subject.table;
    let listed = matches!(subject.source.reading, Reading::Listed(_));
    let own = subject
        .pair
        .and_then(|pair| pair.table)
        .map(|table| table.value.clone());
    let evidence: Vec<Evidence> = refused
        .evidence
        .iter()
        .map(|retained| Evidence::of("refusal", retained.id, retained.bytes))
        .collect();
    // The candidate's material is not what a stopped pair is counted over; only the source list is.
    let retained: Vec<Evidence> = evidence
        .iter()
        .cloned()
        .chain(
            subject
                .supplied()
                .into_iter()
                .filter(|entry| entry.role == "source_elements"),
        )
        .collect();
    // The failure document is the refusal record, retained or not.
    let seen: &[&str] = &["refusal", "source_bytes"];
    let with = |extra: &'static str| -> Vec<&str> { vec!["refusal", extra] };
    let unsupported = refused.disposition == "unsupported";
    let base = |mut metrics: Vec<Metric>, kinds: Vec<KindRow>, fired: &[u64], caveats: &[&str]| {
        rest_on_lists(&mut metrics, listed, false);
        Record {
            format: super::METRICS_FORMAT.to_owned(),
            id: subject.id.to_owned(),
            label: clip(subject.label, 14),
            operation: subject.operation.to_owned(),
            disposition: refused.disposition.to_owned(),
            conversion: subject.conversion.map(str::to_owned),
            implementation: None,
            inputs: vec![artifact(&subject.source, "source")],
            output: None,
            evidence: retained.clone(),
            measured: MeasuredOver {
                universe: "typed_values".to_owned(),
                unit: "typed values".to_owned(),
                relation: None,
                denominators: if listed { "supplied" } else { "independent" }.to_owned(),
                oracle: "none".to_owned(),
            },
            reference: None,
            metrics: metrics
                .into_iter()
                .map(|metric| {
                    if metric.anchor.is_some() {
                        metric
                    } else {
                        metric.step(subject.id)
                    }
                })
                .collect(),
            kinds,
            rules: table
                .as_ref()
                .map_or_else(Vec::new, |table| table::rule_rows(table, fired, None)),
            timing: None,
            caveats: caveats
                .iter()
                .map(|caveat| {
                    if listed && *caveat == "correlated_parser" {
                        "supplied_elements"
                    } else {
                        *caveat
                    }
                    .to_owned()
                })
                .collect(),
        }
    };
    let rule = table
        .as_ref()
        .filter(|_| unsupported)
        .and_then(|table| table.refusal(refused.code));
    let mut fired = vec![0u64; table.as_ref().map_or(0, |table| table.rules.len())];
    if let Some(rule) = rule {
        fired[rule] = 1;
    }
    let size = Metric::count(
        "size.source_bytes",
        subject.source.bytes.len() as u64,
        "bytes",
    )
    .from(&["source_bytes"]);
    let read = reading(&subject.source, context, grouped, limits, cancel, |a| {
        let total = a.layer.elements.len();
        // The innermost value that starts at the refusal's byte offset.
        // A refusal about a name (an item's key, an attribute's name) is located at that name where no value starts there.
        let starts = |element: &usize, offset: u64| {
            a.layer.elements[*element]
                .span
                .is_some_and(|span| span.start == offset)
        };
        let stopped = refused.offset.and_then(|offset| {
            (0..total)
                .rev()
                .find(|element| {
                    a.layer.elements[*element].role == "value" && starts(element, offset)
                })
                .or_else(|| (0..total).rev().find(|element| starts(element, offset)))
        });
        let mut kinds: Vec<KindRow> = Vec::new();
        for element in 0..total {
            let kind = a.kind(element);
            let at = kinds
                .iter()
                .position(|row| row.kind == kind)
                .unwrap_or_else(|| {
                    kinds.push(KindRow {
                        kind: kind.clone(),
                        class: a.class(element).to_owned(),
                        universe: "typed_values".to_owned(),
                        ..KindRow::default()
                    });
                    kinds.len() - 1
                });
            kinds[at].add(if Some(element) == stopped {
                "failed"
            } else {
                "unknown"
            });
        }
        let ends: Vec<Terminal> = stopped
            .iter()
            .map(|element| Terminal {
                element: Some(*element as u64),
                state: if unsupported { "refused" } else { "failed" }.to_owned(),
                rule: rule.map(|rule| rule as u64),
                count: 1,
                reason: Some(clip(refused.message, 200)),
                code: Some(refused.code.to_owned()),
                ..Terminal::default()
            })
            .chain(
                (0..total)
                    .filter(|element| Some(*element) != stopped)
                    .map(|element| Terminal {
                        element: Some(element as u64),
                        state: "not_written".to_owned(),
                        rule: None,
                        count: 1,
                        reason: Some(NOT_WRITTEN.to_owned()),
                        ..Terminal::default()
                    }),
            )
            .collect();
        let mut metrics = vec![
            Metric::share("coverage.typed_values", 0, total as u64, "typed values").from(seen),
        ];
        if unsupported {
            metrics.extend([
                Metric::share(
                    "refusal.declared",
                    u64::from(rule.is_some()),
                    1,
                    "refusal codes",
                )
                .from(&with("rule_table")),
                Metric::share("refusal.no_output", 1, 1, "refused runs").from(&["refusal"]),
                Metric::share(
                    "refusal.located",
                    u64::from(stopped.is_some()),
                    1,
                    "refusals",
                )
                .from(seen),
                Metric::count(
                    "refusal.unwritten",
                    total as u64 - u64::from(stopped.is_some()),
                    "typed values",
                )
                .from(seen),
            ]);
            match (&table, rule) {
                (Some(table), Some(rule)) => metrics.push(
                    Metric::share("exercise.rules", 1, table.rules.len() as u64, "rules")
                        .from(&with("rule_table"))
                        .step(subject.id)
                        .adapter(&table.id)
                        .rule(rule),
                ),
                (Some(table), None) => metrics.extend([
                    Metric::share("exercise.rules", 0, table.rules.len() as u64, "rules")
                        .from(&with("rule_table"))
                        .step(subject.id)
                        .adapter(&table.id),
                    Metric::count("exercise.undeclared", 1, "refusal codes")
                        .from(&with("rule_table"))
                        .parts([Part::count(format!("refused: {}", refused.code), 1)]),
                ]),
                (None, _) => metrics.push(
                    Metric::unsupported("exercise.rules", &subject.no_table())
                        .from(&["rule_table"]),
                ),
            }
        }
        metrics.push(size.clone());
        let mut rules = table
            .as_ref()
            .map_or_else(Vec::new, |table| table::trace_rules(table, &fired));
        if rules.is_empty() {
            rules.push(trace::Rule {
                label: clip(&format!("stopped: {}", refused.code), 48),
                effect: "refused".to_owned(),
                basis: "run".to_owned(),
                code: Some(refused.code.to_owned()),
                ..trace::Rule::default()
            });
        }
        let step = trace::Step {
            id: subject.id.to_owned(),
            label: clip(subject.label, 14),
            disposition: refused.disposition.to_owned(),
            sources: vec![subject.source.layer.to_owned()],
            target: None,
            adapter: subject.adapter().to_owned(),
            scope: trace::Scope {
                universe: "typed_values".to_owned(),
                measured: total as u64,
                outside: 0,
                reason: None,
            },
            rules,
            links: Vec::new(),
            bundles: None,
            totals: trace::StepTotals {
                links: 0,
                carried: 0,
                ended: ends.len() as u64,
                started: 0,
            },
            ends,
            starts: Vec::new(),
            evidence: evidence.clone(),
        };
        Ok((metrics, kinds, step, a.layer.clone()))
    });
    match read {
        Ok((metrics, kinds, step, layer)) => Ok(Measured {
            record: base(
                metrics,
                kinds,
                &fired,
                &[
                    "single_input",
                    "correlated_parser",
                    "refusal_stops_at_first",
                ],
            ),
            step,
            source: layer,
            target: None,
            fired,
            table: own,
        }),
        // Input its own format rejects has no elements to count: the record states the outcome and the size.
        Err(error)
            if error.disposition == Disposition::InvalidInput
                || error.disposition == Disposition::Unsupported =>
        {
            let layer = trace::Layer {
                id: subject.source.layer.to_owned(),
                label: clip(subject.source.label, 80),
                role: subject.source.role.to_owned(),
                rank: subject.source.rank,
                lane: subject.source.lane,
                artifact: trace::LayerArtifact {
                    id: subject.source.artifact.to_owned(),
                    media_type: subject.source.media_type.to_owned(),
                    profile: Some(subject.source.profile().to_owned()),
                    bytes: subject.source.bytes.len() as u64,
                    sha256: regen_core::sha256(subject.source.bytes),
                },
                universe: "typed_values".to_owned(),
                unit: "typed values".to_owned(),
                totals: trace::Totals {
                    elements: 0,
                    listed: 0,
                },
                groups: Vec::new(),
                elements: Vec::new(),
            };
            let step = trace::Step {
                id: subject.id.to_owned(),
                label: clip(subject.label, 14),
                disposition: refused.disposition.to_owned(),
                sources: vec![subject.source.layer.to_owned()],
                target: None,
                adapter: subject.adapter().to_owned(),
                scope: trace::Scope {
                    universe: "typed_values".to_owned(),
                    measured: 0,
                    outside: 0,
                    reason: Some(clip(
                        &format!(
                            "The source could not be read as {}: {}",
                            subject.source.profile(),
                            error.code
                        ),
                        200,
                    )),
                },
                rules: vec![trace::Rule {
                    label: clip(&format!("stopped: {}", refused.code), 48),
                    effect: "refused".to_owned(),
                    basis: "run".to_owned(),
                    code: Some(refused.code.to_owned()),
                    ..trace::Rule::default()
                }],
                links: Vec::new(),
                bundles: None,
                ends: Vec::new(),
                starts: Vec::new(),
                totals: trace::StepTotals {
                    links: 0,
                    carried: 0,
                    ended: 0,
                    started: 0,
                },
                evidence: evidence.clone(),
            };
            Ok(Measured {
                record: base(vec![size], Vec::new(), &fired, &["single_input"]),
                step,
                source: layer,
                target: None,
                fired,
                table: own,
            })
        }
        Err(error) => Err(error),
    }
}
