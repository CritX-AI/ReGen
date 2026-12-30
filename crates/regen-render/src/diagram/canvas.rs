// SPDX-License-Identifier: Apache-2.0
use super::{
    model::*,
    routing,
    text::{self, Text},
};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use serde::Serialize;
use serde_json::{Value, json};

pub fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("diagram_render", message)
}

impl Background {
    pub(super) fn write_svg(self, out: &mut Text, paper: &'static str) -> Result<()> {
        if self == Self::Paper {
            out.raw("<rect width=\"100%\" height=\"100%\" fill=\"")?;
            out.raw(paper)?;
            out.raw("\"/>")?;
        }
        Ok(())
    }
}

/// Extents for the fixed grammars. Admission and drawing use the same plan.
#[derive(Clone, Copy)]
pub(super) struct GridSize {
    pub width: f64,
    pub height: f64,
}

pub(super) fn snap(value: f64) -> f64 {
    (value / 4.).ceil() * 4.
}

// Layout counts, time intervals and grid ticks are bounded before projection.
pub(super) fn grid_count(count: impl TryInto<u32>) -> Result<f64> {
    let Ok(value) = count.try_into() else {
        return Err(invalid("layout count exceeds the grid range"));
    };
    Ok(f64::from(value))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "J-FALSE-POSITIVE: GridSize admits whole, nonnegative pixel extents up to 8192, including the timing span after subtracting snapped margins"
)]
pub(super) fn grid_pixels(extent: f64) -> u32 {
    debug_assert!((0.0..=8192.).contains(&extent) && extent.fract() == 0.);
    extent as u32
}

pub(super) fn box_at(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

pub(super) fn panel(node: &Node) -> &'static str {
    if node.focal { "rgd-focal" } else { "rgd-box" }
}

impl GridSize {
    pub fn new(view: &View, w: f64, h: f64) -> Result<Self> {
        let (width, height) = view.size.dimensions();
        let (mut width, mut height) = (f64::from(width), f64::from(height));
        if view.size == Size::Fit {
            width = width.max(snap(w));
            height = height.max(snap(h));
        }
        if !(0.0..=width.min(8192.)).contains(&w) || !(0.0..=height.min(8192.)).contains(&h) {
            return Err(invalid(format!(
                "{} needs {w} by {h} pixels. Choose fit, shorten labels or split the view",
                view.layout.kind()
            )));
        }
        Ok(Self { width, height })
    }

    pub fn left(self, w: f64) -> f64 {
        snap((self.width - w) / 2.)
    }
    pub fn top(self, h: f64) -> f64 {
        snap((self.height - h) / 2.)
    }
    pub fn canvas<'a>(
        self,
        view: &'a View,
        prefix: &'a str,
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
        mode: DrawMode<'a>,
    ) -> Result<Canvas<'a>> {
        Canvas::new_draw(
            view,
            prefix,
            grid_pixels(self.width),
            grid_pixels(self.height),
            limits,
            cancel,
            mode,
        )
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Rect {
    pub fn right(self) -> f64 {
        self.x + self.width
    }
    pub fn bottom(self) -> f64 {
        self.y + self.height
    }
    pub fn cx(self) -> f64 {
        self.x + self.width / 2.0
    }
    pub fn cy(self) -> f64 {
        self.y + self.height / 2.0
    }
    pub(super) fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Box,
    Round,
    Diamond,
    Start,
    End,
    Merge,
    /// An assurance-case element: relations meet its drawn outline.
    Case(Outline),
}
/// The outline of an assurance-case element inside its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outline {
    pub form: Form,
    /// A strip under the outline holds the undeveloped or uninstantiated mark.
    pub foot: bool,
    /// A Module's tab stands above the outline at its left.
    pub tab: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Rect,
    Round,
    Slanted,
    Circle,
    Ellipse,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}
