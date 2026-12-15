// SPDX-License-Identifier: Apache-2.0
//! Join Markdown events to native preview targets before the inspection graph
//! is dropped. Neither the HTML nor the site report carries this private map.
use super::{
    Cancellation, CatalogRequest, Error, Event, Limits, Result, Value, html, service, site,
};
use pulldown_cmark::{HeadingLevel, Tag, TagEnd};
use serde::Serialize;
use std::{cell::Cell, collections::BTreeMap, fmt::Write, ops::Range};

const MAX_PAGES: usize = 1024;
const MAX_RANGES: usize = 100_000;

pub(super) type Marks = Vec<(usize, Range<usize>)>;

struct Emission {
    output: Range<usize>,
    original: Range<usize>,
}

struct Source {
    original: String,
    normalized: String,
    prefix: usize,
    body_start: usize,
    emissions: Vec<Emission>,
}

#[derive(Default)]
pub(super) struct Guide {
    pages: BTreeMap<String, Source>,
    emissions: Vec<Emission>,
    marked: usize,
}

/// Observe exactly the writes made between two pulls of the event iterator.
/// One start event can write two tags (pre/code or thead/tr), or none (inside
/// an image label). Only a native start tag can consume a recorded interval.
struct Writer<'a> {
    body: &'a mut String,
    offset: &'a Cell<usize>,
}

impl Write for Writer<'_> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.body.push_str(text);
        self.offset.set(self.body.len());
        Ok(())
    }
}

const STATIONS: &str = "guide-stations";
const CONTINUATION: &str = "before-you-start";

