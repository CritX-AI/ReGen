// SPDX-License-Identifier: Apache-2.0
//! A provider's decisions, shared by the record writer and the measuring host.
use crate::{Profile, semantic::Index};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{Disposition, EquivalencePolicy, EquivalencePolicyTrivia, Universe},
};
use std::collections::BTreeMap;

/// Why a record states the reason of one rule of the conversion's table, or of the pair of profiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Why {
    /// The rule excludes the value ([`crate::exclusion_reason`]).
    Excluded,
    /// The conversion states that the rule carries the value to another address ([`crate::moved_reason`]).
    Moved,
    /// As [`Why::Moved`], a member name for a value or the reverse ([`crate::renamed_reason`]).
    Renamed,
    /// The rule rewrites the value it carries ([`crate::rewritten_reason`]).
    Rewritten,
    /// The build has no comparison between the values of the two profiles ([`crate::incomparable_reason`]); no rule.
    Incomparable,
}
/// Where a value the conversion moved stands in the output, the rule it follows, and whether a name stands for a value there or the reverse.
#[derive(Clone, Copy)]
pub(super) struct Moved {
    pub(super) target: Option<usize>,
    rule: usize,
    crossed: bool,
}
/// What a disposition record can state as its reason, in the order of the reason dictionary of a compact record.
pub(crate) const DISPOSITION_REASONS: [&str; 7] = [
    "Exact unchanged same-profile source interval; host must check actual bytes.",
    "Actual emitted native nodes compare at the same complete semantic address under pinned policy/conversion. Nullable units retain span:null; any selectors denote real document contexts, not unit-owned ranges. Independent C must recheck.",
    "Complete CommonMark relation supplies only a coarse root assertion; non-root contextual preservation remains unproved.",
    "The conversion states that it drops this value under the named policy; the value stays in the denominator.",
    "Exact authorized normalization excludes original syntax/trivia or actual alias-reference expansion, retaining the denominator.",
    "Actual native nodes or significant known interval spellings differ under selected policy.",
    "No selected native/contextual proof establishes this occurrence.",
];

#[expect(
    clippy::struct_excessive_bools,
    reason = "J-PERFORMANCE: independent profile properties are evaluated once rather than per source unit"
)]
pub(crate) struct Decisions<'a> {
    source_index: Option<&'a Index<'a>>,
    output_index: Option<&'a Index<'a>>,
    pub(super) moves: BTreeMap<String, Vec<(crate::Destination, usize)>>,
    pub(super) moved_nodes: BTreeMap<usize, Moved>,
    rules: Option<&'static crate::rules::Adapter>,
    stated: BTreeMap<String, (String, Option<usize>)>,
    own_rules: Vec<(&'static [&'static str], usize)>,
    table_conversion: bool,
    table_document: Option<usize>,
    records: bool,
    incomparable: bool,
    checked_conversion: bool,
    rule_reasons: Vec<((Why, usize), String)>,
}

