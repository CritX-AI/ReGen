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
        Limits, Universe, Version,
    },
};
use std::collections::{BTreeMap, BTreeSet};

/// A conversion whose decisions feed the product directly, without a retained run.
#[derive(Debug)]
pub struct Observation {
    pub output: Vec<u8>,
    statements: crate::Exclusions,
    aligned: Option<aligned::Walk>,
    tracing: bool,
    pub tally: Option<crate::records::Tally>,
}

#[cfg(debug_assertions)]
thread_local! { static PASSES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }

/// Number of traversals of provider decisions on this thread.
#[cfg(debug_assertions)]
#[doc(hidden)]
#[must_use]
pub fn passes() -> u64 {
    PASSES.get()
}

impl Observation {
    /// Execute the selected conversion under the caller's resource and parser budgets.
    /// `trace` requests a listing for a single step; `None` keeps the full
    /// address relation for a chain, where reduction must see all steps.
    /// # Errors
    /// Returns the reader's or writer's refusal, including a refused output allocation.
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: pass the resolved route, trace choice and conversion budgets together"
    )]
    pub fn convert(
        mode: &str,
        trace: Option<bool>,
        from: crate::Profile,
        to: crate::Profile,
        input: &[u8],
        context: &crate::Context<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let statements = crate::Exclusions::default();
        let bound = crate::Context {
            excluded: Some(&statements),
            ..*context
        };
        let (output, aligned) = if let Some(trace) =
            trace.filter(|_| from == crate::Profile::Json && to == from && mode == "same-profile")
        {
            let (output, walk) = aligned::convert(input, trace, limits, cancel)?;
            (output, Some(walk))
        } else {
            (
                crate::provider::conversion_bytes(
                    mode, to, from, input, &bound, limits, cancel, true,
                )
                .map_err(|error| source_failure(error, from, to, input, context, limits, cancel))?,
                None,
            )
        };
        if output.len() as u64 > limits.output_bytes.min(limits.memory_bytes / 16) {
            return Err(crate::source::exceeded(
                if limits.memory_bytes / 16 < limits.output_bytes {
                    "memory_bytes"
                } else {
                    "output_bytes"
                },
                "measurement output bytes",
                output.len() as u64,
                limits.output_bytes.min(limits.memory_bytes / 16),
                regen_core::Quantity::Bytes,
            ));
        }
        Ok(Self {
            output,
            statements,
            aligned,
            tracing: trace.unwrap_or(true),
            tally: None,
        })
    }
}

