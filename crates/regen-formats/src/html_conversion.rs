// SPDX-License-Identifier: Apache-2.0
//! The native HTML reader is supplied by the embedding (`regen-render`); no parser registry or reverse dependency.
#[cfg(feature = "csv")]
mod csv_table;
pub(crate) mod tables;
use crate::{
    Profile,
    semantic::{Binder, Native, Step},
    source::{Budget, Inventory},
};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{EquivalencePolicy, Limits, UnitRef, Universe},
};
use std::ops::Range;

/// A native occurrence in the selected fragment, not a substring search. For a
/// generated tag the source event is paired only at its actual writer interval.
#[derive(Debug)]
pub struct Mark {
    pub kind: &'static str,
    pub address: String,
    pub span: Option<Range<usize>>,
    pub value: String,
}
#[derive(Debug, Default)]
pub struct Marks {
    pub values: Vec<Mark>,
    pub syntax: Vec<(&'static str, Range<usize>)>,
}
impl Marks {
    pub(crate) fn inventory<'a, B: Binder<'a>, F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &'a self,
        profile: Profile,
        parent: usize,
        bindings: &mut B,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        let prefix = if profile == Profile::Html {
            "html"
        } else {
            "commonmark"
        };
        for (kind, span) in &self.syntax {
            inventory.emit(Universe::Syntax, Some(span.clone()), &[prefix, kind])?;
        }
        let mut root = parent;
        inventory.emit_bound(
            Universe::TypedValues,
            None,
            &[prefix, "occurrences"],
            |unit| {
                root = bindings.bind(unit, Native::Mark(None), Some(parent), Step::ValueRoot)?;
                Ok(())
            },
        )?;
        for mark in &self.values {
            inventory.emit_bound(
                Universe::TypedValues,
                mark.span.clone(),
                &[prefix, mark.kind],
                |unit| {
                    bindings
                        .bind(
                            unit,
                            Native::Mark(Some(&mark.value)),
                            Some(root),
                            Step::Value(&mark.address),
                        )
                        .map(|_| ())
                },
            )?;
        }
        Ok(())
    }
}

/// Plain fragment validation uses parser limits, not authored plan limits.
pub trait PlainValidation {
    /// Validate the complete fragment without an evidence-unit ceiling.
    ///
    /// # Errors
    /// Returns encoding, grammar, capacity and cancellation failures.
    fn validate_plain(
        &self,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()>;
}

/// Borrowed children of the native fragment tree. The synthetic HTML root is
/// the container, not a child. `kind` and `layout` use the reader's own mark
/// vocabulary so a conversion can address the same occurrences as `marks`.
pub trait Body: std::fmt::Debug {
    /// # Errors
    /// Refuses material outside the HTML namespace or other than elements and text.
    fn child(&self, index: usize) -> Result<Option<BodyChild<'_>>>;
}

#[derive(Debug)]
pub enum BodyChild<'a> {
    Element {
        name: &'a str,
        kind: &'static str,
        attributes: &'a [(String, String, String)],
        children: &'a dyn Body,
        at: usize,
    },
    Text {
        text: &'a str,
        layout: bool,
    },
}

