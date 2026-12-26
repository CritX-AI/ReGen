// SPDX-License-Identifier: Apache-2.0
//! CommonMark with standalone, rectangular GFM pipe tables. Frontmatter is a separately
//! selected composition; content never selects the profile.
use crate::source::*;
use pulldown_cmark::{Event, Options, Parser, Tag};
use regen_core::{Cancellation, Error, Result, contracts::*};
use std::cell::Cell;
use std::ops::Range;
pub(crate) mod framing;
mod output;
mod references;
mod writer;
use output::{Memory, Output, append};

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
#[cfg(any(feature = "yaml", feature = "toml"))]
impl std::fmt::Debug for Metadata<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            #[cfg(feature = "yaml")]
            Self::Yaml(_) => "Yaml(..)",
            #[cfg(feature = "toml")]
            Self::Toml(_) => "Toml(..)",
        })
    }
}
#[derive(Debug)]
pub struct Delimiters {
    pub opening: Range<usize>,
    pub metadata: Range<usize>,
    pub closing: Range<usize>,
}
pub struct Occurrence<'a> {
    pub event: Event<'a>,
    pub span: Range<usize>,
}
impl std::fmt::Debug for Occurrence<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Occurrence")
            .field("span", &self.span)
            .finish_non_exhaustive()
    }
}
#[derive(Debug)]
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
    /// The bytes the parse charged and the document holds: its input, events and definitions. A writer
    /// charges what it builds against what remains of the memory budget.
    held: u64,
}
impl std::fmt::Debug for Document<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("body", &self.body)
            .field("events", &self.events.len())
            .field("definitions", &self.definitions.len())
            .field("held", &self.held)
            .finish_non_exhaustive()
    }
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
        Self::read(bytes, mode, limits, cancel, true)
    }
    /// Read the document as [`Document::parse_with_cancel`] does, keeping its events where `keep` is set.
    /// Without them it accepts and refuses the same documents for the same reasons (frontmatter, metadata,
    /// UTF-8, nesting), holding only what the parser itself builds: what a check of the format needs.
    fn read(
        bytes: &'a [u8],
        mode: Frontmatter,
        limits: &Limits,
        cancel: &dyn Cancellation,
        keep: bool,
    ) -> Result<Self> {
        let mut document = Self::header(bytes, mode, limits, cancel)?;
        let mut budget = Budget::new(limits, cancel, document.held)?;
        let tree = parser_tree_bytes(document.body_source);
        budget.charge_named(tree, "CommonMark parser tree")?;
        (document.definitions, document.events) = read_events(
            document.body_source,
            document.body.start,
            keep,
            &mut budget,
            cancel,
        )?;
        budget.release(tree);
        if keep {
            references::collect(
                document.body_source,
                document.body.start,
                &document.events,
                &mut document.definitions,
                &mut budget,
            )?;
        }
        document.held = budget.charged();
        Ok(document)
    }
    fn header(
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
        // The input is held, and nothing is reserved for it beyond its own length: each structure below is
        // charged where it is built.
        let budget = Budget::new(limits, cancel, bytes.len() as u64)?;
        if let Some(ceiling) = Holding::Tree.ceilings(RunPath::Plain, limits).input {
            ceiling.admit(bytes.len() as u64, "CommonMark input bytes")?;
        }
        let delimiters = partition(bytes, mode)?;
        let body = delimiters
            .as_ref()
            .map_or(0..bytes.len(), |d| d.closing.end..bytes.len());
        #[cfg(any(feature = "yaml", feature = "toml"))]
        let metadata = delimiters
            .as_ref()
            .map(|delimiters| read_metadata(bytes, delimiters, mode, limits, cancel))
            .transpose()?;
        let body_source = std::str::from_utf8(bytes.get(body.clone()).unwrap_or_default())
            .map_err(|error| {
                Error::invalid("utf8", "malformed UTF-8 in CommonMark body")
                    .at(body.start + error.valid_up_to())
            })?;
        check_table(body_source, cancel)?;
        Ok(Self {
            source: bytes,
            body_source,
            body,
            delimiters,
            #[cfg(any(feature = "yaml", feature = "toml"))]
            metadata,
            events: Vec::new(),
            definitions: Vec::new(),
            held: budget.charged(),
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
        let written = Cell::new(0);
        let mut events = self.events.iter();
        let mut previous = None;
        let observed = std::iter::from_fn(|| {
            if let Some((occurrence, start)) = previous.take() {
                observe(occurrence, start..written.get());
            }
            let occurrence = events.next()?;
            previous = Some((occurrence, written.get()));
            Some(Ok(occurrence.event.clone()))
        });
        render(observed, &written, limits, cancel, self.held)
    }
    /// Canonical CommonMark writer over parsed typed events, not source echo.
    /// References become inline links; unused definitions/trivia are declared
    /// lexical losses. Fences, code, list ordinals, HTML and Unicode remain data.
    pub fn serialize(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let mut budget = Budget::new(limits, cancel, self.held)?;
        let hints = writer::hints(self.events.iter(), &mut budget)?;
        let memory = Memory::new(limits.memory_bytes, budget.charged());
        let mut output = Output::new(&memory);
        self.write_header(&mut output, limits, cancel)?;
        writer::write(self.events.iter(), &hints, &mut output, limits, cancel)?;
        Ok(output.into_bytes())
    }
    fn write_header(
        &self,
        output: &mut Output<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        #[cfg(not(any(feature = "yaml", feature = "toml")))]
        let _ = (output, limits, cancel);
        #[cfg(any(feature = "yaml", feature = "toml"))]
        if let Some(metadata) = &self.metadata {
            let memory = output.memory;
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
            let data = Output::from_vec(data, memory)?;
            append(output, delimiter, limits.output_bytes)?;
            append(output, b"\n", limits.output_bytes)?;
            append(output, &data, limits.output_bytes)?;
            if !data.ends_with(b"\n") {
                append(output, b"\n", limits.output_bytes)?;
            }
            append(output, delimiter, limits.output_bytes)?;
            append(output, b"\n", limits.output_bytes)?;
        }
        Ok(())
    }
}
// Enable the extension only for an explicitly delimited table. Pulldown
// otherwise pads short rows and silently discards surplus cells.
fn separator(text: &str) -> Option<&str> {
    let mut lines = text.trim().lines();
    lines.next()?.strip_prefix('|')?;
    let rule = lines.next()?.trim().strip_prefix('|')?.strip_suffix('|')?;
    // A blank line ends a standalone table. Keep the existing CommonMark
    // interpretation for mixed prose, including fenced examples of tables.
    if lines.any(|line| line.trim().is_empty()) {
        return None;
    }
    rule.split('|')
        .all(|cell| {
            let cell = cell.trim();
            cell.len() >= 3 && cell.bytes().all(|b| b == b'-')
        })
        .then_some(rule)
}

fn check_table(text: &str, cancel: &dyn Cancellation) -> Result<()> {
    let Some(rule) = separator(text) else {
        return Ok(());
    };
    let width = rule.split('|').count();
    let mut offset = text.len() - text.trim_start().len();
    for line in text.trim().split_inclusive('\n') {
        check_cancel(cancel)?;
        let mut escape = false;
        let mut pipes = 0;
        for b in line.trim().bytes() {
            if b == b'|' && !escape {
                pipes += 1;
            }
            escape = !escape && b == b'\\';
        }
        if pipes != width + 1
            || !line.trim().starts_with('|')
            || !line.trim().ends_with('|')
            || width > 4096
        {
            return Err(unsupported(
                "markdown_table_width",
                "use one rectangular pipe table with at most 4096 columns",
                offset,
            ));
        }
        offset += line.len();
    }
    Ok(())
}

fn parser(text: &str) -> Parser<'_> {
    #[cfg(any(test, debug_assertions))]
    PARSER_CONSTRUCTIONS.set(PARSER_CONSTRUCTIONS.get() + 1);
    Parser::new_ext(
        text,
        if separator(text).is_some() {
            Options::ENABLE_TABLES
        } else {
            Options::empty()
        },
    )
}