// A target writer or the smaller measurement index can exhaust storage before
// counting the source. Give the same input refusal precedence as native admission.
// Successful conversions do not need another reading or a second decision pass.
fn source_failure(
    error: Error,
    from: crate::Profile,
    to: crate::Profile,
    input: &[u8],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Error {
    if error.disposition == Disposition::LimitExceeded
        && error.refusal.as_ref().is_none_or(|r| r.budget != "units")
    {
        let grouped = crate::has_document_view(from)
            || crate::has_document_view(to)
            || input.len() > crate::records::PER_UNIT_SOURCE_BYTES;
        if let Err(refusal) =
            crate::source_units_checked(from, input, context, grouped, "input", limits, cancel)
        {
            return refusal;
        }
    }
    error
}

struct Row<'a> {
    universe: &'static str,
    span: Option<(u64, u64)>,
    path: &'a [String],
    host: bool,
    element: Option<usize>,
    outputs: &'a [usize],
    disposition: &'a str,
    reason: &'a str,
    policy: Option<&'a str>,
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
fn artifact(side: &PairSide<'_>, role: &str, digest: Option<&str>) -> Artifact {
    Artifact {
        id: side.artifact.to_owned(),
        label: Some(clip(side.label, 80)),
        role: role.to_owned(),
        profile: Some(side.profile().to_owned()),
        media_type: side.media_type.to_owned(),
        bytes: side.bytes.len() as u64,
        sha256: digest.map_or_else(|| regen_core::sha256(side.bytes), str::to_owned),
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
    listing: bool,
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
            listing,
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
    conversion_data(subject, run, units, None, context, limits, cancel)
}
/// Measure the typed decisions of a completed conversion without encoding its records.
/// # Errors
/// Refuses a missing target, an unreadable side or an exceeded measurement budget.
pub fn observed(
    subject: &Subject<'_>,
    observation: &Observation,
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    conversion_data(
        subject,
        None,
        None,
        Some(observation),
        context,
        limits,
        cancel,
    )
    .map_err(|error| match &subject.target {
        Some(target) => source_failure(
            error,
            subject.source.profile,
            target.profile,
            subject.source.bytes,
            context,
            limits,
            cancel,
        ),
        None => error,
    })
}
fn conversion_data(
    subject: &Subject<'_>,
    run: Option<&Run<'_>>,
    units: Option<&[Retained<'_>; 2]>,
    observation: Option<&Observation>,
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
    let grouped = crate::has_document_view(subject.source.profile)
        || crate::has_document_view(target.profile)
        || ((observation.is_some()
            || run.is_some_and(|run| crate::records::is_compact(run.dispositions.bytes)))
            && subject.source.bytes.len() > crate::records::PER_UNIT_SOURCE_BYTES);
    let context = &crate::Context {
        rst_markup: crate::rst_markup_pair(subject.source.profile, target.profile),
        ..*context
    };
    let listing = observation.is_none_or(|rows| rows.tracing);
    reading(
        &frame.source,
        context,
        grouped,
        listing,
        limits,
        cancel,
        |a| {
            reading(
                &PairSide::of(target),
                context,
                grouped,
                listing,
                limits,
                cancel,
                |b| measure(&frame, a, b, run, units, observation, limits, cancel),
            )
        },
    )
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
    let context = &crate::Context {
        rst_markup: pair
            .source
            .host()
            .zip(pair.target.host())
            .is_some_and(|(a, b)| crate::rst_markup_pair(a, b)),
        ..*context
    };
    let grouped = [pair.source.host(), pair.target.host()]
        .into_iter()
        .flatten()
        .any(crate::has_document_view);
    reading(&pair.source, context, grouped, true, limits, cancel, |a| {
        reading(&pair.target, context, grouped, true, limits, cancel, |b| {
            measure(&frame, a, b, None, None, None, limits, cancel)
        })
    })
}
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "J-PERFORMANCE: live decisions, retained rows and supplied pairs share one set of borrowed counters without buffering live links"
)]
fn measure(
    frame: &Frame<'_>,
    a: &Side<'_>,
    b: &Side<'_>,
    run: Option<&Run<'_>>,
    units: Option<&[Retained<'_>; 2]>,
    observation: Option<&Observation>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Measured> {
    let table = frame.table;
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
    let produced = run.is_some() || observation.is_some();
    let metrics_only = observation.is_some_and(|row| !row.tracing);
    let mut stats = Stats::default();
    let mut counted = vec![false; a.layer.elements.len()];
    let mut carried = vec![false; a.paths.len()];
    let mut order = vec![
        (None, true);
        if metrics_only {
            a.paths.len()
        } else {
            a.layer.groups.len()
        }
    ];
    let mut source_spans = Vec::new();
    let mut output_spans = Vec::new();
    let mut kind_pairs = Vec::<Part>::new();
    let mut denominator = |at: usize| {
        if metrics_only
            || counted
                .get_mut(at)
                .is_some_and(|seen| !std::mem::replace(seen, true))
        {
            match a.class(at) {
                "string" | "number" | "boolean" | "null" | "datetime" => stats.scalar_total += 1,
                "name" => stats.name_total += 1,
                "map" | "sequence" => stats.holder_total += 1,
                _ => (),
            }
        }
    };
    let policy = exact_policy();
    let mut links = Vec::new();
    let mut unchecked = 0u64;
    let mut undeclared = BTreeMap::<(String, String), u64>::new();
    let mut extra = Vec::<((String, String), u64)>::new();
    let mut addresses = (String::new(), String::new());
    let mut link = |from: usize,
                    to: usize,
                    named: Option<usize>,
                    last: bool,
                    fired: &mut [u64]|
     -> Result<()> {
        let missing = || Error::missing("measured link endpoint");
        let (class, address, group) = if metrics_only {
            let left = a.address(from, &mut addresses.0)?;
            let right = b.address(to, &mut addresses.1)?;
            (
                a.class(from) == b.class(to),
                left == right && addresses.0 == addresses.1,
                a.index.as_ref().ok_or_else(missing)?.place(from).0,
            )
        } else {
            let ea = a.layer.elements.get(from).ok_or_else(missing)?;
            let eb = b.layer.elements.get(to).ok_or_else(missing)?;
            (
                ea.class == eb.class,
                ea.address == eb.address && ea.role == eb.role,
                ea.group.and_then(|n| usize::try_from(n).ok()),
            )
        };
        let first = !std::mem::replace(carried.get_mut(from).ok_or_else(missing)?, true);
        stats.carried += u64::from(first);
        stats.link_count += 1;
        let leaf = a.leaf(from);
        let value = leaf
            && same_value(a, from, b, to, &policy, cancel).unwrap_or_else(|| {
                unchecked += 1;
                false
            });
        let lexeme = leaf && a.text(from).is_some_and(|text| Some(text) == b.text(to));
        if lexeme {
            source_spans.extend(a.span(from));
            output_spans.extend(b.span(to));
        }
        stats.leaves += u64::from(leaf);
        stats.values += u64::from(value);
        stats.classes += u64::from(class);
        stats.addresses += u64::from(address);
        stats.lexemes += u64::from(lexeme);
        match a.class(from) {
            "string" | "number" | "boolean" | "null" | "datetime" => {
                stats.scalars += u64::from(first);
                stats.scalar_links += 1;
                stats.scalar_values += u64::from(value);
            }
            "name" => {
                stats.names += u64::from(first);
                stats.name_links += 1;
                stats.name_values += u64::from(value);
            }
            "map" | "sequence" => stats.holders += u64::from(first),
            _ => (),
        }
        if last
            && let Some(group) = group
            && let Some(at) = b.position(to)
        {
            let (previous, ordered) = order.get_mut(group).ok_or_else(missing)?;
            *ordered &= previous.is_none_or(|position| position <= at);
            *previous = Some(at);
        }
        let source = a.paths.get(from).ok_or_else(missing)?;
        let target = b.paths.get(to).ok_or_else(missing)?;
        let declared = table.and_then(|table| {
            table.observed("typed_values", source.as_slice(), Some(target.as_slice()))
        });
        let selected = if own { named } else { named.or(declared) };
        let rule = if let Some(rule) = selected {
            *fired.get_mut(rule).ok_or_else(missing)? += 1;
            rule
        } else {
            let pair = (a.kind(from), b.kind(to));
            if table.is_some() && declared.is_none() {
                *undeclared.entry(pair.clone()).or_default() += 1;
            }
            let next = extra.len();
            let at = match extra
                .iter_mut()
                .enumerate()
                .find(|(_, (known, _))| *known == pair)
            {
                Some((at, (_, count))) => {
                    *count += 1;
                    at
                }
                None if rule_count + next < 64 => {
                    extra.push((pair, 1));
                    next
                }
                None if next != 0 => next - 1,
                None => {
                    return Err(crate::source::exceeded(
                        "rules",
                        "a trace step holds 64 rules and this table leaves none for an undeclared kind pair",
                        rule_count as u64 + 1,
                        64,
                        regen_core::Quantity::Records,
                    ));
                }
            };
            rule_count + at
        };
        let key = clip(&format!("{} → {}", a.kind(from), b.kind(to)), 96);
        if let Some(part) = kind_pairs.iter_mut().find(|part| part.key == key) {
            *part.value.get_or_insert(0) += 1;
        } else {
            let merged = table.is_some_and(|table| table::sources_of(table, target).len() > 1);
            let note = if a.class(from) != b.class(to) {
                "class_changed"
            } else if merged {
                "collapsed"
            } else if source.last() == target.last() {
                "same"
            } else {
                "refined"
            };
            kind_pairs.push(
                Part::count(key, 1)
                    .with_rule((rule < rule_count).then_some(rule))
                    .with_note(note),
            );
        }
        if !metrics_only {
            let same = [
                (value, "value"),
                (class, "class"),
                (address, "address"),
                (lexeme, "lexeme"),
            ]
            .into_iter()
            .filter(|(yes, _)| *yes)
            .map(|(_, word)| word.to_owned())
            .collect();
            links.push(Link {
                source: None,
                from: from as u64,
                to: to as u64,
                rule: rule as u64,
                same,
            });
        }
        Ok(())
    };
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
    let excluding = |element: usize, reason: &str| {
        table.and_then(|table| {
            by_reason
                .get(reason)
                .copied()
                .or_else(|| table.observed("typed_values", a.paths.get(element)?.as_slice(), None))
        })
    };
    let mut collect = |unit: Row<'_>| -> Result<()> {
        match universes
            .iter_mut()
            .find(|(universe, _)| *universe == unit.universe)
        {
            Some((_, count)) => *count += 1,
            None => universes.push((unit.universe.to_owned(), 1)),
        }
        *recorded.entry(unit.universe).or_default() += 1;
        if unit.host {
            *reconciled.entry(unit.universe).or_default() += 1;
        }
        if unit.universe == "lexical_trivia"
            && let Some(span) = &unit.span
        {
            lexical.push((
                usize::try_from(span.0).map_err(|_overflow| Error::limit("lexical start"))?,
                usize::try_from(span.1).map_err(|_overflow| Error::limit("lexical end"))?,
            ));
        }
        let carried = matches!(unit.disposition, "mapped" | "passthrough");
        if unit.universe != "typed_values" {
            if carried {
                return Ok(());
            }
            let rule = if unit.disposition == "excluded" {
                table.and_then(|table| table.observed(unit.universe, unit.path, None))
            } else {
                None
            };
            if let Some(rule) = rule {
                *fired
                    .get_mut(rule)
                    .ok_or_else(|| Error::missing("spelling rule"))? += 1;
            }
            let label = clip(
                &match unit.universe {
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
            let outcome = end_state(unit.disposition);
            let bytes = match unit.universe {
                "syntax" => None,
                _ => unit.span.as_ref().map(|span| span.1 - span.0),
            };
            // A shared label such as "syntax" can cover several distinct table rules.
            match lost.iter_mut().find(|entry| {
                entry.universe == unit.universe
                    && entry.label == label
                    && entry.state == outcome
                    && entry.rule == rule
            }) {
                Some(entry) => {
                    entry.count += 1;
                    if let (Some(sum), Some(bytes)) = (entry.bytes.as_mut(), bytes) {
                        *sum += bytes;
                    }
                }
                None => lost.push(Lost {
                    universe: unit.universe.to_owned(),
                    label,
                    state: outcome,
                    rule,
                    count: 1,
                    bytes,
                    reason: unit.reason.to_owned(),
                    policy: unit.policy.map(str::to_owned),
                }),
            }
            return Ok(());
        }
        // A typed-value record is located by its occurrence in the host's own reading.
        let Some(element) = unit.element else {
            return Ok(());
        };
        kind_row(&mut kinds, element, unit.disposition);
        let outputs = unit.outputs;
        let named = by_carrying.get(unit.reason).copied();
        if metrics_only {
            // Live decisions have one row per source element and at most one target.
            denominator(element);
            if let Some(&target) = outputs.first() {
                link(element, target, named, true, &mut fired)?;
            } else {
                stats.ended += 1;
                if unit.disposition == "excluded"
                    && let Some(rule) = excluding(element, unit.reason)
                    && let Some(count) = fired.get_mut(rule)
                {
                    *count += 1;
                }
            }
            return Ok(());
        }
        if outputs.is_empty() {
            ended.push((
                element,
                if carried {
                    "unknown".to_owned()
                } else {
                    unit.disposition.to_owned()
                },
                unit.policy.map(str::to_owned),
                unit.reason.to_owned(),
            ));
        }
        for &output in outputs {
            pairs.push((
                element,
                output,
                if unit.disposition == "passthrough" {
                    "passthrough"
                } else {
                    "mapped"
                },
                named,
            ));
        }

        Ok(())
    };
    if let Some(observation) = observation {
        let mode = frame
            .conversion
            .ok_or_else(|| Error::missing("measured conversion mode"))?;
        let (Some(left), Some(right)) = (&a.index, &b.index) else {
            return Err(Error::missing("measured conversion indexes"));
        };
        let policy = EquivalencePolicy {
            number: EquivalencePolicyNumber::ExactValue,
            nan: EquivalencePolicyNan::Unsupported,
            ..exact_policy()
        };
        let exact =
            mode == "same-profile" && left.profile() == right.profile() && a.bytes == b.bytes;
        let decisions = crate::provider::decisions::Decisions::new(
            &observation.statements,
            mode,
            left.profile(),
            right.profile(),
            Some(left),
            Some(right),
            mode != "same-profile",
        );
        #[cfg(debug_assertions)]
        PASSES.set(PASSES.get() + 1);
        for (&occurrence, unit) in &a.units {
            crate::source::check_cancel(cancel)?;
            let node = a.elements.get(&occurrence).copied();
            let alias = node.is_some_and(|n| left.is_reference_node(n))
                || unit.path.iter().any(|part| part == "alias-expansion");
            let decision = decisions.decide(
                node,
                unit.kind,
                unit.span,
                alias,
                a.bytes,
                b.bytes,
                exact,
                false,
                true,
                false,
                &policy,
                cancel,
                |_| Ok(()),
            )?;
            if let Some(tally) = &observation.tally {
                let mut path = [""; 64];
                for (slot, part) in path.iter_mut().zip(&unit.path) {
                    *slot = part;
                }
                tally.add(
                    unit.kind,
                    path.get(..unit.path.len()).ok_or_else(|| {
                        crate::source::exceeded(
                            "depth",
                            "unit path depth",
                            unit.path.len() as u64,
                            path.len() as u64,
                            regen_core::Quantity::Levels,
                        )
                    })?,
                    decision.disposition,
                )?;
            }
            let output = match decision.disposition {
                "passthrough" => node,
                "mapped" => decision.target,
                _ => None,
            };
            collect(Row {
                universe: unit.universe,
                span: unit.span,
                path: &unit.path,
                host: true,
                element: node,
                outputs: output.as_slice(),
                disposition: decision.disposition,
                reason: decision.reason,
                policy: decision.dropped.or_else(|| {
                    (decision.disposition == "excluded").then_some("normalization-loss")
                }),
            })?;
        }
        records = a.units.len() as u64;
        for unit in b.units.values().filter(|u| u.kind != Universe::TypedValues) {
            *started.entry(unit.universe.to_owned()).or_default() += 1;
        }
    } else if let Some(run) = run {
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
                let unit = &row.unit;
                let universe = layer::universe_name(unit.universe);
                let host = a.units.get(&unit.occurrence).is_some_and(|host| {
                    host.universe == universe && host.span == unit.span && host.path == unit.path
                });
                let outputs = row
                    .outputs
                    .iter()
                    .filter(|_| matches!(row.disposition.as_str(), "mapped" | "passthrough"))
                    .filter_map(|output| {
                        b.elements.get(&output.occurrence).copied().filter(|found| {
                            output.universe == Universe::TypedValues
                                && b.paths[*found] == output.path
                                && b.layer
                                    .elements
                                    .get(*found)
                                    .and_then(|row| row.span)
                                    .map(|s| (s.start, s.end))
                                    == output.span
                        })
                    })
                    .collect::<Vec<_>>();
                collect(Row {
                    universe,
                    span: unit.span,
                    path: &unit.path,
                    host,
                    element: host
                        .then(|| a.elements.get(&unit.occurrence).copied())
                        .flatten(),
                    outputs: &outputs,
                    disposition: &row.disposition,
                    reason: &row.reason,
                    policy: row.policy.as_deref(),
                })
            })
            .map_err(|error| unreadable("the dispositions", run.dispositions.id, error))?;
        implementation =
            crate::records::provenance(run.provenance.bytes, tables.as_ref(), limits, |universe| {
                if let Some(universe) =
                    universe.filter(|universe| *universe != Universe::TypedValues)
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
    if run.is_some() {
        pairs.sort_by_key(|pair| (pair.0, pair.1));
    }
    for (element, ..) in &ended {
        denominator(*element);
    }
    for (i, &(from, to, _, named)) in pairs.iter().enumerate() {
        crate::source::check_cancel(cancel)?;
        denominator(from);
        let final_target = pairs.get(i + 1).is_none_or(|next| next.0 != from);
        link(
            from,
            to,
            if own {
                claimed.get(&from).copied()
            } else {
                named
            },
            final_target,
            &mut fired,
        )?;
    }
    let ends: Vec<Terminal> = ended
        .iter()
        .map(|(element, disposition, policy, reason)| Terminal {
            element: Some(*element as u64),
            state: if produced || disposition == "excluded" {
                end_state(disposition)
            } else {
                "omitted"
            }
            .to_owned(),
            rule: if produced {
                (disposition == "excluded")
                    .then(|| excluding(*element, reason))
                    .flatten()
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
    stats.ordered = order
        .iter()
        .enumerate()
        .filter(|&(at, &(_, ordered))| {
            let element = if metrics_only {
                Some(at)
            } else {
                a.layer
                    .groups
                    .get(at)
                    .and_then(|group| usize::try_from(group.element?).ok())
            };
            ordered
                && element.is_some_and(|node| {
                    node != 0 && carried.get(node) == Some(&true) && !a.leaf(node)
                })
        })
        .count() as u64;
    let typed_total = if produced {
        recorded.get("typed_values").copied().unwrap_or(0)
    } else {
        a.layer.elements.len() as u64
    };
    // A ReqIF side that is a fragment of a tool's model says how many of its references name nothing it holds: the
    // source's count, or where the source states none, the target's (a written fragment holds the source's references).
    #[cfg(feature = "reqif")]
    let unresolved: usize = [
        (frame.source.host(), a.bytes),
        (frame.target.as_ref().and_then(PairSide::host), b.bytes),
    ]
    .into_iter()
    .filter(|(profile, _)| *profile == Some(crate::Profile::Reqif))
    .map(|(_, bytes)| crate::reqif::unresolved_references(bytes, limits, cancel).unwrap_or(0))
    .find(|count| *count > 0)
    .unwrap_or(0);
    #[cfg(not(feature = "reqif"))]
    let unresolved = 0usize;
    let stats = Stats {
        unresolved,
        typed_total,
        exact: exactly_once(&lexical),
        ended: stats.ended + ended.len() as u64,
        source_bytes: union(source_spans),
        output_bytes: union(output_spans),
        unchecked,
        lost,
        kinds,
        universes,
        started,
        recorded,
        reconciled,
        kind_pairs,
        links,
        ends,
        fired,
        implementation,
        evidence,
        undeclared,
        extra,
        misfits,
        claimed,
        records,
        syntax: a
            .units
            .values()
            .filter(|unit| unit.universe == "syntax")
            .count() as u64,
        host_typed: a
            .units
            .values()
            .filter(|unit| unit.universe == "typed_values")
            .count() as u64,
        ..stats
    };
    finish(frame, a, b, run, produced, stats)
}

#[derive(Default)]
struct Stats {
    unresolved: usize,
    carried: u64,
    scalars: u64,
    scalar_total: u64,
    names: u64,
    name_total: u64,
    holders: u64,
    holder_total: u64,
    typed_total: u64,
    exact: u64,
    ended: u64,
    values: u64,
    leaves: u64,
    scalar_values: u64,
    scalar_links: u64,
    name_values: u64,
    name_links: u64,
    classes: u64,
    addresses: u64,
    link_count: u64,
    ordered: u64,
    lexemes: u64,
    source_bytes: u64,
    output_bytes: u64,
    unchecked: u64,
    lost: Vec<Lost>,
    kinds: Vec<KindRow>,
    universes: Vec<(String, u64)>,
    started: BTreeMap<String, u64>,
    recorded: BTreeMap<&'static str, u64>,
    reconciled: BTreeMap<&'static str, u64>,
    kind_pairs: Vec<Part>,
    links: Vec<Link>,
    ends: Vec<Terminal>,
    fired: Vec<u64>,
    implementation: Option<Implementation>,
    evidence: Vec<Evidence>,
    undeclared: BTreeMap<(String, String), u64>,
    extra: Vec<((String, String), u64)>,
    misfits: Vec<String>,
    claimed: BTreeMap<usize, usize>,
    records: u64,
    host_typed: u64,
    syntax: u64,
    bundles: Option<Vec<trace::Bundle>>,
}

#[expect(
    clippy::too_many_lines,
    clippy::similar_names,
    reason = "J-INTERFACE: assemble the metric and trace contracts together from shared counts, retaining their distinct rule, start and end vocabulary"
)]
fn finish(
    frame: &Frame<'_>,
    a: &Side<'_>,
    b: &Side<'_>,
    run: Option<&Run<'_>>,
    produced: bool,
    stats: Stats,
) -> Result<Measured> {
    let Stats {
        mut lost,
        kinds,
        universes,
        started,
        recorded,
        reconciled,
        kind_pairs,
        links,
        mut ends,
        fired,
        implementation,
        mut evidence,
        undeclared,
        extra,
        misfits,
        claimed,
        records,
        unchecked,
        ..
    } = stats;
    let target = frame
        .target
        .as_ref()
        .ok_or_else(|| Error::missing("measured output"))?;
    let table = frame.table;
    let step_id = frame.id;
    let own = frame.pair.is_some_and(|pair| pair.table.is_some());
    let claims = frame.pair.and_then(|pair| pair.claims);
    let (source, output) = (&frame.source, target);
    let by = if produced { "producer" } else { "host" };
    let seen: &[&str] = if produced {
        &["dispositions"]
    } else {
        &["source_bytes", "output_bytes"]
    };
    let mut metrics = vec![
        Metric::share(
            "coverage.typed_values",
            stats.carried,
            stats.typed_total,
            "typed values",
        )
        .by(by)
        .from(seen),
        Metric::share(
            "coverage.scalars",
            stats.scalars,
            stats.scalar_total,
            "scalar values",
        )
        .by(by)
        .from(seen),
        Metric::share(
            "coverage.names",
            stats.names,
            stats.name_total,
            "member names",
        )
        .by(by)
        .from(seen),
        Metric::share(
            "coverage.containers",
            stats.holders,
            stats.holder_total,
            "containers",
        )
        .by(by)
        .from(seen),
    ];
    if produced {
        // Every source byte lies inside exactly one recorded lexical leaf.
        let exact = stats.exact;
        let host_count = |universe: &str| {
            if universe == "syntax" {
                stats.syntax
            } else {
                stats.host_typed
            }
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
            let mut rules = lost
                .iter()
                .filter(|entry| entry.universe == universe)
                .map(|entry| entry.rule);
            let first = rules.next()??;
            rules.all(|rule| rule == Some(first)).then_some(first)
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
            Part::count("typed values", stats.ended),
        ];
        if other > 0 {
            parts.push(Part::count("other units", other));
        }
        metrics.push(
            Metric::count(
                "loss.units",
                lost.iter().map(|entry| entry.count).sum::<u64>() + stats.ended,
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
                let range = usize::try_from(start)
                    .map_err(|_overflow| Error::limit("unlisted start"))?
                    ..usize::try_from(end).map_err(|_overflow| Error::limit("unlisted end"))?;
                let text: String = String::from_utf8_lossy(
                    side.bytes
                        .get(range)
                        .ok_or_else(|| Error::missing("unlisted span"))?,
                )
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
    let native = (produced && a.index.is_none())
        || matches!((&a.index, &b.index), (Some(left), Some(right)) if left.comparable(right));
    let mut value = Metric::share(
        "fidelity.value",
        stats.values,
        stats.leaves,
        "names and scalars",
    )
    .from(&both)
    .relation(if native {
        VALUE_RELATION
    } else {
        CANON_RELATION
    })
    .parts([
        Part::share("scalar values", stats.scalar_values, stats.scalar_links),
        Part::share("member names", stats.name_values, stats.name_links),
    ]);
    if unchecked > 0 {
        value = value.state("unknown").reason(&format!(
            "{unchecked} carried values have no comparison between these two profiles in this build"
        ));
    }
    let typed_from: &[&str] = if produced {
        &["dispositions", "format_model"]
    } else {
        &["source_bytes", "output_bytes", "format_model"]
    };
    let placed_from: &[&str] = if produced {
        &["dispositions", "source_bytes", "output_bytes"]
    } else {
        &both
    };
    let order_from: &[&str] = if produced {
        &["dispositions", "output_bytes"]
    } else {
        &both
    };
    metrics.extend([
        value,
        Metric::share(
            "fidelity.type",
            stats.classes,
            stats.link_count,
            "typed values",
        )
        .from(typed_from)
        .parts(kind_pairs),
        Metric::share(
            "fidelity.structure",
            stats.addresses,
            stats.link_count,
            "typed values",
        )
        .from(placed_from),
        Metric::share("fidelity.order", stats.ordered, stats.holders, "containers")
            .from(order_from),
        Metric::share(
            "fidelity.lexeme",
            stats.lexemes,
            stats.leaves,
            "names and scalars",
        )
        .from(&both),
        Metric::share(
            "bytes.source_carried",
            stats.source_bytes,
            source.bytes.len() as u64,
            "bytes",
        )
        .from(&both),
        Metric::share(
            "bytes.target_from_source",
            stats.output_bytes,
            output.bytes.len() as u64,
            "bytes",
        )
        .from(&both),
    ]);
    let ruled: &[&str] = if produced {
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
    if let Some(table) = table {
        let unseen = Metric::count("exercise.undeclared", undeclared.len() as u64, "kind pairs")
            .from(ruled)
            .parts(
                undeclared
                    .iter()
                    .map(|((from, to), count)| Part::count(format!("{from} → {to}"), *count)),
            );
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
    } else {
        let reason = frame.no_table();
        metrics.extend([
            Metric::unsupported("exercise.rules", &reason).from(&["rule_table"]),
            Metric::unsupported("exercise.undeclared", &reason).from(&["rule_table"]),
        ]);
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
    }
    if produced {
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
    for ((from, to), count) in &extra {
        rules.push(trace::Rule {
            label: clip(&format!("{from} → {to}"), 48),
            effect: "mapped".to_owned(),
            basis: "run".to_owned(),
            source_kind: Some(from.clone()),
            target_kind: Some(to.clone()),
            general: Some(clip(
                if undeclared.contains_key(&(from.clone(), to.clone())) {
                    "undeclared: no rule of the table covers this pair"
                } else if table.is_some() {
                    "observed: no claim of the rule trace covers it"
                } else {
                    "observed: no rule table is declared"
                },
                48,
            )),
            count: *count,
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
        bytes: if entry.universe == "source_bytes" && produced {
            Some(source.bytes.len() as u64)
        } else {
            entry.bytes
        },
        reason: Some(clip(&entry.reason, 200)).filter(|reason| !reason.is_empty()),
        policy: entry.policy.clone(),
        ..Terminal::default()
    }));
    let starts: Vec<Terminal> = started.iter().map(|(universe, count)| Terminal { units: Some(Units { universe: universe.clone(), label: match universe.as_str() { "syntax" => "syntax".to_owned(), "lexical_trivia" => "lexical units".to_owned(), "source_bytes" => "target bytes".to_owned(), other => clip(&universe_words(other), 48) } }),
        state: if produced { "normalized" } else { "generated" }.to_owned(), rule: None, count: *count,
        reason: Some(if produced { "Written by the target format's writer; the provenance record attributes it to the whole source, not to one element." } else { "Units of the target outside its typed values, counted by the host; pair mode has no provenance record." }.to_owned()), ..Terminal::default() }).collect();
    let listed = a.supplied.as_ref().map(|who| clip(&format!("The source elements are a list supplied by {who}; no parser of this build read the artifact."), 200));
    let (measured, outside) =
        regen_core::evidence::measured_scope(a.layer.totals.elements, stats.carried, stats.ended)
            .ok_or_else(|| {
            Error::invalid(
                "measure_scope",
                "measured units exceed the source population",
            )
        })?;
    let step = trace::Step {
        id: step_id.to_owned(),
        label: clip(frame.label, 14),
        disposition: "completed".to_owned(),
        sources: vec![source.layer.to_owned()],
        target: Some(output.layer.to_owned()),
        adapter: frame.adapter().to_owned(),
        scope: trace::Scope {
            universe: "typed_values".to_owned(),
            measured,
            outside,
            reason: listed,
        },
        totals: trace::StepTotals {
            links: stats.link_count,
            carried: stats.carried,
            ended: ends.iter().map(|end| end.count).sum(),
            started: starts.iter().map(|start| start.count).sum(),
        },
        rules,
        links,
        bundles: stats.bundles,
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
    if produced || claims.is_some() {
        caveats.push("producer_asserted_mapping");
    }
    if produced || a.index.is_some() || b.index.is_some() {
        caveats.push("correlated_parser");
    }
    caveats.push("no_independent_oracle");
    // Without the conversion's own records a link is the element at the same address: a value its conversion moved to
    // another address reads as ended there and another as carried in its place.
    if !produced
        && [frame.source.host(), target.host()]
            .into_iter()
            .flatten()
            .any(|p| {
                crate::has_document_view(p)
                    || matches!(p, crate::Profile::Xml | crate::Profile::Xhtml)
            })
    {
        caveats.push("pairs_by_address");
    }
    // A profile that delimits units it does not check against its grammar says so in every record it reads or writes.
    #[cfg(feature = "requirements")]
    if !frame
        .source
        .host()
        .zip(target.host())
        .is_some_and(|(a, b)| crate::rst_markup_pair(a, b))
        && [frame.source.host(), target.host()]
            .into_iter()
            .flatten()
            .any(|profile| crate::requirements::validity(profile).is_some())
    {
        caveats.push("opaque_not_validated");
    }
    let unresolved = stats.unresolved;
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
                .enumerate()
                .filter(|(at, path)| {
                    path.last().is_some_and(|kind| kind == "opaque")
                        && side.text(*at).is_some_and(|bytes| {
                            crate::rst::is_include(&clip(&String::from_utf8_lossy(bytes), 48))
                        })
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
        inputs: vec![artifact(source, "source", Some(&a.layer.artifact.sha256))],
        output: Some(artifact(output, "output", Some(&b.layer.artifact.sha256))),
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

/// Measure the ordered, one-to-one mapping of a JSON normalization. The writer
/// preserves every kind, member, number token and position. Check both readings
/// together and retain only the requested trace listing, not two address indexes.
/// The second result says whether the writer sampled links or folded groups.
/// # Errors
/// Refuses unreadable or unequal typed values, or a population outside the budget.
pub fn normalized_json(
    subject: &Subject<'_>,
    observation: Option<&Observation>,
    listing: Option<usize>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Measured, bool)> {
    let target = subject
        .target
        .as_ref()
        .ok_or_else(|| Error::missing("normalized JSON output"))?;
    if subject.source.profile != crate::Profile::Json
        || target.profile != crate::Profile::Json
        || subject.conversion != "same-profile"
    {
        return Err(Error::invalid(
            "measure_subject",
            "expected JSON normalization",
        ));
    }
    let table = Table::of(&crate::rules::JSON_FORMAT);
    let frame = Frame {
        id: subject.id,
        label: subject.label,
        operation: subject.operation,
        conversion: Some(subject.conversion),
        source: PairSide::of(&subject.source),
        target: Some(PairSide::of(target)),
        table: Some(&table),
        pair: None,
    };
    aligned::measure(&frame, &table, listing, observation, limits, cancel)
}
mod aligned;

#[test]
fn folding_without_link_loss_agrees_with_a_full_address_join() -> Result<()> {
    use crate::{Context, Profile::Json, measure::laws};
    use regen_core::NeverCancel;
    let limits = Limits::bounded();
    let context = Context::default();
    let arrays = ["[{},{},{},{},{}]"; 200].join(",");
    let data = format!("[{arrays}]");
    let input = data.as_bytes();
    let convert = |trace| {
        Observation::convert(
            "same-profile",
            trace,
            Json,
            Json,
            input,
            &context,
            &limits,
            &NeverCancel,
        )
    };
    let streamed = convert(Some(true))?;
    let source = Bound {
        layer: "input",
        artifact: "input",
        label: "Input",
        role: "source",
        rank: 0,
        lane: 0,
        profile: Json,
        media_type: "application/json",
        bytes: input,
    };
    let subject = Subject {
        id: "normalize",
        label: "Normalize",
        operation: "serialize",
        conversion: "same-profile",
        source,
        target: Some(Bound {
            layer: "output",
            artifact: "result.json",
            label: "Output",
            role: "target",
            rank: 1,
            bytes: &streamed.output,
            ..source
        }),
        target_profile: None,
    };
    let (sample, sampled) =
        normalized_json(&subject, Some(&streamed), Some(2048), &limits, &NeverCancel)?;
    let full = observed(&subject, &convert(None)?, &context, &limits, &NeverCancel)?;
    let unlisted = convert(Some(false))?;
    #[cfg(debug_assertions)]
    let before = passes();
    let counts = observed(&subject, &unlisted, &context, &limits, &NeverCancel)?;
    #[cfg(debug_assertions)]
    assert_eq!(passes() - before, 1);
    let (member, ..) = counts.member(None, false, None, None);
    let expected = super::Expectation {
        completed: true,
        code: None,
    };
    assert!(expected.matches(&member));
    assert_eq!(member.record, full.record);
    assert_eq!(sample.record, full.record);
    let joined = trace::Trace::assemble(
        "JSON",
        "",
        None,
        vec![
            full.source,
            full.target.ok_or_else(|| Error::missing("target"))?,
        ],
        vec![full.step],
    )?;
    let reduced = trace::reduce(&joined, 2048, trace::DEFAULT_PER_STRATUM)?;
    assert!(sampled && reduced.listing.mode == "sampled");
    assert_eq!(Some(&sample.source), reduced.layers.first());
    assert_eq!(Some(&sample.step), reduced.steps.first());
    let layers = ["input", "output"];
    let from = ["source_bytes", "output_bytes"];
    assert_eq!(
        laws::normalization_results(false, true, true, subject.id, layers, &from),
        laws::normalization(
            Json,
            input,
            &streamed.output,
            subject.id,
            layers,
            &from,
            &limits,
            &NeverCancel
        )?
    );
    Ok(())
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
    let context = &crate::Context {
        rst_markup: subject
            .target_profile
            .is_some_and(|other| crate::rst_markup_pair(subject.source.profile, other)),
        ..*context
    };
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
        crate::has_document_view(subject.source.profile)
            || subject.target_profile.is_some_and(crate::has_document_view),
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
    let context = &crate::Context {
        rst_markup: pair
            .source
            .host()
            .zip(pair.target.host())
            .is_some_and(|(a, b)| crate::rst_markup_pair(a, b)),
        ..*context
    };
    refuse(
        &pair_frame(pair, table.as_ref()),
        refused,
        context,
        [pair.source.host(), pair.target.host()]
            .into_iter()
            .flatten()
            .any(crate::has_document_view),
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
            inputs: vec![artifact(&subject.source, "source", None)],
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
    let read = reading(
        &subject.source,
        context,
        grouped,
        true,
        limits,
        cancel,
        |a| {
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
        },
    );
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
        // An unreadable or over-budget source has no elements to count.
        Err(error)
            if error.disposition == Disposition::InvalidInput
                || error.disposition == Disposition::Unsupported
                || error.disposition == Disposition::LimitExceeded
                    && refused.disposition == "limit_exceeded" =>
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
