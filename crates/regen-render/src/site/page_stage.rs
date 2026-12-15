// SPDX-License-Identifier: Apache-2.0
//! Compact one checked page and keep only the tree and verdict of its delivered bytes.
use super::{Copies, Route, check, copies, processing, template};
use crate::html::{HtmlDocument, compact};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{Disposition, Limits},
};
use std::ops::Range;

const PROCESSOR: &str = "html";

pub(super) fn options(
    copies: Option<&Copies<'_>>,
    placement: &copies::Placement<'_>,
    processing: &mut processing::Processing,
) -> compact::Options {
    let guard = if let Some(copies) = copies {
        copies.whitespace_guard.clone()
    } else {
        placement.assets.iter().find_map(|asset| {
            if asset.media_type != "text/css" {
                return None;
            }
            let source = asset.source?;
            crate::compact::css::stylesheet_guard(source.bytes)
                .map(|range| (asset.destination.clone(), range.start))
        })
    };
    let text_whitespace = guard.is_none();
    if let Some((path, offset)) = guard {
        processing.guards.push(processing::Guard { path, offset });
    }
    compact::Options { text_whitespace }
}

/// One outcome travels with its page until ordered delivery. No complete-record
/// state is allocated here when only the artifact or summary was requested.
pub(super) struct Outcome {
    before: u64,
    after: u64,
    unchanged: Option<&'static str>,
    discarded: Option<String>,
    guard: Option<usize>,
    pub(super) record: Option<processing::Record>,
}

impl Outcome {
    pub(super) fn collect(self, path: &str, processing: &mut processing::Processing) {
        let counts = processing.processors.entry(PROCESSOR).or_default();
        counts.processed += 1;
        counts.bytes_before += self.before;
        counts.bytes_after += self.after;
        if let Some(reason) = self.unchanged {
            counts.unchanged.push(processing::Notice {
                path: path.into(),
                reason: reason.into(),
            });
        }
        if let Some(reason) = self.discarded {
            counts.discarded.push(processing::Notice {
                path: path.into(),
                reason,
            });
        }
        if let Some(offset) = self.guard {
            processing.guards.push(processing::Guard {
                path: path.into(),
                offset,
            });
        }
        if let Some(record) = self.record {
            processing.records.push(record);
        }
    }
}

pub(super) struct Page<'a> {
    pub(super) route: &'a Route,
    pub(super) artifact: &'a str,
    pub(super) parser: Option<&'a dyn template::PageParser>,
    pub(super) limits: &'a Limits,
    pub(super) cancel: &'a dyn Cancellation,
    /// A shared worker retries at the actual build limits before declaring a fault.
    pub(super) bounded: bool,
}

