// SPDX-License-Identifier: Apache-2.0
//! Ordered JSON normalization. No address join is needed: the writer emits each
//! member in source order. Its events count the rules
//! and, only for a trace, retain spans and parent offsets for the listing.
use super::{
    Frame, Lost, Measured, PairSide, Part, Side, Stats, Table, Universe, clip, finish, layer,
    table, trace,
};
use crate::{
    json::Event,
    source::{Budget, check_cancel},
};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::{collections::BTreeMap, ops::Range};

// Positions in the JSON_FORMAT table, including its three spelling rules.
const DOCUMENT: usize = 0;
const OBJECT: usize = 1;
const ARRAY: usize = 2;
const NAME: usize = 3;
const STRING: usize = 4;
const NUMBER: usize = 5;
const BOOLEAN: usize = 6;
const NULL: usize = 7;
const CLASSES: [&str; 8] = [
    "document", "map", "sequence", "name", "string", "number", "boolean", "null",
];

#[derive(Debug)]
struct Entry {
    parent: u32,
    ordinal: u32,
    below: u32,
    spans: [Range<u32>; 2],
    rule: u8,
    depth: u8,
    same: bool,
}
impl Entry {
    fn parent(&self) -> Option<usize> {
        (self.parent != u32::MAX).then_some(self.parent as usize)
    }
    fn span(&self, output: bool) -> Range<usize> {
        let [source, target] = &self.spans;
        let r = if output { target } else { source };
        r.start as usize..r.end as usize
    }
}
#[derive(Debug)]
pub(super) struct Walk {
    counts: [u64; 8],
    order: Vec<usize>,
    ordinals: u64,
    lexemes: u64,
    carried: u64,
    listing: Option<Vec<Entry>>,
    groups_by_depth: Vec<usize>,
    stack: Vec<(u32, usize, u32)>,
}
fn mismatch() -> Error {
    Error::invalid(
        "measure_json",
        "normalized JSON differs from the writer's output",
    )
}
fn population(observed: u64, limits: &Limits) -> Error {
    crate::source::Refusal {
        limit: "units",
        what: "source unit population",
        observed,
        allowed: limits.units,
        quantity: crate::source::Quantity::Records,
        exact: true,
    }
    .record()
}
fn offset(n: usize) -> Result<u32> {
    u32::try_from(n).map_err(|_overflow| Error::limit("JSON listing offset"))
}
impl Walk {
    fn grouped_syntax(&self) -> u64 {
        self.order.len() as u64 + u64::from(self.counts[NAME] > 0) + u64::from(self.ordinals > 0)
    }
    fn event(&mut self, event: Event, budget: &mut Budget<'_>) -> Result<()> {
        let (rule, input, output, same) = match event {
            Event::Open {
                object,
                input,
                output,
            } => (
                if object { OBJECT } else { ARRAY },
                input..input,
                output..output,
                false,
            ),
            Event::Close { input, output } => {
                let (at, _, _) = self.stack.pop().ok_or_else(mismatch)?;
                if let Some(rows) = &mut self.listing {
                    let at = at as usize;
                    let len = rows.len();
                    let row = rows.get_mut(at).ok_or_else(mismatch)?;
                    row.below = offset(len - at - 1)?;
                    row.spans[0].end = offset(input)?;
                    row.spans[1].end = offset(output)?;
                }
                return Ok(());
            }
            Event::Leaf {
                kind,
                input,
                output,
                same,
            } => {
                let rule = match kind {
                    b'k' => NAME,
                    b'"' => STRING,
                    b't' | b'f' => BOOLEAN,
                    b'n' => NULL,
                    _ => NUMBER,
                };
                (rule, input, output, same)
            }
        };
        let depth = self.stack.len();
        let (parent, kind, ordinal) = self.stack.last_mut().ok_or_else(mismatch)?;
        if *kind == ARRAY {
            self.ordinals += 1;
            *ordinal += 1;
        }
        let count = self.counts.get_mut(rule).ok_or_else(mismatch)?;
        if *count == 0 {
            self.order.push(rule);
        }
        *count += 1;
        if same {
            self.lexemes += 1;
            self.carried += input.len() as u64;
        }
        let mut at = 0;
        // Stop retaining rows at the ceiling, but finish parsing so a parser
        // refusal has the same precedence with and without a requested listing.
        if self
            .listing
            .as_ref()
            .is_some_and(|rows| rows.len() as u64 >= budget.limits.units)
        {
            self.listing = None;
        }
        if let Some(rows) = &mut self.listing {
            at = offset(rows.len())?;
            budget.push(
                rows,
                Entry {
                    parent: *parent,
                    ordinal: *ordinal,
                    rule: u8::try_from(rule).map_err(|_overflow| mismatch())?,
                    depth: u8::try_from(depth)
                        .map_err(|_overflow| Error::limit("JSON listing depth"))?,
                    spans: [
                        offset(input.start)?..offset(input.end)?,
                        offset(output.start)?..offset(output.end)?,
                    ],
                    below: 0,
                    same,
                },
            )?;
        }
        if rule < NAME {
            if self.listing.is_some() {
                if let Some(count) = self.groups_by_depth.get_mut(depth) {
                    *count += 1;
                } else {
                    // The first container at a new depth always has a parent one level up.
                    self.groups_by_depth.push(1);
                }
            }
            self.stack.push((at, rule, 0));
        }
        Ok(())
    }
}
/// The format input and output byte limits fit a 32-bit offset; one selected
/// population fits a 32-bit row index. The parser bounds the parent stack.
pub(super) fn convert(
    input: &[u8],
    trace: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Vec<u8>, Walk)> {
    let mut output = Vec::new();
    let input_end = offset(input.len())?;
    let mut walk = Walk {
        counts: [0; 8],
        order: vec![DOCUMENT],
        ordinals: 0,
        lexemes: 0,
        carried: 0,
        listing: trace.then(|| {
            vec![Entry {
                parent: u32::MAX,
                ordinal: 0,
                below: 0,
                spans: [0..input_end, 0..0],
                rule: 0,
                depth: 0,
                same: false,
            }]
        }),
        groups_by_depth: if trace { vec![1] } else { Vec::new() },
        stack: vec![(0, DOCUMENT, 0)],
    };
    walk.counts[DOCUMENT] = 1;
    #[cfg(debug_assertions)]
    super::PASSES.set(super::PASSES.get() + 1);
    crate::json::stream_with(
        input,
        limits,
        cancel,
        Some(&mut output),
        limits.output_bytes,
        &mut |event, budget| walk.event(event, budget),
    )?;
    if input.len() > crate::records::PER_UNIT_SOURCE_BYTES {
        let records = walk.counts.iter().sum::<u64>() + walk.grouped_syntax() + 2;
        if records > limits.units {
            return Err(population(records, limits));
        }
    } else if trace && walk.listing.is_none() {
        return Err(crate::source::exceeded(
            "units",
            "source unit population",
            limits.units + 1,
            limits.units,
            regen_core::Quantity::Records,
        ));
    }
    let output = crate::finish_lines(output, true, input.len(), limits, cancel)?;
    if let Some(rows) = &mut walk.listing {
        let (root, descendants) = rows.split_first_mut().ok_or_else(mismatch)?;
        root.below = offset(descendants.len())?;
        root.spans[1].end = offset(output.len())?;
    }
    Ok((output, walk))
}
fn side<'a>(bound: &PairSide<'a>, total: u64) -> Side<'a> {
    Side {
        bytes: bound.bytes,
        index: None,
        units: BTreeMap::new(),
        elements: BTreeMap::new(),
        paths: Vec::new(),
        canon: Vec::new(),
        supplied: None,
        layer: trace::Layer {
            id: bound.layer.into(),
            label: clip(bound.label, 80),
            role: bound.role.into(),
            rank: bound.rank,
            lane: bound.lane,
            artifact: trace::LayerArtifact {
                id: bound.artifact.into(),
                media_type: bound.media_type.into(),
                profile: Some(bound.profile().into()),
                bytes: bound.bytes.len() as u64,
                sha256: regen_core::sha256(bound.bytes),
            },
            universe: "typed_values".into(),
            unit: "typed values".into(),
            totals: trace::Totals {
                elements: total,
                listed: 0,
            },
            groups: Vec::new(),
            elements: Vec::new(),
        },
    }
}

