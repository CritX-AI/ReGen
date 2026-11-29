// SPDX-License-Identifier: Apache-2.0
//! Levels below a lineage: a transformation as its source and destination
//! models with the rule that carried each part, and one step further the
//! general rules of the adapter it used. The producing host computes every
//! view; this module validates them and draws each as one more figure. With
//! script a level opens in the overlay above the lineage; without it, and in
//! print, every level follows the lineage as static content.
use super::{TEXT_CEILING, TEXT_FLOOR, bounded, escape, icons, measure};
use regen_core::{BoundedBytes, Error, Result};
use serde::Deserialize;
use std::io::Write;

macro_rules! write {
    ($($args:tt)*) => { std::write!($($args)*).map_err(|error| Error::limit(error.to_string())) };
}

/// Whether a view shows this run's parts or an adapter's rules for any input.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Level {
    Transformation,
    Adapter,
}
/// What became of a part: carried to the target, or absent from it and why.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Mapped,
    Excluded,
    Refused,
    Omitted,
}
impl State {
    fn key(self) -> &'static str {
        match self {
            Self::Mapped => "mapped",
            Self::Excluded => "excluded",
            Self::Refused => "refused",
            Self::Omitted => "omitted",
        }
    }
    fn word(self) -> &'static str {
        match self {
            Self::Mapped => "Carried",
            Self::Excluded => "Excluded",
            Self::Refused => "Refused",
            Self::Omitted => "Omitted",
        }
    }
}
/// One row of a model: a part, or a group of parts that share a rule.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    label: String,
    #[serde(default)]
    kind: String,
}
/// One rule with the part it reads and the part it writes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    label: String,
    state: State,
    #[serde(default)]
    count: Option<u64>,
    #[serde(default)]
    source: Option<Part>,
    #[serde(default)]
    target: Option<Part>,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    opens: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct View {
    id: String,
    level: Level,
    title: String,
    summary: String,
    source: String,
    target: String,
    #[serde(default)]
    unit: String,
    rules: Vec<Rule>,
    #[serde(default)]
    adapter: Option<String>,
}
impl View {
    fn unit(&self) -> &str {
        if self.unit.is_empty() {
            "parts"
        } else {
            &self.unit
        }
    }
}
fn refuse(message: &str) -> Error {
    Error::invalid("showcase_view", message)
}
fn view_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !id.starts_with('-')
}

