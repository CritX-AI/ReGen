// SPDX-License-Identifier: Apache-2.0
//! Emit CommonMark from native events, retaining block boundaries and inline
//! lexical context rather than treating decoded text as Markdown source.
use super::{
    Occurrence,
    output::{Output, append},
};
use crate::source::{CounterText, check_cancel, unsupported};
use pulldown_cmark::{CodeBlockKind, Event, LinkType, Tag, TagEnd};
use regen_core::{Cancellation, Error, Result, contracts::Limits};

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

pub(super) fn write(
    events: &[Occurrence<'_>],
    output: &mut Output<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    events_from(
        events,
        &mut 0,
        output,
        limits,
        cancel,
        0,
        Context::default(),
    )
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
    for (offset, c) in value.char_indices() {
        // Decoded whitespace is data: emitting it literally can introduce a
        // paragraph, indentation, or delimiter-flanking transition.
        if c.is_whitespace()
            || ((before && offset == 0 || after && offset + c.len_utf8() == value.len())
                && !c.is_ascii_punctuation())
        {
            reference(output, c, maximum)?;
        } else {
            if c.is_ascii_punctuation() {
                append(output, b"\\", maximum)?;
            }
            append(output, c.encode_utf8(&mut [0; 4]).as_bytes(), maximum)?;
        }
    }
    Ok(())
}
fn attribute(output: &mut Output<'_>, value: &str, title: bool, maximum: u64) -> Result<()> {
    for c in value.chars() {
        if c.is_whitespace() {
            reference(output, c, maximum)?;
        } else {
            if matches!(c, '\\' | '&' | '<' | '>') || title && c == '"' {
                append(output, b"\\", maximum)?;
            }
            append(output, c.encode_utf8(&mut [0; 4]).as_bytes(), maximum)?;
        }
    }
    Ok(())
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
fn closing(events: &[Occurrence<'_>], at: usize, cancel: &dyn Cancellation) -> Result<usize> {
    let mut depth = 0usize;
    for (index, occurrence) in events.iter().enumerate().skip(at) {
        check_cancel(cancel)?;
        match occurrence.event {
            Event::Start(_) => depth += 1,
            Event::End(_) if depth == 0 => return Ok(index),
            Event::End(_) => depth -= 1,
            _ => (),
        }
    }
    Err(Error::invalid(
        "markdown_balance",
        "native container lacks its closing event",
    ))
}
fn loose_list(
    events: &[Occurrence<'_>],
    at: usize,
    end: usize,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    let mut depth = 0usize;
    for occurrence in &events[at..end] {
        check_cancel(cancel)?;
        match occurrence.event {
            Event::Start(Tag::Paragraph) if depth == 1 => return Ok(true),
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => (),
        }
    }
    Ok(false)
}
fn events_from(
    events: &[Occurrence<'_>],
    at: &mut usize,
    output: &mut Output<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    depth: u64,
    context: Context,
) -> Result<()> {
    if depth > limits.depth {
        return Err(Error::limit("CommonMark serialization depth"));
    }
    let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
    let mut previous_emphasis = None;
    let mut previous_list: Option<(bool, bool)> = None;
    while let Some(occurrence) = events.get(*at) {
        check_cancel(cancel)?;
        *at += 1;
        let last_emphasis = previous_emphasis.take();
        let last_list = previous_list.take();
        match &occurrence.event {
            Event::End(_) => return Ok(()),
            Event::Text(value) if context.raw_html => append(output, value.as_bytes(), maximum)?,
            Event::Text(value) => {
                let next_emphasis = events.get(*at).is_some_and(|next| {
                    matches!(next.event, Event::Start(Tag::Emphasis | Tag::Strong))
                });
                text(
                    output,
                    value,
                    last_emphasis.is_some(),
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
                append(output, value.as_bytes(), maximum)?
            }
            Event::SoftBreak => append(output, b"\n", maximum)?,
            Event::HardBreak => append(output, b"\\\n", maximum)?,
            Event::Rule => {
                block_start(output, context, maximum)?;
                append(output, b"***", maximum)?;
                output.gap(context.gap(), maximum)?;
            }
            Event::Start(tag) => {
                match tag {
                    Tag::Paragraph => {
                        block_start(output, context, maximum)?;
                        events_from(events, at, output, limits, cancel, depth + 1, context)?;
                        output.gap(2, maximum)?;
                    }
                    Tag::Heading { level, .. } => {
                        block_start(output, context, maximum)?;
                        let end = closing(events, *at, cancel)?;
                        let multiline = events[*at..end].iter().any(|o| matches!(&o.event, Event::SoftBreak | Event::HardBreak) || matches!(&o.event, Event::InlineHtml(value) if value.contains('\n')));
                        if !multiline {
                            repeat(output, b'#', *level as usize, maximum)?;
                            append(output, b" ", maximum)?;
                        }
                        events_from(
                            events,
                            at,
                            output,
                            limits,
                            cancel,
                            depth + 1,
                            Context::default(),
                        )?;
                        if multiline {
                            if *level as usize > 2 {
                                return Err(Error::invalid(
                                    "markdown_heading",
                                    "use a single line for a level 3 to 6 heading",
                                )
                                .at(occurrence.span.start));
                            }
                            output.gap(1, maximum)?;
                            append(
                                output,
                                if *level as usize == 1 { b"===" } else { b"---" },
                                maximum,
                            )?;
                        }
                        output.gap(context.gap(), maximum)?;
                    }
                    Tag::Emphasis | Tag::Strong => {
                        let preferred = context.delimiter();
                        let delimiter = if last_emphasis == Some(preferred) {
                            if preferred == b'*' { b'_' } else { b'*' }
                        } else {
                            preferred
                        };
                        let count = if matches!(tag, Tag::Strong) { 2 } else { 1 };
                        repeat(output, delimiter, count, maximum)?;
                        events_from(
                            events,
                            at,
                            output,
                            limits,
                            cancel,
                            depth + 1,
                            Context {
                                emphasis: delimiter,
                                ..context
                            },
                        )?;
                        repeat(output, delimiter, count, maximum)?;
                        previous_emphasis = Some(delimiter);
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
                        append(
                            output,
                            if matches!(tag, Tag::Image { .. }) {
                                b"!["
                            } else {
                                b"["
                            },
                            maximum,
                        )?;
                        events_from(events, at, output, limits, cancel, depth + 1, context)?;
                        append(output, b"](<", maximum)?;
                        if matches!(tag, Tag::Link { .. }) && *link_type == LinkType::Email {
                            append(output, b"mailto:", maximum)?;
                        }
                        attribute(output, dest_url, false, maximum)?;
                        append(output, b">", maximum)?;
                        if !title.is_empty() {
                            append(output, b" \"", maximum)?;
                            attribute(output, title, true, maximum)?;
                            append(output, b"\"", maximum)?;
                        }
                        append(output, b")", maximum)?;
                    }
                    Tag::CodeBlock(kind) => {
                        block_start(output, context, maximum)?;
                        let begin = *at;
                        let end = closing(events, begin, cancel)?;
                        if !matches!(events[end].event, Event::End(TagEnd::CodeBlock)) {
                            return Err(Error::invalid(
                                "markdown_code",
                                "native code block has a different closing event",
                            )
                            .at(events[end].span.start));
                        }
                        let (mut current, mut longest, mut last) = (0usize, 0usize, None);
                        for o in &events[begin..end] {
                            check_cancel(cancel)?;
                            let Event::Text(value) = &o.event else {
                                return Err(Error::invalid(
                                    "markdown_code",
                                    "unexpected native code event",
                                )
                                .at(o.span.start));
                            };
                            for byte in value.bytes() {
                                if byte == b'~' {
                                    current += 1;
                                    longest = longest.max(current);
                                } else {
                                    current = 0;
                                }
                            }
                            last = value.as_bytes().last().copied().or(last);
                        }
                        let fence = (longest + 1).max(3);
                        repeat(output, b'~', fence, maximum)?;
                        if let CodeBlockKind::Fenced(info) = kind {
                            text(output, info, false, false, maximum)?;
                        }
                        append(output, b"\n", maximum)?;
                        for o in &events[begin..end] {
                            check_cancel(cancel)?;
                            if let Event::Text(value) = &o.event {
                                append(output, value.as_bytes(), maximum)?;
                            }
                        }
                        *at = end + 1;
                        if last.is_some_and(|byte| byte != b'\n') {
                            append(output, b"\n", maximum)?;
                        }
                        repeat(output, b'~', fence, maximum)?;
                        output.gap(context.gap(), maximum)?;
                    }
                    Tag::BlockQuote(_) => {
                        block_start(output, context, maximum)?;
                        let mut body = Output::new(output.memory);
                        events_from(
                            events,
                            at,
                            &mut body,
                            limits,
                            cancel,
                            depth + 1,
                            Context::default(),
                        )?;
                        body.trim_gap(1);
                        if body.is_empty() {
                            append(output, b">", maximum)?;
                        }
                        for line in body.split_inclusive(|b| *b == b'\n') {
                            append(output, b"> ", maximum)?;
                            append(output, line, maximum)?;
                        }
                        output.gap(context.gap(), maximum)?;
                    }
                    Tag::List(start) => {
                        block_start(output, context, maximum)?;
                        let end = closing(events, *at, cancel)?;
                        let loose = loose_list(events, *at, end, cancel)?;
                        let alternate = last_list
                            .filter(|(ordered, _)| *ordered == start.is_some())
                            .is_some_and(|(_, alternate)| !alternate);
                        let ordinal = CounterText::new(start.unwrap_or(0));
                        let marker_len = if start.is_some() {
                            ordinal.as_str().len() + 2
                        } else {
                            2
                        };
                        while *at < end {
                            let item_start = &events[*at];
                            if !matches!(item_start.event, Event::Start(Tag::Item)) {
                                return Err(Error::invalid(
                                    "markdown_list",
                                    "unexpected native list child",
                                )
                                .at(item_start.span.start));
                            }
                            *at += 1;
                            let mut item = Output::new(output.memory);
                            events_from(
                                events,
                                at,
                                &mut item,
                                limits,
                                cancel,
                                depth + 1,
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
                            output.gap(if loose && *at < end { 2 } else { 1 }, maximum)?;
                        }
                        *at = end + 1;
                        output.gap(context.gap(), maximum)?;
                        previous_list = Some((start.is_some(), alternate));
                    }
                    Tag::Item => {
                        return Err(Error::invalid(
                            "markdown_list",
                            "list item outside native list",
                        )
                        .at(occurrence.span.start));
                    }
                    Tag::HtmlBlock => {
                        block_start(output, context, maximum)?;
                        events_from(
                            events,
                            at,
                            output,
                            limits,
                            cancel,
                            depth + 1,
                            Context {
                                raw_html: true,
                                ..context
                            },
                        )?;
                        if events
                            .get(*at)
                            .is_some_and(|next| !matches!(next.event, Event::End(_)))
                        {
                            output.gap(context.gap(), maximum)?;
                        }
                    }
                    _ => {
                        return Err(unsupported(
                            "markdown_extension",
                            "non-CommonMark typed event is not admitted",
                            occurrence.span.start,
                        ));
                    }
                }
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
