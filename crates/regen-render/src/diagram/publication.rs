// SPDX-License-Identifier: Apache-2.0
//! Editable source figures and standalone images from the widest native drawing.
use super::{
    Config, Drawing, View,
    canvas::DrawMode,
    compile, decode, default_palette, draw, html, invalid,
    palette::{self, Target},
};
use crate::html::{DomNode, NodeValue};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
mod frame;
use frame::FrameBox;
mod images;
pub use images::{ImageFormat, render_images};
#[cfg(test)]
mod tests;
mod writer;
use writer::Writer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Tikz,
    Cetz,
}
impl Format {
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Tikz => "tex",
            Self::Cetz => "typ",
        }
    }
    #[must_use]
    pub const fn preview(self) -> &'static str {
        match self {
            Self::Tikz => {
                "\\documentclass[border=3pt]{standalone}\n\\usepackage{fontspec,tikz}\n\\usetikzlibrary{calc,arrows.meta}\n\\begin{document}\n\\input{figure.tex}\n\\end{document}\n"
            }
            Self::Cetz => {
                "#set page(width: auto, height: auto, margin: 3pt)\n#include \"figure.typ\"\n"
            }
        }
    }
}
#[derive(Debug)]
pub struct Figure {
    pub directory: String,
    pub source: Vec<u8>,
}

/// Render all views, or only `config.view`, in authored order.
///
/// # Errors
/// Refuses invalid diagrams, configurations or view selections and capacity overruns.
pub fn render(
    source: &[u8],
    config: &Config,
    format: Format,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<Figure>> {
    let mut remaining = limits.output_bytes.min(limits.memory_bytes / 8);
    figures(source, config, limits, cancel, |native| {
        let dom = crate::html::drawing_tree(&native.drawing.svg, limits, cancel)?;
        let mut scene = Scene::new(native.view, &native.drawing.geometry, format, remaining)?;
        let styles = scene.define_styles(native.colors, native.paints, native.frame)?;
        scene.writer.comment(&format!("View {}", native.view.id))?;
        scene.frames(&dom, Context::default(), &styles)?;
        scene.visit(
            &dom,
            Context {
                style: "paper",
                ..Context::default()
            },
            &styles,
        )?;
        let bytes = scene.writer.finish()?;
        remaining = remaining
            .checked_sub(bytes.len() as u64 + format.preview().len() as u64)
            .ok_or_else(|| Error::limit("diagram publication bytes"))?;
        Ok(bytes)
    })
}

struct Native<'a> {
    view: &'a View,
    colors: &'a palette::CompiledPalette,
    paints: &'a palette::ViewColors,
    frame: &'a palette::Frame,
    drawing: Drawing,
}

fn figures(
    source: &[u8],
    config: &Config,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mut emit: impl FnMut(Native<'_>) -> Result<Vec<u8>>,
) -> Result<Vec<Figure>> {
    crate::check(cancel)?;
    if config.format != "regen.diagram-config/1" || config.theme != "critx-ai-2026" {
        return Err(invalid("expected supported diagram configuration"));
    }
    let book = decode(source, limits, cancel)?;
    let colors = compile(
        &book,
        config
            .palette
            .as_ref()
            .or(book.palette.as_ref())
            .unwrap_or(default_palette()),
        limits,
        cancel,
    )?;
    let mut figures = Vec::new();
    for (index, (view, paints)) in book.views.iter().zip(&colors.views).enumerate() {
        if config.view.as_ref().is_some_and(|id| id != &view.id) {
            continue;
        }
        let frame = paints
            .frames
            .iter()
            .find(|f| f.selection.is_none())
            .ok_or_else(geometry)?;
        let drawing = draw(
            view,
            &view.id,
            limits,
            cancel,
            DrawMode {
                views: &book.views,
                preview: true,
                colors: Some((paints, frame)),
                arrangement: 0,
                fitted: false,
            },
        )?;
        let source = emit(Native {
            view,
            colors: &colors,
            paints,
            frame,
            drawing,
        })?;
        crate::check(cancel)?;
        figures.push(Figure {
            directory: format!("view-{}-{}", index + 1, safe(&view.id)),
            source,
        });
    }
    if figures.is_empty() {
        return Err(invalid("publication view does not exist"));
    }
    Ok(figures)
}

fn geometry() -> Error {
    invalid("incomplete native publication geometry")
}
type XY = (f64, f64);
fn point(v: &Value) -> Result<XY> {
    Ok((
        v["x"].as_f64().ok_or_else(geometry)?,
        v["y"].as_f64().ok_or_else(geometry)?,
    ))
}
fn array<'a>(v: &'a Value, k: &str) -> Result<&'a [Value]> {
    v[k].as_array().map(Vec::as_slice).ok_or_else(geometry)
}
// Both target languages and portable directory components accept this alphabet.
// Q introduces a byte escape; escaping Q itself makes ordinary names collision-free.
fn safe(id: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for b in id.bytes() {
        if (b.is_ascii_alphanumeric() && b != b'Q') || b == b'-' {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "Q{b:02X}");
        }
    }
    if out.len() > 180 {
        out.truncate(100);
        out.push_str("Qh");
        out.push_str(&regen_core::sha256(id.as_bytes()));
    }
    out
}
fn name(snapshot: &str, id: &str) -> String {
    format!("n{snapshot}-{}", safe(id))
}