/// Validated views, each with the view that leads to it.
pub(super) struct Levels<'a> {
    scope: &'a str,
    views: &'a [View],
    parent: Vec<Option<usize>>,
}
impl<'a> Levels<'a> {
    /// `roots` holds the view each transformation's check opens, where it names one.
    pub(super) fn new(scope: &'a str, views: &'a [View], roots: &[Option<&str>]) -> Result<Self> {
        if views.len() > 24 {
            return Err(refuse("a showcase holds at most 24 views"));
        }
        let find = |id: &str| views.iter().position(|view| view.id == id);
        for (index, view) in views.iter().enumerate() {
            if !view_id(&view.id) || find(&view.id) != Some(index) {
                return Err(refuse(
                    "a view needs a unique id of 1–32 lowercase letters, digits and hyphens",
                ));
            }
            if !bounded(&view.title, 40)
                || !bounded(&view.summary, 280)
                || !bounded(&view.source, 40)
                || !bounded(&view.target, 40)
                || view.unit.chars().count() > 24
                || view.unit.chars().any(char::is_control)
            {
                return Err(refuse(
                    "a view needs a title and two model names of 1–40 characters, a summary of 1–280 and a unit of at most 24",
                ));
            }
            if view.rules.is_empty() || view.rules.len() > 12 {
                return Err(refuse("a view holds 1–12 rules"));
            }
            for rule in &view.rules {
                let part = |part: &Part| {
                    bounded(&part.label, 48)
                        && part.kind.chars().count() <= 32
                        && !part.kind.chars().any(char::is_control)
                };
                if !bounded(&rule.label, 48)
                    || rule.detail.chars().count() > 200
                    || rule.detail.chars().any(char::is_control)
                    || rule.count == Some(0)
                    || !rule.source.as_ref().is_none_or(part)
                    || !rule.target.as_ref().is_none_or(part)
                {
                    return Err(refuse(
                        "a rule needs a label of 1–48 characters, parts named in 1–48, a detail of at most 200 and a count of at least 1",
                    ));
                }
                // A carried part arrives somewhere; any other state names what is absent from the target.
                if match rule.state {
                    State::Mapped => rule.target.is_none(),
                    _ => rule.source.is_none() || rule.target.is_some(),
                } {
                    return Err(refuse(
                        "a mapped rule names its target part; an excluded, refused or omitted rule names its source part alone",
                    ));
                }
            }
            // Views are declared before the views they lead to, so the levels cannot form a cycle.
            for link in view
                .adapter
                .iter()
                .chain(view.rules.iter().filter_map(|rule| rule.opens.as_ref()))
            {
                if !find(link).is_some_and(|target| target > index) {
                    return Err(refuse("a view links only to views declared after it"));
                }
            }
            if view
                .adapter
                .as_deref()
                .and_then(find)
                .is_some_and(|target| views[target].level != Level::Adapter)
            {
                return Err(refuse("adapter names a view whose level is adapter"));
            }
        }
        for root in roots.iter().flatten() {
            if !find(root).is_some_and(|target| views[target].level == Level::Transformation) {
                return Err(refuse(
                    "a check opens a declared view whose level is transformation",
                ));
            }
        }
        let parent: Vec<Option<usize>> = (0..views.len())
            .map(|index| {
                views[..index].iter().position(|view| {
                    view.adapter.as_deref() == Some(views[index].id.as_str())
                        || view
                            .rules
                            .iter()
                            .any(|rule| rule.opens.as_deref() == Some(views[index].id.as_str()))
                })
            })
            .collect();
        if (0..views.len()).any(|index| {
            parent[index].is_none() && !roots.iter().flatten().any(|root| *root == views[index].id)
        }) {
            return Err(refuse("every view is opened by a check or by another view"));
        }
        Ok(Self {
            scope,
            views,
            parent,
        })
    }
    pub(super) fn any(&self) -> bool {
        !self.views.is_empty()
    }
    fn anchor(&self, view: usize) -> String {
        format!("{}~level-{}", self.scope, self.views[view].id)
    }
    /// The fragment of the level a check's view opens.
    pub(super) fn opens(&self, id: &str) -> Option<String> {
        self.views
            .iter()
            .position(|view| view.id == id)
            .map(|view| self.anchor(view))
    }
    /// One rule per arrangement, as for the lineage: the widest whose text stays at 11.5px or more shows.
    pub(super) fn styles(&self, out: &mut BoundedBytes) -> Result<()> {
        for (index, view) in self.views.iter().enumerate() {
            let (anchor, wide, tall) = (
                escape(&self.anchor(index)),
                Plan::wide(view),
                Plan::tall(view),
            );
            // The column keeps its natural size, so a level is never taller than it must be; two cards grow with the frame.
            write!(
                out,
                "[id=\"{anchor}\"] [data-rgs-map=\"tall\"]{{display:block;width:min(100cqi - var(--rgs-gutter),{:.0}px);min-width:{:.0}px}}",
                tall.width.floor(),
                (tall.width * TEXT_FLOOR).ceil()
            )?;
            write!(
                out,
                "@container rgs-flows (min-width:{}px){{[id=\"{anchor}\"] [data-rgs-map=\"wide\"]{{display:block;width:min(100cqi - var(--rgs-gutter),{:.0}px)}}[id=\"{anchor}\"] [data-rgs-map=\"tall\"]{{display:none}}}}",
                (wide.width * TEXT_FLOOR).ceil() + 26.0,
                (wide.width * TEXT_CEILING).floor()
            )?;
        }
        Ok(())
    }
    /// Every level as a figure of its own with its sentences, in declared order.
    pub(super) fn blocks(&self, out: &mut BoundedBytes) -> Result<()> {
        for (index, view) in self.views.iter().enumerate() {
            let anchor = escape(&self.anchor(index));
            // The overlay sizes itself from these: the frame width from which two cards show, then the natural widths of both arrangements.
            let (wide, tall) = (Plan::wide(view), Plan::tall(view));
            write!(
                out,
                "<div class=\"rgs-level\" id=\"{anchor}\" data-rgs-level data-rgs-title=\"{}\" data-rgs-parent=\"{}\" data-rgs-fit=\"{:.0} {:.0} {:.0}\"><figure class=\"rgs-frame\" aria-label=\"{}\"><div class=\"rgs-level-bar\"><nav class=\"rgs-crumbs\" aria-label=\"Lineage level\"><ol><li><a href=\"#{}\" data-rgs-into=\"\">Lineage</a></li>",
                escape(&view.title),
                self.parent[index].map_or(String::new(), |parent| escape(&self.anchor(parent))),
                (wide.width * TEXT_FLOOR).ceil() + 26.0,
                wide.width.ceil(),
                tall.width.ceil(),
                escape(&view.title),
                escape(self.scope)
            )?;
            let mut chain = Vec::new();
            let mut above = self.parent[index];
            while let Some(parent) = above {
                chain.push(parent);
                above = self.parent[parent];
            }
            for &parent in chain.iter().rev() {
                write!(
                    out,
                    "<li><a href=\"#{}\" data-rgs-into=\"{}\">{}</a></li>",
                    escape(&self.anchor(parent)),
                    escape(&self.anchor(parent)),
                    escape(&self.views[parent].title)
                )?;
            }
            write!(
                out,
                "<li><span aria-current=\"location\" tabindex=\"-1\">{}</span></li></ol></nav>",
                escape(&view.title)
            )?;
            if let Some(adapter) = view
                .adapter
                .as_deref()
                .and_then(|id| self.views.iter().position(|view| view.id == id))
            {
                write!(
                    out,
                    "<a class=\"rgs-into\" href=\"#{}\" data-rgs-into=\"{}\">Open {}</a>",
                    escape(&self.anchor(adapter)),
                    escape(&self.anchor(adapter)),
                    escape(&self.views[adapter].title)
                )?;
            }
            write!(out, "</div>")?;
            for (name, plan) in [("wide", wide), ("tall", tall)] {
                self.draw(out, index, name, &plan)?;
            }
            write!(
                out,
                "</figure><ol class=\"rgs-tells\" aria-label=\"What {} shows\"><li class=\"rgs-tell\" data-rgs-tell=\"summary\" data-rgs-on><span>{}</span></li>",
                escape(&view.title),
                escape(&view.summary)
            )?;
            for (place, rule) in view.rules.iter().enumerate() {
                write!(
                    out,
                    "<li class=\"rgs-tell\" id=\"{anchor}~rule-{place}\" data-rgs-tell=\"{place}\"{}>{}<span><strong>{}</strong> {}",
                    if rule.state == State::Refused {
                        " data-rgs-outcome=\"refused\""
                    } else {
                        ""
                    },
                    if rule.state == State::Refused {
                        icons::ERROR_OUTLINE.svg("rgs-icon", "", 16)
                    } else {
                        String::new()
                    },
                    escape(&rule.label),
                    escape(&parts(rule, " → "))
                )?;
                if let Some(count) = rule.count.filter(|count| *count > 1) {
                    write!(out, ", {count} {}", escape(view.unit()))?;
                }
                write!(out, ", {}.", rule.state.word().to_lowercase())?;
                if !rule.detail.is_empty() {
                    write!(out, " {}", escape(&rule.detail))?;
                }
                if let Some(child) = rule.opens.as_deref().and_then(|id| self.opens(id)) {
                    write!(
                        out,
                        " <a class=\"rgs-into\" href=\"#{}\" data-rgs-into=\"{}\">Open {}</a>",
                        escape(&child),
                        escape(&child),
                        escape(part_name(rule))
                    )?;
                }
                write!(out, "</span></li>")?;
            }
            write!(out, "</ol></div>")?;
        }
        Ok(())
    }
    fn draw(&self, out: &mut BoundedBytes, index: usize, name: &str, plan: &Plan) -> Result<()> {
        let (view, anchor) = (&self.views[index], escape(&self.anchor(index)));
        write!(
            out,
            "<svg class=\"rgs-map\" data-rgs-map=\"{name}\" viewBox=\"0 0 {:.1} {:.1}\" width=\"{:.1}\" height=\"{:.1}\" role=\"group\" aria-label=\"{}: {} to {}\">",
            plan.width,
            plan.height,
            plan.width,
            plan.height,
            escape(&view.title),
            escape(&view.source),
            escape(&view.target)
        )?;
        write!(out, "<g class=\"rgs-model\">")?;
        for (x, y, wide, high) in &plan.cards {
            write!(
                out,
                "<rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{wide:.1}\" height=\"{high:.1}\" rx=\"8\"/><path d=\"M{x:.1} {:.1}h{wide:.1}\"/>",
                y + HEAD
            )?;
        }
        for (label, x, y, room) in &plan.heads {
            write!(
                out,
                "<text x=\"{x:.1}\" y=\"{y:.1}\">{}</text>",
                escape(&clip(label, *room, 13.0))
            )?;
        }
        write!(out, "</g>")?;
        for (place, (rule, band)) in view.rules.iter().zip(&plan.bands).enumerate() {
            let child = rule.opens.as_deref().and_then(|id| self.opens(id));
            let mut spoken = format!("{}: {}", rule.label, parts(rule, " to "));
            if let Some(count) = rule.count.filter(|count| *count > 1) {
                spoken.push_str(&format!(", {count} {}", view.unit()));
            }
            spoken.push_str(&format!(". {}.", rule.state.word()));
            if child.is_some() {
                spoken.push_str(&format!(" Opens {}.", part_name(rule)));
            }
            write!(
                out,
                "<a class=\"rgs-rule\" href=\"#{}\" data-rgs-rule=\"{place}\" data-rgs-state=\"{}\"{}{} aria-label=\"{}\"><path class=\"rgs-run\" d=\"{}\"/>",
                child
                    .as_deref()
                    .map_or_else(|| format!("{anchor}~rule-{place}"), escape),
                rule.state.key(),
                if rule.state == State::Refused {
                    " data-rgs-outcome=\"refused\""
                } else {
                    ""
                },
                child.as_deref().map_or(String::new(), |child| format!(
                    " data-rgs-into=\"{}\"",
                    escape(child)
                )),
                escape(&spoken),
                band.run
            )?;
            if let Some(tip) = &band.tip {
                write!(out, "<path class=\"rgs-tip\" d=\"{tip}\"/>")?;
            }
            for (part, row) in [(&rule.source, band.rows[0]), (&rule.target, band.rows[1])] {
                let (Some(part), Some((x, y, wide, high))) = (part, row) else {
                    continue;
                };
                let kind = if part.kind.is_empty() {
                    0.0
                } else {
                    measure(&part.kind, 12.0) + 14.0
                };
                write!(
                    out,
                    "<rect class=\"rgs-row\" x=\"{x:.1}\" y=\"{y:.1}\" width=\"{wide:.1}\" height=\"{high:.1}\" rx=\"5\"/><text x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                    x + 10.0,
                    y + high / 2.0 + 4.5,
                    escape(&clip(&part.label, wide - 20.0 - kind, 13.0))
                )?;
                if !part.kind.is_empty() {
                    write!(
                        out,
                        "<text class=\"rgs-sort\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                        x + wide - 10.0,
                        y + high / 2.0 + 4.0,
                        escape(&part.kind)
                    )?;
                }
            }
            let (x, y, wide, high) = band.pill;
            write!(
                out,
                "<rect class=\"rgs-pill\" x=\"{x:.1}\" y=\"{y:.1}\" width=\"{wide:.1}\" height=\"{high:.1}\" rx=\"11\"/>"
            )?;
            let mut cursor = x + 10.0;
            if rule.state == State::Refused {
                write!(
                    out,
                    "{}",
                    icons::ERROR_OUTLINE.placed("rgs-glyph", cursor, y + 3.0, 16.0)
                )?;
                cursor += 20.0;
            }
            write!(
                out,
                "<text class=\"rgs-name\" x=\"{cursor:.1}\" y=\"{:.1}\">{}</text>",
                y + 15.5,
                escape(&rule.label)
            )?;
            if let Some(count) = rule.count.filter(|count| *count > 1) {
                write!(
                    out,
                    "<text class=\"rgs-share\" x=\"{:.1}\" y=\"{:.1}\">×{count}</text>",
                    cursor + measure(&rule.label, 13.0) + 6.0,
                    y + 15.5
                )?;
            }
            write!(out, "</a>")?;
        }
        write!(out, "</svg>")
    }
}
fn parts(rule: &Rule, joint: &str) -> String {
    match (&rule.source, &rule.target) {
        (Some(source), Some(target)) => format!("{}{joint}{}", source.label, target.label),
        (Some(part), None) | (None, Some(part)) => part.label.clone(),
        (None, None) => String::new(),
    }
}
fn part_name(rule: &Rule) -> &str {
    rule.source
        .as_ref()
        .or(rule.target.as_ref())
        .map_or(rule.label.as_str(), |part| part.label.as_str())
}
/// The text that fits `room`, ending in an ellipsis where it was cut.
fn clip(text: &str, room: f64, size: f64) -> String {
    if measure(text, size) <= room {
        return text.to_owned();
    }
    let mut kept = String::new();
    for c in text.chars() {
        let mut next = kept.clone();
        next.push(c);
        if measure(&next, size) + measure("…", size) > room {
            break;
        }
        kept = next;
    }
    format!("{}…", kept.trim_end())
}

