// SPDX-License-Identifier: Apache-2.0
//! Plain CommonMark with every extension disabled. Frontmatter is a separately
//! selected composition; content never selects the profile.
use crate::source::append as append_bytes;
use crate::source::*;
use pulldown_cmark::{Event, Options, Parser, Tag};
use regen_core::{Cancellation, Error, Result, contracts::*};
use std::ops::Range;
pub(crate) mod framing;
mod output;
mod references;
mod writer;
#[cfg(any(feature = "yaml", feature = "toml"))]
use output::append;
use output::{Memory, Output};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frontmatter {
    None,
    Yaml,
    Toml,
}
#[cfg(any(feature = "yaml", feature = "toml"))]
pub enum Metadata<'a> {
    #[cfg(feature = "yaml")]
    Yaml(crate::yaml::Document<'a>),
    #[cfg(feature = "toml")]
    // Keep every plain/CommonMark document small; allocate the large native
    // TOML root only when that explicitly selected frontmatter is present.
    Toml(Box<crate::toml::Document<'a>>),
}
pub struct Delimiters {
    pub opening: Range<usize>,
    pub metadata: Range<usize>,
    pub closing: Range<usize>,
}
pub struct Occurrence<'a> {
    pub event: Event<'a>,
    pub span: Range<usize>,
}
pub struct Definition {
    pub span: Range<usize>,
}
pub struct Document<'a> {
    source: &'a [u8],
    body_source: &'a str,
    pub body: Range<usize>,
    pub delimiters: Option<Delimiters>,
    #[cfg(any(feature = "yaml", feature = "toml"))]
    pub metadata: Option<Metadata<'a>>,
    pub events: Vec<Occurrence<'a>>,
    pub definitions: Vec<Definition>,
}
impl<'a> Document<'a> {
    pub fn parse(bytes: &'a [u8], mode: Frontmatter, limits: &Limits) -> Result<Self> {
        Self::parse_with_cancel(bytes, mode, limits, &regen_core::NeverCancel)
    }
    pub fn parse_with_cancel(
        bytes: &'a [u8],
        mode: Frontmatter,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        #[cfg(not(feature = "yaml"))]
        if mode == Frontmatter::Yaml {
            return Err(unsupported(
                "yaml_feature",
                "YAML frontmatter is not installed",
                0,
            ));
        }
        #[cfg(not(feature = "toml"))]
        if mode == Frontmatter::Toml {
            return Err(unsupported(
                "toml_feature",
                "TOML frontmatter is not installed",
                0,
            ));
        }
        admit_input(bytes, limits, 384, cancel)?;
        let delimiters = partition(bytes, mode)?;
        let body = delimiters
            .as_ref()
            .map_or(0..bytes.len(), |d| d.closing.end..bytes.len());
        #[cfg(any(feature = "yaml", feature = "toml"))]
        let metadata = if let Some(delimiters) = &delimiters {
            let data = &bytes[delimiters.metadata.clone()];
            let result: Result<Metadata<'a>> = match mode {
                Frontmatter::None => unreachable!(),
                #[cfg(feature = "yaml")]
                Frontmatter::Yaml => crate::yaml::Document::parse_with_cancel(data, limits, cancel)
                    .map(Metadata::Yaml),
                #[cfg(not(feature = "yaml"))]
                Frontmatter::Yaml => Err(unsupported(
                    "yaml_feature",
                    "YAML frontmatter is not installed",
                    delimiters.metadata.start,
                )),
                #[cfg(feature = "toml")]
                Frontmatter::Toml => crate::toml::Document::parse_with_cancel(data, limits, cancel)
                    .map(|document| Metadata::Toml(Box::new(document))),
                #[cfg(not(feature = "toml"))]
                Frontmatter::Toml => Err(unsupported(
                    "toml_feature",
                    "TOML frontmatter is not installed",
                    delimiters.metadata.start,
                )),
            };
            Some(result.map_err(|mut e| {
                e.offset = e.offset.map(|n| n + delimiters.metadata.start as u64);
                e
            })?)
        } else {
            None
        };
        let body_source = std::str::from_utf8(&bytes[body.clone()]).map_err(|error| {
            Error::invalid("utf8", "malformed UTF-8 in CommonMark body")
                .at(body.start + error.valid_up_to())
        })?;
        let parser = Parser::new_ext(body_source, Options::empty());
        let mut budget = Budget::new(limits, cancel, bytes.len() as u64 * 256 + 4096)?;
        let mut definitions = Vec::new();
        for (_, definition) in parser.reference_definitions().iter() {
            budget.unit()?;
            budget.push(
                &mut definitions,
                Definition {
                    span: body.start + definition.span.start..body.start + definition.span.end,
                },
            )?;
        }
        // Upstream map iteration is randomized; source occurrence order is not.
        definitions.sort_unstable_by_key(|definition| (definition.span.start, definition.span.end));
        let mut events = Vec::new();
        let mut depth = 0u64;
        for (event, span) in parser.into_offset_iter() {
            check_cancel(cancel)?;
            match event {
                Event::Start(_) => {
                    depth += 1;
                    if depth > limits.depth {
                        return Err(Error::limit("CommonMark nesting").at(body.start + span.start));
                    }
                }
                Event::End(_) => {
                    depth = depth.checked_sub(1).ok_or_else(|| {
                        Error::invalid("markdown_balance", "unbalanced parser event")
                    })?
                }
                _ => (),
            }
            budget.unit()?;
            budget.push(
                &mut events,
                Occurrence {
                    event,
                    span: body.start + span.start..body.start + span.end,
                },
            )?;
        }
        references::collect(
            body_source,
            body.start,
            &events,
            &mut definitions,
            &mut budget,
        )?;
        Ok(Self {
            source: bytes,
            body_source,
            body,
            delimiters,
            #[cfg(any(feature = "yaml", feature = "toml"))]
            metadata,
            events,
            definitions,
        })
    }
    /// Original bytes, including independently encoded metadata. All spans address this view.
    pub fn source(&self) -> &'a [u8] {
        self.source
    }
    fn lexical<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &self,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        if let Some(delimiters) = &self.delimiters {
            lexical_bytes(&self.source[delimiters.opening.clone()], 0, inventory)?;
            #[cfg(any(feature = "yaml", feature = "toml"))]
            if !delimiters.metadata.is_empty() {
                match self.metadata.as_ref() {
                    #[cfg(feature = "yaml")]
                    Some(Metadata::Yaml(document)) => {
                        document.lexical(delimiters.metadata.start, inventory)?;
                    }
                    #[cfg(feature = "toml")]
                    Some(Metadata::Toml(document)) => {
                        lexical(document.source(), delimiters.metadata.start, inventory)?;
                    }
                    _ => unreachable!("parsed frontmatter has its selected metadata document"),
                }
            }
            lexical_bytes(
                &self.source[delimiters.closing.clone()],
                delimiters.closing.start,
                inventory,
            )?;
        }
        if self.body_source.is_empty() && !self.source.is_empty() {
            Ok(())
        } else {
            lexical(self.body_source, self.body.start, inventory)
        }
    }
    pub fn inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &self,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        inventory.emit(
            Universe::Syntax,
            Some(0..self.source.len()),
            &["commonmark", "document"],
        )?;
        inventory.emit(
            Universe::TypedValues,
            Some(self.body.clone()),
            &["commonmark", "document"],
        )?;
        if let Some(delimiters) = &self.delimiters {
            inventory.emit(
                Universe::Syntax,
                Some(delimiters.opening.clone()),
                &["frontmatter", "opening"],
            )?;
            inventory.emit(
                Universe::Syntax,
                Some(delimiters.closing.clone()),
                &["frontmatter", "closing"],
            )?;
            inventory.emit(
                Universe::Syntax,
                Some(delimiters.metadata.clone()),
                &["frontmatter", "metadata"],
            )?;
            #[cfg(any(feature = "yaml", feature = "toml"))]
            match self.metadata.as_ref() {
                #[cfg(feature = "yaml")]
                Some(Metadata::Yaml(document)) => {
                    document.inventory(delimiters.metadata.start, inventory)?
                }
                #[cfg(feature = "toml")]
                Some(Metadata::Toml(document)) => {
                    document.inventory(delimiters.metadata.start, inventory)?
                }
                _ => (),
            }
        }
        for definition in &self.definitions {
            inventory.emit(
                Universe::Syntax,
                Some(definition.span.clone()),
                &["commonmark", "reference-definition"],
            )?;
        }
        for occurrence in &self.events {
            let role = event_role(&occurrence.event);
            inventory.emit(
                Universe::Syntax,
                Some(occurrence.span.clone()),
                &["commonmark", role],
            )?;
            if !matches!(occurrence.event, Event::End(_)) {
                inventory.emit(
                    Universe::TypedValues,
                    Some(occurrence.span.clone()),
                    &["commonmark", role],
                )?;
            }
        }
        Ok(())
    }
    /// Pinned CommonMark HTML rendering, intentionally not sanitization. Raw HTML
    /// and unsafe links retain upstream CommonMark behavior and must be governed
    /// by an explicitly selected downstream policy.
    pub fn render_html(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        self.render_observed(limits, cancel, |_, _| {})
    }
    /// Observe the byte range written while the renderer consumed each event. An
    /// empty range means the event wrote nothing (e.g. emphasis inside image alt
    /// text). These are writer intervals, not inferred HTML subtree extents.
    ///
    /// # Errors
    /// Rendering refuses cancellation and writes beyond the selected limits.
    pub fn render_observed(
        &self,
        limits: &Limits,
        cancel: &dyn Cancellation,
        mut observe: impl FnMut(&Occurrence<'_>, Range<usize>),
    ) -> Result<Vec<u8>> {
        struct Writer<'a>(
            &'a mut Vec<u8>,
            u64,
            &'a dyn Cancellation,
            &'a std::cell::Cell<bool>,
            &'a std::cell::Cell<usize>,
        );
        impl std::io::Write for Writer<'_> {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                check_cancel(self.2).map_err(std::io::Error::other)?;
                append_bytes(self.0, bytes, self.1).map_err(std::io::Error::other)?;
                self.4.set(self.0.len());
                if let Some(last) = bytes.last() {
                    self.3.set(*last == b'\n');
                }
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut output = Vec::new();
        let line_end = std::cell::Cell::new(true);
        let written = std::cell::Cell::new(0);
        let remaining = limits
            .memory_bytes
            .saturating_sub(self.source.len() as u64 * 256 + 4096);
        // The pinned renderer treats HtmlBlock as a no-op. Supply the missing
        // block boundary from actual emitted-byte state (not a fixture ID or
        // raw-source rewrite), including a raw block beginning a tight item.
        let mut events = self.events.iter();
        let mut pending = None;
        let mut previous: Option<(&Occurrence<'_>, usize)> = None;
        let rendered = std::iter::from_fn(|| {
            if let Some(event) = pending.take() {
                return Some(event);
            }
            if let Some((occurrence, start)) = previous.take() {
                observe(occurrence, start..written.get());
            }
            let occurrence = events.next()?;
            previous = Some((occurrence, written.get()));
            let event = occurrence.event.clone();
            if matches!(event, Event::Start(Tag::HtmlBlock)) && !line_end.get() {
                pending = Some(event);
                Some(Event::SoftBreak)
            } else {
                Some(event)
            }
        });
        pulldown_cmark::html::write_html_io(
            Writer(
                &mut output,
                limits.output_bytes.min(remaining),
                cancel,
                &line_end,
                &written,
            ),
            rendered,
        )
        .map_err(|e| {
            if cancel.is_cancelled() {
                Error::new(
                    Disposition::Cancelled,
                    "cancelled",
                    "CommonMark rendering cancelled",
                )
            } else {
                Error::limit(e.to_string())
            }
        })?;
        Ok(output)
    }
    /// Canonical CommonMark writer over parsed typed events, not source echo.
    /// References become inline links; unused definitions/trivia are declared
    /// lexical losses. Fences, code, list ordinals, HTML and Unicode remain data.
    pub fn serialize(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let memory = Memory::new(
            limits
                .memory_bytes
                .saturating_sub(self.source.len() as u64 * 256 + 4096),
        );
        let mut output = Output::new(&memory);
        #[cfg(any(feature = "yaml", feature = "toml"))]
        if let Some(metadata) = &self.metadata {
            let mut metadata_limits = *limits;
            metadata_limits.memory_bytes = memory.remaining();
            metadata_limits.output_bytes = metadata_limits.output_bytes.min(memory.remaining() / 2);
            let (delimiter, data): (&[u8], Vec<u8>) = match metadata {
                #[cfg(feature = "yaml")]
                Metadata::Yaml(document) => (
                    b"---".as_slice(),
                    document.serialize(&metadata_limits, cancel)?,
                ),
                #[cfg(feature = "toml")]
                Metadata::Toml(document) => (
                    b"+++".as_slice(),
                    document.serialize(&metadata_limits, cancel)?,
                ),
            };
            let data = Output::from_vec(data, &memory)?;
            append(&mut output, delimiter, limits.output_bytes)?;
            append(&mut output, b"\n", limits.output_bytes)?;
            append(&mut output, &data, limits.output_bytes)?;
            if !data.ends_with(b"\n") {
                append(&mut output, b"\n", limits.output_bytes)?;
            }
            append(&mut output, delimiter, limits.output_bytes)?;
            append(&mut output, b"\n", limits.output_bytes)?;
        }
        writer::write(&self.events, &mut output, limits, cancel)?;
        Ok(output.into_bytes())
    }
}
/// Write balanced `CommonMark` events with the same delimiter and escaping
/// rules as the native serializer. Event spans locate malformed containers.
///
/// # Errors
/// Unbalanced, unsupported or unrepresentable events, insufficient capacity
/// and cancellation return errors rather than partial output.
#[cfg(feature = "html-convert")]
pub fn write_events(
    events: &[Occurrence<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let mut open = Vec::new();
    let mut budget = Budget::new(limits, cancel, 0)?;
    for occurrence in events {
        budget.unit()?;
        match &occurrence.event {
            Event::Start(tag) => {
                if open.len() as u64 >= limits.depth {
                    return Err(Error::limit("CommonMark nesting").at(occurrence.span.start));
                }
                budget.push(&mut open, tag.to_end())?;
            }
            Event::End(end) if open.pop() != Some(*end) => {
                return Err(
                    Error::invalid("markdown_balance", "mismatched closing event")
                        .at(occurrence.span.start),
                );
            }
            _ => (),
        }
    }
    if !open.is_empty() {
        return Err(Error::invalid(
            "markdown_balance",
            "unclosed CommonMark container",
        ));
    }
    let memory = Memory::new(limits.memory_bytes);
    let mut output = Output::new(&memory);
    writer::write(events, &mut output, limits, cancel)?;
    output.trim_gap(1);
    Ok(output.into_bytes())
}
#[cfg(all(test, feature = "html-convert"))]
#[test]
fn writing_mismatched_container_events_refuses_at_the_closing_event() {
    let events = [
        Occurrence {
            event: Event::Start(Tag::Paragraph),
            span: 1..2,
        },
        Occurrence {
            event: Event::End(pulldown_cmark::TagEnd::Emphasis),
            span: 3..4,
        },
    ];
    let result = write_events(&events, &Limits::bounded(), &regen_core::NeverCancel);
    assert!(
        matches!(result, Err(error) if error.code == "markdown_balance" && error.offset == Some(3))
    );
}
pub(crate) fn source_inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
    bytes: &[u8],
    mode: Frontmatter,
    inventory: &mut Inventory<'_, F>,
) -> Result<()> {
    match Document::parse_with_cancel(
        bytes,
        mode,
        inventory.budget.limits,
        inventory.budget.cancel,
    ) {
        Ok(document) => {
            document.lexical(inventory)?;
            document.inventory(inventory)
        }
        Err(error) => {
            if error.disposition == Disposition::InvalidInput {
                if let Ok(Some(delimiters)) = partition(bytes, mode) {
                    lexical_bytes(&bytes[delimiters.opening.clone()], 0, inventory)?;
                    let metadata = &bytes[delimiters.metadata.clone()];
                    match mode {
                        #[cfg(feature = "yaml")]
                        Frontmatter::Yaml => {
                            crate::yaml::lexical_source(
                                metadata,
                                delimiters.metadata.start,
                                inventory,
                            )?;
                        }
                        _ => lexical_bytes(metadata, delimiters.metadata.start, inventory)?,
                    }
                    lexical_bytes(
                        &bytes[delimiters.closing.clone()],
                        delimiters.closing.start,
                        inventory,
                    )?;
                    lexical_bytes(
                        &bytes[delimiters.closing.end..],
                        delimiters.closing.end,
                        inventory,
                    )?;
                } else {
                    lexical_bytes(bytes, 0, inventory)?;
                }
            }
            Err(error)
        }
    }
}