fn check_scalar(event: &Event<'_>, budget: &Budget<'_>) -> Result<()> {
    let len = match event {
        Event::Text(text)
        | Event::Code(text)
        | Event::Html(text)
        | Event::InlineHtml(text)
        | Event::Start(Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Fenced(text))) => text.len(),
        Event::Start(
            Tag::Link {
                dest_url,
                title,
                id,
                ..
            }
            | Tag::Image {
                dest_url,
                title,
                id,
                ..
            },
        ) => dest_url.len().max(title.len()).max(id.len()),
        _ => return Ok(()),
    };
    budget.scalar(len, "CommonMark scalar")
}

pub(crate) fn serialize(
    bytes: &[u8],
    mode: Frontmatter,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let document = Document::header(bytes, mode, limits, cancel)?;
    let mut budget = Budget::new(limits, cancel, document.held)?;
    let text = document.body_source;
    let start = document.body.start;
    let tree = parser_tree_bytes(text);
    budget.charge_named(tree, "CommonMark parser tree")?;
    // The parser resolves references itself. Only inspection needs to recover
    // unused and duplicate definitions. Replay the same immutable input after
    // collecting layout decisions; the two parser trees never overlap.
    let events = || {
        parser(text)
            .into_offset_iter()
            .map(|(event, span)| Occurrence {
                event,
                span: start + span.start..start + span.end,
            })
    };
    let hints = writer::hints(events(), &mut budget)?;
    let memory = Memory::new(limits.memory_bytes, budget.charged());
    let mut output = Output::new(&memory);
    document.write_header(&mut output, limits, cancel)?;
    writer::write(events(), &hints, &mut output, limits, cancel)?;
    Ok(output.into_bytes())
}

