// SPDX-License-Identifier: Apache-2.0
//! Project only the canvas's geometry and text. Styles, links, DOM identities,
//! selection hooks and arbitrary resource references never pass through.
use super::{
    ByteLimit, MAX_LABELS, Native, Scene, Size, TOTAL_LABELS,
    fonts::{Coverage, Face, Used},
};
use crate::{
    check,
    diagram::{
        Appearance, Background, Config, Layout,
        canvas::MARKERS,
        invalid,
        palette::Paint,
        publication::{frame::attr, geometry},
        text::Text,
    },
    html::{DomNode, NodeValue},
};
use regen_core::{Cancellation, Error, Result};
use std::collections::BTreeSet;

// Mineral's two fixed reading planes (component.css). Element colors come
// from the compiled palette, including manual and per-view overrides.
struct Theme {
    paper: &'static str,
    surface: &'static str,
    ink: &'static str,
    muted: &'static str,
    soft: &'static str,
    rule: &'static str,
    outline: &'static str,
    accent: &'static str,
    tint: &'static str,
    link: &'static str,
}
const LIGHT: Theme = Theme {
    paper: "#ECEBF0",
    surface: "#F5F3F7",
    ink: "#21222B",
    muted: "#575364",
    soft: "#60576F",
    rule: "#C1BCC9",
    outline: "#7F748B",
    accent: "#5E447F",
    tint: "#E6E0EC",
    link: "#225F59",
};
const DARK: Theme = Theme {
    paper: "#101216",
    surface: "#191D20",
    ink: "#F5F7FA",
    muted: "#BDB9C9",
    soft: "#A29AAF",
    rule: "#42414C",
    outline: "#817889",
    accent: "#CEB7F3",
    tint: "#292630",
    link: "#92D8CF",
};

impl Theme {
    fn decoration<'a>(
        &self,
        class: &str,
        outline: &'a str,
    ) -> Result<(&'a str, &'a str, &'static str)> {
        Ok(match class {
            "rgd-gsn-claim-square" => (self.ink, "none", "0"),
            "rgd-gsn-band" => ("none", outline, "1"),
            "rgd-gsn-module" => (outline, outline, "1"),
            "rgd-gsn-mark" => (self.paper, outline, "1.5"),
            "rgd-gsn-defeat" => ("none", self.accent, "2"),
            "rgd-terminal" => ("none", self.ink, "1"),
            "rgd-rule" => ("none", self.rule, "1"),
            "rgd-label-mask" => (self.paper, "none", "0"),
            "rgd-surface" => (self.surface, self.outline, "1"),
            "rgd-box" => (self.surface, self.outline, "1.5"),
            "rgd-muted" => (self.surface, self.outline, "1.2"),
            "rgd-focal" => (self.tint, self.accent, "1.6"),
            _ => return Err(geometry()),
        })
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Role {
    #[default]
    Plain,
    Node,
    Edge,
    Label,
    Part,
}
#[derive(Default, Clone, Copy)]
struct Context<'a> {
    paint: Option<&'a Paint>,
    role: Role,
    italic: bool,
    face: Option<Face>,
}

// Unbroken soft hyphens have no ink. Exclude only wholly blank lines;
// spacing and discretionary hyphens in visible text remain intact.
fn blank(node: &DomNode) -> bool {
    match &node.value {
        NodeValue::Text { text } => text.chars().all(|c| c.is_whitespace() || c == '\u{ad}'),
        NodeValue::Element { local, .. } if local == "tspan" => node.children.iter().all(blank),
        _ => false,
    }
}

pub(super) fn charge_line(n: u64, labels: &mut u64, remaining: &mut u64) -> Result<()> {
    let (observed, allowed, scope, action) = if n > 512 {
        (n, 512, "line", "shorten the label")
    } else if *labels + n > MAX_LABELS {
        (*labels + n, MAX_LABELS, "view", "split the view")
    } else if n > *remaining {
        (
            TOTAL_LABELS - *remaining + n,
            TOTAL_LABELS,
            "call",
            "select fewer views",
        )
    } else {
        *labels += n;
        *remaining -= n;
        return Ok(());
    };
    Err(Error::limit(format!(
        "diagram image text: observed {observed} scalars, fixed limit {allowed} per {scope}; {action}"
    )))
}