#[derive(Clone, Copy, Debug)]
pub struct Port {
    pub side: Side,
    pub offset: Option<f64>,
}
#[derive(Clone, Copy, Debug)]
pub enum Marker {
    Arrow,
    Open,
    Triangle,
    FilledDiamond,
    Diamond,
    Blocked,
    None,
}
impl Marker {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Arrow => "arrow",
            Self::Open => "open",
            Self::Triangle => "triangle",
            Self::FilledDiamond => "filled-diamond",
            Self::Diamond => "diamond",
            Self::Blocked => "blocked",
            Self::None => "none",
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub enum LineTone {
    Muted,
    Accent,
    Link,
    Soft,
}
impl LineTone {
    pub(super) fn class(self) -> &'static str {
        match self {
            Self::Muted => "rgd-muted",
            Self::Accent => "rgd-accent",
            Self::Link => "rgd-link",
            Self::Soft => "rgd-soft",
        }
    }
}
#[derive(Clone, Copy)]
pub struct Placed<'a> {
    pub id: &'a str,
    pub bounds: Rect,
    pub shape: Shape,
}
#[derive(Clone)]
pub struct Route<'a> {
    pub id: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub label: &'a str,
    pub tone: LineTone,
    pub dashed: bool,
    pub start_marker: Marker,
    pub end_marker: Marker,
    pub source: Option<Port>,
    pub target: Option<Port>,
    pub from_note: Option<&'a str>,
    pub to_note: Option<&'a str>,
    /// GSN Defeated decorator: a cross over the relation.
    pub defeated: bool,
    /// GSN Assurance Claim Point: a solid square on the relation with this identifier beside it.
    pub claim_point: Option<&'a str>,
}
impl<'a> Route<'a> {
    pub fn flow(edge: &'a Edge) -> Self {
        Self {
            id: &edge.id,
            from: &edge.from,
            to: &edge.to,
            label: &edge.label,
            tone: if matches!(edge.relation, Relation::Reference | Relation::Read) {
                LineTone::Link
            } else {
                LineTone::Muted
            },
            dashed: edge.optional || matches!(edge.relation, Relation::Reference),
            start_marker: Marker::None,
            end_marker: Marker::Arrow,
            source: None,
            target: None,
            from_note: None,
            to_note: None,
            defeated: false,
            claim_point: None,
        }
    }
}
pub struct DeltaPath<'a> {
    pub id: &'a str,
    pub status: &'a str,
    pub signature: &'a str,
    pub from: &'a str,
    pub to: &'a str,
}
pub struct Drawing {
    pub svg: Vec<u8>,
    /// Computed readings for the inspector, in authored order.
    pub(super) readings: Option<super::analysis_layout::Readings>,
    pub geometry: Value,
    /// The world hugs its content; a page shows it whole at its native size.
    pub fitted: bool,
}
#[derive(Clone, Copy)]
pub(super) struct DrawMode<'a> {
    pub views: &'a [View],
    pub preview: bool,
    pub colors: Option<(&'a super::palette::ViewColors, &'a super::palette::Frame)>,
    /// Zero is the widest arrangement of a view; narrower ones follow. Each
    /// is a complete drawing with its own element identifiers.
    pub arrangement: u8,
    /// The world hugs its content with its own margin, so a page frames it whole.
    pub fitted: bool,
}
impl DrawMode<'_> {
    #[cfg(test)]
    pub const INTERACTIVE: Self = Self {
        views: &[],
        preview: false,
        colors: None,
        arrangement: 0,
        fitted: false,
    };
    fn paint(self, kind: super::palette::Target, id: &str) -> Option<usize> {
        let (view, frame) = self.colors?;
        view.elements
            .iter()
            .position(|e| e.kind == kind && e.id == id)
            .map(|i| frame.paints[i])
    }
}
pub struct Canvas<'a> {
    view: &'a View,
    prefix: &'a str,
    width: u32,
    height: u32,
    out: Text,
    cancel: &'a dyn Cancellation,
    nodes: Vec<Value>,
    paths: Vec<Value>,
    delta: Option<Value>,
    mode: DrawMode<'a>,
    /// Identifier stem of this drawing's own title, geometry group and markers.
    identity: String,
    markers: [bool; MARKERS.len()],
}
pub(super) const MARKERS: [(&str, &str, bool); 6] = [
    ("arrow", "M0 0 L8 4 L0 8 Z", true),
    ("open", "M0 0 L8 4 L0 8", false),
    ("triangle", "M0 0 L8 4 L0 8 Z", false),
    ("filled-diamond", "M0 4 L4 0 L8 4 L4 8 Z", true),
    ("diamond", "M0 4 L4 0 L8 4 L4 8 Z", false),
    ("blocked", "M7 0 H9 V8 H7 Z", true),
];
impl<'a> Canvas<'a> {
    #[cfg(test)]
    pub fn new(
        view: &'a View,
        prefix: &'a str,
        width: u32,
        height: u32,
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
    ) -> Result<Self> {
        Self::new_draw(
            view,
            prefix,
            width,
            height,
            limits,
            cancel,
            DrawMode::INTERACTIVE,
        )
    }
    pub(super) fn new_draw(
        view: &'a View,
        prefix: &'a str,
        width: u32,
        height: u32,
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
        mode: DrawMode<'a>,
    ) -> Result<Self> {
        if width < 160 || height < 160 || width > 8192 || height > 8192 {
            return Err(invalid(
                "diagram dimensions must be 160..8192; split into linked child views",
            ));
        }
        let identity = if mode.arrangement == 0 {
            prefix.to_owned()
        } else {
            format!("{prefix}-a{}", mode.arrangement)
        };
        let mut canvas = Self::surface(
            view,
            prefix,
            (width, height),
            Text::new(limits.output_bytes.min(limits.memory_bytes / 64)),
            cancel,
            mode,
        );
        canvas.identity = identity;
        // An image may not contain controls: the interactive drawing is a labelled group.
        canvas.raw(if mode.preview { "<svg xmlns=\"http://www.w3.org/2000/svg\" role=\"img\" class=\"rgd-svg\" aria-labelledby=\"" }
            else { "<svg xmlns=\"http://www.w3.org/2000/svg\" role=\"group\" class=\"rgd-svg\" aria-labelledby=\"" })?;
        let identity = canvas.identity.clone();
        canvas.escaped(&identity)?;
        canvas.raw("-title ")?;
        canvas.escaped(&identity)?;
        canvas.raw("-desc\" data-diagram=\"")?;
        canvas.escaped(view.layout.kind())?;
        canvas.raw("\" data-rgd-arrangement=\"")?;
        canvas.raw(&mode.arrangement.to_string())?;
        if mode.fitted {
            canvas.raw("\" data-rgd-fitted=\"")?;
        }
        canvas.raw("\" viewBox=\"0 0 ")?;
        canvas.number(width as f64)?;
        canvas.raw(" ")?;
        canvas.number(height as f64)?;
        canvas.raw("\" width=\"")?;
        canvas.number(width as f64)?;
        canvas.raw("\" height=\"")?;
        canvas.number(height as f64)?;
        canvas.raw("\"><title id=\"")?;
        canvas.escaped(&identity)?;
        canvas.raw("-title\">")?;
        canvas.escaped(&view.title)?;
        canvas.raw("</title><desc id=\"")?;
        canvas.escaped(&identity)?;
        canvas.raw("-desc\">")?;
        canvas.escaped(&view.description)?;
        canvas.raw("</desc><g id=\"")?;
        canvas.escaped(&identity)?;
        canvas.raw("-geometry\">")?;
        Ok(canvas)
    }
    fn surface(
        view: &'a View,
        prefix: &'a str,
        (width, height): (u32, u32),
        out: Text,
        cancel: &'a dyn Cancellation,
        mode: DrawMode<'a>,
    ) -> Self {
        Self {
            view,
            mode,
            prefix,
            width,
            height,
            out,
            cancel,
            nodes: Vec::new(),
            paths: Vec::new(),
            delta: None,
            identity: String::new(),
            markers: [false; MARKERS.len()],
        }
    }

    /// The map translates each symbol in the outer SVG. Its own coordinates
    /// stay local. The link can point to a different view from the paint.
    pub(super) fn case_symbol(
        out: Text,
        view: &'a View,
        prefix: &'a str,
        colors: &'a super::palette::ViewColors,
        node: &Node,
        bounds: Rect,
        cancel: &'a dyn Cancellation,
    ) -> Result<Text> {
        let frame = colors
            .frames
            .first()
            .ok_or_else(|| invalid("missing case paint"))?;
        let mode = DrawMode {
            views: &[],
            preview: false,
            colors: Some((colors, frame)),
            arrangement: 0,
            fitted: false,
        };
        let mut canvas = Self::surface(view, prefix, (8192, 8192), out, cancel, mode);
        super::assurance::draw(&mut canvas, node, bounds, &node.id)?;
        Ok(canvas.out)
    }

    /// Name a marker for a connector and remember to define it.
    pub(super) fn marker_reference(&mut self, marker: Marker) -> Result<()> {
        let Some(index) = MARKERS
            .iter()
            .position(|(name, _, _)| *name == marker.name())
        else {
            return Err(invalid("connector end has no marker"));
        };
        self.markers[index] = true;
        let identity = self.identity.clone();
        self.escaped(&identity)?;
        self.raw("-")?;
        self.raw(MARKERS[index].0)
    }
    pub(super) fn checkpoint(&self) -> Result<()> {
        crate::check(self.cancel)
    }
    pub fn raw(&mut self, markup: &str) -> Result<()> {
        crate::check(self.cancel)?;
        self.out.raw(markup)
    }
    pub fn escaped(&mut self, text: &str) -> Result<()> {
        self.out.escaped(text)
    }
    fn content(&mut self, text: &str) -> Result<()> {
        self.out.content(text)
    }
    pub fn number(&mut self, value: f64) -> Result<()> {
        self.out.number(value)
    }
    pub fn text(&mut self, x: f64, y: f64, text: &str, role: &str, anchor: &str) -> Result<()> {
        self.positioned_text(Point { x, y }, text, role, anchor, None, None)
    }