pub(crate) fn render_html(
    bytes: &[u8],
    mode: Frontmatter,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    render_html_in(bytes, mode, bytes.len() as u64, limits, cancel)
}

/// Render with the caller's live allocations, including the input, in `held`.
///
/// # Errors
/// Invalid input, cancellation or exhausted parser and output budgets.
pub fn render_html_in(
    bytes: &[u8],
    mode: Frontmatter,
    held: u64,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let document = Document::header(bytes, mode, limits, cancel)?;
    let start = document.body.start;
    let text = document.body_source;
    let mut budget = Budget::new(limits, cancel, held.max(document.held))?;
    budget.charge_named(parser_tree_bytes(text), "CommonMark parser tree")?;
    let held = budget.charged();
    let mut depth = 0;
    let events = parser(text).into_offset_iter().map(|(event, span)| {
        if limits.unit_ceiling().is_some() {
            budget.unit()?;
        } else {
            budget.cancelled()?;
        }
        match event {
            Event::Start(_) => {
                depth += 1;
                budget
                    .depth(depth, "CommonMark nesting")
                    .map_err(|e| e.at(start + span.start))?;
            }
            Event::End(_) => depth -= 1,
            _ => (),
        }
        check_scalar(&event, &budget).map_err(|e| e.at(start + span.start))?;
        Ok(event)
    });
    render(events, &Cell::new(0), limits, cancel, held)
}

