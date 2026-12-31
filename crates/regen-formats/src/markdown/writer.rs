// SPDX-License-Identifier: Apache-2.0
//! Emit CommonMark from native events, retaining block boundaries and inline
//! lexical context rather than treating decoded text as Markdown source.
use super::{
    Occurrence,
    output::{Output, append},
};
use crate::source::{Budget, CounterText, check_cancel, unsupported};
use pulldown_cmark::{CodeBlockKind, Event, LinkType, Tag, TagEnd};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::borrow::Borrow;

#[derive(Clone, Copy, Default)]
struct Context {
    tight: bool,
    emphasis: u8,
    raw_html: bool,
}
impl Context {
    fn gap(self) -> usize {
        if self.tight { 1 } else { 2 }
    }
    fn delimiter(self) -> u8 {
        if self.emphasis == b'*' { b'_' } else { b'*' }
    }
}

// Only these three containers need lookahead. Keep one word per opening in
// source order, never the events of a whole list or a long code block.
pub(super) fn hints<'a>(
    events: impl Iterator<Item = impl Borrow<Occurrence<'a>>>,
    budget: &mut Budget<'_>,
) -> Result<Vec<usize>> {
    let mut hints = Vec::new();
    let mut open = Vec::new();
    let mut run = 0;
    for item in events {
        if budget.limits.unit_ceiling().is_some() {
            budget.unit()?;
        }
        let occurrence = item.borrow();
        let event = &occurrence.event;
        let offset = occurrence.span.start;
        super::check_scalar(event, budget).map_err(|e| e.at(offset))?;
        if let Some(&(TagEnd::CodeBlock, index)) = open.last() {
            if let Event::Text(text) = event {
                for byte in text.bytes() {
                    run = if byte == b'~' { run + 1 } else { 0 };
                    if let Some(fence) = hints.get_mut(index) {
                        *fence = usize::max(*fence, run + 1);
                    }
                }
            } else if !matches!(event, Event::End(TagEnd::CodeBlock)) {
                return Err(
                    Error::invalid("markdown_code", "unexpected native code event").at(offset),
                );
            }
        }
        if matches!(event, Event::SoftBreak | Event::HardBreak)
            || matches!(event, Event::InlineHtml(text) if text.contains('\n'))
        {
            for &(tag, index) in &open {
                if matches!(tag, TagEnd::Heading(_))
                    && let Some(hint) = hints.get_mut(index)
                {
                    *hint = 1;
                }
            }
        }
        match event {
            Event::Start(tag) => {
                budget
                    .depth(open.len() as u64 + 1, "CommonMark nesting")
                    .map_err(|e| e.at(offset))?;
                let index = hints.len();
                match tag {
                    Tag::List(_) | Tag::Heading { .. } => super::keep_value(budget, &mut hints, 0)?,
                    Tag::CodeBlock(_) => {
                        run = 0;
                        super::keep_value(budget, &mut hints, 3)?;
                    }
                    Tag::Paragraph => {
                        if let [.., (TagEnd::List(_), list), (TagEnd::Item, _)] = open.as_slice()
                            && let Some(hint) = hints.get_mut(*list)
                        {
                            *hint = 1;
                        }
                    }
                    _ => (),
                }
                super::keep_value(budget, &mut open, (tag.to_end(), index))?;
            }
            Event::End(end) if open.pop().map(|(tag, _)| tag) != Some(*end) => {
                return Err(
                    Error::invalid("markdown_balance", "mismatched closing event").at(offset),
                );
            }
            _ => budget.cancelled()?,
        }
    }
    if !open.is_empty() {
        return Err(Error::invalid(
            "markdown_balance",
            "unclosed CommonMark container",
        ));
    }
    budget.release(open.capacity() * size_of::<(TagEnd, usize)>());
    Ok(hints)
}

#[derive(Clone, Copy, Default)]
struct Siblings {
    emphasis: Option<u8>,
    list: Option<(bool, bool)>,
}