/// Partition exact raw delimiter lines before decoding either child region.
pub fn partition(source: &[u8], mode: Frontmatter) -> Result<Option<Delimiters>> {
    let Some(mut scanner) = framing::Scanner::new(mode) else {
        return Ok(None);
    };
    scanner.feed(source);
    scanner.finish()
}
pub(crate) fn event_role(event: &Event<'_>) -> &'static str {
    match event {
        Event::Start(tag) => match tag {
            Tag::Paragraph => "paragraph",
            Tag::Heading { .. } => "heading",
            Tag::BlockQuote(_) => "block-quote",
            Tag::CodeBlock(_) => "code-block",
            Tag::HtmlBlock => "html-block",
            Tag::List(_) => "list",
            Tag::Item => "list-item",
            Tag::Emphasis => "emphasis",
            Tag::Strong => "strong",
            Tag::Link { .. } => "link-use",
            Tag::Image { .. } => "image",
            _ => "extension-tag",
        },
        Event::End(_) => "end",
        Event::Text(_) => "text",
        Event::Code(_) => "code-span",
        Event::Html(_) => "html",
        Event::InlineHtml(_) => "inline-html",
        Event::SoftBreak => "soft-break",
        Event::HardBreak => "hard-break",
        Event::Rule => "thematic-break",
        _ => "extension-event",
    }
}

pub fn compare(
    left: &[u8],
    right: &[u8],
    mode: Frontmatter,
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    crate::json_support::validate_policy(policy)?;
    let mut sublimits = *limits;
    sublimits.memory_bytes /= 2;
    let a = Document::parse_with_cancel(left, mode, &sublimits, cancel)?;
    let b = Document::parse_with_cancel(right, mode, &sublimits, cancel)?;
    if policy.trivia == EquivalencePolicyTrivia::Significant && left != right {
        return Ok(false);
    }
    #[cfg(any(feature = "yaml", feature = "toml"))]
    match (&a.metadata, &b.metadata) {
        (None, None) => (),
        #[cfg(feature = "yaml")]
        (Some(Metadata::Yaml(a)), Some(Metadata::Yaml(b))) => {
            if !crate::yaml::compare(
                a.source().as_bytes(),
                b.source().as_bytes(),
                policy,
                &sublimits,
                cancel,
            )? {
                return Ok(false);
            }
        }
        #[cfg(feature = "toml")]
        (Some(Metadata::Toml(a)), Some(Metadata::Toml(b))) => {
            if !crate::toml::compare(
                a.source().as_bytes(),
                b.source().as_bytes(),
                policy,
                &sublimits,
                cancel,
            )? {
                return Ok(false);
            }
        }
        _ => return Ok(false),
    }
    // Event shape is semantic rather than source spelling: fenced/indented code,
    // reference/inline/autolink links and soft-break segmentation normalize by
    // the pinned CommonMark HTML relation. This is structural, not browser or
    // sanitization equivalence. Independent spec expected-HTML remains required.
    Ok(a.render_html(&sublimits, cancel)? == b.render_html(&sublimits, cancel)?)
}