type Area = (f64, f64, f64, f64);
const PAD: f64 = 4.0;
const HEAD: f64 = 28.0;
const ROW: f64 = 30.0;
/// One rule in natural pixels: its run, its arrowhead where a part arrives, the two rows and the pill.
struct Band {
    run: String,
    tip: Option<String>,
    rows: [Option<Area>; 2],
    pill: Area,
}
/// One arrangement of a view: the two model cards with their name places, then a band per rule.
struct Plan {
    width: f64,
    height: f64,
    cards: Vec<Area>,
    heads: Vec<(String, f64, f64, f64)>,
    bands: Vec<Band>,
}
fn part_width(part: &Part) -> f64 {
    measure(&part.label, 13.0)
        + if part.kind.is_empty() {
            0.0
        } else {
            measure(&part.kind, 12.0) + 14.0
        }
        + 26.0
}
fn pill_width(rule: &Rule) -> f64 {
    (measure(&rule.label, 13.0)
        + rule
            .count
            .filter(|count| *count > 1)
            .map_or(0.0, |count| measure(&format!("×{count}"), 13.0) + 6.0)
        + if rule.state == State::Refused {
            20.0
        } else {
            0.0
        }
        + 20.0)
        .ceil()
}
impl Plan {
    /// Two cards side by side, one row per rule, every rule a straight run from its
    /// source row through its pill to its target row.
    fn wide(view: &View) -> Self {
        const STUB: f64 = 20.0;
        // Two cards show from a 44rem frame at the smallest text size, so both columns share what the widest pill leaves of that width.
        const FRAME: f64 = 704.0;
        let column = |name: &str, side: fn(&Rule) -> Option<&Part>| {
            view.rules
                .iter()
                .filter_map(side)
                .map(part_width)
                .fold(measure(name, 13.0) + 26.0, f64::max)
                .ceil()
                .max(96.0)
        };
        let (mut left, mut right) = (
            column(&view.source, |rule| rule.source.as_ref()),
            column(&view.target, |rule| rule.target.as_ref()),
        );
        let lane = view.rules.iter().map(pill_width).fold(0.0, f64::max);
        let room =
            (((FRAME - 26.0) / TEXT_FLOOR).floor() - 2.0 * PAD - 2.0 * STUB - lane).max(192.0);
        if left + right > room {
            let share = room / (left + right);
            (left, right) = (
                (left * share).floor().max(96.0),
                (right * share).floor().max(96.0),
            );
        }
        let (source, pills, target) = (PAD, PAD + left + STUB, PAD + left + STUB + lane + STUB);
        let last =
            |side: fn(&Rule) -> bool| view.rules.iter().rposition(side).map_or(0, |last| last + 1);
        let card = |x: f64, wide: f64, rows: usize| {
            (rows > 0).then_some((x, PAD, wide, HEAD + rows as f64 * ROW))
        };
        let bands = view
            .rules
            .iter()
            .enumerate()
            .map(|(place, rule)| {
                let (top, wide) = (PAD + HEAD + place as f64 * ROW, pill_width(rule));
                let (middle, pill) = (
                    top + ROW / 2.0,
                    (pills + (lane - wide) / 2.0, top + 4.0, wide, 22.0),
                );
                let (start, end) = (
                    if rule.source.is_some() {
                        source + left
                    } else {
                        pill.0
                    },
                    if rule.target.is_some() {
                        target - 2.0
                    } else {
                        pill.0 + pill.2
                    },
                );
                Band {
                    run: format!("M{start:.1} {middle:.1}H{end:.1}"),
                    tip: rule
                        .target
                        .as_ref()
                        .map(|_| format!("M{:.1} {middle:.1}l-8 -4.5v9z", target - 1.0)),
                    rows: [
                        rule.source
                            .as_ref()
                            .map(|_| (source + 2.0, top + 2.0, left - 4.0, ROW - 4.0)),
                        rule.target
                            .as_ref()
                            .map(|_| (target + 2.0, top + 2.0, right - 4.0, ROW - 4.0)),
                    ],
                    pill,
                }
            })
            .collect();
        Self {
            width: target + right + PAD,
            height: PAD + HEAD + view.rules.len() as f64 * ROW + PAD,
            cards: [
                card(source, left, last(|rule| rule.source.is_some())),
                card(target, right, last(|rule| rule.target.is_some())),
            ]
            .into_iter()
            .flatten()
            .collect(),
            heads: vec![
                (view.source.clone(), source + 10.0, PAD + 18.5, left - 20.0),
                (view.target.clone(), target + 10.0, PAD + 18.5, right - 20.0),
            ],
            bands,
        }
    }
    /// One column for frames too narrow for two cards: each rule is its source part,
    /// the pill under it and the target part under that, joined by one vertical run.
    fn tall(view: &View) -> Self {
        let sides = |rule: &Rule| {
            [rule.source.as_ref(), rule.target.as_ref()]
                .into_iter()
                .flatten()
                .map(part_width)
                .fold(0.0, f64::max)
        };
        let heading = format!("{} to {}", view.source, view.target);
        let wide = view
            .rules
            .iter()
            .map(|rule| sides(rule).max(pill_width(rule) + 12.0))
            .fold(measure(&heading, 13.0).min(300.0), f64::max)
            .ceil()
            .clamp(160.0, 300.0);
        let (trunk, mut top, mut bands) =
            (PAD + 24.0, PAD + HEAD, Vec::with_capacity(view.rules.len()));
        for rule in &view.rules {
            let source = rule.source.as_ref().map(|_| {
                let row = (PAD, top, wide, 24.0);
                top += 28.0;
                row
            });
            let pill = (PAD + 12.0, top, pill_width(rule).min(wide - 12.0), 22.0);
            top += 22.0;
            let target = rule.target.as_ref().map(|_| {
                top += 11.0;
                let row = (PAD, top, wide, 24.0);
                top += 24.0;
                row
            });
            let (start, end) = (
                source.map_or(pill.1, |row| row.1 + row.3),
                target.map_or(pill.1 + pill.3, |row| row.1 - 2.0),
            );
            bands.push(Band {
                run: format!("M{trunk:.1} {start:.1}V{end:.1}"),
                tip: target.map(|row| format!("M{trunk:.1} {:.1}l-4.5 -8h9z", row.1 - 1.0)),
                rows: [source, target],
                pill,
            });
            top += 12.0;
        }
        Self {
            width: wide + 2.0 * PAD,
            height: top - 12.0 + PAD,
            cards: Vec::new(),
            heads: vec![(heading, PAD, PAD + 17.0, wide)],
            bands,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FORMAT, render_fragment};
    use regen_core::{contracts::Limits, sha256};
    use serde_json::{Value, json};

    fn case() -> Value {
        let artifact = |id: &str, label: &str, role: &str| json!({"id":id,"label":label,"role":role,"media_type":"application/json","content":id,"sha256":sha256(id.as_bytes())});
        json!({"format":FORMAT,"title":"Levels","summary":"A conversion with its parts and its adapter",
            "artifacts":[artifact("in","Input JSON","input"),artifact("out","Output TOML","output"),artifact("null","Null input","input"),artifact("refusal","Refusal","evidence")],
            "relations":[{"from":"in","to":"out","label":"Convert","check":{"outcome":"held","title":"All values carried","summary":"Every value arrives.","view":"convert"}},
                {"from":"null","to":"refusal","label":"Refuse null","check":{"outcome":"refused","title":"Refused as declared","summary":"TOML has no null.","view":"refuse"}}],
            "views":[
                {"id":"convert","level":"transformation","title":"Convert","summary":"Each part of the input with the rule that carried it.","source":"Input JSON","target":"Output TOML","unit":"typed values","adapter":"rules",
                    "rules":[{"label":"string → string","state":"mapped","count":2,"source":{"label":"title, owner","kind":"string"},"target":{"label":"title, owner","kind":"string"}},
                        {"label":"object → inline table","state":"mapped","source":{"label":"service","kind":"object"},"target":{"label":"service","kind":"inline table"},"opens":"service"},
                        {"label":"excluded","state":"excluded","count":298,"source":{"label":"Syntax and spacing"},"detail":"Policy normalization-loss."}]},
                {"id":"service","level":"transformation","title":"service","summary":"The parts inside service.","source":"service","target":"service",
                    "rules":[{"label":"number → integer","state":"mapped","source":{"label":"port","kind":"number"},"target":{"label":"port","kind":"integer"}}]},
                {"id":"refuse","level":"transformation","title":"Refuse null","summary":"The null stops the conversion.","source":"Null input","target":"No output","adapter":"rules",
                    "rules":[{"label":"refused: json_toml_null","state":"refused","count":1,"source":{"label":"value","kind":"null"}}]},
                {"id":"rules","level":"adapter","title":"JSON to TOML rules","summary":"What the adapter does with any input.","source":"JSON","target":"TOML",
                    "rules":[{"label":"carried","state":"mapped","source":{"label":"string"},"target":{"label":"string"}},
                        {"label":"refused: json_toml_null","state":"refused","source":{"label":"null"},"detail":"TOML has no null value."}]}],
            "notes":[]})
    }
    fn attempt(case: &Value) -> regen_core::Result<String> {
        render_fragment(
            &serde_json::to_vec(case).unwrap(),
            "case-1",
            &Limits::bounded(),
            &regen_core::NeverCancel,
        )
        .map(|bytes| String::from_utf8(bytes).unwrap())
    }
    fn between<'a>(html: &'a str, start: &str, end: &str) -> &'a str {
        html.split_once(start).unwrap().1.split_once(end).unwrap().0
    }
    #[test]
    fn a_transformation_opens_into_models_and_rules_then_into_its_adapter() {
        let html = attempt(&case()).unwrap();
        // The verb and the record of a transformation with a view lead to its level; the frame is marked once.
        assert!(html.contains("<div class=\"rgs-flows\" data-rgs-levels>"));
        let mut remaining = html.as_str();
        for marker in [
            "class=\"rgs-layout\"",
            "data-rgs-part=\"header\"",
            "class=\"rgs-coverage\"",
            "data-rgs-part=\"drawing\"",
            "data-rgs-part=\"key\"",
            "data-rgs-part=\"tools\"",
            "data-rgs-part=\"results\"",
            "data-rgs-part=\"levels\"",
            "data-rgs-record=",
        ] {
            remaining = remaining.split_once(marker).map_or("", |(_, tail)| tail);
            assert!(!remaining.is_empty(), "missing {marker} in reading order");
        }
        assert_eq!(
            html.matches(
                "aria-describedby=\"case-1~caption-0\" data-rgs-into=\"case-1~level-convert\">"
            )
            .count(),
            html.matches("<svg class=\"rgs-svg\"").count()
        );
        assert!(html.contains("<p class=\"rgs-summary\" id=\"case-1~caption-0\">Every value arrives.</p><p><a class=\"rgs-into\" href=\"#case-1~level-convert\" data-rgs-into=\"case-1~level-convert\">Open Convert</a></p>"));
        // One overlay per showcase holds whichever level is open; it is empty until script fills it.
        assert_eq!(html.matches("<dialog class=\"rgs-over\" data-rgs-over id=\"case-1~over\" aria-label=\"Transformation\"></dialog>").count(), 1);
        // Each level names the frame width from which its two cards show and both natural widths.
        let fit: Vec<f64> = between(&html, "id=\"case-1~level-convert\" data-rgs-level data-rgs-title=\"Convert\" data-rgs-parent=\"\" data-rgs-fit=\"", "\"").split(' ').map(|part| part.parse().unwrap()).collect();
        assert!(
            fit.len() == 3 && fit[0] < fit[1] + 26.0 && fit[2] < fit[1],
            "{fit:?}"
        );
        // Every level is static content after the lineage, in declared order, each in two arrangements.
        let levels: Vec<&str> = html
            .split("<div class=\"rgs-level\" id=\"")
            .skip(1)
            .map(|level| level.split_once('"').unwrap().0)
            .collect();
        assert_eq!(
            levels,
            [
                "case-1~level-convert",
                "case-1~level-service",
                "case-1~level-refuse",
                "case-1~level-rules"
            ]
        );
        assert_eq!(
            html.matches("<svg class=\"rgs-map\" data-rgs-map=\"wide\"")
                .count(),
            4
        );
        assert_eq!(
            html.matches("<svg class=\"rgs-map\" data-rgs-map=\"tall\"")
                .count(),
            4
        );
        let convert = between(
            &html,
            "<div class=\"rgs-level\" id=\"case-1~level-convert\"",
            "</ol></div>",
        );
        // The breadcrumb leads back to the lineage; one more step opens the adapter.
        assert!(convert.contains("<li><a href=\"#case-1\" data-rgs-into=\"\">Lineage</a></li><li><span aria-current=\"location\" tabindex=\"-1\">Convert</span></li></ol></nav><a class=\"rgs-into\" href=\"#case-1~level-rules\" data-rgs-into=\"case-1~level-rules\">Open JSON to TOML rules</a>"));
        // Two models and one straight run per rule, with its count; an excluded part has no target row and no arrowhead.
        let wide = between(convert, "data-rgs-map=\"wide\"", "</svg>");
        assert_eq!(
            (
                wide.matches("<rect x=").count(),
                wide.matches("<a class=\"rgs-rule\"").count(),
                wide.matches("<path class=\"rgs-tip\"").count(),
                wide.matches("<rect class=\"rgs-row\"").count()
            ),
            (2, 3, 2, 5)
        );
        assert!(
            wide.contains(">Input JSON</text>")
                && wide.contains(">Output TOML</text>")
                && wide.contains(">×2</text>")
                && wide.contains(">×298</text>")
        );
        for run in wide.split("<path class=\"rgs-run\" d=\"").skip(1) {
            let run = run.split_once('"').unwrap().0;
            assert!(
                run.starts_with('M')
                    && run.matches('H').count() == 1
                    && !run.contains(['V', 'L', 'Q']),
                "{run}"
            );
        }
        assert!(wide.contains("data-rgs-rule=\"0\" data-rgs-state=\"mapped\" aria-label=\"string → string: title, owner to title, owner, 2 typed values. Carried.\">"));
        // A group opens further: its rule links to the next level and says so.
        assert!(wide.contains("href=\"#case-1~level-service\" data-rgs-rule=\"1\" data-rgs-state=\"mapped\" data-rgs-into=\"case-1~level-service\" aria-label=\"object → inline table: service to service. Carried. Opens service.\">"));
        // The same rules as sentences, the summary first; a reason follows its rule.
        let tells = convert.split_once("<ol class=\"rgs-tells\"").unwrap().1;
        assert_eq!(tells.matches("<li class=\"rgs-tell\"").count(), 4);
        assert!(tells.contains("data-rgs-tell=\"summary\" data-rgs-on><span>Each part of the input with the rule that carried it.</span></li>"));
        assert!(tells.contains("<strong>excluded</strong> Syntax and spacing, 298 typed values, excluded. Policy normalization-loss.</span></li>"));
        assert!(tells.contains(", carried. <a class=\"rgs-into\" href=\"#case-1~level-service\" data-rgs-into=\"case-1~level-service\">Open service</a></span></li>"));
        // A refusal carries the refused outcome mark and tone; nothing arrives.
        let refuse = between(
            &html,
            "<div class=\"rgs-level\" id=\"case-1~level-refuse\"",
            "</ol></div>",
        );
        assert!(
            refuse.contains("data-rgs-state=\"refused\" data-rgs-outcome=\"refused\"")
                && !between(refuse, "data-rgs-map=\"wide\"", "</svg>").contains("rgs-tip")
                && refuse.contains(super::icons::ERROR_OUTLINE.body)
        );
        // A shared adapter keeps one block; its static breadcrumb names the first view that leads to it.
        let rules = between(
            &html,
            "<div class=\"rgs-level\" id=\"case-1~level-rules\"",
            "</ol></div>",
        );
        assert!(html.contains("id=\"case-1~level-rules\" data-rgs-level data-rgs-title=\"JSON to TOML rules\" data-rgs-parent=\"case-1~level-convert\"") && rules.contains(">Convert</a></li><li><span aria-current=\"location\""));
        // One arrangement rule per level and arrangement; the narrow one never shrinks below 11.5px.
        let styles = between(&html, "<style>", "</style>");
        assert_eq!(styles.matches("~level-").count(), 12);
        assert!(styles.contains("[id=\"case-1~level-convert\"] [data-rgs-map=\"tall\"]{display:block;width:min(100cqi - var(--rgs-gutter),"));
        // The narrow arrangement stays within a phone frame at the smallest text size.
        for tall in html
            .split("<svg class=\"rgs-map\" data-rgs-map=\"tall\"")
            .skip(1)
        {
            let width: f64 = tall
                .split_once("width=\"")
                .unwrap()
                .1
                .split_once('"')
                .unwrap()
                .0
                .parse()
                .unwrap();
            assert!(width * 11.5 / 13.0 <= 288.0, "{width}");
        }
    }
    #[test]
    fn a_showcase_without_views_is_unchanged() {
        let mut plain = case();
        plain.as_object_mut().unwrap().remove("views");
        for relation in plain["relations"].as_array_mut().unwrap() {
            relation["check"].as_object_mut().unwrap().remove("view");
        }
        let html = attempt(&plain).unwrap();
        assert!(
            !html.contains("rgs-level")
                && !html.contains("data-rgs-into")
                && !html.contains("data-rgs-levels")
                && html.contains("<div class=\"rgs-flows\"><figure class=\"rgs-flow\">")
        );
        let mut empty = plain.clone();
        empty["views"] = json!([]);
        assert_eq!(attempt(&empty).unwrap(), html);
    }
    #[test]
    fn views_are_closed_bounded_and_acyclic() {
        // Set one member, adding it where the valid case leaves it out.
        let set = |pointer: &str, value: Value| {
            let mut bad = case();
            let (parent, member) = pointer.rsplit_once('/').unwrap();
            bad.pointer_mut(parent)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .insert(member.to_owned(), value);
            bad
        };
        for (pointer, value) in [
            ("/relations/0/check/view", json!("absent")),
            ("/relations/0/check/view", json!("rules")),
            ("/views/0/id", json!("Convert")),
            ("/views/1/id", json!("convert")),
            ("/views/0/level", json!("overview")),
            ("/views/0/title", json!("")),
            ("/views/0/title", json!("x".repeat(41))),
            ("/views/0/summary", json!("x".repeat(281))),
            ("/views/0/source", json!("")),
            ("/views/0/unit", json!("x".repeat(25))),
            ("/views/0/rules", json!([])),
            ("/views/0/adapter", json!("service")),
            ("/views/0/adapter", json!("absent")),
            ("/views/0/rules/0/state", json!("dropped")),
            ("/views/0/rules/0/count", json!(0)),
            ("/views/0/rules/0/label", json!("x".repeat(49))),
            ("/views/0/rules/0/detail", json!("x".repeat(201))),
            ("/views/0/rules/0/source/label", json!("")),
            ("/views/0/rules/0/target/kind", json!("x".repeat(33))),
            ("/views/0/rules/1/opens", json!("convert")),
            ("/views/1/rules/0/opens", json!("convert")),
            ("/views/0/rules/1/opens", json!("absent")),
        ] {
            assert!(attempt(&set(pointer, value)).is_err(), "{pointer}");
        }
        let mut bad = case();
        bad["views"][0]["rules"][0]
            .as_object_mut()
            .unwrap()
            .remove("target");
        assert!(attempt(&bad).is_err());
        let mut bad = case();
        bad["views"][0]["rules"][2]["target"] = json!({"label":"somewhere"});
        assert!(attempt(&bad).is_err());
        let mut bad = case();
        bad["views"][0]["rules"][0]["weight"] = json!(1);
        assert!(attempt(&bad).is_err());
        let mut bad = case();
        bad["views"][0]["rules"] = json!(vec![bad["views"][0]["rules"][0].clone(); 13]);
        assert!(attempt(&bad).is_err());
        // A view nothing opens is refused, as is a twenty-fifth view.
        let mut bad = case();
        bad["views"][0]["rules"][1]
            .as_object_mut()
            .unwrap()
            .remove("opens");
        assert!(
            attempt(&bad)
                .unwrap_err()
                .to_string()
                .contains("opened by a check or by another view")
        );
        let mut many = case();
        let spare = many["views"][1].clone();
        for index in 0..21 {
            let mut view = spare.clone();
            view["id"] = json!(format!("spare-{index}"));
            many["views"].as_array_mut().unwrap().push(view);
        }
        assert!(
            attempt(&many)
                .unwrap_err()
                .to_string()
                .contains("at most 24 views")
        );
    }
    #[test]
    fn schema_declares_the_same_closed_view_contract() {
        let schema: Value = serde_json::from_slice(super::super::SCHEMA).unwrap();
        let (view, rule) = (&schema["$defs"]["view"], &schema["$defs"]["rule"]);
        assert_eq!(
            (
                &schema["properties"]["views"]["maxItems"],
                &schema["properties"]["views"]["items"]["$ref"]
            ),
            (&json!(24), &json!("#/$defs/view"))
        );
        assert!(
            !schema["required"]
                .as_array()
                .unwrap()
                .contains(&json!("views"))
        );
        assert_eq!(
            schema["$defs"]["check"]["properties"]["view"]["$ref"],
            "#/$defs/view_id"
        );
        assert_eq!(
            (
                &view["additionalProperties"],
                &rule["additionalProperties"],
                &schema["$defs"]["part"]["additionalProperties"]
            ),
            (&json!(false), &json!(false), &json!(false))
        );
        assert_eq!(
            view["required"],
            json!([
                "id", "level", "title", "summary", "source", "target", "rules"
            ])
        );
        assert_eq!(
            (
                &view["properties"]["level"]["enum"],
                &view["properties"]["rules"]["minItems"],
                &view["properties"]["rules"]["maxItems"]
            ),
            (&json!(["transformation", "adapter"]), &json!(1), &json!(12))
        );
        assert_eq!(
            (&rule["required"], &rule["properties"]["state"]["enum"]),
            (
                &json!(["label", "state"]),
                &json!(["mapped", "excluded", "refused", "omitted"])
            )
        );
        assert_eq!(
            (
                &rule["properties"]["label"]["maxLength"],
                &rule["properties"]["detail"]["maxLength"],
                &rule["properties"]["count"]["minimum"]
            ),
            (&json!(48), &json!(200), &json!(1))
        );
        assert_eq!(
            schema["$defs"]["view_id"]["pattern"],
            "^[a-z0-9][a-z0-9-]{0,31}$"
        );
    }
}