struct Stream<'s, I: Iterator> {
    events: std::iter::Peekable<I>,
    hints: std::slice::Iter<'s, usize>,
    maximum: u64,
    cancel: &'s dyn Cancellation,
}

pub(super) fn write<'a>(
    events: impl Iterator<Item = impl Borrow<Occurrence<'a>>>,
    hints: &[usize],
    output: &mut Output<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    Stream {
        events: events.peekable(),
        hints: hints.iter(),
        maximum: limits.output_bytes,
        cancel,
    }
    .events_from(output, Context::default())
}
fn repeat(output: &mut Output<'_>, byte: u8, count: usize, maximum: u64) -> Result<()> {
    for _ in 0..count {
        append(output, &[byte], maximum)?;
    }
    Ok(())
}
fn reference(output: &mut Output<'_>, value: char, maximum: u64) -> Result<()> {
    append(output, b"&#", maximum)?;
    append(
        output,
        CounterText::new(value as u64).as_str().as_bytes(),
        maximum,
    )?;
    append(output, b";", maximum)
}
fn text(
    output: &mut Output<'_>,
    value: &str,
    before: bool,
    after: bool,
    maximum: u64,
) -> Result<()> {
    // Characters written as they are go out in runs; `run` is where the pending run starts.
    let mut run = 0;
    for (offset, c) in value.char_indices() {
        // Decoded whitespace is data: emitting it literally can introduce a
        // paragraph, indentation, or delimiter-flanking transition.
        if c.is_whitespace()
            || ((before && offset == 0 || after && offset + c.len_utf8() == value.len())
                && !c.is_ascii_punctuation())
        {
            append(
                output,
                value.as_bytes().get(run..offset).unwrap_or_default(),
                maximum,
            )?;
            reference(output, c, maximum)?;
            run = offset + c.len_utf8();
        } else if c.is_ascii_punctuation() {
            append(
                output,
                value.as_bytes().get(run..offset).unwrap_or_default(),
                maximum,
            )?;
            append(output, b"\\", maximum)?;
            run = offset;
        }
    }
    append(
        output,
        value.as_bytes().get(run..).unwrap_or_default(),
        maximum,
    )
}
fn attribute(output: &mut Output<'_>, value: &str, title: bool, maximum: u64) -> Result<()> {
    let mut run = 0;
    for (offset, c) in value.char_indices() {
        if c.is_whitespace() {
            append(
                output,
                value.as_bytes().get(run..offset).unwrap_or_default(),
                maximum,
            )?;
            reference(output, c, maximum)?;
            run = offset + c.len_utf8();
        } else if matches!(c, '\\' | '&' | '<' | '>') || title && c == '"' {
            append(
                output,
                value.as_bytes().get(run..offset).unwrap_or_default(),
                maximum,
            )?;
            append(output, b"\\", maximum)?;
            run = offset;
        }
    }
    append(
        output,
        value.as_bytes().get(run..).unwrap_or_default(),
        maximum,
    )
}
fn destination(
    output: &mut Output<'_>,
    url: &str,
    title: &str,
    email: bool,
    maximum: u64,
) -> Result<()> {
    append(output, b"](<", maximum)?;
    if email {
        append(output, b"mailto:", maximum)?;
    }
    attribute(output, url, false, maximum)?;
    append(output, b">", maximum)?;
    if !title.is_empty() {
        append(output, b" \"", maximum)?;
        attribute(output, title, true, maximum)?;
        append(output, b"\"", maximum)?;
    }
    append(output, b")", maximum)
}