pub(super) struct Writer<'a> {
    out: Text,
    native: &'a Native<'a>,
    theme: &'static Theme,
    dark: bool,
    background: Background,
    fonts: &'a Coverage,
    cancel: &'a dyn Cancellation,
    faces: Used,
    markers: BTreeSet<(usize, &'a str)>,
    labels: u64,
    lines: usize,
}

impl<'a> Writer<'a> {
    pub(super) fn new(
        limit: ByteLimit,
        native: &'a Native<'a>,
        config: &Config,
        fonts: &'a Coverage,
        cancel: &'a dyn Cancellation,
    ) -> Self {
        let dark = config.appearance == Appearance::Dark;
        Self {
            out: Text::bounded(limit.maximum, limit.description),
            native,
            theme: if dark { &DARK } else { &LIGHT },
            dark,
            background: config.background,
            fonts,
            cancel,
            faces: Used::new(),
            markers: BTreeSet::new(),
            labels: 0,
            lines: 0,
        }
    }

    pub(super) fn draw(&mut self, dom: &DomNode, size: Size, remaining: &mut u64) -> Result<()> {
        let Size { width, height } = size;
        self.out.raw(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" role="img" width="{width}" height="{height}" viewBox="0 0 {width} {height}">"#))?;
        self.visit(dom, Context::default(), remaining)
    }

    fn visit(&mut self, dom: &DomNode, mut ctx: Context<'a>, remaining: &mut u64) -> Result<()> {
        check(self.cancel)?;
        let tag = match &dom.value {
            NodeValue::Document => "",
            NodeValue::Element { local, .. } => local.as_str(),
            NodeValue::Text { text } => {
                if text.contains(['\u{fffe}', '\u{ffff}']) {
                    return Err(invalid(
                        "diagram image contains a non-XML character; change the text",
                    ));
                }
                if let Some(face) = ctx.face {
                    charge_line(text.chars().count() as u64, &mut self.labels, remaining)?;
                    return self.fonts.line(face, text, &mut self.faces, &mut self.out);
                }
                return self.out.content(text);
            }
            _ => return Err(geometry()),
        };
        let class = attr(dom, "class");
        match tag {
            "defs" => return Ok(()),
            "text" | "tspan" if dom.children.iter().all(blank) => return Ok(()),
            "" | "html" | "head" | "body" => (),
            "svg" if class == "rgd-svg" => (),
            "svg" | "g" | "title" | "desc" | "path" | "rect" | "line" | "ellipse" | "circle"
            | "text" | "tspan" => {
                self.context(dom, &mut ctx)?;
                self.out.raw("<")?;
                self.out.raw(tag)?;
                self.geometry(dom)?;
                match tag {
                    "text" | "tspan" => self.text(dom, tag, &mut ctx)?,
                    "title" | "desc" => (),
                    _ => self.paint(dom, tag, ctx)?,
                }
                if dom.children.is_empty() {
                    return self.out.raw("/>");
                }
                self.out.raw(">")?;
                for child in &dom.children {
                    self.visit(child, ctx, remaining)?;
                }
                self.out.raw("</")?;
                self.out.raw(tag)?;
                return self.out.raw(">");
            }
            _ => return Err(geometry()),
        }
        for child in &dom.children {
            self.visit(child, ctx, remaining)?;
        }
        Ok(())
    }

    fn context(&mut self, dom: &DomNode, ctx: &mut Context<'a>) -> Result<()> {
        if !attr(dom, "data-rgd-paint").is_empty() {
            let index = attr(dom, "data-rgd-paint")
                .parse::<usize>()
                .map_err(|e| invalid(format!("diagram image paint: {e}")))?;
            let style = self.native.colors.styles.get(index).ok_or_else(geometry)?;
            ctx.paint = Some(if self.dark { &style.dark } else { &style.light });
        }
        if !attr(dom, "data-node").is_empty() {
            ctx.role = Role::Node;
        } else if !attr(dom, "data-edge").is_empty() {
            ctx.role = Role::Edge;
        } else if !attr(dom, "data-edge-label").is_empty() || attr(dom, "data-role") == "label" {
            ctx.role = Role::Label;
        } else if !attr(dom, "data-part").is_empty() {
            ctx.role = Role::Part;
        }
        ctx.italic |= attr(dom, "font-style") == "italic";
        if self.background == Background::Paper
            && attr(dom, "id").strip_suffix("-geometry") == Some(self.native.view.id.as_str())
        {
            self.background.write_svg(&mut self.out, self.theme.paper)?;
        }
        Ok(())
    }

    fn geometry(&mut self, dom: &DomNode) -> Result<()> {
        if let NodeValue::Element { attributes, .. } = &dom.value {
            for (_, name, value) in attributes {
                if matches!(
                    name.as_str(),
                    "x" | "y"
                        | "x1"
                        | "x2"
                        | "y1"
                        | "y2"
                        | "cx"
                        | "cy"
                        | "r"
                        | "rx"
                        | "ry"
                        | "d"
                        | "width"
                        | "height"
                        | "viewBox"
                        | "transform"
                        | "text-anchor"
                        | "fill-rule"
                        | "stroke-dasharray"
                ) {
                    self.attribute(name, value)?;
                }
            }
        }
        Ok(())
    }

    fn attribute(&mut self, name: &str, value: &str) -> Result<()> {
        self.out.raw(" ")?;
        self.out.raw(name)?;
        self.out.raw("=\"")?;
        self.out.escaped(value)?;
        self.out.raw("\"")
    }

    fn text(&mut self, dom: &DomNode, tag: &str, ctx: &mut Context<'a>) -> Result<()> {
        let theme = self.theme;
        let (preferred, size, ink) = match attr(dom, "class") {
            "" if tag == "tspan" => (Face::Prose, "12", theme.ink),
            "rgd-name" => (Face::Name, "12", theme.ink),
            "rgd-group" => (Face::Name, "14", theme.ink),
            "rgd-prose" => (Face::Prose, "12", theme.ink),
            "rgd-technical" if matches!(self.native.view.layout, Layout::BubbleGraph { .. }) => {
                (Face::Prose, "9", theme.soft)
            }
            "rgd-technical" => (Face::Mono, "11", theme.soft),
            "rgd-label"
                if ctx.role == Role::Node
                    && matches!(self.native.view.layout, Layout::AssuranceCase {}) =>
            {
                (Face::Mono, "12", theme.muted)
            }
            "rgd-label" => (Face::Mono, "11", theme.muted),
            _ => return Err(geometry()),
        };
        // Delta places each ledger line in a separate, positioned tspan.
        if tag == "text" {
            self.lines += 1;
        }
        match dom.children.as_slice() {
            [DomNode { value: NodeValue::Text { .. }, .. }] => (),
            children if tag == "text" && children.iter().all(
                |c| matches!(&c.value, NodeValue::Element { local, .. } if local == "tspan"),
            ) => (),
            _ => return Err(geometry()),
        }
        let size = if attr(dom, "class") == "rgd-name" {
            match attr(dom, "data-rgd-size") {
                "10.5" => "10.5",
                "11" => "11",
                "11.5" => "11.5",
                _ => size,
            }
        } else {
            size
        };
        ctx.face = Some(preferred);
        preferred.style(preferred, &mut self.out)?;
        self.attribute("font-size", size)?;
        let fill = ctx.paint.map_or(ink, |p| {
            if ctx.role == Role::Label {
                &p.label
            } else {
                &p.text
            }
        });
        self.attribute("fill", fill)?;
        // Abstract UML names use the same oblique transform in both consumers.
        if ctx.italic {
            let y = attr(dom, "y");
            self.attribute(
                "transform",
                &format!("translate(0 {y}) skewX(-12) translate(0 -{y})"),
            )?;
        }
        Ok(())
    }

    fn paint(&mut self, dom: &DomNode, tag: &str, ctx: Context<'a>) -> Result<()> {
        let t = self.theme;
        let class = attr(dom, "class");
        let has = |s| class.split_ascii_whitespace().any(|c| c == s);
        let role = attr(dom, "data-role");
        let outline = ctx.paint.map_or(t.outline, |p| p.stroke.as_str());
        let mut round = false;
        let (fill, stroke, width) =
            if ctx.role == Role::Edge && tag == "path" || has("rgd-connector") {
                round = true;
                let stroke = if ctx.role == Role::Edge {
                    outline
                } else if has("rgd-link") {
                    t.link
                } else if has("rgd-soft") {
                    t.soft
                } else if has("rgd-accent") {
                    t.accent
                } else {
                    t.muted
                };
                for key in ["marker-start", "marker-end"] {
                    let value = attr(dom, key);
                    if !value.is_empty() {
                        self.marker(key, value, stroke)?;
                    }
                }
                (
                    "none",
                    stroke,
                    if has("rgd-connector") { "1.5" } else { "1.2" },
                )
            } else if role == "bounds" || ctx.role == Role::Part && tag == "path" {
                let paint = ctx.paint.ok_or_else(geometry)?;
                let width = if has("rgd-focal") || has("rgd-store") {
                    "1.6"
                } else if ctx.role == Role::Part
                    || has("rgd-muted")
                    || has("rgd-optional")
                    || has("rgd-boundary")
                {
                    "1.2"
                } else if class.is_empty() {
                    "1"
                } else {
                    "1.5"
                };
                (paint.fill.as_str(), outline, width)
            } else if has("rgd-zone") {
                (t.paper, t.outline, "1")
            } else {
                round = matches!(class, "rgd-type-icon" | "rgd-gsn-defeat");
                match (class, role, tag) {
                    (_, "trace", _) => ("none", t.rule, "1"),
                    (_, "leader", _) => ("none", outline, "0.8"),
                    (_, _, "circle") if ctx.role == Role::Label => (outline, "none", "0"),
                    ("rgd-bubble-preview", _, "circle") => {
                        self.attribute("fill-opacity", "0.07")?;
                        self.attribute("stroke-opacity", "0.32")?;
                        (outline, outline, "1")
                    }
                    ("rgd-kind-glyph", _, _) => (outline, "none", "0"),
                    ("rgd-type-icon", _, _) => ("none", outline, "1.4"),
                    ("rgd-status-mark", _, _) => (t.ink, "none", "0"),
                    // Structural groups and the children of native icons inherit paint.
                    (_, _, "g") | ("", _, "path") => return Ok(()),
                    _ => t.decoration(class, outline)?,
                }
            };
        self.attribute("fill", fill)?;
        self.attribute("stroke", stroke)?;
        if stroke != "none" {
            self.attribute("stroke-width", width)?;
        }
        if round {
            self.out
                .raw(" stroke-linecap=\"round\" stroke-linejoin=\"round\"")?;
        }
        if has("rgd-optional") || has("rgd-external") || has("rgd-boundary") {
            self.attribute("stroke-dasharray", "5 4")?;
        }
        Ok(())
    }

    // Resolve only the five native terminal shapes. Explicit colors work in
    // consumers without context-stroke and keep hollow and solid ends distinct.
    fn marker(&mut self, key: &str, value: &str, stroke: &'a str) -> Result<()> {
        let name = value
            .strip_prefix("url(#")
            .and_then(|v| v.strip_prefix(self.native.view.id.as_str()))
            .and_then(|v| v.strip_prefix('-'))
            .and_then(|v| v.strip_suffix(')'))
            .ok_or_else(geometry)?;
        let index = MARKERS
            .iter()
            .position(|m| m.0 == name)
            .ok_or_else(geometry)?;
        self.markers.insert((index, stroke));
        self.attribute(
            key,
            &format!("url(#m{index}-{})", stroke.trim_start_matches('#')),
        )
    }

    pub(super) fn finish(mut self, embed: bool) -> Result<Scene> {
        if !self.markers.is_empty() {
            self.out.raw("<defs>")?;
            for (index, stroke) in self.markers {
                let &(_, path, solid) = MARKERS.get(index).ok_or_else(geometry)?;
                let fill = if solid { stroke } else { self.theme.paper };
                let id = stroke.trim_start_matches('#');
                self.out.raw(&format!(r#"<marker id="m{index}-{id}" markerWidth="10" markerHeight="10" refX="8" refY="4" orient="auto-start-reverse" markerUnits="userSpaceOnUse"><path d="{path}" fill="{fill}" stroke="{stroke}"/></marker>"#))?;
            }
            self.out.raw("</defs>")?;
        }
        if embed {
            Face::embed_used(&self.faces, &mut self.out, self.cancel)?;
        }
        self.out.raw("</svg>")?;
        Ok(Scene {
            svg: self.out.finish(),
            #[cfg(feature = "diagram-png")]
            labels: self.labels,
            #[cfg(feature = "diagram-png")]
            lines: self.lines,
            #[cfg(feature = "diagram-png")]
            faces: self.faces,
        })
    }
}