/// Check the Markdown nesting before callouts, includes and term references
/// turn into raw HTML events. Only two plain top-level headings delimit the map.
pub(super) fn has_stations(events: &[(Event<'_>, Range<usize>)]) -> bool {
    let mut depth = 0usize;
    let mut headings = events.windows(3).filter_map(|window| {
        let [(event, _), (text, _), (end, _)] = window else {
            return None;
        };
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
        if depth == 1
            && let Event::Start(Tag::Heading {
                level: HeadingLevel::H2,
                id,
                ..
            }) = event
            && let Event::Text(title) = text
            && matches!(title.as_ref(), "Guide stations" | "Before you start")
            && matches!(end, Event::End(TagEnd::Heading(_)))
        {
            return id.as_deref();
        }
        None
    });
    headings.next() == Some(STATIONS)
        && headings.next() == Some(CONTINUATION)
        && headings.next().is_none()
}

impl Guide {
    pub(super) fn mark(&mut self, marks: &mut Marks, at: usize, original: Range<usize>) {
        // A missing GFM cell, for example, has no source bytes. Once over
        // capacity, finish rendering but withhold the entire catalog in bind.
        if !original.is_empty() && self.marked <= MAX_RANGES {
            self.marked += 1;
            if self.marked <= MAX_RANGES {
                marks.push((at, original));
            }
        }
    }

    pub(super) fn render(
        mut trace: Option<&mut Self>,
        body: &mut String,
        source: &str,
        events: Vec<Event<'_>>,
        marks: Marks,
        map: bool,
    ) -> Result<Option<Range<usize>>> {
        if !map && trace.is_none() {
            html::push_html(body, events.into_iter());
            return Ok(None);
        }
        if marks
            .iter()
            .any(|(_, span)| source.get(span.clone()).is_none())
        {
            return Err(invalid("Markdown event outside the original UTF-8 input"));
        }
        let mut marks = marks.into_iter().peekable();
        let (mut stations, mut continuation) = (None, None);
        let mut events = events.into_iter().enumerate();
        let offset = Cell::new(0);
        let mut active = None;
        let stream = std::iter::from_fn(|| {
            let end = offset.get();
            if let Some((start, original)) = active.take()
                && start < end
                && let Some(guide) = trace.as_deref_mut()
            {
                guide.emissions.push(Emission {
                    output: start..end,
                    original,
                });
            }
            let (index, event) = events.next()?;
            if map && let Event::Start(Tag::Heading { id, .. }) = &event {
                match id.as_deref() {
                    Some(STATIONS) => stations = Some(end),
                    Some(CONTINUATION) => continuation = Some(end),
                    _ => {}
                }
            }
            if let Some((_, span)) = marks.next_if(|(at, _)| *at == index) {
                active = Some((end, span));
            }
            Some(event)
        });
        html::write_html_fmt(
            Writer {
                body,
                offset: &offset,
            },
            stream,
        )
        .map_err(|error| invalid(error.to_string()))?;
        if marks.next().is_some() {
            return Err(invalid("unconsumed Markdown event position"));
        }
        Ok(stations.zip(continuation).map(|(start, end)| start..end))
    }

    pub(super) fn page(
        &mut self,
        destination: String,
        original: String,
        normalized: String,
        prefix: usize,
        body_start: usize,
    ) -> Result<()> {
        if self.pages.len() == MAX_PAGES {
            return Err(Error::limit(format!(
                "editor Markdown pages exceed {MAX_PAGES}; split the guide"
            )));
        }
        let source = Source {
            original,
            normalized,
            prefix,
            body_start,
            emissions: std::mem::take(&mut self.emissions),
        };
        if self.pages.insert(destination, source).is_some() {
            return Err(invalid("duplicate Markdown destination"));
        }
        Ok(())
    }

    pub(super) fn bind(
        mut self,
        mut report: site::Report,
        products: &[site::Product],
        cancel: &dyn Cancellation,
    ) -> Result<Catalog> {
        if self.marked > MAX_RANGES {
            return Err(range_limit());
        }
        if report.site_id != "regen-documentation" || report.pages.len() != self.pages.len() {
            return Err(invalid("Markdown selection differs from the native guide"));
        }
        // Inspection verifies the exact resource bytes and serializes these
        // same page records. Bind the private join to that index, not just a
        // route or a reusable logical artifact ID.
        let index = products
            .iter()
            .find(|p| p.destination == "regen-site.json")
            .ok_or_else(|| invalid("missing native guide index"))?;
        let resources: BTreeMap<_, _> = report
            .resources
            .iter()
            .map(|r| (r.artifact.id(), r.artifact.digest()))
            .collect();
        report
            .pages
            .sort_unstable_by(|a, b| a.destination.cmp(&b.destination));
        let mut markdown = Vec::new();
        let mut remaining = MAX_RANGES;
        for page in report.pages {
            let source = self
                .pages
                .remove(&page.destination)
                .ok_or_else(|| invalid("native page outside the Markdown selection"))?;
            let digest = resources
                .get(source.normalized.as_str())
                .ok_or_else(|| invalid("missing normalized guide input"))?;
            let mut ranges = Vec::new();
            let elements: BTreeMap<_, _> = page
                .elements
                .iter()
                .map(|e| (e.id.as_str(), &e.origin))
                .collect();
            // Native traversal is preorder over childNodes, including text:
            // numeric path order, not lexicographic order of decimal strings.
            if page
                .navigation
                .windows(2)
                .any(|pair| matches!(pair, [a, b] if a.path >= b.path))
            {
                return Err(invalid("ambiguous native navigation path"));
            }
            for target in page.navigation {
                if cancel.is_cancelled() {
                    return Err(Error::new(
                        regen_core::contracts::Disposition::Cancelled,
                        "docs_cancelled",
                        "cancelled",
                    ));
                }
                let (Some(at), [owner]) = (target.fragment_start, target.content.as_slice()) else {
                    continue;
                };
                let origin = elements
                    .get(owner.as_str())
                    .ok_or_else(|| invalid("missing native content owner"))?;
                let (pointer, base) = match origin.pointer.as_deref() {
                    Some("/data/body") => ("/data/body", source.body_start),
                    Some("/data/studio_opening") => ("/data/studio_opening", 0),
                    _ => continue,
                };
                if origin.span.artifact_id != source.normalized || origin.span.sha256 != *digest {
                    return Err(invalid(
                        "native content differs from the normalized guide input",
                    ));
                }
                let Some(span) = source.lookup(base + at) else {
                    continue;
                };
                remaining = remaining.checked_sub(1).ok_or_else(range_limit)?;
                if target.tag.len() > 256 {
                    return Err(Error::limit("editor Markdown tag exceeds 256 UTF-8 bytes"));
                }
                ranges.push((
                    path(&target.path)?,
                    target.tag,
                    pointer,
                    span.start,
                    span.end,
                ));
            }
            if !ranges.is_empty() {
                markdown.push(Markdown {
                    destination: page.destination,
                    source_artifact: source.original,
                    ranges,
                });
            }
        }
        Ok(Catalog {
            index: index.artifact.digest().to_owned(),
            markdown,
        })
    }
}

impl Source {
    fn lookup(&self, absolute: usize) -> Option<&Range<usize>> {
        let at = absolute.checked_sub(self.prefix)?;
        let index = self
            .emissions
            .partition_point(|entry| entry.output.end <= at);
        self.emissions
            .get(index)
            .filter(|e| e.output.contains(&at))
            .map(|e| &e.original)
    }
}

fn path(parts: &[usize]) -> Result<String> {
    // At most 64 decimal u32s and 63 separators: 703 bytes.
    if !(1..=64).contains(&parts.len()) || parts.iter().any(|&p| u32::try_from(p).is_err()) {
        return Err(Error::limit(
            "editor Markdown path requires 1 through 64 u32 components",
        ));
    }
    let mut path = String::new();
    for component in parts {
        if !path.is_empty() {
            path.push('.');
        }
        write!(path, "{component}").map_err(|error| invalid(error.to_string()))?;
    }
    Ok(path)
}

fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("editor_session", message)
}

fn range_limit() -> Error {
    Error::limit(format!(
        "editor Markdown ranges exceed {MAX_RANGES}; split the guide"
    ))
}

#[cfg_attr(test, derive(Clone))]
#[derive(Serialize)]
struct Markdown {
    destination: String,
    source_artifact: String,
    ranges: Vec<(String, String, &'static str, usize, usize)>,
}

#[cfg_attr(test, derive(Clone))]
pub(super) struct Catalog {
    index: String,
    markdown: Vec<Markdown>,
}

impl Catalog {
    pub(super) fn encode(self, request: &CatalogRequest<'_>, limits: &Limits) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        struct Live {
            #[serde(flatten)]
            session: Value,
            markdown: Vec<Markdown>,
        }
        // Reuse /2 custody, source re-capture and report admission. A new
        // selection at the same path cannot inherit the earlier event map.
        let mut session: Value =
            serde_json::from_slice(&regen_dev::editor::create(request, limits)?)
                .map_err(|error| invalid(error.to_string()))?;
        if !request.live
            || session.pointer("/report/sha256").and_then(Value::as_str) != Some(&self.index)
            || self
                .markdown
                .iter()
                .any(|page| !request.sources.contains_key(&page.source_artifact))
        {
            return Err(invalid(
                "editor selection differs from the live guide inspection",
            ));
        }
        *session
            .get_mut("format")
            .ok_or_else(|| invalid("missing editor format"))? = "regen.editor-session/3".into();
        // Six JSON values per range, four per page, six per registered
        // source (one per page plus the shell) and at most 32 roots keep the
        // closed catalog below one million values. The service cap is tighter
        // than the wire's 32 MiB ceiling.
        let maximum = service::Limits::documentation()
            .control_bytes
            .min(32 * 1024 * 1024);
        super::encode_within(
            &Live {
                session,
                markdown: self.markdown,
            },
            maximum,
        )
    }
}

#[test]
fn private_ranges_accept_exactly_1024_pages() -> Result<()> {
    use regen_core::contracts::Disposition;

    let mut guide = Guide::default();
    let mut add = |page| {
        guide.page(
            format!("{page}/index.html"),
            format!("original-{page}"),
            format!("normalized-{page}"),
            0,
            0,
        )
    };
    for page in 1..=1024 {
        add(page)?;
    }
    assert!(matches!(add(1025), Err(error) if error.disposition == Disposition::LimitExceeded));
    assert_eq!(guide.pages.len(), 1024);
    Ok(())
}

#[test]
fn private_ranges_bind_only_a_complete_live_selection()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    use super::{
        Inputs, NeverCancel, Pass, Records, SourceLocator, generation, run_selected, sha256,
    };
    use regen_core::contracts::Disposition;
    use std::fs;

    let selection = generation(None, Records::Complete)?.for_preview();
    let build = |count: usize| -> Result<_> {
        // Code spans in an image label count as marks but emit no child tags.
        // Two paragraphs and the image supply the other three marks, so the
        // final paragraph tests the boundary without a 100,000-node site.
        let source = format!("![{}](dot.svg)\n\nLast.", "`x` ".repeat(count - 3));
        let image = br#"<svg xmlns="http://www.w3.org/2000/svg"><circle r="1"/></svg>"#;
        let (dir, args) = super::tests::generic_consumer(&source, &[("dot.svg", image)]);
        let mut catalog = None;
        run_selected(
            &args,
            &selection,
            Records::Complete,
            None,
            None,
            &Inputs::default(),
            Pass::Live(&mut catalog),
            &NeverCancel,
        )?
        .ok_or_else(|| Error::missing("guide products"))?;
        let inspection = catalog.ok_or_else(|| Error::missing("live guide inspection"))?;
        Ok((dir, source.len(), inspection))
    };

    let (at, end, catalog) = build(100_000)?;
    let catalog = catalog?;
    let [page] = catalog.markdown.as_slice() else {
        return Err("missing Markdown page at the mark limit".into());
    };
    let (_, tag, pointer, start, stop) = page.ranges.last().ok_or("last paragraph")?;
    assert_eq!(
        (tag.as_str(), *pointer, *start, *stop),
        ("p", "/data/body", end - 5, end)
    );

    // The build still finishes. Only bind refuses, rather than returning a
    // catalog with the last paragraph missing.
    let (over, _, refused) = build(100_001)?;
    assert!(matches!(refused, Err(error) if error.disposition == Disposition::LimitExceeded));
    assert!(fs::read_to_string(over.0.join("stage/guide/index.html"))?.contains("<p>Last.</p>"));

    let roots = BTreeMap::from([("originals".into(), at.0.join("source"))]);
    let sources = BTreeMap::from([(
        format!("docs-{}", sha256(b"original/README.md")),
        SourceLocator {
            root: "originals".into(),
            path: "README.md".into(),
        },
    )]);
    let request = CatalogRequest {
        session_id: "guide",
        generation: "guide-1",
        live: true,
        report_root: &at.0,
        report_path: "stage/guide/regen-site.json",
        source_roots: &roots,
        sources: &sources,
    };
    let limits = &selection.limits;
    let live: Value = serde_json::from_slice(&catalog.clone().encode(&request, limits)?)?;
    assert_eq!(
        live.pointer("/markdown/0/destination")
            .and_then(Value::as_str),
        Some("index.html")
    );

    // Each request is admissible to the underlying /2 source capture.
    for changed in [
        CatalogRequest {
            live: false,
            ..request
        },
        CatalogRequest {
            sources: &BTreeMap::new(),
            ..request
        },
    ] {
        regen_dev::editor::create(&changed, limits)?;
        let result = catalog.clone().encode(&changed, limits);
        assert!(matches!(result, Err(error) if error.code == "editor_session"));
    }
    let stale = Catalog {
        index: sha256(&fs::read(over.0.join(request.report_path))?),
        ..catalog
    };
    let result = stale.encode(&request, limits);
    assert!(matches!(result, Err(error) if error.code == "editor_session"));
    Ok(())
}

#[test]
fn private_ranges_refuse_clipped_characters_and_unaddressable_paths() -> Result<()> {
    use regen_core::contracts::Disposition;
    let mut guide = Guide::default();
    let mut html = String::new();
    let result = Guide::render(
        Some(&mut guide),
        &mut html,
        "𝛂",
        vec![Event::Rule],
        vec![(0, 0..3)],
        false,
    );
    assert!(matches!(result, Err(error) if error.code == "editor_session"));
    assert_eq!(path(&[0, 10, 2])?, "0.10.2");
    let maximum = u32::MAX as usize;
    assert_eq!(
        path(&[maximum; 64])?,
        format!("{}4294967295", "4294967295.".repeat(63))
    );
    for components in [&[][..], &[0; 65][..]] {
        assert!(
            matches!(path(components), Err(error) if error.disposition == Disposition::LimitExceeded)
        );
    }
    if let Some(too_large) = maximum.checked_add(1) {
        assert!(
            matches!(path(&[too_large]), Err(error) if error.disposition == Disposition::LimitExceeded)
        );
    }
    Ok(())
}