type Styles<'a> = BTreeMap<(Target, &'a str), String>;

fn translation(value: &str) -> Result<XY> {
    let (x, y) = value
        .strip_prefix("translate(")
        .and_then(|v| v.strip_suffix(')'))
        .and_then(|v| v.split_once(' '))
        .ok_or_else(geometry)?;
    Ok((number(x)?, number(y)?))
}
fn number(value: &str) -> Result<f64> {
    value
        .parse()
        .map_err(|e| invalid(format!("invalid native coordinate: {e}")))
}

#[derive(Default, Clone, Copy)]
struct Context<'a> {
    snapshot: &'a str,
    origin: XY,
    node: Option<&'a str>,
    edge: Option<&'a str>,
    style: &'a str,
}
struct Scene<'a> {
    view: &'a View,
    geometry: &'a Value,
    boxes: BTreeMap<String, FrameBox>,
    writer: Writer,
}
impl<'a> Scene<'a> {
    fn new(view: &'a View, record: &'a Value, format: Format, maximum: u64) -> Result<Self> {
        let mut boxes = BTreeMap::new();
        for n in array(record, "nodes")? {
            let b = &n["bounds"];
            let (x, y) = point(b)?;
            let snapshot = n["variant"]
                .as_str()
                .filter(|v| matches!(*v, "before" | "after"))
                .unwrap_or_default();
            let width = b["width"].as_f64().ok_or_else(geometry)? / 100.;
            let height = b["height"].as_f64().ok_or_else(geometry)? / 100.;
            boxes.insert(
                name(snapshot, n["id"].as_str().ok_or_else(geometry)?),
                FrameBox {
                    cx: x / 100. + width / 2.,
                    cy: y / 100. + height / 2.,
                    width,
                    height,
                    ..FrameBox::default()
                },
            );
        }
        Ok(Self {
            view,
            geometry: record,
            boxes,
            writer: Writer::new(
                format,
                record["width"].as_f64().ok_or_else(geometry)?,
                maximum,
            )?,
        })
    }
    fn define_styles<'b>(
        &mut self,
        colors: &palette::CompiledPalette,
        paints: &'b palette::ViewColors,
        frame: &palette::Frame,
    ) -> Result<Styles<'b>> {
        let mut styles = BTreeMap::new();
        let mut groups = BTreeMap::<_, BTreeSet<_>>::new();
        let mut base_paints = BTreeMap::new();
        for ((element, &paint), &slot) in paints
            .elements
            .iter()
            .zip(&frame.paints)
            .zip(&paints.base_slots)
        {
            let (tag, kind) = match element.kind {
                Target::Node => (
                    "node",
                    self.view
                        .nodes
                        .iter()
                        .find(|n| n.id == element.id)
                        .map(html::node_type),
                ),
                Target::Edge => (
                    "edge",
                    self.view
                        .edges
                        .iter()
                        .find(|e| e.id == element.id)
                        .map(html::relation_type),
                ),
                Target::Both => return Err(geometry()),
            };
            let kind = kind
                .ok_or_else(geometry)?
                .to_ascii_lowercase()
                .replace(' ', "-");
            let base = format!("{tag}-{}", safe(&kind));
            let key = (slot, paint);
            let palette = slot.map_or_else(
                || format!("custom-{}", paint + 1),
                |s| format!("palette-{}", s + 1),
            );
            let style = if *base_paints.entry(base.clone()).or_insert(key) == key {
                base
            } else {
                format!("{base}-{palette}")
            };
            groups
                .entry((palette, paint))
                .or_default()
                .insert((style.clone(), element.kind));
            styles.insert((element.kind, element.id.as_str()), style);
        }
        for ((palette, paint), kinds) in groups {
            let p = &colors.styles.get(paint).ok_or_else(geometry)?.light;
            let usage = kinds
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            self.writer.comment(&format!("{palette}: {usage}"))?;
            if kinds.iter().any(|(_, k)| *k == Target::Node) {
                self.writer.color(&format!("{palette}-fill"), &p.fill)?;
            }
            self.writer.color(&format!("{palette}-stroke"), &p.stroke)?;
            self.writer.color(&format!("{palette}-ink"), &p.text)?;
            for (name, kind) in kinds {
                self.writer.style(
                    &name,
                    &palette,
                    kind == Target::Edge,
                    matches!(self.view.layout, super::Layout::Sankey { .. }),
                )?;
            }
        }
        Ok(styles)
    }

    fn coord(&self, ctx: Context<'_>, (x, y): XY, id: Option<&str>) -> String {
        let (x, y) = (x + ctx.origin.0, y + ctx.origin.1);
        if let Some(id) = id {
            let n = name(ctx.snapshot, id);
            return self
                .writer
                .coord((x, y), self.boxes.get(&n).map(|b| (n.as_str(), b)));
        }
        if let Some(e) = ctx
            .edge
            .and_then(|id| self.view.edges.iter().find(|e| e.id == id))
        {
            let state = if ctx.snapshot == "before" {
                &e.before
            } else {
                &e.after
            };
            let (a, b) = state
                .as_ref()
                .map_or((&e.from, &e.to), |s| (&s.from, &s.to));
            let (a, b) = (name(ctx.snapshot, a), name(ctx.snapshot, b));
            if let (Some(u), Some(v)) = (self.boxes.get(&a), self.boxes.get(&b)) {
                return self.writer.relative(
                    &a,
                    &b,
                    x - u.cx.midpoint(v.cx),
                    u.cy.midpoint(v.cy) - y,
                );
            }
        }
        self.writer.coord((x, y), None)
    }
    fn text(&mut self, dom: &DomNode, ctx: Context<'_>) -> Result<()> {
        let get = |key| frame::attr(dom, key);
        let class = get("class");
        if class == "rgd-name"
            && let Some(id) = ctx.node
        {
            let n = name(ctx.snapshot, id);
            let b = self.boxes.get(&n).ok_or_else(geometry)?;
            let y = number(get("y"))? + ctx.origin.1;
            if (y - b.top - 10.).abs() < 0.01 {
                let p = self.writer.coord((b.left, b.top), Some((&n, b)));
                return self.writer.title(&n, &p, ctx.style);
            }
            if y > b.top && y < b.bottom {
                return Ok(());
            }
        }
        if let Some(text) = dom.children.iter().find_map(|n| match &n.value {
            NodeValue::Text { text } => Some(text.as_str()),
            _ => None,
        }) {
            let pos = self.coord(ctx, (number(get("x"))?, number(get("y"))?), ctx.node);
            self.writer
                .label(&pos, text, class, get("text-anchor"), ctx.style)?;
        }
        Ok(())
    }
    fn visit<'b>(
        &mut self,
        dom: &'b DomNode,
        mut ctx: Context<'b>,
        styles: &'b Styles<'_>,
    ) -> Result<()> {
        if let NodeValue::Element { local, .. } = &dom.value {
            let get = |key: &str| frame::attr(dom, key);
            let class = get("class");
            if matches!(local.as_str(), "defs" | "title" | "desc")
                || matches!(class, "rgd-type-icon" | "rgd-kind-icon")
            {
                return Ok(());
            }
            if class == "rgd-status-mark" {
                let (x, y) = translation(get("transform"))?;
                ctx.origin = (ctx.origin.0 + x, ctx.origin.1 + y);
                return self.status(ctx, get("data-rgd-state"));
            }
            if !get("data-snapshot").is_empty() {
                ctx.snapshot = get("data-snapshot");
                ctx.origin = translation(get("transform"))?;
            }
            for (key, target) in [
                ("data-node", Target::Node),
                ("data-edge", Target::Edge),
                ("data-edge-label", Target::Edge),
            ] {
                let id = get(key);
                if !id.is_empty() {
                    if target == Target::Node {
                        ctx.node = Some(id);
                    } else {
                        ctx.edge = Some(id);
                    }
                    ctx.style = styles.get(&(target, id)).ok_or_else(geometry)?;
                }
            }
            if class.split_whitespace().any(|c| c == "rgd-zone") {
                ctx.style = "zone";
            }
            self.draw_element(dom, local, ctx)?;
        }
        for child in &dom.children {
            self.visit(child, ctx, styles)?;
        }
        Ok(())
    }
    fn draw_element(&mut self, dom: &DomNode, local: &str, ctx: Context<'_>) -> Result<()> {
        let get = |key: &str| frame::attr(dom, key);
        let num = |key: &str| number(get(key));
        let class = get("class");
        let dashed = !get("stroke-dasharray").is_empty()
            || class
                .split_whitespace()
                .any(|c| matches!(c, "rgd-external" | "rgd-optional" | "rgd-boundary"));
        let pos = |p| self.coord(ctx, p, ctx.node);
        match local {
            "text" | "tspan" => self.text(dom, ctx)?,
            "rect" => {
                let (x, y) = (num("x")?, num("y")?);
                self.writer.rect(
                    &pos((x, y)),
                    &pos((x + num("width")?, y + num("height")?)),
                    get("rx").parse().unwrap_or(0.),
                    ctx.style,
                    class,
                    dashed,
                )?;
            }
            "circle" if class == "rgd-bubble-preview" => {
                self.writer
                    .preview_circle(&pos((num("cx")?, num("cy")?)), num("r")?, ctx.style)?;
            }
            "ellipse" | "circle" => {
                let circle = local == "circle";
                self.writer.ellipse(
                    &pos((num("cx")?, num("cy")?)),
                    num(if circle { "r" } else { "rx" })?,
                    num(if circle { "r" } else { "ry" })?,
                    ctx.style,
                    ctx.node
                        .filter(|_| get("data-role") == "bounds")
                        .map(|id| name(ctx.snapshot, id))
                        .as_deref(),
                )?;
            }
            "line" => {
                let pts = [pos((num("x1")?, num("y1")?)), pos((num("x2")?, num("y2")?))];
                self.writer.line(&pts, false, ctx.style, "", "", dashed)?;
            }
            "path" if ctx.edge.is_some() => {
                self.edge(
                    ctx,
                    get("d"),
                    get("marker-start"),
                    get("marker-end"),
                    dashed,
                )?;
            }
            "path" => self.outline(
                ctx,
                get("d"),
                get("marker-start"),
                get("marker-end"),
                dashed,
            )?,
            _ => (),
        }
        Ok(())
    }

    fn outline(
        &mut self,
        ctx: Context<'_>,
        path: &str,
        start: &str,
        end: &str,
        dashed: bool,
    ) -> Result<()> {
        for outline in outlines(path)? {
            let path = outline.project(
                |_, p| self.coord(ctx, p, ctx.node),
                |_, p| self.coord(ctx, p, ctx.node),
            );
            self.writer
                .path(&path, ctx.style, start, end, dashed, false)?;
        }
        Ok(())
    }
    // GSN status marks, in the same 16-unit square as the native drawing.
    fn status(&mut self, ctx: Context<'_>, status: &str) -> Result<()> {
        self.writer.comment(status)?;
        let strokes: &[&[XY]] = match status {
            "Supported" => &[&[(1., 8.), (6., 13.), (15., 2.)]],
            "Planned" => &[&[(8., 1.), (15., 8.), (8., 15.), (1., 8.), (8., 1.)]],
            "Open challenge" => &[&[
                (2., 15.),
                (2., 2.),
                (14., 2.),
                (10., 6.),
                (14., 10.),
                (2., 10.),
            ]],
            "Defeated" | "Defeated challenge" => {
                &[&[(2., 2.), (14., 14.)], &[(14., 2.), (2., 14.)]]
            }
            "Not run" => &[&[(1., 8.), (15., 8.)]],
            "Challenged" => &[&[(8., 1.), (8., 10.)], &[(8., 13.), (8., 15.)]],
            "In progress" => {
                let at = self.coord(ctx, (8., 8.), ctx.node);
                self.writer.ellipse(&at, 7., 7., ctx.style, None)?;
                &[&[(8., 1.), (8., 15.)]]
            }
            _ => &[
                &[(3., 5.), (6., 2.), (11., 2.), (13., 5.), (8., 10.)],
                &[(8., 13.), (8., 15.)],
            ],
        };
        for stroke in strokes {
            let pts = stroke
                .iter()
                .map(|&p| self.coord(ctx, p, ctx.node))
                .collect::<Vec<_>>();
            self.writer.line(&pts, false, ctx.style, "", "", false)?;
        }
        Ok(())
    }

    fn edge(
        &mut self,
        ctx: Context<'_>,
        d: &str,
        start: &str,
        end: &str,
        dashed: bool,
    ) -> Result<()> {
        let id = ctx.edge.ok_or_else(geometry)?;
        let edge = self
            .view
            .edges
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(geometry)?;
        let state = if ctx.snapshot == "before" {
            edge.before.as_ref()
        } else {
            edge.after.as_ref()
        };
        let mut paths = array(self.geometry, "paths")?
            .iter()
            .filter(|p| p["id"] == id && p["kind"] != "delta");
        let path = paths
            .nth(usize::from(
                ctx.snapshot == "after" && edge.before.is_some(),
            ))
            .ok_or_else(geometry)?;
        let data = &path["data"];
        let (from, to) = state.map_or((edge.from.as_str(), edge.to.as_str()), |s| {
            (s.from.as_str(), s.to.as_str())
        });
        self.writer.comment(&format!("Edge {id}: {from} -> {to}"))?;
        let kind = path
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(geometry)?;
        let ribbon = kind == "ribbon";
        if ribbon || kind == "bubble_arc" || kind == "orthogonal" && d.contains(['Q', 'C']) {
            let outlines = outlines(d)?;
            let [outline] = outlines.as_slice() else {
                return Err(geometry());
            };
            if ribbon
                && (!outline.closed
                    || outline.vertices.len() != 4
                    || data["d"] != d
                    || !start.is_empty()
                    || !end.is_empty())
            {
                return Err(geometry());
            }
            let projected = self.project_edge(ctx, outline, from, to, ribbon);
            self.writer
                .path(&projected, ctx.style, start, end, dashed, ribbon)?;
        } else if kind == "orthogonal" {
            let corners = array(data, "points")?;
            let points = corners
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    Ok(self.coord(
                        ctx,
                        point(p)?,
                        if i == 0 {
                            Some(from)
                        } else if i + 1 == corners.len() {
                            Some(to)
                        } else {
                            None
                        },
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            self.writer
                .line(&points, false, ctx.style, start, end, dashed)?;
        } else {
            let source = point(&data["start"])?;
            let target = point(&data["end"])?;
            let (first, last) = (
                self.coord(ctx, source, Some(from)),
                self.coord(ctx, target, Some(to)),
            );
            if kind == "circular_arc" {
                let (x, y) = point(&data["center"])?;
                let angle = (source.1 - y).atan2(source.0 - x);
                let sweep =
                    ((target.1 - y).atan2(target.0 - x) - angle).rem_euclid(std::f64::consts::TAU);
                let radius = data["radius"].as_f64().ok_or_else(geometry)?;
                let mid = self.coord(
                    ctx,
                    (
                        x + radius * (angle + sweep / 2.).cos(),
                        y + radius * (angle + sweep / 2.).sin(),
                    ),
                    None,
                );
                self.writer
                    .arc(&first, &mid, &last, sweep.to_degrees(), ctx.style)
            } else {
                self.writer
                    .line(&[first, last], false, ctx.style, start, end, dashed)
            }?;
        }
        if end.ends_with("-blocked)") {
            self.stop_bar(ctx, data, to)?;
        }
        Ok(())
    }

    fn project_edge(
        &self,
        ctx: Context<'_>,
        outline: &Path<XY>,
        from: &str,
        to: &str,
        ribbon: bool,
    ) -> Path<String> {
        outline.project(
            |i, p| {
                let port = if ribbon {
                    Some(if i == 0 || i == 3 { from } else { to })
                } else if i == 0 {
                    Some(from)
                } else if i + 1 == outline.vertices.len() {
                    Some(to)
                } else {
                    None
                };
                self.coord(ctx, p, port)
            },
            // Keep each horizontal tangent tied to the same bar as
            // its endpoint if a typesetter grows a title frame.
            |i, p| {
                self.coord(
                    ctx,
                    p,
                    if ribbon {
                        Some(if i == 0 || i == 3 { from } else { to })
                    } else {
                        None
                    },
                )
            },
        )
    }

    // Attach a solid stop bar to the target frame independently of the
    // host's available arrow-tip names and line dash settings.
    fn stop_bar(&mut self, ctx: Context<'_>, data: &Value, to: &str) -> Result<()> {
        let [.., previous, last] = array(data, "points")? else {
            return Err(geometry());
        };
        let (x, y) = point(last)?;
        let (prev_x, prev_y) = point(previous)?;
        let (dx, dy) = match (x - prev_x, y - prev_y) {
            (0., vertical) if vertical != 0. => (4., 0.),
            (horizontal, 0.) if horizontal != 0. => (0., 4.),
            _ => return Err(geometry()),
        };
        let bar = [
            self.coord(ctx, (x - dx, y - dy), Some(to)),
            self.coord(ctx, (x + dx, y + dy), Some(to)),
        ];
        self.writer.line(&bar, false, ctx.style, "", "", false)
    }
}

struct Vertex<T> {
    point: T,
    controls: Option<[T; 2]>,
}

struct Path<T> {
    vertices: Vec<Vertex<T>>,
    closed: bool,
}

impl Path<XY> {
    fn project(
        &self,
        point: impl Fn(usize, XY) -> String,
        control: impl Fn(usize, XY) -> String,
    ) -> Path<String> {
        Path {
            closed: self.closed,
            vertices: self
                .vertices
                .iter()
                .enumerate()
                .map(|(i, v)| Vertex {
                    point: point(i, v.point),
                    controls: v
                        .controls
                        .map(|[a, b]| [control(i.saturating_sub(1), a), control(i, b)]),
                })
                .collect(),
        }
    }
}

// Native absolute commands only. Elevate quadratic corners exactly to cubic
// segments so both writers can preserve the original endpoint tangents.
fn outlines(path: &str) -> Result<Vec<Path<XY>>> {
    let mut paths: Vec<Path<XY>> = Vec::new();
    let mut xy = (0., 0.);
    let mut starts = path
        .match_indices(|c: char| c.is_ascii_uppercase())
        .map(|(i, _)| i)
        .peekable();
    while let Some(i) = starts.next() {
        let segment = path
            .get(i..starts.peek().copied().unwrap_or(path.len()))
            .ok_or_else(geometry)?;
        let (op, args) = segment.split_at(1);
        let mut args = args
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|v| !v.is_empty());
        let mut number = || {
            args.next()
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|n| n.is_finite())
                .ok_or_else(geometry)
        };
        let mut controls = None;
        match op {
            "M" | "L" => xy = (number()?, number()?),
            "H" => xy.0 = number()?,
            "V" => xy.1 = number()?,
            "Q" => {
                let q = (number()?, number()?);
                let end = (number()?, number()?);
                let toward = |(x, y): XY| ((x + 2. * q.0) / 3., (y + 2. * q.1) / 3.);
                controls = Some([toward(xy), toward(end)]);
                xy = end;
            }
            "C" => {
                controls = Some([(number()?, number()?), (number()?, number()?)]);
                xy = (number()?, number()?);
            }
            "A" => {
                for _ in 0..5 {
                    number()?;
                }
                xy = (number()?, number()?);
            }
            "Z" => {
                paths.last_mut().ok_or_else(geometry)?.closed = true;
                continue;
            }
            _ => {
                return Err(invalid(format!(
                    "unsupported native publication outline {op}"
                )));
            }
        }
        if op == "M" {
            paths.push(Path {
                vertices: Vec::new(),
                closed: false,
            });
        }
        paths
            .last_mut()
            .ok_or_else(geometry)?
            .vertices
            .push(Vertex {
                point: xy,
                controls,
            });
    }
    Ok(paths)
}
