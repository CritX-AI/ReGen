// SPDX-License-Identifier: Apache-2.0
//! The draft as blocks, sections and text runs, each bound to its source
//! bytes, and the HTML of one block with the marks of the remarks placed in it.
use super::MAX_BLOCKS;
use pulldown_cmark::{CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd};
use regen_core::{Cancellation, Error, Result};
use std::collections::BTreeMap;
use std::ops::Range;

/// The CommonMark extensions of the documentation producer: tables, strikethrough, task lists.
pub(super) fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// One top-level block of the draft.
pub(crate) struct Block {
    /// `b1`, `b2`, … in document order.
    pub id: String,
    pub kind: &'static str,
    /// The block's events.
    pub events: Range<usize>,
    /// The block's source bytes.
    pub bytes: Range<usize>,
    /// The innermost section the block belongs to (the last heading at or before it).
    pub section: Option<usize>,
    /// The section this block heads.
    pub heading: Option<usize>,
}
/// One top-level heading and the blocks under it.
pub(crate) struct Section {
    /// `s-` and the heading's slug; unique on the page.
    pub id: String,
    /// `title` for a lone first level-one heading, otherwise its number (`2.1`).
    pub number: String,
    /// The heading's block.
    pub block: usize,
}
/// What the page shows differently from the draft's Markdown.
#[derive(Debug, Default)]
pub struct Changed {
    /// Raw HTML blocks and inline HTML, shown as text.
    pub raw_html: usize,
    /// Images, shown as their text and destination; nothing is fetched.
    pub images: usize,
    /// Links whose destination is not http, https, mailto or a fragment, shown as text.
    pub links: usize,
}
/// One part of a remark's mark inside one text event.
pub(crate) struct Mark {
    pub remark: usize,
    pub start: usize,
    pub end: usize,
    /// The first part of the remark: it carries the mark's id.
    pub first: bool,
    /// The last part: the reference to the note follows it.
    pub last: bool,
}
/// A remark as its marks show it.
pub(crate) struct Label<'a> {
    pub id: &'a str,
    pub severity: &'a str,
    pub kind: &'a str,
}

pub(crate) struct Draft<'a> {
    pub events: Vec<(Event<'a>, Range<usize>)>,
    pub blocks: Vec<Block>,
    pub sections: Vec<Section>,
    line_starts: Vec<usize>,
}

fn append_rendered(text: &mut String, event: &Event<'_>) {
    match event {
        Event::Text(part) | Event::Code(part) | Event::Html(part) | Event::InlineHtml(part) => {
            text.push_str(part)
        }
        Event::SoftBreak | Event::HardBreak => text.push(' '),
        Event::Rule
        | Event::End(
            TagEnd::Paragraph
            | TagEnd::Item
            | TagEnd::TableCell
            | TagEnd::Heading(_)
            | TagEnd::CodeBlock
            | TagEnd::BlockQuote(_)
            | TagEnd::TableRow
            | TagEnd::TableHead
            | TagEnd::HtmlBlock,
        ) => text.push('\n'),
        _ => (),
    }
}

fn kind_of(tag: &Tag<'_>) -> &'static str {
    match tag {
        Tag::Heading { .. } => "heading",
        Tag::Paragraph => "paragraph",
        Tag::List(_) => "list",
        Tag::Table(_) => "table",
        Tag::CodeBlock(_) => "code",
        Tag::BlockQuote(_) => "quote",
        Tag::HtmlBlock => "html",
        _ => "other",
    }
}
fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 64 {
            break;
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "section".into()
    } else {
        out.into()
    }
}
pub(crate) fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
}
pub(crate) fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    escape(text, &mut out);
    out
}
/// A link destination the page keeps as a link: web, mail, or a fragment of the page.
fn kept(link_type: LinkType, url: &str) -> Option<String> {
    if link_type == LinkType::Email {
        return Some(format!("mailto:{url}"));
    }
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("mailto:")
        || url.starts_with('#'))
    .then(|| url.to_owned())
}