impl Page<'_> {
    pub(super) fn render_artifact(
        &self,
        engine: &template::Environment<'_>,
        (entry, context, context_bytes): (&str, &tera::Context, u64),
        options: Option<compact::Options>,
    ) -> Result<(template::Rendered, Option<Outcome>)> {
        let mut outcome = None;
        let mut finish = |doc: HtmlDocument<'_>, _: &mut [template::Observation]| {
            let (replacement, tree, observed) =
                self.process(doc, options.unwrap_or_default(), false, |delivered, _| {
                    Ok(delivered.into_tree())
                })?;
            outcome = Some(observed);
            Ok(template::PageOutput {
                replacement,
                tree: Some(tree),
            })
        };
        let rendering = engine.render_values(
            entry,
            context,
            context_bytes,
            self.cancel,
            template::PageCheck {
                site: true,
                artifact: self.artifact,
                parser: self.parser,
                finish: if options.is_some() {
                    Some(&mut finish)
                } else {
                    None
                },
            },
        )?;
        Ok((rendering, outcome))
    }

    pub(super) fn process<T>(
        &self,
        input: HtmlDocument<'_>,
        options: compact::Options,
        evidence: bool,
        deliver: impl FnOnce(HtmlDocument<'_>, Option<(&[u8], &[compact::Edit])>) -> Result<T>,
    ) -> Result<(Option<Vec<u8>>, T, Outcome)> {
        let original = input.serialize();
        let mut outcome = Outcome {
            before: original.len() as u64,
            after: original.len() as u64,
            unchanged: None,
            discarded: None,
            guard: None,
            record: None,
        };
        let limits = Limits {
            memory_bytes: self
                .limits
                .memory_bytes
                .saturating_sub(input.accounted_bytes())
                .saturating_sub(original.len() as u64),
            ..*self.limits
        };
        match compact::compact(&input, options, &limits) {
            compact::Compaction::Unchanged(unchanged) => {
                if self.bounded && matches!(unchanged.reason, compact::Reason::MemoryBound { .. }) {
                    return Err(Error::limit("page compaction worker share"));
                }
                outcome.unchanged = Some(unchanged.reason.name());
                outcome.guard = guard(&unchanged.text_whitespace, &[]);
            }
            compact::Compaction::Compacted(compacted) => {
                let limits = Limits {
                    memory_bytes: limits
                        .memory_bytes
                        .saturating_sub(compacted.bytes.capacity() as u64)
                        .saturating_sub(
                            (compacted.edits.capacity() as u64).saturating_mul(size_of::<
                                compact::Edit,
                            >(
                            )
                                as u64),
                        ),
                    ..limits
                };
                let mut relation = None;
                let mut accept = |document: &HtmlDocument<'_>| {
                    let checked = compact::relation(&input, document, options);
                    let accepted = checked.is_ok();
                    relation = Some(checked);
                    accepted
                };
                let candidate = self.candidate(&compacted.bytes, &limits, &mut accept);
                check(self.cancel)?;
                match candidate {
                    Ok(document) if matches!(relation, Some(Ok(()))) => {
                        outcome.after = compacted.bytes.len() as u64;
                        outcome.guard = guard(&compacted.text_whitespace, &compacted.edits);
                        outcome.record = evidence
                            .then(|| self.record(original, &compacted.bytes, &compacted.edits));
                        let result = deliver(document, Some((original, &compacted.edits)))?;
                        return Ok((Some(compacted.bytes), result, outcome));
                    }
                    Ok(_) => {
                        outcome.discarded = Some(match relation {
                            Some(Err(difference)) => format!(
                                "HTML relation differs at output byte {}: {:?}",
                                difference.output, difference.kind
                            ),
                            _ => "The compacted HTML parse returned no relation verdict".into(),
                        });
                    }
                    Err(error)
                        if matches!(
                            error.disposition,
                            Disposition::Cancelled | Disposition::Timeout
                        ) || (self.bounded
                            && error.disposition == Disposition::LimitExceeded) =>
                    {
                        return Err(error);
                    }
                    Err(error) => {
                        let offset = error.offset.unwrap_or_else(|| {
                            compacted
                                .edits
                                .first()
                                .map_or(0, |edit| edit.range.start as u64)
                        });
                        outcome.discarded = Some(format!(
                            "Strict HTML parse failed at output byte {offset}: {}",
                            error.message
                        ));
                    }
                }
                outcome.guard = guard(&compacted.text_whitespace, &[]);
            }
        }
        outcome.record = evidence.then(|| self.record(original, original, &[]));
        let result = deliver(input, None)?;
        Ok((None, result, outcome))
    }

    fn candidate<'a>(
        &self,
        bytes: &'a [u8],
        limits: &Limits,
        accept: &mut dyn FnMut(&HtmlDocument<'_>) -> bool,
    ) -> Result<HtmlDocument<'a>> {
        if let Some(parser) = self.parser {
            parser.compacted(bytes, self.artifact, limits, self.cancel, accept)
        } else {
            let document = template::parse_compacted(bytes, self.artifact, limits, self.cancel)?;
            accept(&document);
            Ok(document)
        }
    }

    fn record(
        &self,
        original: &[u8],
        delivered: &[u8],
        edits: &[compact::Edit],
    ) -> processing::Record {
        let input = processing::Binding::of(original);
        let delivered = if edits.is_empty() {
            input.clone()
        } else {
            processing::Binding::of(delivered)
        };
        processing::Record {
            path: self.route.destination.clone(),
            processor: PROCESSOR.into(),
            input,
            delivered,
            edits: edits
                .iter()
                .map(|edit| processing::Edit::new(edit.range.clone(), edit.replacement.bytes()))
                .collect(),
            derived: None,
        }
    }
}

fn guard(whitespace: &compact::TextWhitespace, edits: &[compact::Edit]) -> Option<usize> {
    let compact::TextWhitespace::KeptForPage(range) = whitespace else {
        return None;
    };
    let mut removed = 0;
    for edit in edits
        .iter()
        .take_while(|edit| edit.range.start <= range.start)
    {
        if range.start < edit.range.end {
            return Some(edit.range.start - removed);
        }
        removed += edit.range.len() - edit.replacement.bytes().len();
    }
    Some(range.start - removed)
}

/// Cumulative offsets for repeated projection of complete-record ranges.
pub(super) struct OffsetMap(Vec<Breakpoint>);

struct Breakpoint {
    source: Range<usize>,
    output: Range<usize>,
    removed: usize,
}

impl OffsetMap {
    pub(super) fn new(edits: &[compact::Edit]) -> Self {
        let mut removed = 0;
        Self(
            edits
                .iter()
                .map(|edit| {
                    let start = edit.range.start - removed;
                    let length = edit.replacement.bytes().len();
                    removed += edit.range.len() - length;
                    Breakpoint {
                        source: edit.range.clone(),
                        output: start..start + length,
                        removed,
                    }
                })
                .collect(),
        )
    }

    pub(super) fn output(&self, offset: usize) -> usize {
        let i = self.0.partition_point(|entry| entry.source.start <= offset);
        self.before(i).map_or(offset, |entry| {
            if offset < entry.source.end {
                entry.output.start
            } else {
                offset - entry.removed
            }
        })
    }

    /// Exact token boundaries belong to the kept bytes, not any adjacent deletion.
    pub(super) fn token_input(&self, token: &Range<usize>) -> Range<usize> {
        let start = self
            .0
            .partition_point(|entry| entry.output.end <= token.start);
        let end = self.0.partition_point(|entry| {
            entry.output.end < token.end
                || (entry.output.end == token.end && !entry.output.is_empty())
        });
        token.start + self.before(start).map_or(0, |entry| entry.removed)
            ..token.end + self.before(end).map_or(0, |entry| entry.removed)
    }

    fn before(&self, index: usize) -> Option<&Breakpoint> {
        index.checked_sub(1).and_then(|i| self.0.get(i))
    }
}