fn spelling(
    text: &str,
    grouped: bool,
    cancel: &dyn Cancellation,
) -> Result<Vec<(String, u64, u64)>> {
    if grouped {
        return Ok(vec![(
            crate::source::grouped_leaves(text, cancel)?.to_string(),
            1,
            text.len() as u64,
        )]);
    }
    let mut groups = Vec::<(String, u64, u64)>::new();
    let mut count = 0;
    crate::source::lexical_ranges(text, |range, path| {
        count += 1;
        if count % 4096 == 0 {
            check_cancel(cancel)?;
        }
        {
            let role = *path.last().ok_or_else(mismatch)?;
            if let Some((_, n, bytes)) = groups.iter_mut().find(|(k, _, _)| *k == role) {
                *n += 1;
                *bytes += range.len() as u64;
            } else {
                groups.push((role.to_owned(), 1, range.len() as u64));
            }
        }
        Ok(())
    })?;
    Ok(groups)
}

#[expect(
    clippy::too_many_lines,
    reason = "J-PERFORMANCE: derive all universes and rule counts from the same streamed JSON counters"
)]
pub(super) fn measure(
    frame: &Frame<'_>,
    table: &Table,
    listing: Option<usize>,
    observation: Option<&super::Observation>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Measured, bool)> {
    let target = frame.target.as_ref().ok_or_else(mismatch)?;
    let bytes = [frame.source.bytes, target.bytes];
    let exact = bytes[0] == bytes[1];
    let grouped = bytes[0].len() > crate::records::PER_UNIT_SOURCE_BYTES;
    let owned;
    let walk = if let Some(observation) = observation {
        let walk = observation.aligned.as_ref().ok_or_else(mismatch)?;
        if observation.output != bytes[1] || listing.is_some() != walk.listing.is_some() {
            return Err(mismatch());
        }
        walk
    } else {
        let (output, walk) = convert(bytes[0], listing.is_some(), limits, cancel)?;
        if output != bytes[1] {
            return Err(mismatch());
        }
        owned = walk;
        &owned
    };
    let tally = observation.and_then(|rows| rows.tally.as_ref());
    let total = walk.counts.iter().sum::<u64>();
    let names = walk.counts[NAME];
    let holders = walk.counts[OBJECT] + walk.counts[ARRAY];
    let leaves = total - holders - 1;
    let scalars = leaves - names;
    let syntax_units = total + names + walk.ordinals;
    let syntax = if grouped {
        walk.grouped_syntax()
    } else {
        syntax_units
    };
    let lexical = spelling(
        std::str::from_utf8(bytes[0]).map_err(|_utf8| mismatch())?,
        grouped,
        cancel,
    )?;
    let lexical_count = lexical.iter().map(|(_, n, _)| n).sum::<u64>();
    let output_lexical = if exact || grouped {
        lexical_count
    } else {
        spelling(
            std::str::from_utf8(bytes[1]).map_err(|_utf8| mismatch())?,
            false,
            cancel,
        )?
        .iter()
        .map(|(_, n, _)| n)
        .sum()
    };
    let records = 1 + total + syntax + lexical_count;
    let peak = records.max(1 + total + syntax + output_lexical);
    if peak > limits.units {
        return Err(population(peak, limits));
    }
    let mut stats = Stats {
        carried: total,
        scalars,
        scalar_total: scalars,
        names,
        name_total: names,
        holders,
        holder_total: holders,
        typed_total: total,
        host_typed: total,
        exact: bytes[0].len() as u64,
        values: leaves,
        leaves,
        scalar_values: scalars,
        scalar_links: scalars,
        name_values: names,
        name_links: names,
        classes: total,
        addresses: total,
        link_count: total,
        ordered: holders,
        lexemes: walk.lexemes,
        source_bytes: walk.carried,
        output_bytes: walk.carried,
        syntax,
        records,
        fired: vec![0; table.rules.len()],
        ..Stats::default()
    };
    let disposition = if exact { "passthrough" } else { "mapped" };
    let other = if exact { "passthrough" } else { "excluded" };
    for &rule in &walk.order {
        let path = table
            .rules
            .get(rule)
            .and_then(|row| row.source.as_deref())
            .ok_or_else(mismatch)?;
        let kind = crate::model::kind_id(path);
        let n = *walk.counts.get(rule).ok_or_else(mismatch)?;
        *stats.fired.get_mut(rule).ok_or_else(mismatch)? = n;
        stats.kinds.push(super::KindRow {
            class: (*CLASSES.get(rule).ok_or_else(mismatch)?).into(),
            status: Some(table::status(table, &kind).into()),
            universe: "typed_values".into(),
            total: n,
            mapped: if exact { 0 } else { n },
            passthrough: if exact { n } else { 0 },
            kind: kind.clone(),
            ..super::KindRow::default()
        });
        stats.kind_pairs.push(
            Part::count(format!("{kind} → {kind}"), n)
                .with_rule(Some(rule))
                .with_note("same"),
        );
    }
    for (name, count) in [
        ("source_bytes", 1),
        ("syntax", syntax),
        ("typed_values", total),
        ("lexical_trivia", lexical_count),
    ] {
        stats.universes.push((name.into(), count));
        stats.recorded.insert(name, count);
        stats.reconciled.insert(name, count);
        if name != "typed_values" {
            stats.started.insert(
                name.into(),
                if name == "lexical_trivia" {
                    output_lexical
                } else {
                    count
                },
            );
        }
    }
    if let Some(tally) = tally {
        tally.add_count(Universe::TypedValues, disposition, total)?;
        tally.add_count(Universe::SourceBytes, other, 1)?;
        tally.add_count(Universe::Syntax, other, syntax_units)?;
        tally.add_count(
            Universe::LexicalTrivia,
            other,
            if grouped {
                lexical
                    .first()
                    .ok_or_else(mismatch)?
                    .0
                    .parse()
                    .map_err(|_number| mismatch())?
            } else {
                lexical_count
            },
        )?;
    }
    if !exact {
        let mut loss = |name: &str, label: String, n, bytes| {
            let rule = table.observed::<&str>(name, &[], None);
            if let Some(count) = rule.and_then(|at| stats.fired.get_mut(at)) {
                *count += n;
            }
            stats.lost.push(Lost {
                universe: name.into(),
                label,
                state: "excluded",
                rule,
                count: n,
                bytes,
                reason: crate::provider::decisions::DISPOSITION_REASONS[4].into(),
                policy: Some("normalization-loss".into()),
            });
        };
        loss(
            "source_bytes",
            "source bytes".into(),
            1,
            Some(bytes[0].len() as u64),
        );
        loss("syntax", "syntax".into(), syntax, None);
        for (role, n, len) in lexical {
            loss(
                "lexical_trivia",
                format!("lexical: {}", role.replace('-', " ")),
                n,
                Some(len),
            );
        }
    }
    let (mut a, mut b) = (side(&frame.source, total), side(target, total));
    let sampled = if let (Some(rows), Some(maximum)) = (&walk.listing, listing) {
        list(
            rows,
            &walk.groups_by_depth,
            maximum,
            table,
            &mut stats,
            [&mut a, &mut b],
            cancel,
        )?
    } else {
        false
    };
    Ok((finish(frame, &a, &b, None, true, stats)?, sampled))
}