impl<'a> Draft<'a> {
    pub(crate) fn parse(source: &'a str, cancel: &dyn Cancellation) -> Result<Self> {
        crate::check(cancel)?;
        if source.len() > 4 << 20 {
            return Err(Error::limit("review draft exceeds 4 MiB of Markdown"));
        }
        let mut events = Vec::new();
        for (index, event) in Parser::new_ext(source, options())
            .into_offset_iter()
            .enumerate()
        {
            if index % 4096 == 0 {
                crate::check(cancel)?;
            }
            events.push(event);
        }
        let mut blocks: Vec<Block> = Vec::new();
        let (mut depth, mut open) = (0usize, None);
        for (index, (event, range)) in events.iter().enumerate() {
            let closed = match event {
                Event::Start(tag) => {
                    if depth == 0 {
                        open = Some((index, kind_of(tag), range.clone()));
                    }
                    depth += 1;
                    None
                }
                Event::End(_) => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        open.take()
                            .map(|(start, kind, bytes)| (start..index + 1, kind, bytes))
                    } else {
                        None
                    }
                }
                Event::Rule if depth == 0 => Some((index..index + 1, "rule", range.clone())),
                _ if depth == 0 => Some((index..index + 1, "other", range.clone())),
                _ => None,
            };
            if let Some((events, kind, mut bytes)) = closed {
                // A block's own bytes: the blank lines after it belong to no block.
                while bytes.end > bytes.start
                    && source.as_bytes()[bytes.end - 1].is_ascii_whitespace()
                {
                    bytes.end -= 1;
                }
                if blocks.len() >= MAX_BLOCKS {
                    return Err(Error::limit(format!(
                        "the draft has more than {MAX_BLOCKS} blocks"
                    )));
                }
                blocks.push(Block {
                    id: format!("b{}", blocks.len() + 1),
                    kind,
                    events,
                    bytes,
                    section: None,
                    heading: None,
                });
            }
        }
        let mut draft = Self {
            events,
            blocks,
            sections: Vec::new(),
            line_starts: Vec::new(),
        };
        draft.line_starts = std::iter::once(0)
            .chain(source.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        draft.sections();
        Ok(draft)
    }

    fn sections(&mut self) {
        let mut headings = Vec::new();
        for (index, block) in self.blocks.iter().enumerate() {
            if let (Event::Start(Tag::Heading { level, .. }), _) = &self.events[block.events.start]
            {
                let mut text = String::new();
                for (event, _) in &self.events[block.events.start + 1..block.events.end - 1] {
                    append_rendered(&mut text, event);
                }
                headings.push((index, *level as u8, text));
            }
        }
        let title = headings.first().is_some_and(|(_, level, _)| *level == 1)
            && headings.iter().filter(|(_, level, _)| *level == 1).count() == 1;
        let base = headings
            .iter()
            .skip(usize::from(title))
            .map(|(_, level, _)| *level)
            .min()
            .unwrap_or(1);
        let mut counters = [0usize; 7];
        let mut used = std::collections::BTreeSet::new();
        for (position, (block, level, text)) in headings.iter().enumerate() {
            let number = if title && position == 0 {
                "title".to_owned()
            } else {
                let level = usize::from((*level).max(base));
                counters[level] += 1;
                for deeper in counters.iter_mut().skip(level + 1) {
                    *deeper = 0;
                }
                counters[usize::from(base)..=level]
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(".")
            };
            let stem = format!("s-{}", slug(text));
            let mut id = stem.clone();
            let mut n = 2;
            while !used.insert(id.clone()) {
                id = format!("{stem}-{n}");
                n += 1;
            }
            self.sections.push(Section {
                id,
                number,
                block: *block,
            });
        }
        let mut current = None;
        let mut next = 0;
        for (index, block) in self.blocks.iter_mut().enumerate() {
            if self
                .sections
                .get(next)
                .is_some_and(|section| section.block == index)
            {
                current = Some(next);
                block.heading = Some(next);
                next += 1;
            }
            block.section = current;
        }
    }

    /// The first and last line (1-based) of a source byte range.
    pub(crate) fn lines(&self, bytes: &Range<usize>) -> (usize, usize) {
        let line = |offset: usize| self.line_starts.partition_point(|start| *start <= offset);
        let last = if bytes.end > bytes.start {
            bytes.end - 1
        } else {
            bytes.start
        };
        // A block's range may end with its line feed; the line it ends is the one the feed closes.
        (line(bytes.start), line(last).max(line(bytes.start)))
    }
    /// The block whose bytes hold an offset, or the last that begins before it.
    pub(crate) fn block_at(&self, offset: usize) -> usize {
        self.blocks
            .partition_point(|block| block.bytes.start <= offset)
            .saturating_sub(1)
    }

    /// The HTML of one block with its marks.
    pub(crate) fn block_html(
        &self,
        block: usize,
        marks: &BTreeMap<usize, Vec<Mark>>,
        labels: &[Label<'_>],
        changed: &mut Changed,
    ) -> String {
        let heading = self.blocks[block]
            .heading
            .map(|section| self.sections[section].id.as_str());
        emit(
            self.events[self.blocks[block].events.clone()]
                .iter()
                .enumerate()
                .map(|(k, (event, _))| (self.blocks[block].events.start + k, event)),
            heading,
            marks,
            labels,
            changed,
        )
    }
}

/// Remark text, suggested text and references: Markdown under the same rules, without marks.
pub(crate) fn text_html(markdown: &str) -> String {
    let events: Vec<Event<'_>> = Parser::new_ext(markdown, options()).collect();
    emit(
        events.iter().enumerate(),
        None,
        &BTreeMap::new(),
        &[],
        &mut Changed::default(),
    )
}

