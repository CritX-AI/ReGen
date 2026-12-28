// SPDX-License-Identifier: Apache-2.0
//! Static, selectable guide illustrations. Keep the original as an asset, but
//! only emit the inert drawing vocabulary from the renderer's parsed tree.
use super::{Error, Event, Limits, NeverCancel, Result, Tag, TagEnd, attribute, external};
use regen_render::html::{DomNode, NodeValue, page_parse};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

type Events<'a, 'b> = &'a [(Event<'b>, Range<usize>)];

pub(super) enum Action {
    Skip,
    Figure { alt: String, end: usize },
}

fn path(url: &str) -> &str {
    url.split_once('#').map_or(url, |(path, _)| path)
}

/// Only a paragraph of figures can lose its paragraph tags. Inline icons
/// stay images, and links to other documents keep their destination.
pub(super) fn plan(events: Events<'_, '_>) -> BTreeMap<usize, Action> {
    let mut actions = BTreeMap::new();
    let mut paragraph = None;
    let mut figures = Vec::new();
    let mut through = None;
    for (i, (event, _)) in events.iter().enumerate() {
        if through.is_some_and(|end| i <= end) {
            continue;
        }
        match event {
            Event::Start(Tag::Paragraph) => {
                paragraph = Some(i);
                figures.clear();
            }
            Event::End(TagEnd::Paragraph) => {
                if let Some(start) = paragraph.take()
                    && !figures.is_empty()
                {
                    actions.insert(start, Action::Skip);
                    actions.insert(i, Action::Skip);
                    actions.extend(figures.drain(..));
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                figures.push((i, Action::Skip));
            }
            Event::Start(Tag::Link { .. })
                if matches!(
                    events.get(i + 1),
                    Some((Event::Start(Tag::Image { .. }), _))
                ) => {}
            Event::Start(Tag::Image { dest_url, .. })
                if !external(dest_url) && path(dest_url).ends_with(".svg") =>
            {
                let mut alt = String::new();
                let mut end = i;
                for (j, (part, _)) in events.iter().enumerate().skip(i + 1) {
                    match part {
                        Event::End(TagEnd::Image) => {
                            end = j;
                            break;
                        }
                        Event::Text(text) | Event::Code(text) => alt.push_str(text),
                        Event::SoftBreak | Event::HardBreak => alt.push(' '),
                        Event::Start(Tag::Image { .. }) => break,
                        _ => {}
                    }
                }
                if end == i {
                    paragraph = None;
                    continue;
                }
                through = Some(end);
                if let Some((Event::Start(Tag::Link { dest_url: href, .. }), _)) =
                    i.checked_sub(1).and_then(|before| events.get(before))
                {
                    if path(href) != path(dest_url)
                        || !matches!(events.get(end + 1), Some((Event::End(TagEnd::Link), _)))
                    {
                        paragraph = None;
                        continue;
                    }
                    actions.insert(i - 1, Action::Skip);
                    actions.insert(end + 1, Action::Skip);
                    through = Some(end + 1);
                }
                // The header already supplies this animated wordmark. Keep
                // the ordinary image (and existing source marks) for branding.
                if path(dest_url).starts_with("assets/brand/") || alt.len() > 2048 {
                    paragraph = None;
                } else if paragraph.is_some() {
                    figures.push((i, Action::Figure { alt, end }));
                }
            }
            _ => paragraph = None,
        }
    }
    actions
}

#[derive(Default)]
pub(super) struct Embeds {
    ordinal: usize,
    bytes: u64,
}

impl Embeds {
    pub(super) fn render(
        &mut self,
        bytes: &[u8],
        url: &str,
        alt: &str,
        maximum: u64,
        limits: &Limits,
    ) -> Result<String> {
        // Charge repeated instances before parsing, including those in includes.
        let remaining = maximum.saturating_sub(self.bytes);
        if bytes.len() as u64 > remaining {
            return Err(Error::limit("guide SVGs per page"));
        }
        let doc = page_parse(bytes, "guide-svg", limits, &NeverCancel)?;
        let root = svg_root(doc.tree()).ok_or_else(|| {
            Error::invalid("docs_svg", format!("{url}: expected a local SVG drawing"))
        })?;
        self.ordinal += 1;
        let mut drawing = Drawing {
            prefix: format!("guide-svg-{}-", self.ordinal),
            ids: BTreeSet::new(),
            out: String::new(),
            remaining,
        };
        let variant = match url.split_once('#').map(|(_, fragment)| fragment) {
            Some("gh-dark-mode-only") => r#" data-theme-variant="dark""#,
            Some("gh-light-mode-only") => r#" data-theme-variant="light""#,
            _ => "",
        };
        drawing
            .out
            .push_str(&format!(r#"<figure class="guide-svg-embed"{variant}>"#));
        drawing.element(root, Some(alt))?;
        drawing.out.push_str("</figure>\n");
        self.bytes += bytes.len().max(drawing.out.len()) as u64;
        if self.bytes > maximum {
            return Err(Error::limit("guide SVGs per page"));
        }
        Ok(drawing.out)
    }
}

const SVG: &str = "http://www.w3.org/2000/svg";

fn svg_root(node: &DomNode) -> Option<&DomNode> {
    match &node.value {
        NodeValue::Element {
            namespace, local, ..
        } if namespace == SVG && local == "svg" => Some(node),
        NodeValue::Document => node.children.iter().find_map(svg_root),
        NodeValue::Element { local, .. } if matches!(local.as_str(), "html" | "body") => {
            node.children.iter().find_map(svg_root)
        }
        _ => None,
    }
}

struct Drawing {
    prefix: String,
    ids: BTreeSet<String>,
    out: String,
    remaining: u64,
}

fn local_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}

impl Drawing {
    fn element(&mut self, node: &DomNode, alt: Option<&str>) -> Result<()> {
        let NodeValue::Element {
            namespace,
            local,
            attributes,
        } = &node.value
        else {
            if let NodeValue::Text { text } = &node.value {
                self.out.push_str(&attribute(text));
            }
            return Ok(());
        };
        if namespace != SVG
            || !matches!(
                local.as_str(),
                "svg"
                    | "title"
                    | "desc"
                    | "defs"
                    | "symbol"
                    | "g"
                    | "use"
                    | "path"
                    | "rect"
                    | "circle"
                    | "ellipse"
                    | "line"
                    | "polyline"
                    | "polygon"
                    | "text"
                    | "tspan"
                    | "marker"
                    | "clipPath"
                    | "mask"
                    | "linearGradient"
                    | "radialGradient"
                    | "stop"
            )
        {
            // In particular, discard stylesheet, metadata, foreign content,
            // animation and script subtrees. The guide supplies its own fonts.
            return Ok(());
        }
        self.out.push('<');
        self.out.push_str(local);
        if let Some(alt) = alt {
            self.out.push_str(r#" role="img""#);
            if !alt.is_empty() {
                self.out
                    .push_str(&format!(r#" aria-label="{}""#, attribute(alt)));
            }
        }
        for (ns, name, value) in attributes {
            if !ns.is_empty() && !(ns == "http://www.w3.org/1999/xlink" && name == "href") {
                continue;
            }
            let prefix = &self.prefix;
            let value = match name.as_str() {
                "id" if local_id(value) => {
                    if !self.ids.insert(value.clone()) {
                        return Err(Error::invalid("docs_svg", "duplicate figure identifier"));
                    }
                    format!("{prefix}{value}")
                }
                "href" => {
                    let Some(id) = value.strip_prefix('#').filter(|id| local_id(id)) else {
                        continue;
                    };
                    format!("#{prefix}{id}")
                }
                "aria-labelledby" | "aria-describedby" => value
                    .split_ascii_whitespace()
                    .filter(|id| local_id(id))
                    .map(|id| format!("{prefix}{id}"))
                    .collect::<Vec<_>>()
                    .join(" "),
                "fill" | "stroke" | "stop-color" | "marker-start" | "marker-mid" | "marker-end"
                | "clip-path" | "mask" => {
                    if let Some(id) = value
                        .strip_prefix("url(#")
                        .and_then(|v| v.strip_suffix(')'))
                        .filter(|id| local_id(id))
                    {
                        format!("url(#{prefix}{id})")
                    } else if value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"#-".contains(&b))
                    {
                        value.clone()
                    } else {
                        continue;
                    }
                }
                "viewBox"
                | "preserveAspectRatio"
                | "width"
                | "height"
                | "x"
                | "y"
                | "x1"
                | "x2"
                | "y1"
                | "y2"
                | "dx"
                | "dy"
                | "r"
                | "rx"
                | "ry"
                | "cx"
                | "cy"
                | "d"
                | "points"
                | "transform"
                | "fill-rule"
                | "fill-opacity"
                | "opacity"
                | "stroke-width"
                | "stroke-linecap"
                | "stroke-linejoin"
                | "stroke-dasharray"
                | "stroke-opacity"
                | "markerWidth"
                | "markerHeight"
                | "markerUnits"
                | "orient"
                | "refX"
                | "refY"
                | "gradientUnits"
                | "gradientTransform"
                | "offset"
                | "stop-opacity"
                | "text-anchor"
                | "dominant-baseline"
                | "font-family"
                | "font-size"
                | "font-weight" => value.clone(),
                _ => continue,
            };
            self.out
                .push_str(&format!(r#" {name}="{}""#, attribute(&value)));
            if self.out.len() as u64 > self.remaining {
                return Err(Error::limit("guide SVGs per page"));
            }
        }
        self.out.push('>');
        for child in &node.children {
            self.element(child, None)?;
        }
        self.out.push_str(&format!("</{local}>"));
        Ok(())
    }
}
