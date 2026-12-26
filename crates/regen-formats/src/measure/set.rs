// SPDX-License-Identifier: Apache-2.0
//! A set of measured transformations: the frozen population, one entry per
//! adapter and the metrics that only a set can state. Refused and missing
//! cases stay in the denominator, so refusing input never improves a share.
use super::record::*;
use super::table;
use crate::model::Model;
use crate::rules::Table;
use regen_core::{Error, Result};

/// What a case manifest expected of one case, frozen before the candidate ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expectation {
    pub completed: bool,
    pub code: Option<String>,
}
impl Expectation {
    /// Match the measured disposition and, for a refusal, its optional diagnostic code.
    #[must_use]
    pub fn matches(&self, member: &MemberInput) -> bool {
        match member.record.disposition.as_str() {
            "completed" => self.completed,
            "unsupported" => {
                !self.completed
                    && self
                        .code
                        .as_ref()
                        .is_none_or(|code| member.code.as_ref() == Some(code))
            }
            _ => false,
        }
    }
}
/// One transformation of the set with what the set needs beside its record.
pub struct MemberInput {
    pub record: Record,
    /// The adapter the member is shown under: a conversion mode or a renderer identity.
    pub adapter: Option<String>,
    /// The member's rule table and how often each rule fired, where a table is declared.
    pub table: Option<Table>,
    pub fired: Vec<u64>,
    /// The refusal code, where the transformation stopped with one.
    pub code: Option<String>,
    pub expectation: Option<Expectation>,
    /// A recorded hold: the case ran, and its outcome is counted as held, not as matched or failed.
    pub held: bool,
    /// Digest of the input's canonical value form, where its profile has one.
    pub value_sha256: Option<String>,
}
impl std::fmt::Debug for MemberInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemberInput")
            .field("held", &self.held)
            .field("fired", &self.fired.len())
            .finish_non_exhaustive()
    }
}
/// A case of the manifest whose input could not be read. It stays in the population.
#[derive(Debug)]
pub struct MissingCase {
    pub id: String,
    pub label: String,
    /// Its place among the cases of the manifest, so the population keeps the manifest's order.
    pub position: usize,
    /// Whether the manifest stated an expected outcome for it; an unread case meets none.
    pub expected: bool,
}
pub struct SetInput {
    pub title: String,
    pub members: Vec<MemberInput>,
    pub missing: Vec<MissingCase>,
    /// The format models tables are read against; a profile without one makes the kind metrics unknown.
    pub models: Vec<Model>,
    /// Adapters that are not format rule tables, for example a template renderer.
    pub adapters: Vec<AdapterEntry>,
    /// Chain survival, where the members form a chain and a complete trace was walked.
    pub chain: Option<Metric>,
    pub reference: Option<Reference>,
    pub caveats: Vec<String>,
}
impl std::fmt::Debug for SetInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetInput")
            .field("members", &self.members.len())
            .field("missing", &self.missing.len())
            .field("models", &self.models.len())
            .finish_non_exhaustive()
    }
}
const CAVEATS: [&str; 16] = [
    "producer_asserted_mapping",
    "correlated_parser",
    "no_independent_oracle",
    "single_input",
    "sample_not_population",
    "target_model_undeclared",
    "source_model_undeclared",
    "reference_origin_not_stated",
    "listing_grouped",
    "listing_sampled",
    "inverse_carries_source",
    "scalar_universe_only",
    "refusal_stops_at_first",
    "supplied_elements",
    "opaque_not_validated",
    "pairs_by_address",
];
/// The caveats that state a count (`unresolved_references:N`, `unexpanded_includes:N`), by the prefix before it.
const COUNTED: [&str; 2] = [super::step::UNRESOLVED, "unexpanded_includes:"];
/// One case of a population: its id, the digests of its source and its reference, and the digest of the
/// element list supplied for a source this build cannot read.
pub type Frozen<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<&'a str>);
/// The digest of a population: member ids with their source and reference digests, one line each. A
/// supplied source list is what the case's denominators are, so its digest is part of the case's line:
/// a list changed after the population was frozen changes the digest.
pub fn manifest_sha256<'a>(lines: impl Iterator<Item = Frozen<'a>>) -> String {
    let mut text = String::new();
    for (id, source, reference, elements) in lines {
        text.push_str(&format!(
            "{id}\t{}\t{}",
            source.unwrap_or("missing"),
            reference.unwrap_or("-")
        ));
        if let Some(elements) = elements {
            text.push_str(&format!("\tsource_elements:{elements}"));
        }
        text.push('\n');
    }
    regen_core::sha256(text.as_bytes())
}
/// The members shown under one adapter, and those of them that completed.
fn of<'a>(members: &'a [MemberInput], adapter: &str) -> Vec<&'a MemberInput> {
    members
        .iter()
        .filter(|member| member.adapter.as_deref() == Some(adapter))
        .collect()
}
fn done<'a>(members: &'a [MemberInput], adapter: &str) -> Vec<&'a MemberInput> {
    of(members, adapter)
        .into_iter()
        .filter(|member| !member.held && member.record.disposition == "completed")
        .collect()
}
fn metric_of<'a>(members: &'a [MemberInput], adapter: &str, id: &str) -> Vec<&'a Metric> {
    done(members, adapter)
        .into_iter()
        .filter_map(|member| member.record.metric(id))
        .collect()
}
/// The digest of the element list a member's source was supplied as.
fn listed(record: &Record) -> Option<&str> {
    record
        .evidence
        .iter()
        .find(|entry| entry.role == "source_elements")
        .map(|entry| entry.sha256.as_str())
}
fn digest<'a>(record: &'a Record, role: &str) -> Option<&'a str> {
    record
        .inputs
        .iter()
        .find(|input| input.role == role)
        .map(|input| input.sha256.as_str())
}
fn aggregate(id: &str, adapter: &str, found: &[&Metric]) -> Option<Metric> {
    let first = found.first()?;
    let mut metric = Metric::verdict(id, verdict(found.iter().all(|metric| metric.passed())))
        .scope("set")
        .by(&first.checked_by)
        .adapter(adapter);
    metric.from.clone_from(&first.from);
    if found.iter().all(|metric| metric.relation == first.relation) {
        metric.relation.clone_from(&first.relation);
    }
    let layers = first
        .anchor
        .as_ref()
        .and_then(|anchor| anchor.layers.clone());
    if found.iter().all(|metric| {
        metric
            .anchor
            .as_ref()
            .and_then(|anchor| anchor.layers.clone())
            == layers
    }) && let Some(anchor) = metric.anchor.as_mut()
    {
        anchor.layers = layers;
    }
    Some(metric)
}
/// Assemble the set record.
pub fn set(input: SetInput) -> Result<Set> {
    let SetInput {
        title,
        members,
        missing,
        models,
        adapters: extra,
        chain,
        reference,
        caveats: stated,
    } = input;
    let cases = members.len() + missing.len();
    if cases == 0 {
        return Err(Error::invalid(
            "measure_cases",
            "a metrics set needs at least one case",
        ));
    }
    if cases > 256 {
        return Err(crate::source::exceeded(
            "cases",
            "a metrics set holds 1 to 256 cases",
            cases as u64,
            256,
            regen_core::Quantity::Records,
        ));
    }
    let model = |profile: &str| models.iter().find(|model| model.profile == profile);
    let (mut population, mut caveats) = (
        Population {
            cases: (members.len() + missing.len()) as u64,
            completed: 0,
            refused: 0,
            invalid: 0,
            failed: 0,
            held: 0,
            missing: missing.len() as u64,
            manifest_sha256: String::new(),
        },
        Vec::new(),
    );
    // The population in manifest order: measured members, with each unread case at its own place.
    let mut lines: Vec<Frozen<'_>> = members
        .iter()
        .map(|member| {
            (
                member.record.id.as_str(),
                digest(&member.record, "source"),
                digest(&member.record, "reference"),
                listed(&member.record),
            )
        })
        .collect();
    let mut places: Vec<&MissingCase> = missing.iter().collect();
    places.sort_by_key(|case| case.position);
    for case in &places {
        lines.insert(
            case.position.min(lines.len()),
            (case.id.as_str(), None, None, None),
        );
    }
    population.manifest_sha256 = manifest_sha256(lines.into_iter());
    for member in &members {
        *match (member.held, member.record.disposition.as_str()) {
            (true, _) => &mut population.held,
            (_, "completed") => &mut population.completed,
            (_, "unsupported") => &mut population.refused,
            (_, "invalid_input") => &mut population.invalid,
            _ => &mut population.failed,
        } += 1;
        caveats.extend(member.record.caveats.iter().cloned());
    }
    let counted = |member: &&MemberInput| !member.held;
    let completed =
        |member: &&MemberInput| !member.held && member.record.disposition == "completed";
    let refused =
        |member: &&MemberInput| !member.held && member.record.disposition == "unsupported";
    // One entry per rule table, in the order members first use it.
    let mut entries: Vec<AdapterEntry> = Vec::new();
    let mut tables: Vec<&Table> = Vec::new();
    for member in &members {
        if let Some(table) = &member.table
            && !tables.iter().any(|known| known.id == table.id)
        {
            tables.push(table);
        }
    }
    let mut order: Vec<&str> = Vec::new();
    for member in &members {
        if let Some(adapter) = member.adapter.as_deref()
            && !order.contains(&adapter)
        {
            order.push(adapter);
        }
    }
    for adapter in &order {
        if let Some(table) = tables.iter().find(|table| table.id == *adapter) {
            let (mut fired, mut inputs) =
                (vec![0u64; table.rules.len()], vec![0u64; table.rules.len()]);
            for member in members
                .iter()
                .filter(|member| member.table.as_ref().is_some_and(|own| own.id == table.id))
            {
                for (index, count) in member.fired.iter().enumerate().take(fired.len()) {
                    fired[index] += count;
                    inputs[index] += u64::from(*count > 0);
                }
            }
            let (mut entry, undeclared) = table::adapter_entry(
                table,
                model(&table.source),
                model(&table.target),
                &fired,
                &inputs,
                &["dispositions", "refusal", "rule_table"],
            );
            // A candidate's own table is exercised only as far as its members said which rule each element followed.
            let stated: Vec<&Metric> = of(&members, adapter)
                .into_iter()
                .filter_map(|member| member.record.metric("exercise.rules"))
                .collect();
            if let (Some(first), Some(exercise)) = (
                stated.first(),
                entry
                    .metrics
                    .iter_mut()
                    .find(|metric| metric.id == "exercise.rules"),
            ) {
                if stated
                    .iter()
                    .all(|metric| metric.state.as_deref() == Some("unsupported"))
                {
                    *exercise = Metric::unsupported(
                        "exercise.rules",
                        first
                            .reason
                            .as_deref()
                            .unwrap_or("no member records which rule each element followed"),
                    )
                    .scope("set")
                    .from(&["rule_table"])
                    .adapter(&table.id);
                } else if let Some(claimed) = stated
                    .iter()
                    .find(|metric| metric.from.iter().any(|source| source == "rule_trace"))
                {
                    (exercise.from, exercise.checked_by) =
                        (claimed.from.clone(), claimed.checked_by.clone());
                }
            }
            caveats.extend(undeclared.into_iter().map(str::to_owned));
            entries.push(entry);
        } else if let Some(entry) = extra.iter().find(|entry| entry.id == *adapter) {
            entries.push(entry.clone());
        }
    }
    let shared = |id: &str, unit: &str, from: &[&str]| {
        let found: Vec<&Metric> = members
            .iter()
            .filter(refused)
            .filter_map(|member| member.record.metric(id))
            .collect();
        Metric::share(
            id,
            found.iter().filter_map(|metric| metric.value).sum(),
            found.iter().filter_map(|metric| metric.of).sum(),
            unit,
        )
        .scope("set")
        .from(from)
    };
    let mut metrics = vec![
        Metric::share(
            "acceptance.inputs",
            population.completed,
            population.cases,
            "transformations",
        )
        .scope("set")
        .from(&["cases"])
        .parts(
            order
                .iter()
                .map(|adapter| {
                    Part::share(
                        *adapter,
                        done(&members, adapter).len() as u64,
                        of(&members, adapter).len() as u64,
                    )
                })
                .collect::<Vec<_>>(),
        ),
        shared(
            "refusal.declared",
            "refusal codes",
            &["refusal", "rule_table"],
        ),
        shared("refusal.no_output", "refused runs", &["refusal"]),
        shared("refusal.located", "refusals", &["refusal", "source_bytes"]),
    ];
    let expected: Vec<(&MemberInput, &Expectation)> = members
        .iter()
        .filter(counted)
        .filter_map(|member| {
            member
                .expectation
                .as_ref()
                .map(|expectation| (member, expectation))
        })
        .collect();
    let met = expected
        .iter()
        .filter(|(member, expectation)| expectation.matches(member))
        .count() as u64;
    metrics.push(
        Metric::share(
            "refusal.expected",
            met,
            expected.len() as u64 + missing.iter().filter(|case| case.expected).count() as u64,
            "expected outcomes",
        )
        .scope("set")
        .from(&["refusal", "cases"]),
    );
    metrics.extend(chain);
    let (inverting, normalizing): (Vec<&&Table>, Vec<&&Table>) = (
        tables
            .iter()
            .filter(|table| table.round_trip.is_some())
            .collect(),
        tables
            .iter()
            .filter(|table| table.source == table.target)
            .collect(),
    );
    for table in &inverting {
        metrics.extend(aggregate(
            "roundtrip.source_restored",
            &table.id,
            &metric_of(&members, &table.id, "roundtrip.source_restored"),
        ));
        metrics.extend(aggregate(
            "roundtrip.target_restored",
            &table.id,
            &metric_of(&members, &table.id, "roundtrip.target_restored"),
        ));
    }
    // Pairs of inputs of one adapter, by the digest of their value and of their output.
    let pairs = |adapter: &str| {
        let known: Vec<(&str, &str, &str, &str)> = done(&members, adapter)
            .into_iter()
            .filter_map(|member| {
                Some((
                    member.record.id.as_str(),
                    member.value_sha256.as_deref()?,
                    digest(&member.record, "source")?,
                    member.record.output.as_ref()?.sha256.as_str(),
                ))
            })
            .collect();
        let mut found = Vec::new();
        for (index, left) in known.iter().enumerate() {
            for right in &known[index + 1..] {
                found.push((*left, *right));
            }
        }
        found
    };
    for table in &normalizing {
        metrics.extend(aggregate(
            "normalize.idempotent",
            &table.id,
            &metric_of(&members, &table.id, "normalize.idempotent"),
        ));
        // A value-equal pair: an input and its own normal form where they differ in bytes, and any two inputs of the set that are value-equal.
        let (mut kept, mut total, mut layers, mut relation, mut from) =
            (0, 0, None, None, vec!["cases".to_owned()]);
        for member in done(&members, &table.id) {
            let (Some(bytes), Some(stable)) = (
                member.record.metric("fidelity.bytes"),
                member.record.metric("normalize.idempotent"),
            ) else {
                continue;
            };
            if !bytes.passed()
                && member
                    .record
                    .metric("roundtrip.grade")
                    .is_some_and(|grade| grade.grade.as_deref() == Some("values"))
            {
                total += 1;
                kept += u64::from(stable.passed());
            }
            (layers, relation, from) = (
                bytes
                    .anchor
                    .as_ref()
                    .and_then(|anchor| anchor.layers.clone()),
                member.record.measured.relation.clone(),
                bytes.from.clone(),
            );
        }
        for ((_, value, source, output), (_, other_value, other_source, other_output)) in
            pairs(&table.id)
        {
            if value == other_value && source != other_source {
                total += 1;
                kept += u64::from(output == other_output);
            }
        }
        let mut congruence =
            Metric::share("congruence.sample", kept, total, "value-equal input pairs")
                .scope("set")
                .adapter(&table.id);
        (congruence.from, congruence.relation) = (from, relation);
        if let (Some(layers), Some(anchor)) = (layers, congruence.anchor.as_mut()) {
            anchor.layers = Some(layers);
        }
        metrics.push(congruence);
    }
    for table in &inverting {
        // Two runs on identical bytes: the forward run, and the forward run on a reconstruction that equals the input byte for byte.
        let repeated: Vec<&Metric> = done(&members, &table.id)
            .into_iter()
            .filter(|member| {
                member
                    .record
                    .metric("roundtrip.source_restored")
                    .is_some_and(|metric| {
                        metric.passed() && metric.relation.as_deref() == Some("bytes")
                    })
            })
            .filter_map(|member| member.record.metric("roundtrip.target_restored"))
            .collect();
        if let Some(first) = repeated.first() {
            let mut repeat = Metric::verdict(
                "determinism.repeat",
                verdict(repeated.iter().all(|metric| metric.passed())),
            )
            .relation("bytes")
            .scope("set")
            .adapter(&table.id);
            (repeat.value, repeat.unit, repeat.from) = (
                Some(2),
                Some("runs on identical bytes".to_owned()),
                first.from.clone(),
            );
            metrics.push(repeat);
        }
        let differing: Vec<_> = pairs(&table.id)
            .into_iter()
            .filter(|((_, value, ..), (_, other, ..))| value != other)
            .collect();
        let collisions: Vec<Part> = differing
            .iter()
            .filter(|((.., output), (.., other))| output == other)
            .map(|((id, ..), (other, ..))| {
                Part::state(
                    format!("{id} and {other}: different values, one output"),
                    "fail",
                )
            })
            .collect();
        metrics.push(
            Metric::share(
                "injectivity.sample",
                collisions.len() as u64,
                differing.len() as u64,
                "input pairs",
            )
            .scope("set")
            .from(&["cases"])
            .adapter(&table.id)
            .parts(collisions),
        );
    }
    let agreed = |id: &str| -> Vec<&Metric> {
        members
            .iter()
            .filter(counted)
            .filter_map(|member| member.record.metric(id))
            .collect()
    };
    if agreed("agreement.values").is_empty() {
        metrics.push(
            Metric::verdict("agreement.values", "not_run")
                .scope("set")
                .by("comparator")
                .from(&["cases"]),
        );
    } else {
        for (id, unit, by) in [
            ("agreement.bytes", "cases", "host"),
            ("agreement.values", "cases", "comparator"),
            ("agreement.elements", "reference elements", "host"),
        ] {
            let found = agreed(id);
            metrics.push(
                Metric::share(
                    id,
                    found.iter().filter_map(|metric| metric.value).sum(),
                    found.iter().filter_map(|metric| metric.of).sum(),
                    unit,
                )
                .scope("set")
                .by(by)
                .from(&["cases", "output_bytes", "reference_bytes"]),
            );
        }
    }
    metrics.push(
        Metric::verdict("spec.suite_cases", "not_run")
            .scope("set")
            .from(&["suite"]),
    );
    metrics.push(
        Metric::unsupported("spec.constructs_tested", table::NO_INVENTORY)
            .declared("specification", "set", "host")
            .from(&["spec_inventory"]),
    );
    let sized: Vec<(&str, &Metric)> = members
        .iter()
        .filter(completed)
        .filter_map(|member| {
            member
                .record
                .metric("size.record_bytes")
                .map(|metric| (member.record.id.as_str(), metric))
        })
        .collect();
    let mut roles: Vec<String> = Vec::new();
    for (_, metric) in &sized {
        for role in &metric.from {
            if !roles.contains(role) && roles.len() < 4 {
                roles.push(role.clone());
            }
        }
    }
    let mut size = Metric::count(
        "size.record_bytes",
        sized.iter().filter_map(|(_, metric)| metric.value).sum(),
        "bytes",
    )
    .scope("set")
    .parts(
        sized
            .iter()
            .map(|(id, metric)| Part::count(*id, metric.value.unwrap_or(0))),
    );
    size.from = roles;
    metrics.push(size);
    // One completed input an adapter is the weakest sample there is; several lift that caveat.
    caveats.push("sample_not_population".to_owned());
    if order
        .iter()
        .any(|adapter| done(&members, adapter).len() > 1)
    {
        caveats.retain(|caveat| caveat != "single_input");
    }
    caveats.extend(stated);
    // A caveat that counts (unresolved references, unexpanded includes) states the sum over the records that name it,
    // after the named ones, which leave it room among the twelve a record holds.
    let counted: Vec<String> = COUNTED
        .iter()
        .filter_map(|prefix| {
            let sum: u64 = caveats
                .iter()
                .filter_map(|caveat| caveat.strip_prefix(prefix)?.parse::<u64>().ok())
                .sum();
            (sum > 0).then(|| format!("{prefix}{sum}"))
        })
        .collect();
    let mut caveats: Vec<String> = CAVEATS
        .iter()
        .filter(|known| caveats.iter().any(|found| found == *known))
        .map(|known| (*known).to_owned())
        .take(12 - counted.len())
        .collect();
    caveats.extend(counted);
    let mut listed = Vec::new();
    for member in &members {
        let headline: &[&str] = if member.record.disposition == "completed" {
            &[
                "coverage.scalars",
                "fidelity.value",
                "roundtrip.grade",
                "exercise.rules",
            ]
        } else {
            &[
                "coverage.typed_values",
                "refusal.declared",
                "refusal.no_output",
                "exercise.rules",
            ]
        };
        listed.push(Member {
            id: member.record.id.clone(),
            label: member.record.label.clone(),
            adapter: member.adapter.clone(),
            disposition: member.record.disposition.clone(),
            record_sha256: Some(regen_core::sha256(&member.record.to_bytes()?)),
            headline: member
                .record
                .metrics
                .iter()
                .filter(|metric| headline.contains(&metric.id.as_str()))
                .cloned()
                .collect(),
        });
    }
    for case in &places {
        listed.insert(
            case.position.min(listed.len()),
            Member {
                id: case.id.clone(),
                label: case.label.clone(),
                adapter: None,
                disposition: "dependency_incomplete".to_owned(),
                record_sha256: None,
                headline: Vec::new(),
            },
        );
    }
    Ok(Set {
        format: super::METRICS_SET_FORMAT.to_owned(),
        title: super::clip(&title, 80),
        population,
        reference,
        members: listed,
        records: members
            .into_iter()
            .take(32)
            .map(|member| member.record)
            .collect(),
        adapters: entries,
        metrics,
        timing: None,
        caveats,
    })
}