    fn positioned_text(
        &mut self,
        Point { x, y }: Point,
        text: &str,
        role: &str,
        anchor: &str,
        measure: Option<f64>,
        size: Option<&str>,
    ) -> Result<()> {
        if !matches!(role, "name" | "technical" | "group" | "label" | "prose")
            || !matches!(anchor, "start" | "middle" | "end")
        {
            return Err(invalid("unknown diagram text role"));
        }
        if !(0.0..=f64::from(self.width)).contains(&x)
            || !(0.0..=f64::from(self.height)).contains(&y)
        {
            return Err(invalid("diagram text outside canvas"));
        }
        if text.is_empty() {
            return Ok(());
        }
        self.raw("<text x=\"")?;
        self.number(x)?;
        self.raw("\" y=\"")?;
        self.number(y)?;
        self.raw("\" class=\"rgd-")?;
        self.raw(role)?;
        if let Some(width) = measure {
            self.raw("\" data-title-width=\"")?;
            self.number(width)?;
        }
        if let Some(size) = size {
            self.raw("\" data-rgd-size=\"")?;
            self.raw(size)?;
        }
        if anchor != "start" {
            self.raw("\" text-anchor=\"")?;
            self.raw(anchor)?;
        }
        self.raw("\">")?;
        self.content(text)?;
        self.raw("</text>")
    }
    fn rectangle(&mut self, bounds: Rect, class: &str, radius: f64, record: bool) -> Result<()> {
        if bounds.width < 0.0 || bounds.height < 0.0 {
            return Err(invalid("negative diagram rectangle"));
        }
        if bounds.height == 0.0 || bounds.width == 0.0 {
            self.raw("<line x1=\"")?;
            self.number(bounds.x)?;
            self.raw("\" y1=\"")?;
            self.number(bounds.y)?;
            self.raw("\" x2=\"")?;
            self.number(bounds.right())?;
            self.raw("\" y2=\"")?;
            self.number(bounds.bottom())?;
        } else {
            self.raw("<rect x=\"")?;
            self.number(bounds.x)?;
            self.raw("\" y=\"")?;
            self.number(bounds.y)?;
            self.raw("\" width=\"")?;
            self.number(bounds.width)?;
            self.raw("\" height=\"")?;
            self.number(bounds.height)?;
            self.raw("\" rx=\"")?;
            self.number(radius)?;
        }
        self.raw("\" class=\"")?;
        self.escaped(class)?;
        self.raw("\"")?;
        if record {
            self.raw(" data-role=\"bounds\"")?;
        }
        self.raw("/>")
    }
    pub fn rect(&mut self, bounds: Rect, class: &str, radius: f64) -> Result<()> {
        self.rectangle(bounds, class, radius, false)
    }
    pub fn bounds(&mut self, bounds: Rect, class: &str, radius: f64) -> Result<()> {
        self.rectangle(bounds, class, radius, true)
    }
    pub fn zone(&mut self, id: &str, label: &str, bounds: Rect, dashed: bool) -> Result<()> {
        self.raw("<g data-zone=\"")?;
        self.escaped(id)?;
        self.raw("\">")?;
        self.rect(
            bounds,
            if dashed {
                "rgd-zone rgd-boundary"
            } else {
                "rgd-zone"
            },
            6.0,
        )?;
        self.text(bounds.x + 16.0, bounds.y + 24.0, label, "group", "start")?;
        self.raw("</g>")
    }
    /// A group frame whose title wraps inside it. `title` is the reserved text box.
    pub(super) fn frame(
        &mut self,
        id: &str,
        label: &str,
        bounds: Rect,
        title: Rect,
        dashed: bool,
    ) -> Result<()> {
        self.raw("<g data-zone=\"")?;
        self.escaped(id)?;
        self.raw("\">")?;
        self.rect(
            bounds,
            if dashed {
                "rgd-zone rgd-boundary"
            } else {
                "rgd-zone"
            },
            6.0,
        )?;
        if !label.is_empty() {
            self.label_lines(title, label, "group", 4)?;
        }
        self.raw("</g>")
    }
    pub fn node_open(&mut self, node: &Node, suffix: &str) -> Result<()> {
        self.node_open_named(node, suffix, None)
    }
    pub(super) fn node_challenge(&self, node: &Node, defeated: bool) -> Option<&'static str> {
        Self::challenge_mark(self.view, node, defeated)
    }
    pub(super) fn challenge_mark(view: &View, node: &Node, defeated: bool) -> Option<&'static str> {
        let mut mark = None;
        for edge in view
            .edges
            .iter()
            .filter(|e| e.from == node.id && e.relation == Relation::Challenges)
        {
            if defeated || edge.defeated {
                mark = Some("Defeated challenge");
            } else {
                let answered = view.edges.iter().any(|e| e.id == edge.to && e.defeated)
                    || view
                        .nodes
                        .iter()
                        .any(|n| n.id == edge.to && n.data.case().is_some_and(|c| c.defeated));
                if !answered {
                    return Some("Open challenge");
                }
            }
        }
        mark
    }
    /// Open a node whose accessible name is composed by its layout.
    pub(super) fn node_open_titled(&mut self, node: &Node, title: &str) -> Result<()> {
        self.node_open_named(node, "", Some(title))
    }
    fn node_open_named(&mut self, node: &Node, suffix: &str, title: Option<&str>) -> Result<()> {
        if self.mode.preview {
            self.raw("<g class=\"rgd-node\" data-node=\"")?;
        } else {
            self.raw("<a class=\"rgd-node\" href=\"#")?;
            self.escaped(self.prefix)?;
            self.raw("-node-")?;
            self.escaped(&node.id)?;
            self.raw("\" data-node=\"")?;
        }
        self.escaped(&node.id)?;
        self.raw("\"")?;
        if !suffix.is_empty() {
            self.raw(" data-variant=\"")?;
            self.escaped(suffix)?;
            self.raw("\"")?;
        }
        self.paint_attribute(super::palette::Target::Node, &node.id)?;
        self.raw("><title>")?;
        self.content(title.unwrap_or(&node.label))?;
        if !node.description.is_empty() {
            self.raw(", ")?;
            self.content(&node.description)?;
        }
        self.raw("</title>")
    }
    pub fn node_close(&mut self) -> Result<()> {
        self.raw(if self.mode.preview { "</g>" } else { "</a>" })
    }
    pub(super) fn paint_attribute(&mut self, kind: super::palette::Target, id: &str) -> Result<()> {
        if let Some(index) = self.mode.paint(kind, id) {
            self.raw(" data-rgd-paint=\"")?;
            self.raw(&index.to_string())?;
            self.raw("\"")?;
        }
        if self.mode.colors.is_some_and(|(_, frame)| {
            frame
                .selection
                .as_ref()
                .is_some_and(|s| s.matches(kind, id))
        }) {
            self.raw(" data-selected=\"\"")?;
        }
        let related =
            self.mode
                .colors
                .and_then(|(_, frame)| frame.selection.as_ref())
                .is_some_and(|selection| match (kind, selection) {
                    (
                        super::palette::Target::Edge,
                        super::palette::Selection::Node { id: selected },
                    ) => self.view.edges.iter().any(|edge| {
                        edge.id == id && (edge.from == *selected || edge.to == *selected)
                    }),
                    (
                        super::palette::Target::Node,
                        super::palette::Selection::Edge { id: selected },
                    ) => self
                        .view
                        .edges
                        .iter()
                        .any(|edge| edge.id == *selected && (edge.from == id || edge.to == id)),
                    (
                        super::palette::Target::Node,
                        super::palette::Selection::Node { id: selected },
                    ) => {
                        id != selected
                            && self.view.edges.iter().any(|edge| {
                                (edge.from == *selected && edge.to == id)
                                    || (edge.to == *selected && edge.from == id)
                            })
                    }
                    _ => false,
                });
        if related {
            self.raw(if kind == super::palette::Target::Edge {
                " data-relation-focus=\"\""
            } else {
                " data-near-focus=\"\""
            })?;
        }
        Ok(())
    }
    pub(super) fn edge_open(&mut self, id: &str) -> Result<()> {
        if self.mode.preview {
            self.raw("<g>")
        } else {
            self.raw("<a class=\"rgd-edge-select\" href=\"#")?;
            self.escaped(self.prefix)?;
            self.raw("-edge-")?;
            self.escaped(id)?;
            self.raw("\" data-rgd-select-kind=\"edge\" data-rgd-select-id=\"")?;
            self.escaped(id)?;
            self.raw("\" aria-label=\"Relationship ")?;
            self.escaped(id)?;
            self.raw("\">")
        }
    }
    pub(super) fn edge_close(&mut self) -> Result<()> {
        self.raw(if self.mode.preview { "</g>" } else { "</a>" })
    }
    pub(super) fn edge_label_open(&mut self, id: &str) -> Result<()> {
        self.raw("<g data-edge-label=\"")?;
        self.escaped(id)?;
        self.raw("\"")?;
        self.paint_attribute(super::palette::Target::Edge, id)?;
        self.raw(">")
    }
    pub(super) fn edge_group_open(&mut self, id: &str) -> Result<()> {
        self.edge_open(id)?;
        self.raw("<g data-edge=\"")?;
        self.escaped(id)?;
        self.raw("\"")?;
        self.paint_attribute(super::palette::Target::Edge, id)?;
        self.raw(">")
    }
    pub(super) fn edge_group_close(&mut self) -> Result<()> {
        self.raw("</g>")?;
        self.edge_close()
    }
    pub(super) fn finish_node(&mut self, node: &Node, bounds: Rect) -> Result<()> {
        self.node_close()?;
        self.record_node(&node.id, bounds, None)
    }
    /// A title can occupy just one column of a row or overhang a narrow bar.
    /// Pass its actual measure to the editable publication frames.
    pub(super) fn name(
        &mut self,
        x: f64,
        y: f64,
        value: &str,
        width: f64,
        anchor: &str,
    ) -> Result<()> {
        self.positioned_text(Point { x, y }, value, "name", anchor, Some(width), None)
    }
    pub(super) fn name_sized(
        &mut self,
        x: f64,
        y: f64,
        value: &str,
        width: f64,
        anchor: &str,
        size: Option<&str>,
    ) -> Result<()> {
        self.positioned_text(Point { x, y }, value, "name", anchor, Some(width), size)
    }
    /// Native geometry only. All path coordinates are computed by the layout.
    pub(super) fn shape_path(
        &mut self,
        data: &str,
        class: &str,
        dashed: bool,
        end: Marker,
    ) -> Result<()> {
        self.patterned_path(data, class, dashed.then_some("5 4"), end)
    }
    pub(super) fn patterned_path(
        &mut self,
        data: &str,
        class: &str,
        pattern: Option<&str>,
        end: Marker,
    ) -> Result<()> {
        self.raw("<path class=\"")?;
        self.escaped(class)?;
        self.raw("\" d=\"")?;
        self.escaped(data)?;
        self.raw("\"")?;
        if let Some(dashes) = pattern {
            self.raw(" stroke-dasharray=\"")?;
            self.escaped(dashes)?;
            self.raw("\"")?;
        }
        if !matches!(end, Marker::None) {
            self.raw(" marker-end=\"url(#")?;
            self.marker_reference(end)?;
            self.raw(")\"")?;
        }
        self.raw("/>")
    }
    /// Single source for the drawn and reported corners of prescribed routes.
    pub(super) fn polyline(
        &mut self,
        edge: Option<&Edge>,
        corners: &[(f64, f64)],
        dashed: bool,
        end: Marker,
    ) -> Result<()> {
        use std::fmt::Write as _;
        let mut path = String::new();
        let mut points = Vec::new();
        for &(x, y) in corners {
            let op = if points.is_empty() { 'M' } else { 'L' };
            let _ = write!(path, "{op}{x} {y}");
            points.push(Point { x, y });
        }
        if let Some(e) = edge {
            self.edge_group_open(&e.id)?;
        }
        self.shape_path(&path, "rgd-connector rgd-muted", dashed, end)?;
        if let Some(e) = edge {
            self.edge_group_close()?;
            self.record_path(
                &e.id,
                "orthogonal",
                json!({"points":points, "labels":[], "bridges":false}),
            )?;
        }
        Ok(())
    }
    pub(super) fn circle(&mut self, cx: f64, cy: f64, r: f64, class: &str) -> Result<()> {
        self.raw(&format!(
            r#"<circle cx="{cx}" cy="{cy}" r="{r}" class="{class}"/>"#
        ))
    }
    pub(super) fn ellipse(
        &mut self,
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
        class: &str,
    ) -> Result<()> {
        self.raw(&format!(
            r#"<ellipse cx="{cx}" cy="{cy}" rx="{rx}" ry="{ry}" class="{class}"/>"#
        ))
    }
    pub fn basic_node(
        &mut self,
        node: &Node,
        b: Rect,
        shape: Shape,
        tag: &str,
        badge: Option<&str>,
    ) -> Result<()> {
        self.headed_node(node, b, shape, tag, badge, None)
    }
    /// A card with an optional heading line above its name, such as the step a
    /// data-flow node belongs to. The heading wraps like the name does.
    pub(super) fn headed_node(
        &mut self,
        node: &Node,
        b: Rect,
        shape: Shape,
        tag: &str,
        badge: Option<&str>,
        heading: Option<&str>,
    ) -> Result<()> {
        let diamond = matches!(shape, Shape::Diamond | Shape::Merge);
        let content = if diamond {
            Rect {
                x: b.x + b.width / 4.0,
                y: b.y + b.height / 4.0,
                width: b.width / 2.0,
                height: b.height / 2.0,
            }
        } else {
            Rect {
                x: b.x + 16.0,
                y: b.y + 12.0,
                width: b.width - 32.0,
                height: b.height - 24.0,
            }
        };
        let badge_width = badge.map_or(0.0, |value| text::width(value, 8.0) + 12.0);
        let icon = glyph(node);
        let tag_lines = match heading {
            Some(heading) => text::lines(
                heading,
                content.width - badge_width - if icon.is_some() { ICON_GUTTER } else { 0.0 },
                8.0,
                3,
            )?,
            None if tag.is_empty() || icon.is_some() => Vec::new(),
            None => text::lines(tag, content.width - badge_width, 8.0, 2)?,
        };
        // A typed node without a badge or heading is a chip: its icon sits in a
        // left gutter beside the name, so the box holds no empty header row.
        let compact = icon.is_some() && badge.is_none() && heading.is_none() && !diamond;
        let gutter = if compact { ICON_GUTTER } else { 0.0 };
        let names = text::lines(&node.label, content.width - gutter, 12.0, 3)?;
        let technical = text::lines(&node.technical, content.width - gutter, 9.0, 3)?;
        let header = if compact || (tag_lines.is_empty() && badge.is_none() && icon.is_none()) {
            0.0
        } else {
            tag_lines.len().max(1) as f64 * 16.0 + 4.0
        };
        let name_height = names.len() as f64 * 20.0;
        let technical_height = if technical.is_empty() {
            0.0
        } else {
            8.0 + technical.len() as f64 * 16.0
        };
        let footer = if node.child.is_some() { 20.0 } else { 0.0 };
        if header + name_height + technical_height + footer > content.height + 0.1 {
            return Err(invalid(
                "node text, technical label and child link need separate readable bands; choose fit or split the view",
            ));
        }
        // Without a header row the text block is centred, so a card stretched to
        // its rank keeps even margins.
        let top = content.y
            + if header == 0.0 {
                ((content.height - footer - name_height - technical_height) / 2.0).max(0.0)
            } else {
                header
            };
        self.node_open(node, "")?;
        let class = if node.focal {
            "rgd-box rgd-focal"
        } else {
            match &node.data {
                NodeData::Component {
                    role: Role::External,
                } => "rgd-box rgd-external",
                NodeData::Component {
                    role: Role::Optional,
                } => "rgd-box rgd-optional",
                NodeData::Component {
                    role: Role::Boundary,
                } => "rgd-box rgd-boundary",
                NodeData::Component { role: Role::Input } => "rgd-box rgd-input",
                NodeData::Component { role: Role::Store } => "rgd-box rgd-store",
                NodeData::State { .. } => "rgd-box rgd-state",
                _ => "rgd-box",
            }
        };
        match shape {
            Shape::Diamond | Shape::Merge => {
                self.raw("<path data-role=\"bounds\" class=\"")?;
                self.raw(class)?;
                self.raw("\" d=\"M")?;
                for (i, p) in [
                    Point { x: b.cx(), y: b.y },
                    Point {
                        x: b.right(),
                        y: b.cy(),
                    },
                    Point {
                        x: b.cx(),
                        y: b.bottom(),
                    },
                    Point { x: b.x, y: b.cy() },
                ]
                .iter()
                .enumerate()
                {
                    if i > 0 {
                        self.raw(" L")?;
                    }
                    self.number(p.x)?;
                    self.raw(" ")?;
                    self.number(p.y)?;
                }
                self.raw(" Z\"/>")?;
            }
            _ => self.bounds(
                b,
                class,
                if matches!(shape, Shape::Round | Shape::Start | Shape::End) {
                    b.height.min(32.0) / 2.0
                } else {
                    6.0
                },
            )?,
        }
        if shape == Shape::End {
            self.rect(
                Rect {
                    x: b.x + 4.0,
                    y: b.y + 4.0,
                    width: b.width - 8.0,
                    height: b.height - 8.0,
                },
                "rgd-terminal",
                12.0,
            )?;
        }
        if let Some(glyph) = icon.filter(|_| !diamond) {
            let (x, y) = (content.x, if compact { top + 3.0 } else { content.y });
            match glyph {
                Glyph::Stroke(path) => {
                    self.raw("<g class=\"rgd-type-icon\" role=\"img\" aria-label=\"")?;
                    self.escaped(tag)?;
                    self.raw("\" transform=\"translate(")?;
                    self.number(x)?;
                    self.raw(" ")?;
                    self.number(y)?;
                    self.raw(")\"><title>")?;
                    self.escaped(tag)?;
                    self.raw("</title><path d=\"")?;
                    self.raw(path)?;
                    self.raw("\"/></g>")?;
                }
                // Shared Carbon set: unchanged bodies on their own 32-unit grid.
                Glyph::Carbon(icon) => {
                    self.raw("<g class=\"rgd-kind-icon\" role=\"img\" aria-label=\"")?;
                    self.escaped(tag)?;
                    self.raw("\"><title>")?;
                    self.escaped(tag)?;
                    self.raw("</title>")?;
                    self.raw(&icon.placed("rgd-kind-glyph", x - 1.0, y - 1.0, 16.0))?;
                    self.raw("</g>")?;
                }
            }
        }
        for (i, line) in tag_lines.iter().enumerate() {
            self.text(
                content.x
                    + if heading.is_some() && icon.is_some() {
                        ICON_GUTTER
                    } else {
                        0.0
                    },
                content.y + 9.0 + i as f64 * 16.0,
                line,
                "label",
                "start",
            )?;
        }
        if let Some(badge) = badge {
            self.text(content.right(), content.y + 8.0, badge, "label", "end")?;
        }
        // A decision reads from its centre; cards read from their left edge.
        let (origin, anchor) = if diamond {
            (content.cx(), "middle")
        } else {
            (content.x + gutter, "start")
        };
        let mut y = top;
        for line in names {
            self.text(origin, y + 13.0, &line, "name", anchor)?;
            y += 20.0;
        }
        if !technical.is_empty() {
            y += 8.0;
        }
        for line in technical {
            self.text(origin, y + 10.0, &line, "technical", anchor)?;
            y += 16.0;
        }
        if node.child.is_some() {
            self.text(
                content.right(),
                content.bottom() - 4.0,
                "DETAIL",
                "label",
                "end",
            )?;
        }
        self.node_close()?;
        self.record_node(&node.id, b, None)
    }
    pub fn label_lines(
        &mut self,
        bounds: Rect,
        text: &str,
        role: &str,
        max_lines: usize,
    ) -> Result<()> {
        let size = match role {
            "name" | "prose" => 12.0,
            "group" => 14.0,
            "technical" => 9.0,
            "label" => 8.0,
            _ => return Err(invalid("unknown text role")),
        };
        let line_height = if size >= 12.0 { 20.0 } else { 16.0 };
        let lines = text::lines(text, bounds.width, size, max_lines)?;
        if lines.len() as f64 * line_height > bounds.height + 0.1 {
            return Err(invalid("diagram text does not fit its allocated height"));
        }
        for (index, line) in lines.iter().enumerate() {
            self.text(
                bounds.x,
                bounds.y + size + index as f64 * line_height,
                line,
                role,
                "start",
            )?;
        }
        Ok(())
    }
    /// Write routes solved for this canvas by a planner.
    pub(super) fn connect_solved(
        &mut self,
        routes: &[Route<'_>],
        solution: &routing::Solution,
    ) -> Result<()> {
        routing::emit(self, routes, &[], solution)
    }
    pub fn connect(&mut self, placements: &[Placed<'_>], routes: &[Route<'_>]) -> Result<()> {
        routing::draw(
            self,
            placements,
            routes,
            &[],
            self.width as f64,
            self.height as f64 - 64.0,
        )
    }
    pub fn connect_delta(
        &mut self,
        placements: &[Placed<'_>],
        routes: &[Route<'_>],
        metadata: &[DeltaPath<'_>],
    ) -> Result<()> {
        let width = placements
            .iter()
            .map(|p| p.bounds.right())
            .fold(0.0, f64::max)
            + 48.0;
        let height = placements
            .iter()
            .map(|p| p.bounds.bottom())
            .fold(0.0, f64::max)
            + 48.0;
        routing::draw(self, placements, routes, metadata, width, height)
    }
    pub fn record_node(&mut self, id: &str, bounds: Rect, variant: Option<&str>) -> Result<()> {
        if self.nodes.len() >= 64 {
            return Err(Error::limit("diagram node geometry"));
        }
        if [bounds.x, bounds.y, bounds.width, bounds.height]
            .iter()
            .any(|n| !n.is_finite() || *n < 0.0)
            || bounds.width == 0.0
            || bounds.height == 0.0
            || bounds.right() > self.width as f64 + 0.001
            || bounds.bottom() > self.height as f64 + 0.001
        {
            return Err(invalid("node geometry exceeds the declared canvas"));
        }
        // Only a named drawing contributes to the focused geometry receipt.
        if self.identity.is_empty() {
            return Ok(());
        }
        // The native control schema admits exact integers, not floating-point types.
        // Hundredth-pixel units match the shared SVG writer's two-decimal precision.
        let fixed = |value: f64| (value * 100.0).round() as u64;
        self.nodes.push(json!({"id":id,"bounds":{"unit":"hundredth_px","x":fixed(bounds.x),
            "y":fixed(bounds.y),"width":fixed(bounds.width),"height":fixed(bounds.height)},"variant":variant}));
        Ok(())
    }
    pub fn record_path(&mut self, id: &str, kind: &str, data: Value) -> Result<()> {
        if self.paths.len() >= 128 {
            return Err(Error::limit("diagram path geometry"));
        }
        if kind == "delta" {
            self.delta = Some(data.clone());
        }
        self.paths.push(json!({"id":id,"kind":kind,"data":data}));
        Ok(())
    }
    pub fn legend(&mut self, items: &[(&str, &str)]) -> Result<()> {
        self.legend_strip(items, self.height as f64 - 64.0, 40.0, 2)
    }
    fn legend_strip(
        &mut self,
        items: &[(&str, &str)],
        top: f64,
        inset: f64,
        rows: usize,
    ) -> Result<()> {
        let mut y = top + 24.0;
        let mut x = inset;
        let mut row = 1;
        self.rect(
            Rect {
                x: inset,
                y: top,
                width: self.width as f64 - 2.0 * inset,
                height: 0.0,
            },
            "rgd-rule",
            0.0,
        )?;
        for (label, role) in items {
            let length = legend_item(label);
            if length - LEGEND_GAP > self.width as f64 - 2.0 * inset {
                return Err(invalid(
                    "legend item exceeds view width; choose fit or a concise legend label",
                ));
            }
            if x > inset && x + length - LEGEND_GAP > self.width as f64 - inset {
                x = inset;
                y += 24.0;
                row += 1;
            }
            if row > rows {
                return Err(invalid(
                    "legend exceeds its two-row bottom strip; choose fit",
                ));
            }
            let (tone, dashed, start, end) = match *role {
                "inheritance" => ("rgd-muted", false, Marker::None, Marker::Triangle),
                "realization" => ("rgd-muted", true, Marker::None, Marker::Triangle),
                "composition" => ("rgd-muted", false, Marker::None, Marker::FilledDiamond),
                "aggregation" => ("rgd-muted", false, Marker::None, Marker::Diamond),
                "association" => ("rgd-muted", false, Marker::None, Marker::Open),
                "dependency" => ("rgd-muted", true, Marker::None, Marker::Open),
                "muted" | "rgd-muted" => ("rgd-muted", false, Marker::None, Marker::Arrow),
                "accent" | "rgd-accent" => ("rgd-accent", false, Marker::None, Marker::Arrow),
                "link" | "rgd-link" => ("rgd-link", false, Marker::None, Marker::Arrow),
                "soft" | "rgd-soft" => ("rgd-soft", true, Marker::None, Marker::Open),
                "dashed" => ("rgd-muted", true, Marker::None, Marker::None),
                _ => return Err(invalid("unknown diagram legend grammar")),
            };
            self.raw("<path class=\"rgd-connector ")?;
            self.raw(tone)?;
            self.raw("\"")?;
            if dashed {
                self.raw(" stroke-dasharray=\"5 4\"")?;
            }
            for (position, marker) in [("start", start), ("end", end)] {
                if matches!(marker, Marker::None) {
                    continue;
                }
                self.raw(" marker-")?;
                self.raw(position)?;
                self.raw("=\"url(#")?;
                self.marker_reference(marker)?;
                self.raw(")\"")?;
            }
            self.raw(" d=\"M")?;
            self.number(x)?;
            self.raw(" ")?;
            self.number(y - 4.0)?;
            self.raw(" H")?;
            self.number(x + 28.0)?;
            self.raw("\"/>")?;
            self.text(x + 40.0, y, label, "technical", "start")?;
            x += length;
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<Drawing> {
        self.raw("</g>")?;
        if self.markers.contains(&true) {
            self.raw("<defs>")?;
            let identity = self.identity.clone();
            for (index, (id, path, filled)) in MARKERS.iter().enumerate() {
                if !self.markers[index] {
                    continue;
                }
                self.raw("<marker id=\"")?;
                self.escaped(&identity)?;
                self.raw("-")?;
                self.raw(id)?;
                self.raw("\" markerWidth=\"10\" markerHeight=\"10\" refX=\"8\" refY=\"4\" orient=\"auto-start-reverse\" markerUnits=\"userSpaceOnUse\"><path d=\"")?;
                self.raw(path)?;
                self.raw(if *filled {
                    "\" fill=\"context-stroke\" stroke=\"context-stroke\"/>"
                } else {
                    "\" fill=\"var(--rgd-paper)\" stroke=\"context-stroke\"/>"
                })?;
                self.raw("</marker>")?;
            }
            self.raw("</defs>")?;
        }
        self.raw("</svg>")?;
        let mut geometry = json!({"width":self.width,"height":self.height,"kind":self.view.layout.kind(),"nodes":self.nodes,"paths":self.paths});
        if let Some(delta) = self.delta {
            geometry["delta"] = delta;
        }
        Ok(Drawing {
            fitted: self.mode.fitted,
            readings: None,
            svg: self.out.finish(),
            geometry,
        })
    }
}
fn line_count(value: &str, available: f64, size: f64) -> usize {
    let mut count = 0;
    for paragraph in value.split('\n') {
        let mut occupied = 0.0;
        for word in paragraph.split_whitespace() {
            let width = text::width(word, size);
            let separator = if occupied == 0.0 {
                0.0
            } else {
                text::width(" ", size)
            };
            if occupied > 0.0 && occupied + separator + width > available + 0.01 {
                count += 1;
                occupied = width;
            } else {
                occupied += separator + width;
            }
        }
        if occupied > 0.0 {
            count += 1;
        }
    }
    count
}
const LEGEND_GAP: f64 = 24.0;
fn legend_item(label: &str) -> f64 {
    text::width(label, 9.0) + 40.0 + LEGEND_GAP
}
const ICON_GUTTER: f64 = 20.0;
#[derive(Clone, Copy)]
enum Glyph {
    Stroke(&'static str),
    Carbon(&'static crate::icons::Icon),
}
pub(super) fn role_path(role: Role) -> &'static str {
    match role {
        Role::Backend => "M1 1h12v5H1z M1 9h12v4H1z M3 3h2 M3 11h2",
        Role::Input => "M1 7h8 M6 4l3 3-3 3 M10 1h3v12h-3",
        Role::Store => "M1 3c0-3 12-3 12 0s-12 3-12 0v8c0 3 12 3 12 0V3 M1 7c0 3 12 3 12 0",
        Role::External => "M8 1h5v5 M13 1L6 8 M6 1H1v12h12V8",
        Role::Optional => "M1 5V1h4 M9 1h4v4 M13 9v4H9 M5 13H1V9",
        Role::Boundary => "M7 1l6 2v4c0 3-2 5-6 7-4-2-6-4-6-7V3z M4 7h6",
    }
}
/// The kind mark drawn beside a node name. Terminal outcomes use the shared
/// Carbon set; component roles keep their six local strokes until that set
/// carries equivalents.
fn glyph(node: &Node) -> Option<Glyph> {
    match &node.data {
        NodeData::Component { role } => Some(Glyph::Stroke(role_path(*role))),
        NodeData::State {
            band: StateBand::Success,
        } => Some(Glyph::Carbon(&crate::icons::CHECKMARK)),
        NodeData::State {
            band: StateBand::Failure,
        } => Some(Glyph::Carbon(&crate::icons::CLOSE)),
        NodeData::State {
            band: StateBand::Cancelled,
        } => Some(Glyph::Carbon(&crate::icons::ERROR_OUTLINE)),
        _ => None,
    }
}
pub fn basic_size(node: &Node, fan: usize) -> (f64, f64) {
    sized(node, fan, false)
}
/// A card that follows its text. `measure` is the widest line before the name
/// or technical text wraps; `tag` is the header label drawn by `basic_node`,
/// and `badge` reserves the header row a corner badge shares with the icon.
pub(super) fn card(
    node: &Node,
    tag: &str,
    badge: Option<&str>,
    heading: Option<&str>,
    measure: f64,
) -> (f64, f64) {
    if node.data.case().is_some() {
        return super::assurance::size(node, tag, measure);
    }
    let diamond = matches!(node.data, NodeData::Decision {} | NodeData::Merge {});
    let icon = glyph(node).is_some() && !diamond;
    let compact = icon && badge.is_none() && heading.is_none();
    let gutter = if compact { ICON_GUTTER } else { 0.0 };
    let mut measure = if diamond {
        (measure * 0.7).max(72.0)
    } else {
        measure
    };
    // Three lines each for the name and the technical text are the readable
    // budget; a longer text widens its card instead of being refused.
    let (mut name_width, mut name_count) = text::fit(&node.label, measure, 12.0);
    let (mut technical_width, mut technical_count) =
        text::fit(&node.technical, measure.max(name_width), 9.0);
    // Authored line breaks beyond the budget cannot be widened away; drawing refuses those.
    while (name_count > 3 || technical_count > 3) && measure < 2048.0 {
        measure = (measure * 1.2).ceil();
        (name_width, name_count) = text::fit(&node.label, measure, 12.0);
        (technical_width, technical_count) =
            text::fit(&node.technical, measure.max(name_width), 9.0);
    }
    let badge_width = badge.map_or(0.0, |value| text::width(value, 8.0) + 12.0);
    let header_width = if let Some(heading) = heading {
        text::fit(heading, measure, 8.0).0 + badge_width + if icon { ICON_GUTTER } else { 0.0 }
    } else if icon && !compact {
        14.0 + badge_width
    } else if tag.is_empty() || icon {
        badge_width
    } else {
        tag.split_whitespace()
            .map(|word| text::width(word, 8.0))
            .fold(0.0, f64::max)
            + badge_width
    };
    let content = (name_width.max(technical_width) + gutter)
        .max(header_width)
        .max(24.0);
    let available = content - gutter;
    let name_lines = line_count(&node.label, available, 12.0);
    let technical_lines = line_count(&node.technical, available, 9.0);
    let header = if let Some(heading) = heading {
        line_count(
            heading,
            content - badge_width - if icon { ICON_GUTTER } else { 0.0 },
            8.0,
        )
        .max(1) as f64
            * 16.0
            + 4.0
    } else if compact || (tag.is_empty() && badge.is_none() && !icon) || diamond && badge.is_none()
    {
        0.0
    } else {
        let lines = if tag.is_empty() || icon {
            1
        } else {
            line_count(tag, content - badge_width, 8.0).max(1)
        };
        lines as f64 * 16.0 + 4.0
    };
    let body = header
        + name_lines as f64 * 20.0
        + if technical_lines == 0 {
            0.0
        } else {
            8.0 + technical_lines as f64 * 16.0
        }
        + if node.child.is_some() { 20.0 } else { 0.0 };
    let grid = |value: f64| (value / 4.0).ceil() * 4.0;
    if diamond {
        // The inscribed text box takes half of each diagonal.
        (
            grid((content + 12.0) * 2.0),
            grid((body + 4.0) * 2.0).max(64.0),
        )
    } else {
        (grid(content + 32.0).max(72.0), grid(body + 24.0).max(48.0))
    }
}
/// `badge` reserves the header row that a corner badge shares with the icon.
pub fn sized(node: &Node, fan: usize, badge: bool) -> (f64, f64) {
    let diamond = matches!(node.data, NodeData::Decision {} | NodeData::Merge {});
    let compact = matches!(node.data, NodeData::Component { .. }) && !badge;
    let gutter = if compact { ICON_GUTTER } else { 0.0 };
    let mut width = if compact { 96.0_f64 } else { 160.0_f64 };
    let longest = node
        .label
        .split_whitespace()
        .map(|word| text::width(word, 12.0))
        .chain(
            node.technical
                .split_whitespace()
                .map(|word| text::width(word, 9.0)),
        )
        .fold(0.0, f64::max);
    let preferred = text::width(&node.label, 12.0)
        .max(text::width(&node.technical, 9.0))
        .min(240.0)
        .max(longest);
    width = width.max(if diamond {
        preferred * 2.0
    } else {
        preferred + 32.0 + gutter
    });
    // Component cards draw a type icon, never their ID, so a long stable ID
    // reserves no width. The 160px floor already holds an icon and a badge.
    width = (width / 4.0).ceil() * 4.0;
    let available = if diamond {
        width / 2.0
    } else {
        width - 32.0 - gutter
    };
    let name_lines = line_count(&node.label, available, 12.0);
    let technical_lines = line_count(&node.technical, available, 9.0);
    let content = if compact { 0.0 } else { 20.0 }
        + name_lines as f64 * 20.0
        + if technical_lines == 0 {
            0.0
        } else {
            8.0 + technical_lines as f64 * 16.0
        }
        + if node.child.is_some() { 20.0 } else { 0.0 };
    let height = (if diamond {
        content * 2.0
    } else {
        content + 24.0
    })
    .max((fan as f64 + 1.0) * 16.0);
    (width, (height / 4.0).ceil() * 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::NeverCancel;

    fn view() -> View {
        serde_json::from_value(
            json!({"id":"canvas","title":"Canvas","description":"Synthetic drawing fixture",
            "layout":{"kind":"architecture"},"nodes":[]}),
        )
        .unwrap()
    }

    #[test]
    fn basic_nodes_refuse_text_collision_instead_of_cropping() {
        let view = view();
        let limits = Limits::bounded();
        let node: Node = serde_json::from_value(
            json!({"id":"reader","label":"Read the complete source description",
            "technical":"versioned-source-v1 / checksum", "child":"detail"}),
        )
        .unwrap();
        let (width, height) = basic_size(&node, 2);
        let mut out = Canvas::new(&view, "fit", 960, 600, &limits, &NeverCancel).unwrap();
        out.basic_node(
            &node,
            Rect {
                x: 64.0,
                y: 96.0,
                width,
                height,
            },
            Shape::Box,
            "COMPONENT",
            None,
        )
        .unwrap();
        let mut too_small = Canvas::new(&view, "small", 960, 600, &limits, &NeverCancel).unwrap();
        assert!(
            too_small
                .basic_node(
                    &node,
                    Rect {
                        x: 64.0,
                        y: 96.0,
                        width,
                        height: 48.0
                    },
                    Shape::Box,
                    "COMPONENT",
                    None
                )
                .is_err()
        );
    }

    #[test]
    fn diamond_sizing_keeps_complete_labels_inside_the_safe_content_band() {
        let view = view();
        let limits = Limits::bounded();
        let node: Node = serde_json::from_value(
            json!({"id":"decision","label":"Are all descriptions present?",
            "data":{"kind":"decision"}}),
        )
        .unwrap();
        let (width, height) = basic_size(&node, 3);
        let mut out = Canvas::new(&view, "decision", 960, 600, &limits, &NeverCancel).unwrap();
        out.basic_node(
            &node,
            Rect {
                x: 64.0,
                y: 96.0,
                width,
                height,
            },
            Shape::Diamond,
            "DECISION",
            None,
        )
        .unwrap();
        let names = text::lines(&node.label, width / 2.0, 12.0, 3).unwrap();
        assert!(20.0 + names.len() as f64 * 20.0 <= height / 2.0);
    }

    #[test]
    fn uml_legend_renders_six_distinct_marker_grammars() {
        let view = view();
        let limits = Limits::bounded();
        let mut out = Canvas::new(&view, "grammar", 960, 600, &limits, &NeverCancel).unwrap();
        out.legend(&[
            ("Inheritance", "inheritance"),
            ("Realization", "realization"),
            ("Composition", "composition"),
            ("Aggregation", "aggregation"),
            ("Association", "association"),
            ("Dependency", "dependency"),
        ])
        .unwrap();
        let svg = String::from_utf8(out.finish().unwrap().svg).unwrap();
        assert_eq!(
            svg.matches("marker-end=\"url(#grammar-triangle)\"").count(),
            2
        );
        assert_eq!(
            svg.matches("marker-end=\"url(#grammar-filled-diamond)\"")
                .count(),
            1
        );
        assert_eq!(
            svg.matches("marker-end=\"url(#grammar-diamond)\"").count(),
            1
        );
        assert_eq!(svg.matches("marker-end=\"url(#grammar-open)\"").count(), 2);
        assert_eq!(svg.matches("stroke-dasharray=\"5 4\"").count(), 2);
        assert!(!svg.contains("marker-start="));
    }
}
