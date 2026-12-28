// SPDX-License-Identifier: Apache-2.0
//! What a rule table says by itself (table metrics, declared, adapter scope)
//! and how a run or a set exercised it (observation). A fired rule is not a
//! correct rule, and deleting a rule to raise the exercised share makes its
//! source kind unaddressed in `table.source_kinds`.
use super::record::*;
use super::{clip, trace};
use crate::model::{Model, kind_id};
use crate::rules::{Table, TableEffect, TableRule};

pub(crate) fn no_table(conversion: &str) -> String {
    format!("no rule table is declared for the conversion {conversion}")
}
pub(crate) const NO_INVENTORY: &str =
    "no specification inventory is declared in this build; the contract carries the metric";
fn source_kind(rule: &TableRule) -> Option<String> {
    rule.source.as_deref().map(kind_id)
}
fn target_kind(rule: &TableRule) -> Option<String> {
    match &rule.effect {
        TableEffect::Mapped { target } => Some(kind_id(target)),
        _ => None,
    }
}
fn word(kind: &[String]) -> String {
    super::layer::word(kind)
}
pub(crate) fn rule_label(rule: &TableRule) -> String {
    clip(
        &match &rule.effect {
            TableEffect::Mapped { target } if target.is_empty() => "one document".to_owned(),
            TableEffect::Mapped { target } => format!(
                "{} → {}",
                rule.source
                    .as_deref()
                    .map_or_else(|| "any".to_owned(), word),
                word(target)
            ),
            TableEffect::Excluded => format!(
                "excluded: {}",
                rule.source
                    .as_deref()
                    .map_or_else(|| rule.universe.replace('_', " "), word)
            ),
            TableEffect::Refused { code } => format!("refused: {code}"),
        },
        48,
    )
}
fn conditioned(rule: &TableRule) -> String {
    if rule.when.is_empty() {
        rule_label(rule)
    } else {
        format!("{} [{}]", rule_label(rule), rule.when)
    }
}
pub(crate) fn rule_rows(table: &Table, fired: &[u64], inputs: Option<&[u64]>) -> Vec<RuleRow> {
    table
        .rules
        .iter()
        .enumerate()
        .map(|(index, rule)| RuleRow {
            index: index as u64,
            universe: rule.universe.clone(),
            source: source_kind(rule),
            when: rule.when.clone(),
            effect: rule.effect.name().to_owned(),
            target: target_kind(rule),
            code: match &rule.effect {
                TableEffect::Refused { code } => Some(code.clone()),
                _ => None,
            },
            label: rule_label(rule),
            fired: fired.get(index).copied().unwrap_or(0),
            inputs: inputs.map(|inputs| inputs.get(index).copied().unwrap_or(0)),
        })
        .collect()
}
pub(crate) fn trace_rules(table: &Table, fired: &[u64]) -> Vec<trace::Rule> {
    table
        .rules
        .iter()
        .enumerate()
        .map(|(index, rule)| trace::Rule {
            label: rule_label(rule),
            effect: rule.effect.name().to_owned(),
            basis: "table".to_owned(),
            source_kind: source_kind(rule),
            target_kind: target_kind(rule),
            when: rule.when.clone(),
            code: match &rule.effect {
                TableEffect::Refused { code } => Some(code.clone()),
                _ => None,
            },
            count: fired.get(index).copied().unwrap_or(0),
            ..trace::Rule::default()
        })
        .collect()
}
/// The table's treatment of one typed-value source kind.
pub(crate) fn status(table: &Table, kind: &str) -> &'static str {
    let effects: Vec<&str> = table
        .rules
        .iter()
        .filter(|rule| {
            rule.universe == "typed_values" && source_kind(rule).as_deref() == Some(kind)
        })
        .map(|rule| rule.effect.name())
        .collect();
    match (
        effects.contains(&"mapped"),
        effects.contains(&"refused"),
        effects.contains(&"excluded"),
    ) {
        (true, true, _) | (true, _, true) => "conditional",
        (true, false, false) => "carried",
        (false, true, _) => "refused",
        (false, false, true) => "excluded",
        (false, false, false) => "unaddressed",
    }
}
/// The source kinds that carried rules write onto one target kind, in rule order.
pub(crate) fn sources_of(table: &Table, target: &[String]) -> Vec<String> {
    let mut sources: Vec<String> = Vec::new();
    for rule in &table.rules {
        if rule.universe == "typed_values"
            && let TableEffect::Mapped { target: declared } = &rule.effect
            && declared == target
            && let Some(source) = source_kind(rule)
            && !sources.contains(&source)
        {
            sources.push(source);
        }
    }
    sources
}
/// How many rules of the table at least one unit followed, with the unfired rules named.
pub(crate) fn exercise(table: &Table, fired: &[u64], scope: &str, from: &[&str]) -> Metric {
    let exercised = |effect: &str| {
        (
            table
                .rules
                .iter()
                .zip(fired)
                .filter(|(rule, count)| rule.effect.name() == effect && **count > 0)
                .count() as u64,
            table
                .rules
                .iter()
                .filter(|rule| rule.effect.name() == effect)
                .count() as u64,
        )
    };
    let groups = [
        ("carried", "mapped"),
        ("refused", "refused"),
        ("excluded", "excluded"),
    ]
    .into_iter()
    .map(|(name, effect)| (name, exercised(effect)))
    .filter(|(_, (_, of))| *of > 0)
    .map(|(name, (value, of))| Part::share(name, value, of));
    let unfired = table
        .rules
        .iter()
        .enumerate()
        .filter(|(index, _)| fired.get(*index).copied().unwrap_or(0) == 0)
        .map(|(index, rule)| {
            Part::count(conditioned(rule), 0)
                .with_rule(Some(index))
                .with_note("unfired")
        });
    Metric::share(
        "exercise.rules",
        fired.iter().filter(|count| **count > 0).count() as u64,
        table.rules.len() as u64,
        "rules",
    )
    .scope(scope)
    .from(from)
    .parts(groups.chain(unfired).collect::<Vec<_>>())
}
/// The properties of a table as data, read against the format models where they are declared.
pub fn table_metrics(
    table: &Table,
    source_model: Option<&Model>,
    target_model: Option<&Model>,
) -> (Vec<Metric>, Vec<&'static str>) {
    let declared = |metric: Metric| {
        metric
            .declared("table", "adapter", "declared")
            .adapter(&table.id)
    };
    let of_effect = |effect: &str| {
        table
            .rules
            .iter()
            .filter(|rule| rule.effect.name() == effect)
            .count() as u64
    };
    let mut metrics = vec![declared(
        Metric::count("table.rules", table.rules.len() as u64, "rules")
            .from(&["rule_table"])
            .parts([
                Part::count("carried", of_effect("mapped")),
                Part::count("refused", of_effect("refused")),
                Part::count("excluded", of_effect("excluded")),
                Part::count(
                    "with a condition",
                    table
                        .rules
                        .iter()
                        .filter(|rule| !rule.when.is_empty())
                        .count() as u64,
                ),
            ]),
    )];
    // Source kinds the table names, in rule order, and refusals that name no kind.
    let mut named: Vec<String> = Vec::new();
    for rule in table
        .rules
        .iter()
        .filter(|rule| rule.universe == "typed_values")
    {
        if let Some(kind) = source_kind(rule).filter(|kind| !named.contains(kind)) {
            named.push(kind);
        }
    }
    let anywhere: Vec<Part> = table
        .rules
        .iter()
        .filter(|rule| {
            rule.universe == "typed_values"
                && rule.source.is_none()
                && matches!(rule.effect, TableEffect::Refused { .. })
        })
        .map(|rule| {
            Part::note(
                format!(
                    "any kind: {}",
                    if rule.when.is_empty() {
                        rule_label(rule)
                    } else {
                        rule.when.clone()
                    }
                ),
                "refused",
            )
        })
        .collect();
    let noted = |kind: &str| match status(table, kind) {
        "excluded" => Part::count(format!("{kind} (excluded)"), 0),
        status => Part::note(kind, status),
    };
    let mut caveats = Vec::new();
    metrics.push(declared(match source_model {
        Some(model) => Metric::share(
            "table.source_kinds",
            model
                .kinds
                .iter()
                .filter(|kind| named.contains(&kind.kind))
                .count() as u64,
            model.kinds.len() as u64,
            "source kinds",
        )
        .from(&["rule_table", "format_model"])
        .parts(
            model
                .kinds
                .iter()
                .map(|kind| noted(&kind.kind))
                .chain(
                    named
                        .iter()
                        .filter(|kind| model.class(kind).is_none())
                        .map(|kind| {
                            Part::state(
                                format!("{kind}: not a kind of the source model"),
                                "unknown",
                            )
                        }),
                )
                .chain(anywhere)
                .collect::<Vec<_>>(),
        ),
        None => {
            caveats.push("source_model_undeclared");
            Metric::count(
                "table.source_kinds",
                named.len() as u64,
                "source kinds with a rule",
            )
            .state("unknown")
            .from(&["rule_table"])
            .parts(
                named
                    .iter()
                    .map(|kind| noted(kind))
                    .chain(anywhere)
                    .collect::<Vec<_>>(),
            )
        }
    }));
    // A wildcard names a target, but supplies no named source kind for a collapse.
    let mut written: Vec<(String, Vec<String>)> = Vec::new();
    for rule in table
        .rules
        .iter()
        .filter(|rule| rule.universe == "typed_values")
    {
        let Some(target) = target_kind(rule) else {
            continue;
        };
        match written.iter_mut().find(|(known, _)| *known == target) {
            Some((_, sources)) => {
                if let Some(source) = source_kind(rule)
                    && !sources.contains(&source)
                {
                    sources.push(source);
                }
            }
            None => written.push((target, source_kind(rule).into_iter().collect())),
        }
    }
    metrics.push(declared(match target_model {
        Some(model) => Metric::share(
            "table.target_kinds",
            model
                .kinds
                .iter()
                .filter(|kind| written.iter().any(|(target, _)| *target == kind.kind))
                .count() as u64,
            model.kinds.len() as u64,
            "target kinds",
        )
        .from(&["rule_table", "format_model"])
        .parts(
            model
                .kinds
                .iter()
                .map(|kind| {
                    Part::note(
                        kind.kind.clone(),
                        if written.iter().any(|(target, _)| *target == kind.kind) {
                            "carried"
                        } else {
                            "unreachable"
                        },
                    )
                })
                .chain(
                    written
                        .iter()
                        .filter(|(target, _)| model.class(target).is_none())
                        .map(|(target, _)| {
                            Part::state(
                                format!("{target}: not a kind of the target model"),
                                "unknown",
                            )
                        }),
                )
                .collect::<Vec<_>>(),
        ),
        None => {
            caveats.push("target_model_undeclared");
            Metric::count(
                "table.target_kinds",
                written.len() as u64,
                "target kinds written",
            )
            .state("unknown")
            .from(&["rule_table"])
            .parts(
                written
                    .iter()
                    .map(|(target, _)| Part::note(target.clone(), "carried"))
                    .collect::<Vec<_>>(),
            )
        }
    }));
    let collapses: Vec<&(String, Vec<String>)> = written
        .iter()
        .filter(|(_, sources)| sources.len() > 1)
        .collect();
    metrics.push(declared(
        Metric::count(
            "table.kind_collapses",
            collapses.len() as u64,
            "target kinds",
        )
        .from(&["rule_table"])
        .parts(collapses.iter().map(|(target, sources)| {
            Part::count(
                format!("{target} ← {}", sources.join(", ")),
                sources.len() as u64,
            )
            .with_note("collapsed")
        })),
    ));
    (metrics, caveats)
}
/// One adapter of a set: its table, the table's own properties and how the set exercised it.
pub fn adapter_entry(
    table: &Table,
    source_model: Option<&Model>,
    target_model: Option<&Model>,
    fired: &[u64],
    inputs: &[u64],
    from: &[&str],
) -> (AdapterEntry, Vec<&'static str>) {
    let (mut metrics, caveats) = table_metrics(table, source_model, target_model);
    metrics.push(exercise(table, fired, "set", from).adapter(&table.id));
    metrics.push(
        Metric::unsupported("spec.constructs_ruled", NO_INVENTORY)
            .declared("specification", "adapter", "declared")
            .from(&["spec_inventory"])
            .adapter(&table.id),
    );
    (
        AdapterEntry {
            id: table.id.clone(),
            source: table.source.clone(),
            target: table.target.clone(),
            table: TableInfo {
                rules: table.rules.len() as u64,
                sha256: Some(table.sha256()),
                round_trip: table.round_trip.as_ref().map(|trip| RoundTrip {
                    inverse: trip.inverse.clone(),
                    preformatted: trip.preformatted.clone(),
                    otherwise: trip.otherwise.clone(),
                    except: trip.except.clone(),
                }),
                held_by: table
                    .held_by
                    .iter()
                    .map(|held| HeldBy {
                        test: held.test.clone(),
                        file: held.file.clone(),
                        corpus: Some(held.corpus.clone()).filter(|corpus| !corpus.is_empty()),
                    })
                    .collect(),
            },
            metrics,
            rules: rule_rows(table, fired, Some(inputs)),
            kinds: Vec::new(),
        },
        caveats,
    )
}
/// One rule table with what it says by itself: the `regen rules` entry.
#[derive(Clone, Debug, serde::Serialize)]
pub struct TableReport {
    pub table: Table,
    /// Digest of the table's canonical serialization.
    pub sha256: String,
    pub metrics: Vec<Metric>,
    pub conflicts: Vec<crate::rules::Conflict>,
    pub caveats: Vec<String>,
}
pub fn table_report(
    table: &Table,
    source_model: Option<&Model>,
    target_model: Option<&Model>,
) -> TableReport {
    let (mut metrics, caveats) = table_metrics(table, source_model, target_model);
    metrics.push(
        Metric::unsupported("spec.constructs_ruled", NO_INVENTORY)
            .declared("specification", "adapter", "declared")
            .from(&["spec_inventory"])
            .adapter(&table.id),
    );
    TableReport {
        table: table.clone(),
        sha256: table.sha256(),
        metrics,
        conflicts: table.conflicts(),
        caveats: caveats.into_iter().map(str::to_owned).collect(),
    }
}