pub(crate) struct Decision<'a> {
    pub disposition: &'static str,
    pub target: Option<usize>,
    pub dropped: Option<&'a str>,
    pub reason: &'a str,
    pub(super) reason_index: usize,
}
impl<'a> Decisions<'a> {
    #[expect(
        clippy::too_many_lines,
        reason = "J-INTERFACE: resolve moves, crossings and rule reasons against a single pair of borrowed indexes"
    )]
    pub(crate) fn new(
        exclusions: &crate::Exclusions,
        conversion: &str,
        source_profile: Profile,
        target_profile: Profile,
        source_index: Option<&'a Index<'a>>,
        output_index: Option<&'a Index<'a>>,
        checked_conversion: bool,
    ) -> Self {
        let stated = exclusions.take_stated();
        // What the conversion states it moved to another address of its output, by the address in the source.
        let moves = exclusions.take_moved();
        #[cfg(debug_assertions)]
        let moves = if let Some(supplied) = crate::supplied_moves() {
            let mut moves = moves;
            moves.clear();
            for (from, to, rule) in supplied {
                moves.entry(from).or_default().push((to.into(), rule));
            }
            moves
        } else {
            moves
        };
        // The rule table of the conversion: the rules that rewrite the value they carry, and the kinds with one
        // excluding row of their own, which a value excluded with a value above it takes.
        let rules = crate::rules::adapter(conversion, source_profile, target_profile);
        #[cfg(feature = "requirements")]
        let table_conversion = crate::requirements::convert::table_source(conversion).is_some();
        #[cfg(not(feature = "requirements"))]
        let table_conversion = false;
        let own_rules: Vec<(&'static [&'static str], usize)> =
            rules.map_or_else(Vec::new, |table| {
                let excluding = || {
                    table.rules.iter().enumerate().filter(|(_, rule)| {
                        rule.universe == "typed_values"
                            && rule.effect == crate::rules::Effect::Excluded
                    })
                };
                excluding()
                    .filter_map(|(index, rule)| {
                        rule.source
                            .filter(|kind| {
                                excluding()
                                    .filter(|(_, other)| other.source == Some(*kind))
                                    .count()
                                    == 1
                            })
                            .map(|kind| (kind, index))
                    })
                    .collect()
            });
        // The reason of each rule a record can state, keyed by why it states it and in rule order: after the seven
        // general reasons in the dictionary of a compact record, and the text of the per-unit one. Every reason a row
        // can state is known before the first row: the rules the statements name, the excluding rows of the kinds
        // this source holds where it states an exclusion, and the rewriting rules of the kind pairs both artifacts hold.
        // Each source value the conversion moved, itself or with a value above it: the unit at the address the
        // statement names (a value below the moved one keeps its place under it), and the rule it follows: the
        // statement's for the moved value, and for a value moved with it the rule of its own kind pair where the
        // table declares one. Only the values of the moved subtrees are held; the index walks to each address.
        // A member name and its value share one address: the rule's kinds say which the statement moves, and where
        // the unit of its target kind at `to` is of the other sort, a name stands for a value or the reverse
        // (`crossed`); the unit of the other sort at `from` is then not moved.
        let moved_nodes: BTreeMap<usize, Moved> = match (&source_index, &output_index) {
            (Some(a), Some(b)) if !moves.is_empty() => {
                let resolve = b.move_resolver();
                let declared = |rule: usize| rules.and_then(|table| table.rules.get(rule));
                let of_target = |rule: usize, found: Option<usize>| {
                    found.filter(|found| {
                        declared(rule)
                            .and_then(|declared| declared.effect.target())
                            .is_some_and(|kind| kind == b.kind(*found).as_slice())
                    })
                };
                // The unit at `from` a statement crosses with: of its rule's source kind, with no unit of the target kind
                // of its own sort at `to` and one of the other sort.
                let crossing = |from: &str, to, rule: usize| {
                    [false, true]
                        .into_iter()
                        .filter_map(|name| a.resolve(from, name))
                        .find(|unit| {
                            declared(rule).is_some_and(|declared| {
                                declared
                                    .source
                                    .is_some_and(|kind| kind == a.kind(*unit).as_slice())
                            }) && of_target(rule, resolve(to, "", a.is_name(*unit))).is_none()
                                && of_target(rule, resolve(to, "", !a.is_name(*unit))).is_some()
                        })
                };
                let document = if matches!(source_profile, Profile::Xml | Profile::Xhtml) {
                    a.document().ok()
                } else {
                    None
                };
                (0..a.len())
                    .filter_map(|node| {
                        // The empty pointer denotes the root value, not its enclosing document unit.
                        if Some(node) == document {
                            return None;
                        }
                        let (pointer, length, statements) = a.stated_at(node, &moves)?;
                        let (from, suffix) = pointer.split_at_checked(length)?;
                        // A statement that crosses moves its one unit; any other moves the units under its address, each
                        // of its own sort.
                        let carrying: Vec<_> = statements
                            .iter()
                            .filter(|(to, rule)| crossing(from, to, *rule).is_none())
                            .collect();
                        if length < pointer.len() {
                            let (to, rule) = carrying.first()?;
                            let target = resolve(to, suffix, a.is_name(node));
                            let own = target.and_then(|target| {
                                rules?.observed_at(
                                    "typed_values",
                                    &a.kind(node),
                                    Some(b.kind(target).as_slice()),
                                )
                            });
                            return Some((
                                node,
                                Moved {
                                    target,
                                    rule: own.unwrap_or(*rule),
                                    crossed: false,
                                },
                            ));
                        }
                        if let Some((to, rule)) = statements
                            .iter()
                            .find(|(to, rule)| crossing(from, to, *rule) == Some(node))
                        {
                            return Some((
                                node,
                                Moved {
                                    target: resolve(to, "", !a.is_name(node)),
                                    rule: *rule,
                                    crossed: true,
                                },
                            ));
                        }
                        // The statement whose rule is of the unit's kind; else the first, the unit moving with the one of
                        // its address the rule is about, under the rule of its own kind pair where the table declares one.
                        let kind = a.kind(node);
                        let fitting = carrying.iter().find(|(_, rule)| {
                            declared(*rule).is_some_and(|declared| {
                                declared
                                    .source
                                    .is_none_or(|source| source == kind.as_slice())
                            })
                        });
                        let (to, rule) = fitting.or(carrying.first())?;
                        let target = resolve(to, "", a.is_name(node));
                        let own = target.filter(|_| fitting.is_none()).and_then(|target| {
                            rules?.observed_at(
                                "typed_values",
                                &kind,
                                Some(b.kind(target).as_slice()),
                            )
                        });
                        Some((
                            node,
                            Moved {
                                target,
                                rule: own.unwrap_or(*rule),
                                crossed: false,
                            },
                        ))
                    })
                    .collect()
            }
            _ => BTreeMap::new(),
        };
        // The empty pointer identifies the root value, not the document unit that encloses it.
        let table_document = if table_conversion {
            source_index
                .as_ref()
                .and_then(|index| index.document().ok())
        } else {
            None
        };
        // A record conversion of the requirements formats reads and writes JSON: a record and an item are containers of
        // members, each compared on its own, by the relation of the requirements formats.
        let records = crate::REQUIREMENTS_MODES.contains(&conversion)
            && source_profile == Profile::Json
            && target_profile == Profile::Json;
        // Where the build has no relation between the values of the two profiles, a value paired with a unit of the
        // output says so, naming the two, instead of standing unknown without a word.
        let incomparable = matches!((&source_index, &output_index), (Some(a), Some(b)) if !a.compares_with(b, checked_conversion));
        let mut keyed: std::collections::BTreeSet<(Why, usize)> = stated
            .values()
            .filter_map(|(_, rule)| *rule)
            .map(|rule| (Why::Excluded, rule))
            .collect();
        if !stated.is_empty()
            && let Some(index) = &source_index
        {
            keyed.extend(
                own_rules
                    .iter()
                    .filter(|(kind, _)| index.has_kind(kind))
                    .map(|(_, rule)| (Why::Excluded, *rule)),
            );
        }
        keyed.extend(
            moved_nodes
                .values()
                .filter(|moved| moved.target.is_some())
                .map(|moved| {
                    (
                        if moved.crossed {
                            Why::Renamed
                        } else {
                            Why::Moved
                        },
                        moved.rule,
                    )
                }),
        );
        if incomparable {
            keyed.insert((Why::Incomparable, 0));
        }
        if let (Some(table), Some(a), Some(b)) = (rules, &source_index, &output_index) {
            keyed.extend(
                table
                    .rules
                    .iter()
                    .enumerate()
                    .filter(|(_, rule)| {
                        rule.effect.rewrites()
                            && rule.source.is_none_or(|kind| a.has_kind(kind))
                            && rule.effect.target().is_some_and(|kind| b.has_kind(kind))
                    })
                    .map(|(index, _)| (Why::Rewritten, index)),
            );
        }
        let rule_reasons: Vec<((Why, usize), String)> = keyed
            .into_iter()
            .map(|(why, rule)| {
                let reason: fn(&str, &str, &str, usize) -> String = match why {
                    Why::Excluded => crate::exclusion_reason,
                    Why::Moved => crate::moved_reason,
                    Why::Renamed => crate::renamed_reason,
                    Why::Rewritten => crate::rewritten_reason,
                    Why::Incomparable => {
                        |_, source, target, _| crate::incomparable_reason(source, target)
                    }
                };
                (
                    (why, rule),
                    reason(conversion, source_profile.id(), target_profile.id(), rule),
                )
            })
            .collect();

        Self {
            source_index,
            output_index,
            moves,
            moved_nodes,
            rules,
            stated,
            own_rules,
            table_conversion,
            table_document,
            records,
            incomparable,
            checked_conversion,
            rule_reasons,
        }
    }
    pub(super) fn reasons(&self) -> impl Iterator<Item = &str> {
        DISPOSITION_REASONS
            .iter()
            .copied()
            .chain(self.rule_reasons.iter().map(|(_, reason)| reason.as_str()))
    }
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        clippy::too_many_lines,
        reason = "J-INTERFACE: the writer and measurement share one ordered decision over independent spelling, equivalence, permission and document facts"
    )]
    pub(crate) fn decide(
        &self,
        node: Option<usize>,
        universe: Universe,
        span: Option<(u64, u64)>,
        alias: bool,
        source: &[u8],
        output: &[u8],
        exact_output: bool,
        equivalent: bool,
        permitted: bool,
        documents: bool,
        policy: &EquivalencePolicy<'_>,
        cancel: &dyn Cancellation,
        warning: impl FnOnce(Error) -> Result<()>,
    ) -> Result<Decision<'_>> {
        let (own_rules, moved_nodes, stated, rule_reasons) = (
            &self.own_rules,
            &self.moved_nodes,
            &self.stated,
            &self.rule_reasons,
        );
        let (rules, table_conversion, table_document, records, incomparable, checked_conversion) = (
            self.rules,
            self.table_conversion,
            self.table_document,
            self.records,
            self.incomparable,
            self.checked_conversion,
        );
        let native_source = self.source_index.zip(node);
        let reason_of = |key| rule_reasons.iter().position(|(known, _)| *known == key);
        // A stated move outranks shape correspondence, even if its target is absent.
        let stated_move = native_source
            .zip(self.output_index)
            .and_then(|((a, node), b)| {
                moved_nodes.get(&node).map(|moved| {
                    (
                        moved.target.map(|target| (a, node, b, target)),
                        moved.rule,
                        moved.crossed,
                    )
                })
            });
        let statement = || {
            let (index, node) = native_source?;
            index
                .stated_at(node, stated)
                .map(|(pointer, length, entry)| (length == pointer.len(), entry))
        };
        let table_drop = (table_conversion
            && stated_move.is_none()
            && !stated.is_empty()
            && native_source.is_some_and(|(_, node)| Some(node) != table_document))
        .then(statement)
        .flatten();
        // A table's own exclusions outrank coincident addresses in the view.
        // An excluded mapping subtree is authoritative for its descendants too.
        let table_excludes =
            table_drop.is_some_and(|(exact, (policy, _))| exact || policy == "mapping-exclusion");
        let native_pair = match stated_move {
            Some((pair, ..)) => pair,
            None if table_excludes => None,
            None => native_source
                .zip(self.output_index)
                .and_then(|((a, node), b)| {
                    a.corresponding(node, b).map(|target| (a, node, b, target))
                }),
        };
        let native_result = if exact_output && span.is_some() {
            Some(true)
        } else if let Some((a, source_node, b, target)) = native_pair {
            let spelling = if exact_output || policy.trivia != EquivalencePolicyTrivia::Significant
            {
                Some(true)
            } else {
                b.with_unit(target, |target| {
                    Ok(span.zip(target.span).map(|(a, b)| {
                        fn bytes(data: &[u8], start: u64, end: u64) -> Option<&[u8]> {
                            data.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
                        }
                        bytes(source, a.0, a.1)
                            .is_some_and(|text| Some(text) == bytes(output, b.start, b.end))
                    }))
                })?
            };
            if spelling == Some(true) {
                // A moved value is compared by value alone: its address is another by statement; a name that
                // stands for a value, or a value for a name, by its text.
                let compared = if stated_move.is_some_and(|(_, _, crossed)| crossed) {
                    Ok(a.text(source_node).is_some() && a.text(source_node) == b.text(target))
                } else if records {
                    Ok(a.compare_shape(source_node, b, target, stated_move.is_none()))
                } else if stated_move.is_some() {
                    a.compare_anywhere(source_node, b, target, policy, checked_conversion, cancel)
                } else {
                    a.compare(source_node, b, target, policy, checked_conversion, cancel)
                };
                match compared {
                    Ok(value) => Some(value),
                    Err(error) if error.disposition == Disposition::Unsupported => {
                        warning(error)?;
                        None
                    }
                    Err(error) => return Err(error),
                }
            } else {
                spelling
            }
        } else {
            None
        };
        // A value that differs from its pair where the rule that maps the pair declares that it rewrites the
        // value (`"value": "rewritten"`): the rule's doing, and mapped. Under any other rule a difference is failed.
        let rewritten = native_pair
            .filter(|_| native_result == Some(false))
            .and_then(|(a, source, b, target)| {
                let table = rules?;
                let (from, to) = (a.kind(source), b.kind(target));
                let rule = match stated_move {
                    Some((_, rule, _)) => rule,
                    None => table.observed_at("typed_values", &from, Some(to.as_slice()))?,
                };
                table
                    .rules
                    .get(rule)
                    .filter(|declared| {
                        declared.effect.rewrites()
                            && declared.source.is_none_or(|kind| kind == from.as_slice())
                            && declared
                                .effect
                                .target()
                                .is_some_and(|kind| kind == to.as_slice())
                    })
                    .map(|_| rule)
            });
        // A typed value the conversion states it dropped, itself or with a value above it, under a named policy:
        // Below a stated value, use the rule of the unit's own kind unless it is a table's mapping exclusion.
        let dropped = if stated.is_empty() || native_result == Some(true) {
            None
        } else {
            table_drop
                .or_else(statement)
                .map(|(exact, (policy, rule))| {
                    let own = if exact || table_conversion && policy == "mapping-exclusion" {
                        None
                    } else {
                        native_source.and_then(|(index, node)| {
                            let kind = index.kind(node);
                            own_rules
                                .iter()
                                .find(|(declared, _)| *declared == kind.as_slice())
                                .map(|(_, rule)| *rule)
                        })
                    };
                    (policy, own.or(*rule))
                })
        };
        let byte_passthrough = exact_output && span.is_some();
        let mapped = !byte_passthrough
            && !alias
            && universe == Universe::TypedValues
            && (native_result == Some(true)
                || rewritten.is_some()
                || (self.source_index.is_none() && (equivalent || checked_conversion)));
        let excluded = !documents
            && permitted
            && (alias
                || matches!(
                    universe,
                    Universe::SourceBytes | Universe::LexicalTrivia | Universe::Syntax
                ));
        let disposition = if byte_passthrough {
            "passthrough"
        } else if mapped {
            "mapped"
        } else if excluded || dropped.is_some() {
            "excluded"
        } else if native_result == Some(false) {
            "failed"
        } else {
            "unknown"
        };
        // A value a named rule excludes, moves or rewrites states that rule's reason; any other the general one of
        // its disposition.
        let by_rule = dropped
            .and_then(|(_, rule)| rule)
            .and_then(|rule| reason_of((Why::Excluded, rule)));
        let carried_by = match (stated_move, rewritten) {
            (Some((Some(_), rule, crossed)), _) => {
                reason_of((if crossed { Why::Renamed } else { Why::Moved }, rule))
            }
            (None, Some(rule)) => reason_of((Why::Rewritten, rule)),
            _ => None,
        };
        // A value whose pair the build cannot compare names the two profiles.
        let uncompared = (incomparable && native_pair.is_some() && native_result.is_none())
            .then(|| reason_of((Why::Incomparable, 0)))
            .flatten();
        let dropped = dropped.map(|(policy, _)| policy.as_str());
        let general = if byte_passthrough {
            0
        } else if mapped && native_pair.is_some() {
            1
        } else if mapped {
            2
        } else if dropped.is_some() {
            3
        } else if excluded {
            4
        } else if native_result == Some(false) {
            5
        } else {
            6
        };
        let (reason_index, reason) = match by_rule
            .filter(|_| general == 3)
            .or(carried_by.filter(|_| general == 1))
            .or(uncompared.filter(|_| general == 6))
        {
            Some(rule) => (
                DISPOSITION_REASONS.len() + rule,
                rule_reasons
                    .get(rule)
                    .ok_or_else(|| Error::missing("rule reason"))?
                    .1
                    .as_str(),
            ),
            None => (
                general,
                *DISPOSITION_REASONS
                    .get(general)
                    .ok_or_else(|| Error::missing("disposition reason"))?,
            ),
        };

        Ok(Decision {
            disposition,
            target: native_pair.map(|(_, _, _, target)| target),
            dropped,
            reason,
            reason_index,
        })
    }
}