fn emit<'a, 'e>(
    events: impl Iterator<Item = (usize, &'e Event<'a>)>,
    heading: Option<&str>,
    marks: &BTreeMap<usize, Vec<Mark>>,
    labels: &[Label<'_>],
    changed: &mut Changed,
) -> String
where
    'a: 'e,
{
    let mut out: Vec<Event<'a>> = Vec::new();
    let (mut links, mut in_link) = (Vec::new(), 0usize);
    let mut in_html_block = false;
    for (index, event) in events {
        match event {
            Event::Start(Tag::Heading { level, .. }) => out.push(Event::Start(Tag::Heading {
                level: *level,
                id: heading.map(|id| CowStr::from(id.to_owned())),
                classes: Vec::new(),
                attrs: Vec::new(),
            })),
            Event::Start(Tag::HtmlBlock) => {
                changed.raw_html += 1;
                in_html_block = true;
                out.push(Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(
                    CowStr::Borrowed("html"),
                ))));
            }
            Event::End(TagEnd::HtmlBlock) => {
                in_html_block = false;
                out.push(Event::End(TagEnd::CodeBlock));
            }
            Event::Html(text) | Event::InlineHtml(text) => {
                if !in_html_block {
                    changed.raw_html += 1;
                }
                pieces(
                    text,
                    marks.get(&index),
                    labels,
                    in_link > 0,
                    false,
                    &mut out,
                );
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                ..
            }) => match kept(*link_type, dest_url) {
                Some(href) => {
                    let mut tag = format!("<a href=\"{}\"", escaped(&href));
                    if !title.is_empty() {
                        tag.push_str(&format!(" title=\"{}\"", escaped(title)));
                    }
                    tag.push_str(" rel=\"noreferrer\">");
                    out.push(Event::InlineHtml(CowStr::from(tag)));
                    links.push(true);
                    in_link += 1;
                }
                None => {
                    changed.links += 1;
                    links.push(false);
                }
            },
            Event::End(TagEnd::Link) => {
                if links.pop() == Some(true) {
                    out.push(Event::InlineHtml(CowStr::Borrowed("</a>")));
                    in_link -= 1;
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                changed.images += 1;
                out.push(Event::InlineHtml(CowStr::from(format!(
                    "<span class=\"image\" title=\"Image not loaded: {}\">[image: ",
                    escaped(dest_url)
                ))));
            }
            Event::End(TagEnd::Image) => out.push(Event::InlineHtml(CowStr::Borrowed("]</span>"))),
            Event::Text(text) => pieces(
                text,
                marks.get(&index),
                labels,
                in_link > 0,
                false,
                &mut out,
            ),
            Event::Code(text) => {
                pieces(text, marks.get(&index), labels, in_link > 0, true, &mut out)
            }
            other => out.push(other.clone()),
        }
    }
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, out.into_iter());
    html
}

fn reference(label: &Label<'_>) -> String {
    let id = escaped(label.id);
    format!(
        "<a class=\"ref\" href=\"#r-{id}\" data-severity=\"{}\" data-kind=\"{}\" aria-label=\"Remark {id}\">{id}</a>",
        escaped(label.severity),
        escaped(label.kind)
    )
}

/// A text, code or raw HTML event split at the bounds of its marks; each part inside one or more marks is wrapped in them.
fn pieces<'a>(
    text: &CowStr<'a>,
    marks: Option<&Vec<Mark>>,
    labels: &[Label<'_>],
    in_link: bool,
    code: bool,
    out: &mut Vec<Event<'a>>,
) {
    let Some(marks) = marks.filter(|marks| !marks.is_empty()) else {
        out.push(if code {
            Event::Code(text.clone())
        } else {
            Event::Text(text.clone())
        });
        return;
    };
    let text: &str = text.as_ref();
    let mut bounds = vec![0, text.len()];
    for mark in marks {
        bounds.extend([mark.start.min(text.len()), mark.end.min(text.len())]);
    }
    bounds.retain(|at| text.is_char_boundary(*at));
    bounds.sort_unstable();
    bounds.dedup();
    let mut html = String::new();
    let mut after = String::new();
    if code {
        html.push_str("<code>");
    }
    for pair in bounds.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let covering: Vec<&Mark> = marks
            .iter()
            .filter(|mark| mark.start <= a && b <= mark.end && mark.start < mark.end)
            .collect();
        for mark in &covering {
            let label = &labels[mark.remark];
            let id = if mark.first && a == mark.start {
                format!(" id=\"m-{}\"", escaped(label.id))
            } else {
                String::new()
            };
            html.push_str(&format!(
                "<mark class=\"hl\" data-remark=\"{}\" data-severity=\"{}\" data-kind=\"{}\"{id}>",
                escaped(label.id),
                escaped(label.severity),
                escaped(label.kind)
            ));
        }
        escape(&text[a..b], &mut html);
        for _ in &covering {
            html.push_str("</mark>");
        }
        for mark in covering
            .iter()
            .filter(|mark| mark.last && mark.end.min(text.len()) == b && !in_link)
        {
            if code {
                after.push_str(&reference(&labels[mark.remark]))
            } else {
                html.push_str(&reference(&labels[mark.remark]))
            }
        }
    }
    if code {
        html.push_str("</code>");
    }
    html.push_str(&after);
    out.push(Event::InlineHtml(CowStr::from(html)));
}