pub trait Reader: std::fmt::Debug + Send + Sync + PlainValidation {
    /// # Errors
    /// Rejects invalid UTF-8 and reports parser limits or cancellation.
    fn validate(&self, bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<()>;
    /// # Errors
    /// Parsing or retaining the complete population can exceed the selected limits.
    fn marks(&self, bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Marks>;
    /// Visit the fragment and its storage charge while the native tree is live.
    ///
    /// # Errors
    /// Refuses recovery, implied structure, limits, cancellation and visitor errors.
    fn body(
        &self,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
        visit: &mut dyn FnMut(&dyn Body, u64) -> Result<()>,
    ) -> Result<()>;
    /// # Errors
    /// Refuses unsupported constructs, read-back differences, limits and cancellation.
    fn markdown(&self, bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation)
    -> Result<Vec<u8>>;
    /// # Errors
    /// Rejects unsupported comparison policies and propagates parse errors.
    fn compare(
        &self,
        left: &[u8],
        right: &[u8],
        policy: &EquivalencePolicy<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool>;
    /// Write the pinned rendering, then admit its bytes under the fragment grammar.
    ///
    /// # Errors
    /// Returns the renderer's error or the target reader's admission error.
    fn render(
        &self,
        markdown: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let bytes = crate::render_markdown(Profile::CommonMark, markdown, limits, cancel)?;
        validate_in(self, &bytes, limits, cancel)?;
        Ok(bytes)
    }
}
pub(crate) fn validate_in<R: Reader + ?Sized>(
    reader: &R,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<()> {
    if limits.unit_ceiling().is_none() {
        reader.validate_plain(bytes, limits, cancel)
    } else {
        reader.validate(bytes, limits, cancel)
    }
}
pub(crate) fn reader<'a>(context: &crate::Context<'a>) -> Result<&'a dyn Reader> {
    context
        .html
        .ok_or_else(|| Error::missing("supply the native HTML reader with the format context"))
}

/// Normalize from the admitted native body. A terminal LF would change
/// body text. The reader checks the tree again before returning the bytes.
pub(super) fn normalize(
    bytes: &[u8],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    use crate::source::{append, check_cancel, unsupported};
    fn escaped(out: &mut Vec<u8>, text: &str, max: u64) -> Result<()> {
        let mut start = 0;
        for (i, b) in text.bytes().enumerate() {
            let code: &[u8] = match b {
                b'&' => b"&amp;",
                b'<' => b"&lt;",
                b'>' => b"&gt;",
                b'"' => b"&quot;",
                b'\r' => b"&#13;",
                _ => continue,
            };
            append(out, &text.as_bytes()[start..i], max)?;
            append(out, code, max)?;
            start = i + 1;
        }
        append(out, &text.as_bytes()[start..], max)
    }
    fn write(
        body: &dyn Body,
        out: &mut Vec<u8>,
        max: u64,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        let mut i = 0;
        while let Some(node) = body.child(i)? {
            check_cancel(cancel)?;
            i += 1;
            match node {
                BodyChild::Text { text, .. } => escaped(out, text, max)?,
                BodyChild::Element {
                    name,
                    attributes,
                    children,
                    at,
                    ..
                } => {
                    append(out, b"<", max)?;
                    append(out, name.as_bytes(), max)?;
                    for (ns, key, value) in attributes {
                        if !ns.is_empty() {
                            return Err(unsupported(
                                "html_namespace",
                                "use HTML attributes without a namespace",
                                at,
                            ));
                        }
                        append(out, b" ", max)?;
                        append(out, key.as_bytes(), max)?;
                        append(out, b"=\"", max)?;
                        escaped(out, value, max)?;
                        append(out, b"\"", max)?;
                    }
                    append(out, b">", max)?;
                    if !matches!(name, "br" | "hr" | "img") {
                        write(children, out, max, cancel)?;
                        append(out, b"</", max)?;
                        append(out, name.as_bytes(), max)?;
                        append(out, b">", max)?;
                    }
                }
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    reader(context)?.body(bytes, limits, cancel, &mut |body, held| {
        write(
            body,
            &mut out,
            limits
                .output_bytes
                .min(limits.memory_bytes.saturating_sub(held)),
            cancel,
        )
    })?;
    if !crate::measure::laws::values_equal_in(Profile::Html, bytes, &out, context, limits, cancel)?
    {
        return Err(unsupported(
            "html_normalization",
            "use a fragment whose explicit tags preserve its text on read-back",
            0,
        ));
    }
    Ok(out)
}

// The registry already matched the full (mode, source, target) triple.
// A final newline in a fragment is body text, not file framing.
pub(crate) fn convert(
    pair: (Profile, Profile),
    bytes: &[u8],
    bound: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    newline: bool,
) -> Result<Vec<u8>> {
    match pair {
        (Profile::CommonMark, Profile::Html) => reader(bound)?.render(bytes, limits, cancel),
        (Profile::Html, Profile::CommonMark) => {
            let output = reader(bound)?.markdown(bytes, limits, cancel)?;
            crate::finish_lines(output, newline, bytes.len(), limits, cancel)
        }
        (Profile::AsciiDoc, Profile::Html) => {
            crate::asciidoc::to_html(bytes, bound, limits, cancel)
        }
        (Profile::Html, Profile::AsciiDoc) => {
            let output = crate::asciidoc::from_html(bytes, bound, limits, cancel)?;
            crate::finish_lines(output, newline, bytes.len(), limits, cancel)
        }
        #[cfg(feature = "csv")]
        (Profile::Csv, Profile::Html) => csv_table::csv_to_html(bytes, bound, limits, cancel),
        #[cfg(feature = "csv")]
        (Profile::Html, Profile::Csv) => {
            csv_table::html_to_csv(bytes, bound, limits, cancel, newline)
        }
        #[cfg(feature = "xhtml")]
        (Profile::Html, Profile::Xhtml) | (Profile::Xhtml, Profile::Html) => {
            crate::xml::body::convert(
                bytes,
                pair.1 == Profile::Html,
                bound,
                limits,
                cancel,
                newline,
            )
        }
        _ => Err(crate::source::unsupported(
            "format_feature",
            "install both html-convert and xhtml to convert between their profiles",
            0,
        )),
    }
}

fn literal_pieces(
    literal: &std::collections::BTreeMap<usize, &Mark>,
    emitted: Range<usize>,
    source_start: usize,
    kind: &'static str,
    marks: &mut Marks,
    budget: &mut Budget<'_>,
) -> Result<bool> {
    let pieces = || literal.range(emitted.clone()).map(|(_, mark)| *mark);
    if pieces().try_fold(emitted.start, |cursor, mark| {
        mark.span
            .as_ref()
            .filter(|s| s.start == cursor)
            .map(|s| s.end)
    }) != Some(emitted.end)
    {
        return Ok(false);
    }
    for piece in pieces() {
        let Some(span) = &piece.span else { continue };
        budget.charge(piece.address.len().saturating_add(piece.value.len()))?;
        let original = |i| source_start + (i - emitted.start);
        budget.push(
            &mut marks.values,
            Mark {
                kind,
                address: piece.address.clone(),
                value: piece.value.clone(),
                span: Some(original(span.start)..original(span.end)),
            },
        )?;
    }
    Ok(true)
}
struct Positions<'a> {
    decoded: std::collections::BTreeMap<&'a str, &'a Mark>,
    starts: std::collections::BTreeMap<(usize, &'static str), &'a Mark>,
    literal: std::collections::BTreeMap<usize, &'a Mark>,
}
impl<'a> Positions<'a> {
    fn event(
        &self,
        index: usize,
        occurrence: &crate::markdown::Occurrence<'_>,
        ranges: (Range<usize>, Range<usize>),
        inside_image: bool,
        marks: &mut Marks,
        budget: &mut Budget<'_>,
    ) -> Result<()> {
        use pulldown_cmark::Event;
        let kind = crate::markdown::event_role(&occurrence.event);
        let (source, emitted) = ranges;
        let expected = target_kind(kind);
        let located = self
            .starts
            .range((emitted.start, "")..(emitted.end, ""))
            .map(|(_, v)| *v)
            .find(|mark| {
                mark.kind == expected
                    && mark.span.as_ref().is_some_and(|span| {
                        if expected == "text" {
                            span == &emitted
                        } else {
                            span.end <= emitted.end
                                || (kind == "image" && span.start == emitted.start)
                        }
                    })
            });
        if let Some(mark) = located {
            related_marks(
                mark,
                emitted.end,
                &source,
                &self.starts,
                &self.decoded,
                marks,
                budget,
            )?;
        }
        link_marks(&occurrence.event, &source, index, located, marks, budget)?;
        let kind = if inside_image && !matches!(occurrence.event, Event::Text(_)) {
            "image-description-markup"
        } else {
            kind
        };
        event_mark(
            &occurrence.event,
            kind,
            index,
            located,
            source,
            marks,
            budget,
        )
    }
    fn index(target: &'a Marks, budget: &mut Budget<'_>) -> Result<Self> {
        let mut decoded = std::collections::BTreeMap::new();
        let mut starts = std::collections::BTreeMap::new();
        let mut literal = std::collections::BTreeMap::new();
        for value in &target.values {
            if value.kind == "decoded-text" {
                budget.charge(96)?;
                decoded.insert(value.address.as_str(), value);
            }
            if let Some(span) = &value.span {
                budget.charge(96)?;
                if matches!(value.kind, "token" | "text") {
                    literal.insert(span.start, value);
                }
                starts.insert((span.start, value.kind), value);
            }
        }
        Ok(Self {
            decoded,
            starts,
            literal,
        })
    }
}
fn related_marks(
    mark: &Mark,
    end: usize,
    source: &Range<usize>,
    starts: &std::collections::BTreeMap<(usize, &'static str), &Mark>,
    decoded: &std::collections::BTreeMap<&str, &Mark>,
    marks: &mut Marks,
    budget: &mut Budget<'_>,
) -> Result<()> {
    if let Some(text) = mark
        .address
        .strip_suffix("@literal")
        .and_then(|path| decoded.get(path))
    {
        budget.charge(text.address.len() + text.value.len())?;
        budget.push(
            &mut marks.values,
            Mark {
                kind: "decoded-text",
                address: text.address.clone(),
                value: text.value.clone(),
                span: Some(source.clone()),
            },
        )?;
    }
    if let Some(span) = &mark.span {
        let end = span.end.max(end);
        for (_, attribute) in starts.range((span.start, "")..(end, "")).filter(|(_, m)| {
            m.kind == "attribute"
                && (m.address.ends_with("@alt")
                    || m.address.ends_with("@start")
                    || m.address.ends_with("@class"))
        }) {
            budget.charge(attribute.address.len() + attribute.value.len())?;
            budget.push(
                &mut marks.values,
                Mark {
                    kind: "attribute",
                    address: attribute.address.clone(),
                    value: attribute.value.clone(),
                    span: Some(source.clone()),
                },
            )?;
        }
    }
    Ok(())
}
fn link_marks(
    event: &pulldown_cmark::Event<'_>,
    source: &Range<usize>,
    index: usize,
    located: Option<&Mark>,
    marks: &mut Marks,
    budget: &mut Budget<'_>,
) -> Result<()> {
    use pulldown_cmark::Event;
    if let Event::Start(
        pulldown_cmark::Tag::Link {
            dest_url, title, ..
        }
        | pulldown_cmark::Tag::Image {
            dest_url, title, ..
        },
    ) = event
    {
        let key = if matches!(event, Event::Start(pulldown_cmark::Tag::Image { .. })) {
            "src"
        } else {
            "href"
        };
        for (attr, role, value) in [
            (key, "destination", dest_url.as_ref()),
            ("title", "title", title.as_ref()),
        ] {
            if role == "title" && value.is_empty() {
                continue;
            }
            budget.charge(
                located
                    .map_or(48, |mark| mark.address.len() + 48)
                    .saturating_add(value.len()),
            )?;
            let address = located.map_or_else(
                || format!("md-{index}@{attr}"),
                |mark| format!("{}@{attr}", mark.address),
            );
            budget.push(
                &mut marks.values,
                Mark {
                    kind: role,
                    address,
                    value: value.to_owned(),
                    span: Some(source.clone()),
                },
            )?;
        }
    }
    Ok(())
}
fn event_mark(
    event: &pulldown_cmark::Event<'_>,
    kind: &'static str,
    index: usize,
    located: Option<&Mark>,
    source: Range<usize>,
    marks: &mut Marks,
    budget: &mut Budget<'_>,
) -> Result<()> {
    use pulldown_cmark::Event;
    let (address, value) = if let Some(mark) = located {
        budget.charge(mark.address.len().saturating_add(mark.value.len()))?;
        (mark.address.clone(), mark.value.clone())
    } else {
        let text = match event {
            Event::Text(s) | Event::Code(s) | Event::Html(s) | Event::InlineHtml(s) => s.as_ref(),
            _ => kind,
        };
        budget.charge(text.len().saturating_add(48))?;
        (format!("md-{index}"), text.to_owned())
    };
    budget.push(
        &mut marks.values,
        Mark {
            kind,
            address,
            value,
            span: Some(source),
        },
    )
}
/// The original `CommonMark` occurrences and their addresses in the pinned rendering.
///
/// # Errors
/// Propagates parse, rendering, capacity and cancellation errors.
pub fn markdown_marks(
    reader: &dyn Reader,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Marks> {
    use crate::markdown::{Document, Frontmatter, event_role};
    use pulldown_cmark::Event;
    let mut sub = *limits;
    sub.memory_bytes /= 4;
    let doc = Document::parse_with_cancel(bytes, Frontmatter::None, &sub, cancel)?;
    let mut intervals = Vec::new();
    let mut budget = Budget::new(&sub, cancel, 0)?;
    budget.charge(doc.events.len().saturating_mul(size_of::<Range<usize>>()))?;
    intervals
        .try_reserve_exact(doc.events.len())
        .map_err(|error| Error::limit(format!("Markdown writer positions: {error}")))?;
    let html = doc.render_observed(&sub, cancel, |_, span| intervals.push(span))?;
    if intervals.len() != doc.events.len() {
        return Err(Error::invalid(
            "markdown_positions",
            "the renderer did not consume the complete event ledger",
        ));
    }
    let target = reader.marks(&html, &sub, cancel)?;
    let positions = Positions::index(&target, &mut budget)?;
    let mut marks = Marks::default();
    for def in doc.definitions {
        budget.push(&mut marks.syntax, ("reference-definition", def.span))?;
    }
    let mut events = doc.events.iter().zip(intervals).enumerate().peekable();
    let mut image_depth = 0_usize;
    while let Some((index, (occurrence, mut emitted))) = events.next() {
        let kind = event_role(&occurrence.event);
        budget.push(&mut marks.syntax, (kind, occurrence.span.clone()))?;
        let inside_image = image_depth > 0;
        match occurrence.event {
            Event::Start(pulldown_cmark::Tag::Image { .. }) => image_depth += 1,
            Event::End(pulldown_cmark::TagEnd::Image) => {
                image_depth = image_depth.saturating_sub(1);
            }
            _ => {}
        }
        if matches!(
            occurrence.event,
            Event::End(_) | Event::Start(pulldown_cmark::Tag::HtmlBlock)
        ) {
            continue;
        }
        let mut source = occurrence.span.clone();
        if matches!(occurrence.event, Event::Html(_)) {
            while let Some((_, (next, next_output))) = events.next_if(|(_, (next, out))| {
                matches!(next.event, Event::Html(_))
                    && source.end == next.span.start
                    && emitted.end == out.start
            }) {
                budget.push(&mut marks.syntax, (kind, next.span.clone()))?;
                source.end = next.span.end;
                emitted.end = next_output.end;
            }
        }
        // A raw event can write several HTML tokens. Bind each literal piece only
        // when the original interval and this writer interval are byte-identical.
        if matches!(occurrence.event, Event::Html(_) | Event::InlineHtml(_))
            && bytes.get(source.clone()) == html.get(emitted.clone())
            && !emitted.is_empty()
            && literal_pieces(
                &positions.literal,
                emitted.clone(),
                occurrence.span.start,
                kind,
                &mut marks,
                &mut budget,
            )?
        {
            continue;
        }
        positions.event(
            index,
            occurrence,
            (source, emitted),
            inside_image,
            &mut marks,
            &mut budget,
        )?;
    }
    Ok(marks)
}
pub(crate) fn target_kind(kind: &str) -> &str {
    match kind {
        "table" => "table",
        "table-part" => "other",
        "paragraph" => "p",
        "heading" => "heading",
        "block-quote" => "blockquote",
        "code-block" => "pre",
        "list" => "list",
        "list-item" => "li",
        "emphasis" => "em",
        "strong" => "strong",
        "link-use" => "a",
        "image" => "img",
        "code-span" => "code",
        "hard-break" => "br",
        "thematic-break" => "hr",
        "text" | "soft-break" => "text",
        _ => "raw",
    }
}