/// Fold the parent offsets of aligned links, not the values. A retained ancestor
/// is also a retained link, so its contribution must not enter the bundle.
#[expect(
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "J-PERFORMANCE: the writer supplies preorder parent offsets and eight rule tags; sampling passes reuse scratch arrays with the same row and group indices"
)]
fn list(
    rows: &[Entry],
    depths: &[usize],
    maximum: usize,
    table: &Table,
    stats: &mut Stats,
    mut sides: [&mut Side<'_>; 2],
    cancel: &dyn Cancellation,
) -> Result<bool> {
    let maximum = maximum.min(trace::MAX_LISTED_ELEMENTS);
    let mut total = 0;
    let levels = depths
        .iter()
        .take_while(|count| {
            total += **count;
            total <= trace::MAX_GROUPS
        })
        .count();
    let sampled = rows.len() > maximum || levels < depths.len();
    let mut budget = ("max_elements", maximum);
    for depth in (0..levels).rev() {
        check_cancel(cancel)?;
        let mut groups = Vec::new();
        let mut parents = vec![0usize; depth + 1];
        let mut seen = Vec::<[u64; 8]>::new();
        let mut keep = vec![false; rows.len()];
        let mut listed = 0;
        for (i, row) in rows.iter().enumerate() {
            let group = parents[usize::from(row.depth).saturating_sub(1).min(depth)];
            if usize::from(row.depth) <= depth && usize::from(row.rule) < NAME {
                parents[usize::from(row.depth)] = groups.len();
                groups.push((i, group));
                seen.push([0; 8]);
            }
            if !sampled || i == 0 || seen[group][usize::from(row.rule)] < trace::DEFAULT_PER_STRATUM
            {
                seen[group][usize::from(row.rule)] += 1;
                let mut ancestor = Some(i);
                while let Some(at) = ancestor {
                    if keep[at] {
                        break;
                    }
                    keep[at] = true;
                    listed += 1;
                    ancestor = rows[at].parent();
                }
                if listed > maximum {
                    break;
                }
            }
        }
        if listed > maximum {
            budget = ("max_elements", maximum);
            continue;
        }
        let mut bundles = Vec::<trace::Bundle>::new();
        let mut offsets = vec![[None::<usize>; 8]; groups.len()];
        let mut indices = vec![None; groups.len()];
        let mut selected = Vec::with_capacity(listed);
        let mut listed_below = vec![0u64; groups.len()];
        // Replay the bounded parent stack instead of saving one group index
        // per input row. Only groups and selected elements need it afterwards.
        let mut next_group = 0;
        for (i, row) in rows.iter().enumerate() {
            let group = parents[usize::from(row.depth).saturating_sub(1).min(depth)];
            if usize::from(row.depth) <= depth && usize::from(row.rule) < NAME {
                parents[usize::from(row.depth)] = next_group;
                if keep[i] {
                    indices[next_group] = Some(selected.len() as u64);
                }
                next_group += 1;
            }
            if keep[i] {
                selected.push((i, group));
                let mut at = group;
                if i != 0 {
                    loop {
                        listed_below[at] += 1;
                        if at == 0 {
                            break;
                        }
                        at = groups[at].1;
                    }
                }
            } else {
                let at = *offsets[group][usize::from(row.rule)].get_or_insert_with(|| {
                    bundles.push(trace::Bundle {
                        from_group: group as u64,
                        to_group: group as u64,
                        rule: u64::from(row.rule),
                        ..Default::default()
                    });
                    bundles.len() - 1
                });
                bundles[at].count += 1;
            }
        }
        if bundles.len() > trace::MAX_BUNDLES {
            budget = ("bundles", trace::MAX_BUNDLES);
            continue;
        }
        let source = sides[0].bytes;
        let describe = |i: usize| -> Result<(String, String, String)> {
            let mut path = Vec::new();
            let mut node = Some(i);
            while let Some(at) = node {
                path.push(at);
                node = rows[at].parent();
            }
            let mut address = String::new();
            for at in path.into_iter().rev() {
                let Some(parent) = rows[at].parent() else {
                    continue;
                };
                match usize::from(rows[parent].rule) {
                    OBJECT => {
                        let key = if usize::from(rows[at].rule) == NAME {
                            at
                        } else {
                            at - 1
                        };
                        let name: String = serde_json::from_slice(
                            source.get(rows[key].span(false)).ok_or_else(mismatch)?,
                        )
                        .map_err(|_json| mismatch())?;
                        address.push('/');
                        address.push_str(&layer::escape(&name));
                    }
                    ARRAY => {
                        address.push('/');
                        address.push_str(&(rows[at].ordinal - 1).to_string());
                    }
                    _ => (),
                }
            }
            let label = if i == 0 {
                "document".into()
            } else {
                clip(&layer::shown(&address), 48)
            };
            if address.chars().count() > 256 {
                address = format!("{}…#{i}", address.chars().take(236).collect::<String>());
            }
            Ok((
                address,
                label,
                layer::word(
                    table.rules[usize::from(rows[i].rule)]
                        .source
                        .as_deref()
                        .ok_or_else(mismatch)?,
                ),
            ))
        };
        for (group, &(i, parent)) in groups.iter().enumerate() {
            let (address, label, kind) = describe(i)?;
            let item = trace::Group {
                label,
                parent: (i != 0).then_some(parent as u64),
                address: Some(address),
                kind: Some(kind),
                element: indices[group],
                elements: u64::from(rows[i].below),
                listed: listed_below[group],
                bytes: None,
            };
            for side in &mut sides {
                side.layer.groups.push(item.clone());
            }
        }
        for (at, (i, group)) in selected.into_iter().enumerate() {
            let row = &rows[i];
            let (address, label, kind) = describe(i)?;
            let role = match usize::from(row.rule) {
                DOCUMENT => "document",
                NAME => "name",
                _ => "value",
            };
            for (which, side) in sides.iter_mut().enumerate() {
                let range = row.span(which == 1);
                let spelling = side.bytes.get(range.clone()).ok_or_else(mismatch)?;
                let text = (usize::from(row.rule) >= NAME)
                    .then(|| clip(&String::from_utf8_lossy(spelling), 48));
                side.layer.elements.push(trace::Element {
                    address: address.clone(),
                    role: role.into(),
                    kind: kind.clone(),
                    class: Some(CLASSES[usize::from(row.rule)].into()),
                    label: label.clone(),
                    text,
                    group: (i != 0).then_some(group as u64),
                    span: Some(trace::Span {
                        start: range.start as u64,
                        end: range.end as u64,
                    }),
                });
            }
            let mut same = Vec::with_capacity(4);
            if usize::from(row.rule) >= NAME {
                same.push("value".into());
            }
            same.extend(["class".into(), "address".into()]);
            if row.same {
                same.push("lexeme".into());
            }
            stats.links.push(trace::Link {
                source: None,
                from: at as u64,
                to: at as u64,
                rule: u64::from(row.rule),
                same,
            });
        }
        for side in sides {
            side.layer.totals.listed = listed as u64;
        }
        stats.bundles = (!bundles.is_empty()).then_some(bundles);
        return Ok(sampled);
    }
    Err(crate::source::exceeded(
        budget.0,
        "the listing budget is too small for this trace",
        budget.1 as u64 + 1,
        budget.1 as u64,
        regen_core::Quantity::Records,
    ))
}