fn render<'a>(
    mut events: impl Iterator<Item = Result<Event<'a>>>,
    written: &Cell<usize>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    held: u64,
) -> Result<Vec<u8>> {
    struct Writer<'a, 'b> {
        output: &'a mut Output<'b>,
        written: &'a Cell<usize>,
        line_end: &'a Cell<bool>,
        maximum: u64,
        cancel: &'a dyn Cancellation,
    }
    impl std::io::Write for Writer<'_, '_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            check_cancel(self.cancel).map_err(std::io::Error::other)?;
            append(self.output, bytes, self.maximum).map_err(std::io::Error::other)?;
            self.written.set(self.output.len());
            if let Some(last) = bytes.last() {
                self.line_end.set(*last == b'\n');
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let memory = Memory::new(limits.memory_bytes, held);
    let mut output = Output::new(&memory);
    let line_end = Cell::new(true);
    let mut failure = None;
    let mut pending = None;
    // The pinned renderer treats HtmlBlock as a no-op, even in a tight item.
    let rendered = std::iter::from_fn(|| {
        if let Some(event) = pending.take() {
            return Some(event);
        }
        if failure.is_some() {
            return None;
        }
        let event = match events.next()? {
            Ok(event) => event,
            Err(error) => {
                failure = Some(error);
                return None;
            }
        };
        if matches!(event, Event::Start(Tag::HtmlBlock)) && !line_end.get() {
            pending = Some(event);
            Some(Event::SoftBreak)
        } else {
            Some(event)
        }
    });
    pulldown_cmark::html::write_html_io(
        Writer {
            output: &mut output,
            written,
            line_end: &line_end,
            maximum: limits.output_bytes,
            cancel,
        },
        rendered,
    )
    .map_err(|e| {
        e.downcast::<Error>()
            .unwrap_or_else(|io| Error::limit(io.to_string()))
    })?;
    if let Some(error) = failure {
        return Err(error);
    }
    Ok(output.into_bytes())
}

/// Write balanced `CommonMark` events with the same delimiter and escaping
/// rules as the native serializer. Event spans locate malformed containers.
///
/// # Errors
/// Unbalanced, unsupported or unrepresentable events, insufficient capacity
/// and cancellation return errors rather than partial output.
pub fn write_events(
    events: &[Occurrence<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    write_events_in(events, limits, cancel, 0)
}

/// Write events while `held` bytes of the caller's document remain live.
///
/// # Errors
/// As for [`write_events`].
pub fn write_events_in(
    events: &[Occurrence<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
    held: u64,
) -> Result<Vec<u8>> {
    let mut budget = Budget::new(limits, cancel, held)?;
    let hints = writer::hints(events.iter(), &mut budget)?;
    let memory = Memory::new(limits.memory_bytes, budget.charged());
    let mut output = Output::new(&memory);
    writer::write(events.iter(), &hints, &mut output, limits, cancel)?;
    output.trim_gap(1);
    Ok(output.into_bytes())
}

pub(crate) fn write_commonmark_events(
    events: &[Occurrence<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
    held: u64,
) -> Result<Vec<u8>> {
    let mut budget = Budget::new(limits, cancel, held)?;
    let hints = writer::hints(events.iter(), &mut budget)?;
    let memory = Memory::new(limits.memory_bytes, budget.charged());
    let mut output = Output::new(&memory);
    writer::write(events.iter(), &hints, &mut output, limits, cancel)?;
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

/// The metadata between the frontmatter delimiters, read by the selected profile's reader.
#[cfg(any(feature = "yaml", feature = "toml"))]
fn read_metadata<'a>(
    bytes: &'a [u8],
    delimiters: &Delimiters,
    mode: Frontmatter,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Metadata<'a>> {
    let data = bytes.get(delimiters.metadata.clone()).unwrap_or_default();
    let result: Result<Metadata<'a>> = match mode {
        Frontmatter::None => unreachable!(),
        #[cfg(feature = "yaml")]
        Frontmatter::Yaml => {
            crate::yaml::Document::parse_with_cancel(data, limits, cancel).map(Metadata::Yaml)
        }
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
    result.map_err(|mut e| {
        e.offset = e.offset.map(|n| n + delimiters.metadata.start as u64);
        e
    })
}
#[cfg(any(test, debug_assertions))]
thread_local! {
    static PARSER_CONSTRUCTIONS: Cell<usize> = const { Cell::new(0) };
}

/// Test support: parsers constructed on this thread.
#[cfg(any(test, debug_assertions))]
#[doc(hidden)]
#[must_use]
pub fn parser_constructions() -> usize {
    PARSER_CONSTRUCTIONS.get()
}

#[cfg(test)]
#[test]
fn rendered_bytes_must_fit_beside_the_live_source_tree() -> Result<()> {
    let limits = Limits::bounded().without_unit_ceiling();
    let source = "calibration";
    let render = |held| {
        render_html_in(
            source.as_bytes(),
            Frontmatter::None,
            held,
            &limits,
            &regen_core::NeverCancel,
        )
    };
    let available = limits.memory_bytes - parser_tree_bytes(source) as u64;
    assert_eq!(render(available - 64)?, b"<p>calibration</p>\n");
    let result = render(available - 12);
    assert!(
        matches!((&result, result.as_ref().err().and_then(Refusal::of)), (Err(e), Some(r))
        if e.code == "limit_exceeded" && e.message == r.what
            && r.limit == "memory_bytes" && r.allowed == limits.memory_bytes
            && r.observed > r.allowed)
    );
    Ok(())
}

#[cfg(test)]
#[test]
fn reference_storage_is_admitted_before_constructing_the_parser() -> Result<()> {
    let text = "[manual]: /help?lang=en&amp;section=start \"Operator's guide\"\n".repeat(40);
    let limits = Limits {
        memory_bytes: 60 * 1024,
        ..Limits::bounded()
    };
    PARSER_CONSTRUCTIONS.set(0);
    let refused = check(
        text.as_bytes(),
        Frontmatter::None,
        &limits,
        &regen_core::NeverCancel,
    );
    assert_eq!(parser_constructions(), 0);
    assert_eq!(
        refused.as_ref().err().map(|e| e.message.as_str()),
        Some("CommonMark parser tree")
    );
    check(
        text.as_bytes(),
        Frontmatter::None,
        &Limits::bounded(),
        &regen_core::NeverCancel,
    )?;
    assert_eq!(parser_constructions(), 1);
    Ok(())
}

/// Read the body's events, refusing nesting beyond the limit; where `keep` is set, keep the events and the
/// reference definitions, each charged as it is kept.
fn read_events<'a>(
    body_source: &'a str,
    start: usize,
    keep: bool,
    budget: &mut Budget<'_>,
    cancel: &dyn Cancellation,
) -> Result<(Vec<Definition>, Vec<Occurrence<'a>>)> {
    let parser = parser(body_source);
    let mut definitions = Vec::new();
    if keep {
        for (_, definition) in parser.reference_definitions().iter() {
            budget.unit()?;
            keep_value(
                budget,
                &mut definitions,
                Definition {
                    span: start + definition.span.start..start + definition.span.end,
                },
            )?;
        }
    }
    // Upstream map iteration is randomized; source occurrence order is not.
    definitions.sort_unstable_by_key(|definition| (definition.span.start, definition.span.end));
    let mut events = Vec::new();
    let mut depth = 0u64;
    for (event, span) in parser.into_offset_iter() {
        check_scalar(&event, budget).map_err(|error| error.at(start + span.start))?;
        match event {
            Event::Start(_) => {
                depth += 1;
                budget
                    .depth(depth, "CommonMark nesting")
                    .map_err(|error| error.at(start + span.start))?;
            }
            Event::End(_) => {
                check_cancel(cancel)?;
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| Error::invalid("markdown_balance", "unbalanced parser event"))?;
            }
            _ => check_cancel(cancel)?,
        }
        budget.unit()?;
        if keep {
            budget.charge_named(owned_bytes(&event), "CommonMark event text")?;
            keep_value(
                budget,
                &mut events,
                Occurrence {
                    event,
                    span: start + span.start..start + span.end,
                },
            )?;
        }
    }
    Ok((definitions, events))
}
/// Check that `bytes` is a document of the profile `mode` selects, as [`Document::parse_with_cancel`] reads it,
/// without keeping its events: the same documents are accepted and refused, for the same reasons.
///
/// # Errors
/// As [`Document::parse_with_cancel`].
pub(crate) fn check(
    bytes: &[u8],
    mode: Frontmatter,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    Document::read(bytes, mode, limits, cancel, false).map(drop)
}

/// A bound on the bytes of the tree the parser builds for `text` before its first event, charged before it
/// is built. A node opens only at a byte the parser treats as markup, so the bound counts those bytes, each
/// at the most the tree was measured to hold for it (its node, the text node it ends and the unused slots
/// of the tree's growing vector; worst measured shapes in parentheses): an inline delimiter or list
/// marker (`*`, `_`, `&`, `\`, `[`, `]`, `<`, `!`, backtick, `-`, `+`, and `.` or `)` after a digit) 128
/// bytes (107 for nested list markers, 92 for alternating emphasis), a line end 112 (92 for one-letter
/// lines), and another block marker (`>`, `#`, `=`, `~`) 72 (54 for nested quotes).
fn parser_tree_bytes(text: &str) -> usize {
    type Text<'a> = pulldown_cmark::CowStr<'a>;
    // pulldown-cmark's first pass reserves max(128, len/32) nodes and
    // Allocations::new reserves 128 links, even when no event will use them.
    // Each node has two indices, two offsets and a tagged item body (at
    // most a u64, two flags and a discriminant, rounded up for alignment).
    let node = 4 * size_of::<usize>() + 2 * size_of::<u64>();
    let mut bytes = (text.len() / 32)
        .max(128)
        .saturating_mul(node)
        .saturating_add(128 * size_of::<(pulldown_cmark::LinkType, Text<'_>, Text<'_>, Text<'_>)>())
        .saturating_add(1024);
    let mut digit = false;
    // Reference definitions, fence info, code spans and inline HTML can own
    // strings. Bound their content through the end of the paragraph.
    let mut owns_text = false;
    let mut after_lf = false;
    for byte in text.bytes() {
        if byte == b'\n' && after_lf {
            owns_text = false;
        }
        after_lf = byte == b'\n';
        owns_text |= matches!(byte, b'[' | b'`' | b'~' | b'<');
        if byte == b'[' {
            // Hash table bucket (key, definition, control byte), including
            // vacant buckets and the old table during a doubling.
            let bucket =
                size_of::<(Text<'_>, Text<'_>, Option<Text<'_>>, Range<usize>, usize)>() + 1;
            bytes = bytes.saturating_add(4 * bucket);
        }
        if owns_text {
            // Each decoded byte comes from this run. Allow both input and
            // output strings at doubled capacity plus their replacements.
            bytes = bytes.saturating_add(6);
        }
        bytes = bytes.saturating_add(match byte {
            b'*' | b'_' | b'&' | b'\\' | b'[' | b']' | b'<' | b'!' | b'`' | b'-' | b'+' => 128,
            b'.' | b')' if digit => 128,
            b'\n' | b'\r' => 112,
            b'>' | b'#' | b'=' | b'~' => 72,
            _ => 0,
        });
        digit = byte.is_ascii_digit();
    }
    bytes
}

#[cfg(test)]
#[test]
fn inline_html_content_counts_toward_parser_storage() {
    assert!(
        parser_tree_bytes("see <span title='guide'>") > parser_tree_bytes("see <span title=''>")
    );
}

/// Bytes an event owns beyond its own slot: text the parser decoded into a string of its own.
fn owned_bytes(event: &Event<'_>) -> usize {
    use pulldown_cmark::CowStr;
    let owned = |text: &CowStr<'_>| match text {
        CowStr::Boxed(text) => text.len(),
        _ => 0,
    };
    match event {
        Event::Text(text)
        | Event::Code(text)
        | Event::Html(text)
        | Event::InlineHtml(text)
        | Event::InlineMath(text)
        | Event::DisplayMath(text)
        | Event::FootnoteReference(text) => owned(text),
        Event::Start(
            Tag::Link {
                dest_url,
                title,
                id,
                ..
            }
            | Tag::Image {
                dest_url,
                title,
                id,
                ..
            },
        ) => owned(dest_url) + owned(title) + owned(id),
        Event::Start(Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Fenced(info))) => owned(info),
        _ => 0,
    }
}
/// Keep `value` in `values`, charging a larger buffer before it is allocated and releasing the one it
/// replaces, so that the charge follows the storage the vector holds (both while it moves).
fn keep_value<T>(budget: &mut Budget<'_>, values: &mut Vec<T>, value: T) -> Result<()> {
    if values.len() == values.capacity() {
        let size = size_of::<T>();
        let old = values.capacity();
        // Grown by half, so that the unused slots stay at most a third of the vector.
        let new = old.saturating_add(old / 2).max(16);
        budget.charge_named(
            new.checked_mul(size)
                .ok_or_else(|| Error::limit("CommonMark event storage"))?,
            "CommonMark event storage",
        )?;
        values
            .try_reserve_exact(new - values.len())
            .map_err(|error| Error::limit(format!("CommonMark event storage: {error}")))?;
        budget.release(old * size);
    }
    values.push(value);
    Ok(())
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
            Tag::Table(_) => "table",
            Tag::TableHead | Tag::TableRow | Tag::TableCell => "table-part",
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