fn run(value: &str, byte: u8) -> usize {
    let (mut current, mut longest) = (0, 0);
    for b in value.bytes() {
        if b == byte {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    longest
}
fn block_start(output: &mut Output<'_>, context: Context, maximum: u64) -> Result<()> {
    output.trim_gap(context.gap());
    if !output.is_empty() {
        output.gap(1, maximum)?;
    }
    Ok(())
}
impl<'a, I: Iterator> Stream<'_, I>
where
    I::Item: Borrow<Occurrence<'a>>,
{
    fn hint(&mut self) -> Result<usize> {
        self.hints
            .next()
            .copied()
            .ok_or_else(|| Error::invalid("markdown_balance", "missing container layout"))
    }
    fn peek(&mut self) -> Option<&Event<'a>> {
        self.events.peek().map(|item| &item.borrow().event)
    }
    fn events_from(&mut self, output: &mut Output<'_>, context: Context) -> Result<()> {
        let maximum = self.maximum;
        let mut siblings = Siblings::default();
        while let Some(item) = self.events.next() {
            check_cancel(self.cancel)?;
            let occurrence = item.borrow();
            let last = std::mem::take(&mut siblings);
            match &occurrence.event {
                Event::End(_) => return Ok(()),
                Event::Text(value) if context.raw_html => {
                    append(output, value.as_bytes(), maximum)?;
                }
                Event::Text(value) => {
                    let next_emphasis =
                        matches!(self.peek(), Some(Event::Start(Tag::Emphasis | Tag::Strong)));
                    text(
                        output,
                        value,
                        last.emphasis.is_some(),
                        next_emphasis,
                        maximum,
                    )?;
                }
                Event::Code(value) => {
                    let fence = run(value, b'`') + 1;
                    let pad = value.starts_with('`')
                        || value.ends_with('`')
                        || value.starts_with(' ')
                            && value.ends_with(' ')
                            && value.bytes().any(|b| b != b' ');
                    repeat(output, b'`', fence, maximum)?;
                    if pad {
                        append(output, b" ", maximum)?;
                    }
                    append(output, value.as_bytes(), maximum)?;
                    if pad {
                        append(output, b" ", maximum)?;
                    }
                    repeat(output, b'`', fence, maximum)?;
                }
                Event::Html(value) | Event::InlineHtml(value) => {
                    append(output, value.as_bytes(), maximum)?;
                }
                Event::SoftBreak => append(output, b"\n", maximum)?,
                Event::HardBreak => append(output, b"\\\n", maximum)?,
                Event::Rule => {
                    block_start(output, context, maximum)?;
                    append(output, b"***", maximum)?;
                    output.gap(context.gap(), maximum)?;
                }
                Event::Start(tag) => {
                    siblings = self.container(tag, occurrence.span.start, output, context, last)?;
                }
                _ => {
                    return Err(unsupported(
                        "markdown_extension",
                        "non-CommonMark event is not admitted",
                        occurrence.span.start,
                    ));
                }
            }
        }
        Ok(())
    }
    fn container(
        &mut self,
        tag: &Tag<'_>,
        offset: usize,
        output: &mut Output<'_>,
        context: Context,
        last: Siblings,
    ) -> Result<Siblings> {
        let maximum = self.maximum;
        let mut siblings = Siblings::default();
        match tag {
            Tag::Table(_) => {
                block_start(output, context, maximum)?;
                self.events_from(output, context)?;
                output.gap(1, maximum)?;
            }
            Tag::TableHead | Tag::TableRow => {
                append(output, b"|", maximum)?;
                let mut count = 0;
                while matches!(self.peek(), Some(Event::Start(Tag::TableCell))) {
                    self.events.next();
                    append(output, b" ", maximum)?;
                    while let Some(part) = self.events.next() {
                        check_cancel(self.cancel)?;
                        match &part.borrow().event {
                            Event::End(TagEnd::TableCell) => break,
                            Event::Text(s) => {
                                for c in s.chars() {
                                    if matches!(
                                        c,
                                        '|' | '\\'
                                            | '&'
                                            | '<'
                                            | '>'
                                            | '*'
                                            | '_'
                                            | '['
                                            | ']'
                                            | '\u{60}'
                                    ) || c.is_whitespace()
                                    {
                                        reference(output, c, maximum)?;
                                    } else {
                                        append(
                                            output,
                                            c.encode_utf8(&mut [0; 4]).as_bytes(),
                                            maximum,
                                        )?;
                                    }
                                }
                            }
                            _ => {
                                return Err(unsupported(
                                    "markdown_table_cell",
                                    "use plain text cells",
                                    offset,
                                ));
                            }
                        }
                    }
                    append(output, b" |", maximum)?;
                    count += 1;
                }
                if !matches!(self.events.next(), Some(item) if item.borrow().event == Event::End(tag.to_end()))
                {
                    return Err(unsupported(
                        "markdown_table_row",
                        "supply a row of text cells",
                        offset,
                    ));
                }
                append(output, b"\n", maximum)?;
                if matches!(tag, Tag::TableHead) {
                    append(output, b"|", maximum)?;
                    for _ in 0..count {
                        append(output, b" --- |", maximum)?;
                    }
                    append(output, b"\n", maximum)?;
                }
            }
            Tag::Paragraph => {
                block_start(output, context, maximum)?;
                self.events_from(output, context)?;
                output.gap(2, maximum)?;
            }
            Tag::Heading { level, .. } => self.heading(*level as usize, offset, output, context)?,
            Tag::Emphasis | Tag::Strong => {
                let preferred = context.delimiter();
                let delimiter = if last.emphasis == Some(preferred) {
                    if preferred == b'*' { b'_' } else { b'*' }
                } else {
                    preferred
                };
                let count = if matches!(tag, Tag::Strong) { 2 } else { 1 };
                repeat(output, delimiter, count, maximum)?;
                self.events_from(
                    output,
                    Context {
                        emphasis: delimiter,
                        ..context
                    },
                )?;
                repeat(output, delimiter, count, maximum)?;
                siblings.emphasis = Some(delimiter);
            }
            Tag::Link {
                link_type,
                dest_url,
                title,
                ..
            }
            | Tag::Image {
                link_type,
                dest_url,
                title,
                ..
            } => {
                let image = matches!(tag, Tag::Image { .. });
                append(output, if image { b"![" } else { b"[" }, maximum)?;
                self.events_from(output, context)?;
                destination(
                    output,
                    dest_url,
                    title,
                    !image && *link_type == LinkType::Email,
                    maximum,
                )?;
            }
            Tag::CodeBlock(kind) => self.code_block(kind, output, context)?,
            Tag::BlockQuote(_) => self.quote(output, context)?,
            Tag::List(start) => {
                let alternate = last
                    .list
                    .filter(|(ordered, _)| *ordered == start.is_some())
                    .is_some_and(|(_, alternate)| !alternate);
                self.list(*start, alternate, output, context)?;
                siblings.list = Some((start.is_some(), alternate));
            }
            Tag::Item => {
                return Err(
                    Error::invalid("markdown_list", "list item outside native list").at(offset),
                );
            }
            Tag::HtmlBlock => {
                block_start(output, context, maximum)?;
                self.events_from(
                    output,
                    Context {
                        raw_html: true,
                        ..context
                    },
                )?;
                if self
                    .peek()
                    .is_some_and(|next| !matches!(next, Event::End(_)))
                {
                    output.gap(context.gap(), maximum)?;
                }
            }
            _ => {
                return Err(unsupported(
                    "markdown_extension",
                    "non-CommonMark typed event is not admitted",
                    offset,
                ));
            }
        }
        Ok(siblings)
    }
    fn heading(
        &mut self,
        level: usize,
        offset: usize,
        output: &mut Output<'_>,
        context: Context,
    ) -> Result<()> {
        let maximum = self.maximum;
        block_start(output, context, maximum)?;
        let multiline = self.hint()? != 0;
        if !multiline {
            repeat(output, b'#', level, maximum)?;
            append(output, b" ", maximum)?;
        }
        self.events_from(output, Context::default())?;
        if multiline {
            if level > 2 {
                return Err(Error::invalid(
                    "markdown_heading",
                    "use a single line for a level 3 to 6 heading",
                )
                .at(offset));
            }
            output.gap(1, maximum)?;
            append(output, if level == 1 { b"===" } else { b"---" }, maximum)?;
        }
        output.gap(context.gap(), maximum)
    }
    fn code_block(
        &mut self,
        kind: &CodeBlockKind<'_>,
        output: &mut Output<'_>,
        context: Context,
    ) -> Result<()> {
        let maximum = self.maximum;
        block_start(output, context, maximum)?;
        let fence = self.hint()?;
        repeat(output, b'~', fence, maximum)?;
        if let CodeBlockKind::Fenced(info) = kind {
            text(output, info, false, false, maximum)?;
        }
        append(output, b"\n", maximum)?;
        let mut last = None;
        for item in self.events.by_ref() {
            check_cancel(self.cancel)?;
            let Event::Text(value) = &item.borrow().event else {
                break;
            };
            append(output, value.as_bytes(), maximum)?;
            last = value.as_bytes().last().copied().or(last);
        }
        if last.is_some_and(|byte| byte != b'\n') {
            append(output, b"\n", maximum)?;
        }
        repeat(output, b'~', fence, maximum)?;
        output.gap(context.gap(), maximum)?;
        Ok(())
    }
    fn quote(&mut self, output: &mut Output<'_>, context: Context) -> Result<()> {
        let maximum = self.maximum;
        block_start(output, context, maximum)?;
        let mut body = Output::new(output.memory);
        self.events_from(&mut body, Context::default())?;
        body.trim_gap(1);
        if body.is_empty() {
            append(output, b">", maximum)?;
        }
        for line in body.split_inclusive(|b| *b == b'\n') {
            append(output, b"> ", maximum)?;
            append(output, line, maximum)?;
        }
        output.gap(context.gap(), maximum)?;
        Ok(())
    }
    fn list(
        &mut self,
        start: Option<u64>,
        alternate: bool,
        output: &mut Output<'_>,
        context: Context,
    ) -> Result<()> {
        let maximum = self.maximum;
        block_start(output, context, maximum)?;
        let loose = self.hint()? != 0;
        let ordinal = CounterText::new(start.unwrap_or(0));
        let marker_len = if start.is_some() {
            ordinal.as_str().len() + 2
        } else {
            2
        };
        while let Some(child) = self.events.next() {
            let item_start = child.borrow();
            if matches!(item_start.event, Event::End(TagEnd::List(_))) {
                break;
            }
            if !matches!(item_start.event, Event::Start(Tag::Item)) {
                return Err(
                    Error::invalid("markdown_list", "unexpected native list child")
                        .at(item_start.span.start),
                );
            }
            let mut item = Output::new(output.memory);
            self.events_from(
                &mut item,
                Context {
                    tight: !loose,
                    ..Context::default()
                },
            )?;
            item.trim_gap(1);
            if start.is_some() {
                append(output, ordinal.as_str().as_bytes(), maximum)?;
                append(output, if alternate { b") " } else { b". " }, maximum)?;
            } else {
                append(output, if alternate { b"+ " } else { b"- " }, maximum)?;
            }
            let mut lines = item.split_inclusive(|b| *b == b'\n');
            if let Some(first) = lines.next() {
                append(output, first, maximum)?;
            }
            for line in lines {
                repeat(output, b' ', marker_len, maximum)?;
                append(output, line, maximum)?;
            }
            let another = matches!(self.peek(), Some(Event::Start(Tag::Item)));
            output.gap(if loose && another { 2 } else { 1 }, maximum)?;
        }
        output.gap(context.gap(), maximum)?;
        Ok(())
    }
}
