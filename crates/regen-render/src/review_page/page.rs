// SPDX-License-Identifier: Apache-2.0
//! Script-free review page over the caller's presentation model.
use super::draft::{Changed, Draft, Label, Mark, escaped, text_html};
use super::{Location, Note, Page};
use regen_core::{Cancellation, Error, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

const CSS: &str = include_str!("page.css");

fn note(note: &Note<'_>, out: &mut String) {
    let id = escaped(note.id);
    let kind = escaped(note.kind);
    let severity = escaped(note.severity);
    let _ = write!(
        out,
        "<article class=\"note\" id=\"r-{id}\" data-severity=\"{severity}\" data-kind=\"{kind}\"><header><span class=\"sev\">{severity}</span><span class=\"kind\">{kind}</span><span class=\"rid\">{id}</span></header><div class=\"say\">{}</div>",
        text_html(note.markdown)
    );
    if let Location::Unplaced(reason) = note.location {
        let _ = write!(out, "<p class=\"why\">{}</p>", escaped(reason));
    }
    let _ = write!(out, "<footer>{}</footer></article>", escaped(note.origin));
}

/// Render the supplied placements without searching the draft or inferring a judgement.
pub fn render(page: &Page<'_>, cancel: &dyn Cancellation) -> Result<String> {
    if page.notes.len() > 2048 {
        return Err(Error::limit("review page exceeds 2048 notes"));
    }
    let mut bytes = page.title.len().saturating_add(page.provenance.len());
    for note in page.notes {
        let why = match &note.location {
            Location::Unplaced(reason) => reason.len(),
            Location::Span(_) => 0,
        };
        for len in [
            note.markdown.len(),
            note.origin.len(),
            note.kind.len(),
            note.severity.len(),
            note.id.len(),
            why,
        ] {
            bytes = bytes.saturating_add(len);
        }
    }
    if bytes > 2 << 20 {
        return Err(Error::limit("review page metadata exceeds 2 MiB"));
    }
    let draft = Draft::parse(page.markdown, cancel)?;
    let mut by_block = vec![Vec::new(); draft.blocks.len()];
    let mut marks: BTreeMap<usize, Vec<Mark>> = BTreeMap::new();
    let mut unplaced = Vec::new();
    let mut ids = BTreeSet::new();
    let mut labels = Vec::new();
    for (index, note) in page.notes.iter().enumerate() {
        crate::check(cancel)?;
        if !regen_core::valid_id(note.id) || !ids.insert(note.id) {
            return Err(Error::invalid("review_page", "expected unique note IDs"));
        }
        labels.push(Label {
            id: note.id,
            severity: note.severity,
            kind: note.kind,
        });
        let Location::Span(span) = &note.location else {
            unplaced.push(index);
            continue;
        };
        let block = draft.block_at(span.start);
        if span.is_empty()
            || page.markdown.get(span.clone()).is_none()
            || !draft
                .blocks
                .get(block)
                .is_some_and(|b| b.bytes.contains(&span.start))
        {
            return Err(Error::invalid(
                "review_page",
                "note span does not start in a draft block",
            ));
        }
        by_block[block].push(index);
        let mut segments = Vec::new();
        for b in draft.blocks[block..]
            .iter()
            .take_while(|b| b.bytes.start < span.end)
        {
            for i in b.events.clone() {
                let (event, range) = &draft.events[i];
                if range.end <= span.start || range.start >= span.end {
                    continue;
                }
                use pulldown_cmark::Event;
                let (Event::Text(text)
                | Event::Code(text)
                | Event::Html(text)
                | Event::InlineHtml(text)) = event
                else {
                    continue;
                };
                let source = &page.markdown[range.clone()];
                let (start, end) = if source == text.as_ref() {
                    (
                        span.start.saturating_sub(range.start),
                        (span.end - range.start).min(text.len()),
                    )
                } else if span.start <= range.start && span.end >= range.end {
                    (0, text.len())
                } else {
                    continue;
                };
                if start < end {
                    segments.push((i, start, end));
                }
            }
        }
        let count = segments.len();
        for (j, (i, start, end)) in segments.into_iter().enumerate() {
            marks.entry(i).or_default().push(Mark {
                remark: index,
                start,
                end,
                first: j == 0,
                last: j + 1 == count,
            });
        }
    }
    let title = escaped(page.title);
    let mut out = format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'\"><title>{title}: review</title><style>{CSS}"
    );
    let mut controls = String::new();
    for (attribute, values) in [
        ("severity", ["blocking", "major", "minor", "note"]),
        ("kind", ["issue", "suggestion", "question", "praise"]),
    ] {
        let mut chips = String::new();
        for value in values {
            let count = labels
                .iter()
                .filter(|l| {
                    (if attribute == "kind" {
                        l.kind
                    } else {
                        l.severity
                    }) == value
                })
                .count();
            if count == 0 {
                continue;
            }
            let _ = write!(
                out,
                "body:has(#f-{value}:not(:checked)) :is(.note,.ref)[data-{attribute}={value}]{{display:none}}body:has(#f-{value}:not(:checked)) mark[data-{attribute}={value}]{{background:none;box-shadow:none}}"
            );
            let _ = write!(
                chips,
                "<label class=\"chip\"><input type=\"checkbox\" id=\"f-{value}\" checked>{value} <span class=\"n\">{count}</span></label>"
            );
        }
        if !chips.is_empty() {
            let _ = write!(
                controls,
                "<fieldset><legend>{attribute}</legend>{chips}</fieldset>"
            );
        }
    }
    out.push_str( "</style></head><body><a class=\"skip\" href=\"#draft\">Skip to the draft</a><header class=\"mast\">");
    if !matches!(
        draft.events.first(),
        Some((
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading {
                level: pulldown_cmark::HeadingLevel::H1,
                ..
            }),
            _
        ))
    ) {
        let _ = write!(out, "<h1>{title}</h1>");
    }
    let _ = write!(
        out,
        "<p class=\"byline\">{}</p><form class=\"filters\" aria-label=\"Filter remarks\">{controls}</form></header><main class=\"doc\" id=\"draft\" tabindex=\"-1\"><article class=\"draft\" aria-label=\"Draft\">",
        escaped(page.provenance)
    );
    let mut changed = Changed::default();
    for (i, block) in draft.blocks.iter().enumerate() {
        crate::check(cancel)?;
        let (first, last) = draft.lines(&block.bytes);
        let lines = if first == last {
            format!("L{first}")
        } else {
            format!("L{first}–{last}")
        };
        let section = block
            .section
            .map(|s| &draft.sections[s].number)
            .map_or_else(
                || "preamble".into(),
                |s| {
                    if s == "title" {
                        s.clone()
                    } else {
                        format!("§{s}")
                    }
                },
            );
        let _ = write!(
            out,
            "<div class=\"row\" id=\"{}\" data-block=\"{}\"><a class=\"origin\" href=\"#{}\">draft {section}, {lines}</a><div class=\"block\">{}</div>",
            block.id,
            block.kind,
            block.id,
            draft.block_html(i, &marks, &labels, &mut changed)
        );
        if !by_block[i].is_empty() {
            out.push_str("<aside class=\"notes\" aria-label=\"Remarks on this block\">");
            for &index in &by_block[i] {
                note(&page.notes[index], &mut out);
            }
            out.push_str("</aside>");
        }
        out.push_str("</div>");
    }
    out.push_str("</article>");
    if !unplaced.is_empty() {
        out.push_str("<section class=\"unplaced\" id=\"unanchored\"><h2>Remarks not anchored</h2><div class=\"list\">");
        for i in unplaced {
            note(&page.notes[i], &mut out);
        }
        out.push_str("</div></section>");
    }
    out.push_str("</main></body></html>\n");
    Ok(out)
}
