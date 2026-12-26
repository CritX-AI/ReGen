// SPDX-License-Identifier: Apache-2.0
//! Banded placement, attachment points and arrangement choice for the graph
//! families. A view is a stack of bands (ranks, groups or state bands); each
//! band holds its members across. The same model is laid out at several
//! measures and in both directions, and the widest result that fits a reading
//! width is kept for it. Everything is integer-snapped and order-stable, so
//! the same source always gives the same drawing.
use super::super::canvas::*;
use super::super::model::*;
use super::super::routing::{self, Fault, Scene, Solution, Style};
use super::super::text;
use regen_core::Result;

/// World margin around a fitted drawing.
pub(super) const MARGIN: f64 = 16.0;
/// Padding between a group frame and its members.
const PAD: f64 = 12.0;
/// Free working room around the content while routes are searched.
const ROOM: f64 = 176.0;
/// Reading widths, widest first: the article column, a narrow column and a phone.
pub(super) const TARGETS: [f64; 3] = [728.0, 596.0, 340.0];

pub(super) struct Band<'a> {
    pub members: Vec<usize>,
    /// Identifier, title and whether the frame is dashed.
    pub frame: Option<(&'a str, &'a str, bool)>,
}
pub(super) struct Model<'a> {
    pub bands: Vec<Band<'a>>,
    /// Authored direction: bands stack top to bottom.
    pub down: bool,
    /// Bands are ranks: order inside them is free and relations that skip a
    /// rank keep a lane through it.
    pub ranked: bool,
    /// Whether the other direction is also a reading of this model.
    pub turn: bool,
    /// Satellites: a node that stands beside another one in its line, such as
    /// a GSN Context beside its Goal. Empty when the model has none.
    pub anchors: Vec<Option<usize>>,
    /// An item with an even number of relations to a neighbouring line sits
    /// midway between the middle two, instead of in line with one of them.
    pub balanced: bool,
}
impl Model<'_> {
    fn anchor(&self, node: usize) -> Option<usize> {
        self.anchors.get(node).copied().flatten()
    }
}
/// One way to draw a model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shape {
    pub down: bool,
    /// Widest text line before a name wraps.
    pub measure: f64,
    /// Members per line of a band; zero keeps a band on one line.
    pub wrap: usize,
    /// Closer spacing, for a shape that misses a reading width by a little.
    pub tight: bool,
}
#[derive(Clone)]
pub(super) struct Framed<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub dashed: bool,
    pub bounds: Rect,
    pub title: Rect,
}
#[derive(Clone)]
pub(super) struct Arrangement<'a> {
    pub bounds: Vec<Rect>,
    pub frames: Vec<Framed<'a>>,
    pub routes: Vec<Route<'a>>,
    pub solution: Solution,
    pub width: f64,
    /// Bottom of the drawn content; the legend strip follows it.
    pub content: f64,
}
/// One shape's pass: its arrangement, or none where the shape has no clean solution.
type Solved<'a> = Option<Arrangement<'a>>;
type CardSizes = Vec<(f64, f64)>;
/// The arrangement passes of one view, kept for the view's later askings. A
/// view on a fixed canvas asks twice: for the first shape the canvas holds and
/// for every reading width. A pass depends only on the view, its model and
/// the shape, so a shape is solved once and a later asking gets a copy of the
/// same result; each asking still counts its own passes.
///
/// It also keeps each card's size at each text measure: a size depends only
/// on the card's own text and that measure, and every placement of every
/// shape at the measure asks for it again.
#[derive(Default)]
pub(super) struct Passes<'a> {
    shapes: std::cell::RefCell<Vec<Option<Solved<'a>>>>,
    last_resort: std::cell::RefCell<Option<Arrangement<'a>>>,
    cards: std::cell::RefCell<Vec<(u64, CardSizes)>>,
}
impl<'a> Passes<'a> {
    fn cards(&self, measure: f64, size: impl FnOnce() -> CardSizes) -> CardSizes {
        let key = measure.to_bits();
        if let Some((_, sizes)) = self.cards.borrow().iter().find(|(at, _)| *at == key) {
            return sizes.clone();
        }
        let sizes = size();
        self.cards.borrow_mut().push((key, sizes.clone()));
        sizes
    }
    fn shape(
        &self,
        index: usize,
        scratch: &Canvas<'_>,
        solve: impl FnOnce() -> Result<Solved<'a>>,
    ) -> Result<Solved<'a>> {
        if let Some(Some(done)) = self.shapes.borrow().get(index) {
            scratch.checkpoint()?;
            return Ok(done.clone());
        }
        let done = solve()?;
        let mut shapes = self.shapes.borrow_mut();
        if shapes.len() <= index {
            shapes.resize_with(index + 1, || None);
        }
        shapes[index] = Some(done.clone());
        Ok(done)
    }
    fn last_resort(
        &self,
        scratch: &Canvas<'_>,
        solve: impl FnOnce() -> Result<Arrangement<'a>>,
    ) -> Result<Arrangement<'a>> {
        if let Some(done) = self.last_resort.borrow().as_ref() {
            scratch.checkpoint()?;
            return Ok(done.clone());
        }
        let done = solve()?;
        *self.last_resort.borrow_mut() = Some(done.clone());
        Ok(done)
    }
}

#[derive(Clone, Default)]
struct Tune {
    band: Vec<f64>,
    line: f64,
    across: f64,
    /// Minimum (width, height) a card needs for its attachment points.
    minimum: Vec<(f64, f64)>,
    /// How many ways of leaving and entering each relation has given up.
    turns: Vec<u8>,
}
#[derive(Clone, Copy, PartialEq)]
enum Item {
    Node(usize),
    /// A lane kept clear for the relation with this index.
    Lane(usize),
}
struct Placement<'a> {
    bounds: Vec<Rect>,
    frames: Vec<Framed<'a>>,
    /// Line of every node, in stacking order.
    line: Vec<usize>,
    band: Vec<usize>,
}

fn snap(value: f64) -> f64 {
    value.round()
}

/// Lines of items: a band wrapped at `wrap`, with lanes for skipping relations.
fn lines(
    view: &View,
    model: &Model<'_>,
    shape: Shape,
    ends: &[(usize, usize)],
) -> (Vec<Vec<Item>>, Vec<usize>) {
    let mut lines: Vec<Vec<Item>> = Vec::new();
    let mut band_of_line = Vec::new();
    for (band, group) in model.bands.iter().enumerate() {
        // A satellite travels with its anchor: wrapping counts units, an
        // anchor with the satellites that follow it in the band.
        let mut units: Vec<Vec<usize>> = Vec::new();
        for &node in &group.members {
            match (model.anchor(node), units.last_mut()) {
                (Some(anchor), Some(unit)) if group.members.contains(&anchor) => unit.push(node),
                _ => units.push(vec![node]),
            }
        }
        let size = if shape.wrap == 0 {
            units.len().max(1)
        } else {
            shape.wrap
        };
        for chunk in units.chunks(size) {
            lines.push(
                chunk
                    .iter()
                    .flatten()
                    .map(|&node| Item::Node(node))
                    .collect(),
            );
            band_of_line.push(band);
        }
    }
    if model.ranked && shape.wrap != 1 {
        let mut line_of = vec![0; view.nodes.len()];
        for (index, line) in lines.iter().enumerate() {
            for item in line {
                if let Item::Node(node) = item {
                    line_of[*node] = index;
                }
            }
        }
        for (edge, &(from, to)) in ends.iter().enumerate() {
            // Only forward relations pass through the ranks between their ends.
            for line in lines.iter_mut().take(line_of[to]).skip(line_of[from] + 1) {
                line.push(Item::Lane(edge));
            }
        }
    }
    (lines, band_of_line)
}

/// Pairs of items joined across two neighbouring lines.
fn links(lines: &[Vec<Item>], ends: &[(usize, usize)], nodes: usize) -> Vec<Vec<(usize, usize)>> {
    let mut line_of = vec![usize::MAX; nodes];
    for (index, line) in lines.iter().enumerate() {
        for item in line {
            if let Item::Node(node) = item {
                line_of[*node] = index;
            }
        }
    }
    let position =
        |line: usize, item: Item| lines[line].iter().position(|candidate| *candidate == item);
    let mut result = vec![Vec::new(); lines.len().saturating_sub(1)];
    for (edge, &(from, to)) in ends.iter().enumerate() {
        let (low, high, first, last) = if line_of[from] <= line_of[to] {
            (line_of[from], line_of[to], from, to)
        } else {
            (line_of[to], line_of[from], to, from)
        };
        if low == high {
            continue;
        }
        let mut previous = position(low, Item::Node(first));
        for line in low + 1..=high {
            let current = if line == high {
                position(line, Item::Node(last))
            } else {
                position(line, Item::Lane(edge))
            };
            if let (Some(a), Some(b)) = (previous, current) {
                result[line - 1].push((a, b));
            } else if line != high {
                // No lane: the relation is routed around, not through, this line.
                previous = None;
                continue;
            }
            previous = current;
        }
    }
    result
}

/// Order the items of every rank so that as few relations cross as possible.
/// Authored order wins every tie, so an uncrossed view keeps its order.
fn untangle(lines: &mut [Vec<Item>], ends: &[(usize, usize)], nodes: usize) {
    // Joined items per gap; membership does not change while lines are reordered.
    let joined: Vec<Vec<(Item, Item)>> = links(lines, ends, nodes)
        .iter()
        .enumerate()
        .map(|(gap, pairs)| {
            pairs
                .iter()
                .map(|&(a, b)| (lines[gap][a], lines[gap + 1][b]))
                .collect()
        })
        .collect();
    let crossed = |upper: &[Item], lower: &[Item], pairs: &[(Item, Item)]| {
        let at = |line: &[Item], item: Item| {
            line.iter()
                .position(|candidate| *candidate == item)
                .unwrap_or(0)
        };
        let placed: Vec<(usize, usize)> = pairs
            .iter()
            .map(|&(a, b)| (at(upper, a), at(lower, b)))
            .collect();
        let mut count = 0;
        for (index, a) in placed.iter().enumerate() {
            for b in &placed[index + 1..] {
                if (a.0 < b.0 && a.1 > b.1) || (a.0 > b.0 && a.1 < b.1) {
                    count += 1;
                }
            }
        }
        count
    };
    let cost = |lines: &[Vec<Item>], line: usize, candidate: &[Item]| {
        let mut total = 0;
        if line > 0 {
            total += crossed(&lines[line - 1], candidate, &joined[line - 1]);
        }
        if line + 1 < lines.len() {
            total += crossed(candidate, &lines[line + 1], &joined[line]);
        }
        total
    };
    fn permute(order: &mut Vec<usize>, used: &mut Vec<bool>, visit: &mut dyn FnMut(&[usize])) {
        if order.len() == used.len() {
            visit(order);
            return;
        }
        for next in 0..used.len() {
            if !used[next] {
                used[next] = true;
                order.push(next);
                permute(order, used, visit);
                order.pop();
                used[next] = false;
            }
        }
    }
    for _ in 0..4 {
        let mut improved = false;
        let order: Vec<usize> = (0..lines.len()).chain((0..lines.len()).rev()).collect();
        for line in order {
            let original = lines[line].clone();
            if original.len() < 2 {
                continue;
            }
            let mut best = (cost(lines, line, &original), 0usize, original.clone());
            if best.0 == 0 {
                continue;
            }
            if original.len() <= 6 {
                let mut candidate = original.clone();
                permute(
                    &mut Vec::with_capacity(original.len()),
                    &mut vec![false; original.len()],
                    &mut |order| {
                        for (slot, &from) in order.iter().enumerate() {
                            candidate[slot] = original[from];
                        }
                        let moved = order
                            .iter()
                            .enumerate()
                            .map(|(to, &from)| to.abs_diff(from))
                            .sum::<usize>();
                        let crossings = cost(lines, line, &candidate);
                        if crossings < best.0 || (crossings == best.0 && moved < best.1) {
                            best = (crossings, moved, candidate.clone());
                        }
                    },
                );
            } else {
                // Larger ranks improve by neighbour swaps, which always terminates.
                let mut current = original.clone();
                loop {
                    let mut swapped = false;
                    for index in 0..current.len() - 1 {
                        current.swap(index, index + 1);
                        let crossings = cost(lines, line, &current);
                        if crossings < best.0 {
                            best = (crossings, 0, current.clone());
                            swapped = true;
                        } else {
                            current.swap(index, index + 1);
                        }
                    }
                    if !swapped {
                        break;
                    }
                }
            }
            if best.2 != original {
                lines[line] = best.2;
                improved = true;
            }
        }
        if !improved {
            break;
        }
    }
}

/// Centre of every item across its line. No line grows past the longest one:
/// inside that extent an item moves to the middle of the items it is joined to
/// in the neighbouring line, so their relation is straight, while order and
/// the gaps between neighbours are kept.
fn align(
    lines: &[Vec<Item>],
    span: &dyn Fn(Item) -> f64,
    gap: &dyn Fn(Item, Item) -> f64,
    joined: &[Vec<(usize, usize)>],
    balanced: bool,
) -> Vec<Vec<f64>> {
    // Packed start of every item, and the room the items after it still need.
    let packed = |line: &[Item]| -> Vec<f64> {
        let mut starts = Vec::with_capacity(line.len());
        let mut cursor = 0.0;
        for (slot, item) in line.iter().enumerate() {
            if slot > 0 {
                cursor += gap(line[slot - 1], *item);
            }
            starts.push(cursor);
            cursor += span(*item);
        }
        starts
    };
    let length = |line: &[Item]| {
        packed(line)
            .last()
            .zip(line.last())
            .map_or(0.0, |(start, item)| start + span(*item))
    };
    let extent = lines.iter().map(|line| length(line)).fold(0.0, f64::max);
    // Open every line in the middle of the extent; sweeps then pull items into line.
    let mut start: Vec<Vec<f64>> = lines
        .iter()
        .map(|line| {
            packed(line)
                .iter()
                .map(|value| snap(value + (extent - length(line)) / 2.0))
                .collect()
        })
        .collect();
    let centre = |start: &Vec<Vec<f64>>, line: usize, slot: usize| {
        start[line][slot] + span(lines[line][slot]) / 2.0
    };
    for sweep in 0..8 {
        let downward = sweep % 2 == 0;
        let order: Vec<usize> = if downward {
            (1..lines.len()).collect()
        } else {
            (0..lines.len().saturating_sub(1)).rev().collect()
        };
        let mut moved = false;
        for line in order {
            let reference = if downward { line - 1 } else { line + 1 };
            let pairs = &joined[line.min(reference)];
            let items = &lines[line];
            // Where each item would sit to face the middle one of its relations.
            let wanted: Vec<Option<f64>> = (0..items.len())
                .map(|slot| {
                    let mut others: Vec<f64> = pairs
                        .iter()
                        .filter_map(|&(upper, lower)| {
                            let (own, other) = if line < reference {
                                (upper, lower)
                            } else {
                                (lower, upper)
                            };
                            (own == slot).then(|| centre(&start, reference, other))
                        })
                        .collect();
                    if others.is_empty() {
                        return None;
                    }
                    others.sort_by(f64::total_cmp);
                    // A balanced model centres an item between its two middle
                    // relations, so a shared child sits under both parents.
                    let middle = if balanced && others.len().is_multiple_of(2) {
                        (others[others.len() / 2 - 1] + others[others.len() / 2]) / 2.0
                    } else {
                        others[(others.len() - 1) / 2]
                    };
                    Some(middle - span(items[slot]) / 2.0)
                })
                .collect();
            // Room that the items after `slot` need when packed against the far end.
            let mut tail = vec![0.0; items.len() + 1];
            for slot in (0..items.len()).rev() {
                tail[slot] = span(items[slot])
                    + if slot + 1 < items.len() {
                        gap(items[slot], items[slot + 1]) + tail[slot + 1]
                    } else {
                        0.0
                    };
            }
            let mut cursor = 0.0;
            for slot in 0..items.len() {
                let low = if slot == 0 {
                    0.0
                } else {
                    cursor + gap(items[slot - 1], items[slot])
                };
                let high = (extent - tail[slot]).max(low);
                let value = snap(wanted[slot].unwrap_or(start[line][slot]).clamp(low, high));
                if (value - start[line][slot]).abs() > 0.5 {
                    start[line][slot] = value;
                    moved = true;
                }
                cursor = start[line][slot] + span(items[slot]);
            }
        }
        if !moved && sweep > 0 {
            break;
        }
    }
    (0..lines.len())
        .map(|line| {
            (0..lines[line].len())
                .map(|slot| centre(&start, line, slot))
                .collect()
        })
        .collect()
}

fn label_width(value: &str) -> f64 {
    if value.is_empty() {
        0.0
    } else {
        (text::uppercase_width(value, 8.0) + 16.0).ceil()
    }
}

fn title_lines(label: &str, width: f64) -> usize {
    let mut count = 1;
    let mut used = 0.0;
    for word in label.split_whitespace() {
        let advance = text::width(word, 14.0);
        if used > 0.0 && used + text::width(" ", 14.0) + advance > width + 0.01 {
            count += 1;
            used = advance;
        } else {
            used += if used > 0.0 {
                text::width(" ", 14.0)
            } else {
                0.0
            } + advance;
        }
    }
    count
}

/// The ordered lines of a model at one wrap. Order does not depend on the
/// measure or the direction, so every shape with this wrap shares it.
struct Order {
    wrap: usize,
    lines: Vec<Vec<Item>>,
    band_of_line: Vec<usize>,
}
fn ordered(view: &View, model: &Model<'_>, wrap: usize, ends: &[(usize, usize)]) -> Order {
    let (mut lines, band_of_line) = lines(
        view,
        model,
        Shape {
            down: true,
            measure: 0.0,
            wrap,
            tight: false,
        },
        ends,
    );
    if model.ranked {
        untangle(&mut lines, ends, view.nodes.len());
    }
    if !model.anchors.is_empty() {
        for line in &mut lines {
            reglue(model, line);
        }
    }
    Order {
        wrap,
        lines,
        band_of_line,
    }
}

/// Put every satellite back beside its anchor after the line was reordered:
/// the first to the right, the second to the left, and so on outward.
fn reglue(model: &Model<'_>, line: &mut Vec<Item>) {
    let held = |item: &Item| matches!(item, Item::Node(node) if model.anchor(*node).is_some_and(|anchor| line_has(line, anchor)));
    fn line_has(line: &[Item], node: usize) -> bool {
        line.contains(&Item::Node(node))
    }
    let satellites: Vec<Item> = line.iter().copied().filter(|item| held(item)).collect();
    if satellites.is_empty() {
        return;
    }
    line.retain(|item| !satellites.contains(item));
    let mut glued = Vec::with_capacity(line.len() + satellites.len());
    for item in line.iter().copied() {
        let own: Vec<Item> = match item {
            Item::Node(node) => satellites.iter().copied().filter(|candidate| matches!(candidate, Item::Node(other) if model.anchor(*other) == Some(node))).collect(),
            Item::Lane(_) => Vec::new(),
        };
        let left: Vec<Item> = own.iter().copied().skip(1).step_by(2).collect();
        glued.extend(left.into_iter().rev());
        glued.push(item);
        glued.extend(own.iter().copied().step_by(2));
    }
    *line = glued;
}

/// Pull every satellite in to the closest spacing beside its anchor, outward
/// from the anchor on each side. Gaps only shrink, so nothing comes to overlap.
fn hug(
    model: &Model<'_>,
    lines: &[Vec<Item>],
    centres: &mut [Vec<f64>],
    span: &dyn Fn(Item) -> f64,
    gap: &dyn Fn(Item, Item) -> f64,
) {
    for (index, line) in lines.iter().enumerate() {
        for (slot, item) in line.iter().enumerate() {
            let Item::Node(node) = item else { continue };
            if model.anchor(*node).is_some() {
                continue;
            }
            let mut right = slot;
            while let Some(Item::Node(next)) = line.get(right + 1) {
                if model.anchor(*next) != Some(*node) {
                    break;
                }
                let edge = centres[index][right]
                    + span(line[right]) / 2.0
                    + gap(line[right], line[right + 1]);
                centres[index][right + 1] =
                    snap(edge + span(line[right + 1]) / 2.0).min(centres[index][right + 1]);
                right += 1;
            }
            let mut left = slot;
            while left > 0 {
                let Item::Node(previous) = line[left - 1] else {
                    break;
                };
                if model.anchor(previous) != Some(*node) {
                    break;
                }
                let edge =
                    centres[index][left] - span(line[left]) / 2.0 - gap(line[left - 1], line[left]);
                centres[index][left - 1] =
                    snap(edge - span(line[left - 1]) / 2.0).max(centres[index][left - 1]);
                left -= 1;
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one placement; the arguments are its independent inputs"
)]
fn place<'a>(
    view: &'a View,
    model: &Model<'a>,
    shape: Shape,
    order: &Order,
    tune: &Tune,
    tags: &dyn Fn(usize) -> (&'a str, Option<String>, Option<String>),
    ends: &[(usize, usize)],
    kept: &Passes<'a>,
) -> Placement<'a> {
    let count = view.nodes.len();
    let (lines, band_of_line) = (&order.lines, &order.band_of_line);
    let cards = kept.cards(shape.measure, || {
        (0..count)
            .map(|node| {
                let (tag, badge, heading) = tags(node);
                card(
                    &view.nodes[node],
                    tag,
                    badge.as_deref(),
                    heading.as_deref(),
                    shape.measure,
                )
            })
            .collect()
    });
    let mut size: Vec<(f64, f64)> = (0..count)
        .map(|node| {
            let (w, h) = cards[node];
            let minimum = tune.minimum.get(node).copied().unwrap_or((0.0, 0.0));
            let fan = if model.balanced {
                ends.iter().filter(|&&(from, _)| from == node).count()
            } else {
                0
            };
            let width = if fan > 1 {
                w.max(32.0 + 12.0 * f64::from(u32::try_from(fan).unwrap_or(u32::MAX)))
            } else {
                w
            };
            (width.max(minimum.0), h.max(minimum.1))
        })
        .collect();
    // Stretch along the stacking axis: one height per row, one width per column.
    let mut thickness = vec![0.0_f64; lines.len()];
    for (index, line) in lines.iter().enumerate() {
        for item in line {
            if let Item::Node(node) = item {
                thickness[index] = thickness[index].max(if shape.down {
                    size[*node].1
                } else {
                    size[*node].0
                });
            }
        }
    }
    // A column holds its group title on at most three lines.
    if !shape.down {
        for (index, &band) in band_of_line.iter().enumerate() {
            if let Some((_, label, _)) = model.bands[band].frame {
                let mut width = thickness[index].max(
                    label
                        .split_whitespace()
                        .map(|word| text::width(word, 14.0))
                        .fold(0.0, f64::max),
                );
                while title_lines(label, width) > 3 {
                    width += 16.0;
                }
                thickness[index] = (width / 4.0).ceil() * 4.0;
            }
        }
    }
    for (index, line) in lines.iter().enumerate() {
        for item in line {
            if let Item::Node(node) = item {
                if shape.down {
                    size[*node].1 = thickness[index]
                } else {
                    size[*node].0 = thickness[index]
                }
            }
        }
    }
    let labelled = |a: usize, b: usize| {
        view.edges
            .iter()
            .zip(ends)
            .filter(|(_, pair)| (pair.0 == a && pair.1 == b) || (pair.0 == b && pair.1 == a))
            .map(|(edge, _)| (true, label_width(&edge.label)))
            .fold((false, 0.0_f64), |all, one| (true, all.1.max(one.1)))
    };
    let span = |item: Item| match item {
        Item::Node(node) => {
            if shape.down {
                size[node].0
            } else {
                size[node].1
            }
        }
        Item::Lane(_) => 0.0,
    };
    let gap = |left: Item, right: Item| match (left, right) {
        (Item::Node(a), Item::Node(b)) => {
            let (joined, label) = labelled(a, b);
            let base = if !joined {
                if shape.tight { 16.0 } else { 24.0 }
            } else if shape.down {
                // A relation between neighbours runs along the row; its label sits above it.
                if label > 0.0 { label + 28.0 } else { 40.0 }
            } else if label > 0.0 {
                44.0
            } else {
                32.0
            };
            base + tune.across
        }
        (Item::Lane(_), Item::Lane(_)) => 14.0,
        _ => 18.0 + tune.across / 2.0,
    };
    let joined = links(lines, ends, count);
    let mut centres = align(lines, &span, &gap, &joined, model.balanced);
    if !model.anchors.is_empty() {
        hug(model, lines, &mut centres, &span, &gap);
    }
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for (index, line) in lines.iter().enumerate() {
        for (slot, item) in line.iter().enumerate() {
            if matches!(item, Item::Node(_)) {
                low = low.min(centres[index][slot] - span(*item) / 2.0);
                high = high.max(centres[index][slot] + span(*item) / 2.0);
            }
        }
    }
    if !low.is_finite() {
        low = 0.0;
        high = 0.0;
    }
    // A row is at least wide enough for its group title on three lines.
    if shape.down {
        for band in &model.bands {
            if let Some((_, label, _)) = band.frame {
                let mut width = label
                    .split_whitespace()
                    .map(|word| text::width(word, 14.0))
                    .fold(0.0, f64::max)
                    .ceil();
                while title_lines(label, width) > 3 {
                    width += 16.0;
                }
                high = high.max(low + width);
            }
        }
    }
    // Stack the lines; frames add their padding and title strip.
    let band_count = model.bands.len();
    let framed = |band: usize| model.bands[band].frame.is_some();
    let any_frame = (0..band_count).any(framed);
    let line_of_band = |band: usize| -> Vec<usize> {
        (0..lines.len())
            .filter(|&line| band_of_line[line] == band)
            .collect()
    };
    // Titles: over a column they wrap to the column and share one strip height;
    // over a row each takes what it needs.
    let across_extent = high - low;
    // Under a row title runs a lane, so a relation can still reach a card
    // that sits below the words.
    let strip = |band: usize, inner: f64| -> f64 {
        match model.bands[band].frame {
            Some((_, label, _)) if !label.is_empty() => {
                title_lines(label, inner) as f64 * 20.0 + if shape.down { 18.0 } else { 6.0 }
            }
            _ => 0.0,
        }
    };
    let column_strip = if shape.down {
        0.0
    } else {
        (0..band_count)
            .map(|band| {
                line_of_band(band)
                    .iter()
                    .map(|&line| thickness[line])
                    .fold(0.0, f64::max)
            })
            .enumerate()
            .map(|(band, inner)| strip(band, inner))
            .fold(0.0, f64::max)
    };
    let band_gap = |band: usize| -> f64 {
        // Room between band `band` and the next for the relations crossing it.
        let crossing: Vec<f64> = view
            .edges
            .iter()
            .zip(ends)
            .filter(|(_, pair)| {
                let (a, b) = (band_index(model, pair.0), band_index(model, pair.1));
                a.min(b) <= band && a.max(b) > band
            })
            .map(|(edge, _)| label_width(&edge.label))
            .collect();
        let widest = crossing.iter().copied().fold(0.0, f64::max);
        let base = if shape.down {
            if widest > 0.0 {
                56.0
            } else if crossing.is_empty() {
                28.0
            } else {
                44.0
            }
        } else if widest > 0.0 {
            widest + 44.0
        } else if crossing.is_empty() {
            28.0
        } else {
            48.0
        };
        // Frames already hold their members away from the gap.
        let inset = if framed(band) { PAD } else { 0.0 }
            + if band + 1 < band_count && framed(band + 1) {
                PAD
            } else {
                0.0
            };
        // A gap that relations cross keeps a middle track clear of both frames.
        let mut base = if shape.tight { base - 12.0 } else { base };
        if model.balanced
            && let Some(band_model) = model.bands.get(band)
        {
            for &source in &band_model.members {
                let n = ends
                    .iter()
                    .filter(|&&(from, to)| from == source && band_index(model, to) > band)
                    .count();
                if n > 1 {
                    base =
                        base.max(28.0 + f64::from(u32::try_from(n - 1).unwrap_or(u32::MAX)) * 12.0);
                }
            }
        }
        (base - inset).max(if crossing.is_empty() {
            20.0
        } else if inset > 0.0 && widest > 0.0 && shape.down {
            // A two-line mask plus clearance above and below.
            44.0
        } else if shape.down {
            32.0
        } else {
            36.0
        }) + tune.band.get(band).copied().unwrap_or(0.0)
    };
    let mut origin = vec![0.0; lines.len()];
    let mut frame_extent = vec![(0.0, 0.0); band_count];
    let mut cursor = 0.0;
    for (band, extent) in frame_extent.iter_mut().enumerate() {
        let own = line_of_band(band);
        if own.is_empty() {
            continue;
        }
        let start = cursor;
        if framed(band) {
            cursor += PAD
                + if shape.down {
                    strip(band, across_extent)
                } else {
                    0.0
                };
        }
        for (position, &line) in own.iter().enumerate() {
            if position > 0 {
                cursor += 28.0 + tune.line;
            }
            origin[line] = cursor;
            cursor += thickness[line];
        }
        if framed(band) {
            cursor += PAD;
        }
        *extent = (start, cursor);
        cursor += band_gap(band);
    }
    let across_shift = if any_frame { PAD + column_strip } else { 0.0 };
    let mut bounds = vec![
        Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0
        };
        count
    ];
    let mut line = vec![0; count];
    let mut band = vec![0; count];
    for (index, items) in lines.iter().enumerate() {
        for (slot, item) in items.iter().enumerate() {
            if let Item::Node(node) = item {
                let centre = centres[index][slot] - low + across_shift;
                let (w, h) = size[*node];
                bounds[*node] = if shape.down {
                    Rect {
                        x: snap(centre - w / 2.0),
                        y: snap(origin[index]),
                        width: w,
                        height: h,
                    }
                } else {
                    Rect {
                        x: snap(origin[index]),
                        y: snap(centre - h / 2.0),
                        width: w,
                        height: h,
                    }
                };
                line[*node] = index;
                band[*node] = band_of_line[index];
            }
        }
    }
    let mut frames = Vec::new();
    for (index, group) in model.bands.iter().enumerate() {
        let Some((id, label, dashed)) = group.frame else {
            continue;
        };
        if line_of_band(index).is_empty() {
            continue;
        }
        let (start, end) = frame_extent[index];
        let across_end = across_extent + across_shift + PAD;
        // The title box hugs its text, so routes and labels only keep off the words.
        let hug = |inner: f64| {
            let (width, count) = text::fit(label, inner, 14.0);
            (width.ceil().min(inner), count as f64 * 20.0)
        };
        let (frame, title) = if shape.down {
            let (width, height) = hug(across_extent);
            (
                Rect {
                    x: 0.0,
                    y: start,
                    width: across_end,
                    height: end - start,
                },
                Rect {
                    x: PAD,
                    y: start + 8.0,
                    width,
                    height,
                },
            )
        } else {
            let (width, height) = hug(end - start - 2.0 * PAD);
            (
                Rect {
                    x: start,
                    y: 0.0,
                    width: end - start,
                    height: across_end,
                },
                Rect {
                    x: start + PAD,
                    y: 8.0,
                    width,
                    height,
                },
            )
        };
        frames.push(Framed {
            id,
            label,
            dashed,
            bounds: frame,
            title,
        });
    }
    Placement {
        bounds,
        frames,
        line,
        band,
    }
}

fn band_index(model: &Model<'_>, node: usize) -> usize {
    model
        .bands
        .iter()
        .position(|band| band.members.contains(&node))
        .unwrap_or(0)
}

fn side_range(bounds: Rect, side: Side) -> (f64, f64) {
    if matches!(side, Side::Left | Side::Right) {
        (bounds.y, bounds.bottom())
    } else {
        (bounds.x, bounds.right())
    }
}

/// Sides and attachment points for every relation. Aligned ends share one
/// coordinate so the relation is straight; the others spread along the side
/// facing their other end, ordered so that neighbours do not cross.
/// Returns the cards that are too short for their attachment points.
fn attach(
    view: &View,
    placement: &Placement<'_>,
    shape: Shape,
    ranked: bool,
    ends: &[(usize, usize)],
    turns: &[u8],
    routes: &mut [Route<'_>],
) -> Vec<(usize, bool, f64)> {
    let bounds = &placement.bounds;
    let diamond = |node: usize| {
        matches!(
            view.nodes[node].data,
            NodeData::Decision {} | NodeData::Merge {}
        )
    };
    let between = |a: Rect, b: Rect, vertical: bool, low: f64, high: f64, skip: (usize, usize)| {
        // Another card inside the corridor two facing sides would use.
        let corridor = if vertical {
            Rect {
                x: low,
                y: a.bottom().min(b.bottom()),
                width: high - low,
                height: (a.y.max(b.y) - a.bottom().min(b.bottom())).max(0.0),
            }
        } else {
            Rect {
                x: a.right().min(b.right()),
                y: low,
                width: (a.x.max(b.x) - a.right().min(b.right())).max(0.0),
                height: high - low,
            }
        };
        bounds
            .iter()
            .enumerate()
            .any(|(index, other)| index != skip.0 && index != skip.1 && other.intersects(corridor))
    };
    #[derive(Clone, Copy)]
    struct End {
        side: Side,
        fixed: Option<f64>,
        want: f64,
    }
    // The words of a row title cover part of the top side of the cards under
    // them; relations from other bands attach beside the words where a card
    // reaches past them.
    let covered = |node: usize, side: Side, other: usize| -> Option<(f64, f64)> {
        if !shape.down || side != Side::Top || placement.band[node] == placement.band[other] {
            return None;
        }
        let first = placement
            .band
            .iter()
            .zip(&placement.line)
            .filter(|(band, _)| **band == placement.band[node])
            .map(|(_, line)| *line)
            .min()?;
        if placement.line[node] != first {
            return None;
        }
        let title = placement
            .frames
            .iter()
            .find(|frame| {
                frame.title.y < bounds[node].y
                    && frame.bounds.y < bounds[node].y
                    && frame.bounds.bottom() > bounds[node].y
                    && !frame.label.is_empty()
            })?
            .title;
        (title.right() + 14.0 > bounds[node].x + 8.0 && title.x - 14.0 < bounds[node].right() - 8.0)
            .then_some((title.x - 14.0, title.right() + 14.0))
    };
    let open = |node: usize, side: Side, other: usize| -> (f64, f64) {
        // The part of a side where an end may attach.
        let (start, finish) = side_range(bounds[node], side);
        let (low, high) = (start + 8.0, (finish - 8.0).max(start + 8.0));
        match covered(node, side, other) {
            Some((_, right)) if right <= high => (right.max(low), high),
            Some((left, _)) if left >= low => (low, left.min(high)),
            _ => (low, high),
        }
    };
    let mut chosen: Vec<Option<(End, End)>> = vec![None; routes.len()];
    // Brackets so far on (far, near) sides: [above/below, right/left], and
    // the lines each upright bracket spans with its side.
    let mut brackets = [(0usize, 0usize); 2];
    let mut spans: Vec<(usize, usize, bool)> = Vec::new();
    let mut straight: Vec<(f64, usize, bool, f64, f64)> = Vec::new();
    for (edge, &(from, to)) in ends.iter().enumerate() {
        if routes[edge].source.is_some() || routes[edge].target.is_some() || from == to {
            continue;
        }
        let (a, b) = (bounds[from], bounds[to]);
        let overlap_x = (a.x.max(b.x), a.right().min(b.right()));
        let overlap_y = (a.y.max(b.y), a.bottom().min(b.bottom()));
        let apart_x = b.x >= a.right() || a.x >= b.right();
        let apart_y = b.y >= a.bottom() || a.y >= b.bottom();
        let vertical_pair = if b.cy() >= a.cy() {
            (Side::Bottom, Side::Top)
        } else {
            (Side::Top, Side::Bottom)
        };
        let horizontal_pair = if b.cx() >= a.cx() {
            (Side::Right, Side::Left)
        } else {
            (Side::Left, Side::Right)
        };
        let end = |side: Side, _own: Rect, other: Rect| End {
            side,
            fixed: None,
            want: if matches!(side, Side::Left | Side::Right) {
                other.cy()
            } else {
                other.cx()
            },
        };
        let aligned_x = apart_y && overlap_x.1 - overlap_x.0 >= 20.0;
        let aligned_y = apart_x && overlap_y.1 - overlap_y.0 >= 20.0;
        // An outward bracket on the side where it is shortest; equal sides
        // take turns, so brackets nest as little as possible. Ends are mirrored
        // along their side: the farther the other end, the farther out it
        // attaches, and nested brackets do not cross.
        let mut bracket = |vertical_sides: bool| {
            let (low, high) = if vertical_sides {
                // Left or right of both cards.
                let (top, bottom) = (a.y.min(b.y), a.bottom().max(b.bottom()));
                let reach = |edge: fn(&Rect) -> f64, pick: fn(f64, f64) -> f64| {
                    bounds
                        .iter()
                        .filter(|other| other.bottom() > top && other.y < bottom)
                        .map(edge)
                        .fold(edge(&a), pick)
                };
                (reach(|r| r.x, f64::min), reach(|r| r.right(), f64::max))
            } else {
                let (left, right) = (a.x.min(b.x), a.right().max(b.right()));
                let reach = |edge: fn(&Rect) -> f64, pick: fn(f64, f64) -> f64| {
                    bounds
                        .iter()
                        .filter(|other| other.right() > left && other.x < right)
                        .map(edge)
                        .fold(edge(&a), pick)
                };
                (reach(|r| r.y, f64::min), reach(|r| r.bottom(), f64::max))
            };
            let before = if vertical_sides {
                (a.x - low) + (b.x - low)
            } else {
                (a.y - low) + (b.y - low)
            };
            let after = if vertical_sides {
                (high - a.right()) + (high - b.right())
            } else {
                (high - a.bottom()) + (high - b.bottom())
            };
            // Two brackets on one side cross when their spans overlap without
            // nesting, so a bracket takes the side where it crosses fewer. A
            // single column otherwise keeps them on one side, which keeps it
            // narrow; elsewhere equal sides take turns.
            let span = (
                placement.line[from].min(placement.line[to]),
                placement.line[from].max(placement.line[to]),
            );
            let crossed = |far: bool| {
                spans
                    .iter()
                    .filter(|(low, high, side)| {
                        *side == far
                            && ((*low < span.0 && span.0 < *high && *high < span.1)
                                || (span.0 < *low && *low < span.1 && span.1 < *high))
                    })
                    .count()
            };
            let later = if vertical_sides && crossed(true) != crossed(false) {
                crossed(true) < crossed(false)
            } else if shape.down && shape.wrap == 1 && vertical_sides {
                // Two nested brackets still find room for both labels; a third goes to the other side.
                let (right, left) = brackets[1];
                right < 2 || (left >= 2 && right <= left)
            } else if (after - before).abs() < 24.0 {
                brackets[usize::from(vertical_sides)].0 <= brackets[usize::from(vertical_sides)].1
            } else {
                after <= before
            };
            if later {
                brackets[usize::from(vertical_sides)].0 += 1
            } else {
                brackets[usize::from(vertical_sides)].1 += 1
            }
            if vertical_sides {
                spans.push((span.0, span.1, later));
            }
            let side = match (vertical_sides, later) {
                (true, true) => Side::Right,
                (true, false) => Side::Left,
                (false, true) => Side::Bottom,
                (false, false) => Side::Top,
            };
            let mirrored = |own: Rect, other: Rect| End {
                side,
                fixed: None,
                want: if vertical_sides {
                    2.0 * own.cy() - other.cy()
                } else {
                    2.0 * own.cx() - other.cx()
                },
            };
            (mirrored(a, b), mirrored(b, a))
        };
        let pair = if aligned_x && !between(a, b, true, overlap_x.0, overlap_x.1, (from, to)) {
            straight.push((
                overlap_x.1 - overlap_x.0,
                edge,
                true,
                overlap_x.0,
                overlap_x.1,
            ));
            (end(vertical_pair.0, a, b), end(vertical_pair.1, b, a))
        } else if aligned_y && !between(a, b, false, overlap_y.0, overlap_y.1, (from, to)) {
            straight.push((
                overlap_y.1 - overlap_y.0,
                edge,
                false,
                overlap_y.0,
                overlap_y.1,
            ));
            (end(horizontal_pair.0, a, b), end(horizontal_pair.1, b, a))
        } else if aligned_x {
            bracket(true)
        } else if aligned_y {
            bracket(false)
        } else if ranked && placement.line[to] < placement.line[from] {
            // A return against the flow leaves and enters on one outer side.
            bracket(shape.down)
        } else {
            let room_y = (a.y.max(b.y) - a.bottom().min(b.bottom())) >= 28.0;
            let room_x = (a.x.max(b.x) - a.right().min(b.right())) >= 28.0;
            // Two elbows along either axis, or one corner in either order.
            let (down_down, across_across) = (
                (vertical_pair.0, vertical_pair.1),
                (horizontal_pair.0, horizontal_pair.1),
            );
            let (down_across, across_down) = (
                (vertical_pair.0, horizontal_pair.1),
                (horizontal_pair.0, vertical_pair.1),
            );
            let along_stack = if shape.down { room_y } else { !room_x };
            let first = if along_stack && room_y {
                // A decision branches from its side tips; a merge is entered on them.
                if shape.down && diamond(from) && room_x {
                    across_down
                } else if shape.down && diamond(to) && room_x {
                    down_across
                } else {
                    down_down
                }
            } else if room_x {
                if !shape.down && diamond(from) && room_y {
                    down_across
                } else if !shape.down && diamond(to) && room_y {
                    across_down
                } else {
                    across_across
                }
            } else {
                down_down
            };
            // A relation that found no route this way tries the next way.
            let mut order = vec![first];
            for option in [down_across, across_down, down_down, across_across] {
                if !order.contains(&option) {
                    order.push(option);
                }
            }
            let (leave, enter) =
                order[usize::from(turns.get(edge).copied().unwrap_or(0)) % order.len()];
            (end(leave, a, b), end(enter, b, a))
        };
        chosen[edge] = Some(pair);
    }
    // Straight relations first, the most constrained before the others.
    straight.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut taken: Vec<(usize, Side, f64)> = Vec::new();
    for &(_, edge, _, low, high) in &straight {
        let (from, to) = ends[edge];
        let Some((mut source, mut target)) = chosen[edge] else {
            continue;
        };
        let (a, b) = (
            side_range(bounds[from], source.side),
            side_range(bounds[to], target.side),
        );
        let (open_a, open_b) = (open(from, source.side, to), open(to, target.side, from));
        let (low, high) = (
            (low + 10.0).max(open_a.0).max(open_b.0),
            (high - 10.0).min(open_a.1).min(open_b.1),
        );
        if high < low {
            continue;
        }
        // The shorter side decides: its middle, as far as the overlap allows.
        let preferred = if a.1 - a.0 <= b.1 - b.0 {
            (a.0 + a.1) / 2.0
        } else {
            (b.0 + b.1) / 2.0
        };
        let preferred = snap(preferred.clamp(low, high));
        let free = |value: f64| {
            taken.iter().all(|&(node, side, used)| {
                !((node == from && side == source.side) || (node == to && side == target.side))
                    || (used - value).abs() >= 12.0
            })
        };
        let mut found = None;
        let mut step = 0.0;
        while preferred - step >= low || preferred + step <= high {
            for candidate in [preferred - step, preferred + step] {
                if found.is_none() && candidate >= low && candidate <= high && free(candidate) {
                    found = Some(candidate);
                }
            }
            if found.is_some() {
                break;
            }
            step += 2.0;
        }
        if let Some(value) = found {
            source.fixed = Some(value);
            target.fixed = Some(value);
            taken.push((from, source.side, value));
            taken.push((to, target.side, value));
            chosen[edge] = Some((source, target));
        }
    }
    // Spread the remaining ends along each side, in the order of where they lead.
    let mut short = Vec::new();
    let mut offsets: Vec<(Option<f64>, Option<f64>)> = vec![(None, None); routes.len()];
    let mut keys: Vec<(usize, Side)> = Vec::new();
    for (edge, pair) in chosen.iter().enumerate() {
        if let Some((source, target)) = pair {
            for key in [(ends[edge].0, source.side), (ends[edge].1, target.side)] {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
    }
    keys.sort();
    for round in 0..4 {
        short.clear();
        // A straight relation squeezed against its neighbours gives up its fixed
        // coordinate at both ends and bends like the others.
        let mut crowded: Vec<usize> = Vec::new();
        for &(node, side) in &keys {
            let (start, finish) = side_range(bounds[node], side);
            let length = finish - start;
            let separation = if length < 48.0 { 8.0 } else { 12.0 };
            let mut group: Vec<(usize, bool, End)> = Vec::new();
            for (edge, pair) in chosen.iter().enumerate() {
                if let Some((source, target)) = pair {
                    if ends[edge].0 == node && source.side == side {
                        group.push((edge, false, *source));
                    }
                    if ends[edge].1 == node && target.side == side {
                        group.push((edge, true, *target));
                    }
                }
            }
            let needed = 16.0 + (group.len() as f64 - 1.0) * separation;
            if needed > length + 0.01 {
                short.push((
                    node,
                    matches!(side, Side::Left | Side::Right),
                    16.0 + (group.len() as f64 - 1.0) * 12.0,
                ));
            }
            group.sort_by(|a, b| {
                a.2.fixed
                    .unwrap_or(a.2.want)
                    .total_cmp(&b.2.fixed.unwrap_or(b.2.want))
                    .then(view.edges[a.0].id.cmp(&view.edges[b.0].id))
                    .then(a.1.cmp(&b.1))
            });
            let total = group.len();
            let mut position: Vec<f64> = group
                .iter()
                .enumerate()
                .map(|(slot, (_, _, end))| {
                    end.fixed.unwrap_or_else(|| {
                        if total == 1 || diamond(node) && end.want >= start && end.want <= finish {
                            snap((start + finish) / 2.0)
                        } else {
                            snap(start + length * (slot + 1) as f64 / (total + 1) as f64)
                        }
                    })
                })
                .collect();
            let (mut low, mut high) = (start + 8.0, (finish - 8.0).max(start + 8.0));
            for (edge, target, _) in &group {
                let other = if *target {
                    ends[*edge].0
                } else {
                    ends[*edge].1
                };
                let (open_low, open_high) = open(node, side, other);
                if open_high - open_low >= (total as f64 - 1.0) * separation {
                    low = low.max(open_low);
                    high = high.min(open_high);
                }
            }
            for slot in 0..total {
                if group[slot].2.fixed.is_none() {
                    position[slot] = position[slot].clamp(low, high);
                    let floor = if slot == 0 {
                        low
                    } else {
                        position[slot - 1] + separation
                    };
                    position[slot] = position[slot].max(floor);
                }
            }
            for slot in (0..total).rev() {
                if group[slot].2.fixed.is_none() {
                    let ceiling = if slot + 1 == total {
                        high
                    } else {
                        position[slot + 1] - separation
                    };
                    position[slot] = position[slot].min(ceiling);
                }
            }
            for slot in 0..total {
                let tight = (slot > 0 && position[slot] - position[slot - 1] < separation - 0.01)
                    || position[slot] < low - 0.01
                    || position[slot] > high + 0.01;
                if tight {
                    for near in [slot.saturating_sub(1), slot] {
                        if group[near].2.fixed.is_some() && !crowded.contains(&group[near].0) {
                            crowded.push(group[near].0);
                        }
                    }
                }
            }
            for (slot, (edge, target, _)) in group.iter().enumerate() {
                let offset = snap(position[slot]).clamp(low, high) - start;
                if *target {
                    offsets[*edge].1 = Some(offset)
                } else {
                    offsets[*edge].0 = Some(offset)
                }
            }
        }
        if crowded.is_empty() || round == 3 {
            break;
        }
        for edge in crowded {
            if let Some((source, target)) = chosen[edge].as_mut() {
                source.fixed = None;
                target.fixed = None;
            }
        }
    }
    // Two facing ends a few pixels apart would need a jog too short to draw:
    // one end moves onto the other's line where its side has room.
    let coordinate = |edge: usize,
                      target: bool,
                      offsets: &[(Option<f64>, Option<f64>)]|
     -> Option<(usize, Side, f64, f64, f64)> {
        let (pair, node) = (
            chosen[edge]?,
            if target { ends[edge].1 } else { ends[edge].0 },
        );
        let side = if target { pair.1.side } else { pair.0.side };
        let (start, finish) = side_range(bounds[node], side);
        let offset = if target {
            offsets[edge].1
        } else {
            offsets[edge].0
        }?;
        Some((node, side, start + offset, start, finish))
    };
    for edge in 0..routes.len() {
        let Some((source, target)) = chosen[edge] else {
            continue;
        };
        let facing = matches!(
            (source.side, target.side),
            (Side::Left, Side::Right)
                | (Side::Right, Side::Left)
                | (Side::Top, Side::Bottom)
                | (Side::Bottom, Side::Top)
        );
        let (Some(from), Some(to)) = (
            coordinate(edge, false, &offsets),
            coordinate(edge, true, &offsets),
        ) else {
            continue;
        };
        let apart = (from.2 - to.2).abs();
        if !facing || apart < 0.5 || apart >= 16.0 {
            continue;
        }
        let room = |moving: (usize, Side, f64, f64, f64),
                    value: f64,
                    target: bool,
                    offsets: &[(Option<f64>, Option<f64>)]| {
            let separation = if moving.4 - moving.3 < 48.0 {
                8.0
            } else {
                12.0
            };
            value >= moving.3 + 8.0
                && value <= moving.4 - 8.0
                && (0..routes.len()).all(|other| {
                    [false, true].into_iter().all(|end| {
                        (other == edge && end == target)
                            || coordinate(other, end, offsets).is_none_or(|placed| {
                                placed.0 != moving.0
                                    || placed.1 != moving.1
                                    || (placed.2 - value).abs() >= separation - 0.01
                            })
                    })
                })
        };
        if room(to, from.2, true, &offsets) {
            offsets[edge].1 = Some(from.2 - to.3);
        } else if room(from, to.2, false, &offsets) {
            offsets[edge].0 = Some(to.2 - from.3);
        }
    }
    for (edge, pair) in chosen.iter().enumerate() {
        if let Some((source, target)) = pair {
            routes[edge].source = Some(Port {
                side: source.side,
                offset: offsets[edge].0,
            });
            routes[edge].target = Some(Port {
                side: target.side,
                offset: offsets[edge].1,
            });
        }
    }
    short
}

/// Place, attach and route one shape, widening the gap a refused route or
/// label needs until the drawing is complete.
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: one arrangement pass; the arguments are its independent inputs"
)]
fn arrange<'a>(
    view: &'a View,
    model: &Model<'a>,
    shape: Shape,
    order: &Order,
    scratch: &Canvas<'_>,
    tags: &dyn Fn(usize) -> (&'a str, Option<String>, Option<String>),
    template: &[Route<'a>],
    relaxed: bool,
    kept: &Passes<'a>,
) -> Result<Arrangement<'a>> {
    let ends: Vec<(usize, usize)> = view
        .edges
        .iter()
        .map(|edge| {
            Ok((
                super::index(view, &edge.from)?,
                super::end_index(view, edge)?,
            ))
        })
        .collect::<Result<_>>()?;
    let mut tune = Tune {
        band: vec![0.0; model.bands.len()],
        line: 0.0,
        across: 0.0,
        minimum: vec![(0.0, 0.0); view.nodes.len()],
        turns: vec![0; view.edges.len()],
    };
    if relaxed {
        // The last resort starts from open spacing, where most content does route cleanly.
        tune.across = 32.0;
        tune.line = 24.0;
        tune.band.iter_mut().for_each(|band| *band = 48.0);
    }
    let mut last = None;
    let mut grown = 0;
    for _ in 0..7 {
        scratch.checkpoint()?;
        let mut placement = place(view, model, shape, order, &tune, tags, &ends, kept);
        let mut routes = template.to_vec();
        let short = attach(
            view,
            &placement,
            shape,
            model.ranked,
            &ends,
            &tune.turns,
            &mut routes,
        );
        if !short.is_empty() && grown < 4 {
            grown += 1;
            let mut grew = false;
            for (node, vertical, needed) in short {
                let minimum = &mut tune.minimum[node];
                let slot = if vertical {
                    &mut minimum.1
                } else {
                    &mut minimum.0
                };
                let target = (needed / 4.0).ceil() * 4.0;
                if *slot < target {
                    *slot = target;
                    grew = true;
                }
            }
            if grew {
                continue;
            }
        }
        // Work inside generous room, then crop to what was drawn.
        for bounds in &mut placement.bounds {
            bounds.x += ROOM;
            bounds.y += ROOM;
        }
        for frame in &mut placement.frames {
            frame.bounds.x += ROOM;
            frame.bounds.y += ROOM;
            frame.title.x += ROOM;
            frame.title.y += ROOM;
        }
        let extent = |pick: fn(&Rect) -> f64| {
            placement
                .bounds
                .iter()
                .chain(placement.frames.iter().map(|frame| &frame.bounds))
                .map(pick)
                .fold(0.0, f64::max)
        };
        let (width, height) = (extent(|r| r.right()) + ROOM, extent(|r| r.bottom()) + ROOM);
        let placements: Vec<Placed<'_>> = view
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| Placed {
                id: &node.id,
                bounds: placement.bounds[index],
                shape: super::shape(node),
            })
            .collect();
        let titles: Vec<Rect> = placement
            .frames
            .iter()
            .filter(|frame| !frame.label.is_empty())
            .map(|frame| frame.title)
            .collect();
        let walls: Vec<Rect> = placement.frames.iter().map(|frame| frame.bounds).collect();
        let scene = Scene {
            placements: &placements,
            obstacles: &titles,
            walls: &walls,
            width,
            height,
            style: Style::GRAPH,
            relaxed,
        };
        match routing::solve(scratch, &scene, &routes) {
            Ok(mut solution) => {
                let mut low = (f64::INFINITY, f64::INFINITY);
                let mut high = (0.0_f64, 0.0_f64);
                let mut cover = |x: f64, y: f64, right: f64, bottom: f64| {
                    low = (low.0.min(x), low.1.min(y));
                    high = (high.0.max(right), high.1.max(bottom));
                };
                for bounds in placement
                    .bounds
                    .iter()
                    .chain(placement.frames.iter().map(|frame| &frame.bounds))
                {
                    cover(bounds.x, bounds.y, bounds.right(), bounds.bottom());
                }
                for route in &solution.routed {
                    for point in &route.points {
                        cover(point.x - 8.0, point.y - 8.0, point.x + 8.0, point.y + 8.0);
                    }
                    for (_, bounds) in &route.labels {
                        cover(bounds.x, bounds.y, bounds.right(), bounds.bottom());
                    }
                }
                let (dx, dy) = (snap(MARGIN - low.0), snap(MARGIN - low.1));
                for bounds in &mut placement.bounds {
                    bounds.x += dx;
                    bounds.y += dy;
                }
                for frame in &mut placement.frames {
                    frame.bounds.x += dx;
                    frame.bounds.y += dy;
                    frame.title.x += dx;
                    frame.title.y += dy;
                }
                solution.shift(dx, dy);
                return Ok(Arrangement {
                    bounds: placement.bounds,
                    frames: placement.frames,
                    routes,
                    solution,
                    width: snap(high.0 + dx + MARGIN),
                    content: snap(high.1 + dy),
                });
            }
            Err(Fault { route, error }) => {
                if error.disposition != regen_core::contracts::Disposition::InvalidInput {
                    return Err(error);
                }
                let label = matches!(route, Some((_, true)));
                let endpoints = match route {
                    Some((index, _)) => {
                        let Some(&pair) = ends.get(index) else {
                            return Err(error);
                        };
                        Some(pair)
                    }
                    None => None,
                };
                let between = endpoints.map(|(from, to)| {
                    (
                        placement.band[from],
                        placement.band[to],
                        placement.line[from],
                        placement.line[to],
                    )
                });
                // A refused route first tries another way of leaving and entering;
                // once those are spent, and for a refused label, it gets room.
                if let Some((index, false)) = route {
                    tune.turns[index] += 1;
                    if tune.turns[index] < 3 {
                        last = Some(error);
                        continue;
                    }
                    if shape.wrap != 0 {
                        tune.line += 12.0;
                    }
                }
                match between {
                    Some((a, b, _, _)) if a != b => {
                        for gap in &mut tune.band[a.min(b)..a.max(b)] {
                            *gap += if shape.down {
                                16.0
                            } else if label {
                                28.0
                            } else {
                                16.0
                            };
                        }
                    }
                    Some((_, _, a, b)) if a != b => tune.line += 16.0,
                    Some(_) => tune.across += if shape.down && label { 28.0 } else { 16.0 },
                    None => {
                        tune.across += 12.0;
                        for band in &mut tune.band {
                            *band += 12.0;
                        }
                    }
                }
                last = Some(error);
            }
        }
    }
    Err(last.unwrap_or_else(|| invalid("diagram arrangement did not settle; split the view")))
}

/// Shapes to try, best reading first: the authored direction at a generous
/// measure, then the other direction, then tighter text and wrapped bands.
pub(super) fn shapes(model: &Model<'_>) -> Vec<Shape> {
    let mut result = Vec::new();
    let widest = model
        .bands
        .iter()
        .map(|band| band.members.len())
        .max()
        .unwrap_or(1);
    let mut push = |down: bool, measure: f64, wrap: usize| {
        // Each shape is followed by its closer-spaced twin.
        for tight in [false, true] {
            let shape = Shape {
                down,
                measure,
                wrap: if wrap >= widest { 0 } else { wrap },
                tight,
            };
            if !result.contains(&shape) {
                result.push(shape);
            }
        }
    };
    for measure in [184.0, 148.0, 120.0] {
        push(model.down, measure, 0);
    }
    if model.turn {
        for measure in [184.0, 148.0, 120.0] {
            push(!model.down, measure, 0);
        }
    }
    push(model.down, 96.0, 0);
    if model.turn {
        push(!model.down, 96.0, 0);
    }
    // Wrapped bands run across, so they need the downward stack.
    for wrap in [3, 2] {
        for measure in [148.0, 120.0, 96.0] {
            push(true, measure, wrap);
        }
    }
    for measure in [220.0, 184.0, 148.0, 120.0, 96.0] {
        push(true, measure, 1);
    }
    result
}

#[derive(Clone, Copy)]
pub(super) enum Selection<'predicate, 'a> {
    /// The first arrangement that fits a fixed canvas.
    Preset(&'predicate dyn Fn(&Arrangement<'a>) -> bool),
    /// Only the widest responsive arrangement.
    Primary,
    /// All responsive arrangements, widest first.
    Responsive,
}

/// The arrangements of a view, widest first.
pub(super) fn arrangements<'a>(
    view: &'a View,
    model: &Model<'a>,
    scratch: &Canvas<'_>,
    tags: &dyn Fn(usize) -> (&'a str, Option<String>, Option<String>),
    template: &[Route<'a>],
    selection: Selection<'_, 'a>,
    kept: &Passes<'a>,
) -> Result<Vec<Arrangement<'a>>> {
    let shapes = shapes(model);
    let ends: Vec<(usize, usize)> = view
        .edges
        .iter()
        .map(|edge| {
            Ok((
                super::index(view, &edge.from)?,
                super::end_index(view, edge)?,
            ))
        })
        .collect::<Result<_>>()?;
    let tune = Tune {
        band: vec![0.0; model.bands.len()],
        line: 0.0,
        across: 0.0,
        minimum: Vec::new(),
        turns: Vec::new(),
    };
    let mut orders: Vec<Order> = Vec::new();
    for shape in &shapes {
        if !orders.iter().any(|order| order.wrap == shape.wrap) {
            orders.push(ordered(view, model, shape.wrap, &ends));
        }
    }
    let order_of = |shape: &Shape| {
        orders
            .iter()
            .find(|order| order.wrap == shape.wrap)
            .unwrap_or(&orders[0])
    };
    // A placement is a lower bound on the routed width, and cheap.
    let extents: Vec<f64> = shapes
        .iter()
        .map(|shape| {
            let placement = place(
                view,
                model,
                *shape,
                order_of(shape),
                &tune,
                tags,
                &ends,
                kept,
            );
            placement
                .bounds
                .iter()
                .chain(placement.frames.iter().map(|frame| &frame.bounds))
                .map(|r| r.right())
                .fold(0.0, f64::max)
                + 2.0 * MARGIN
        })
        .collect();
    let mut solved: Vec<Option<Option<Arrangement<'a>>>> = shapes.iter().map(|_| None).collect();
    // Every solve is a full routing pass; a view gets a bounded number of them.
    let passes = std::cell::Cell::new(0usize);
    let solve = |index: usize, solved: &mut Vec<Option<Option<Arrangement<'a>>>>| -> Result<()> {
        if solved[index].is_none() && passes.get() < 14 {
            passes.set(passes.get() + 1);
            solved[index] = Some(kept.shape(index, scratch, || {
                match arrange(
                    view,
                    model,
                    shapes[index],
                    order_of(&shapes[index]),
                    scratch,
                    tags,
                    template,
                    false,
                    kept,
                ) {
                    Ok(arrangement) => Ok(Some(arrangement)),
                    Err(error)
                        if error.disposition
                            == regen_core::contracts::Disposition::InvalidInput =>
                    {
                        Ok(None)
                    }
                    Err(error) => Err(error),
                }
            })?);
        }
        Ok(())
    };
    let width = |index: usize, solved: &Vec<Option<Option<Arrangement<'a>>>>| {
        solved[index]
            .as_ref()
            .and_then(|a| a.as_ref())
            .map(|a| a.width)
    };
    // Content with no clean solution in any shape is still drawn: open spacing,
    // shared tracks where there is no other way, every relation and label kept.
    let last_resort = || {
        kept.last_resort(scratch, || {
            arrange(
                view,
                model,
                shapes[0],
                order_of(&shapes[0]),
                scratch,
                tags,
                template,
                true,
                kept,
            )
        })
    };
    if let Selection::Preset(accept) = selection {
        for index in 0..shapes.len() {
            solve(index, &mut solved)?;
            if solved[index]
                .as_ref()
                .and_then(|a| a.as_ref())
                .is_some_and(accept)
            {
                return Ok(solved[index].take().flatten().into_iter().collect());
            }
        }
        let fallback = last_resort()?;
        return if accept(&fallback) {
            Ok(vec![fallback])
        } else {
            Err(invalid(
                "readable layout does not fit the requested preset; choose fit or split into child views",
            ))
        };
    }
    // Fewer long detours, then fewer crossings and bends, decide between shapes
    // that fit; reading preference settles what is left.
    let quality = |index: usize, solved: &Vec<Option<Option<Arrangement<'a>>>>| {
        solved[index].as_ref().and_then(|a| a.as_ref()).map(|a| {
            let detours = a
                .solution
                .routed
                .iter()
                .filter(|route| route.points.len() > 4)
                .count();
            (detours, a.solution.crossings() * 2 + a.solution.bends())
        })
    };
    // Room a drawing needs beyond its cards when relations run around them.
    let around = |index: usize| -> f64 {
        let order = order_of(&shapes[index]);
        let mut line_of = vec![0usize; view.nodes.len()];
        for (line, items) in order.lines.iter().enumerate() {
            for item in items {
                if let Item::Node(node) = item {
                    line_of[*node] = line;
                }
            }
        }
        view.edges
            .iter()
            .zip(&ends)
            .filter(|(_, pair)| line_of[pair.0].abs_diff(line_of[pair.1]) > 1)
            .map(|(edge, _)| 36.0 + label_width(&edge.label) * 0.6)
            .fold(0.0, f64::max)
    };
    let primary = matches!(selection, Selection::Primary);
    let mut chosen: Vec<usize> = Vec::new();
    let mut narrow_met = false;
    for (position, target) in TARGETS.iter().enumerate() {
        let mut pick: Option<usize> = None;
        let mut fitting = 0;
        // The narrowest width first tries the shapes whose brackets also fit.
        let narrow = position + 1 == TARGETS.len();
        let candidates: Vec<usize> = (0..shapes.len())
            .filter(|&index| !narrow || extents[index] + around(index) <= *target)
            .chain(
                (0..shapes.len())
                    .filter(|&index| narrow && extents[index] + around(index) > *target),
            )
            .collect();
        for index in candidates {
            // The closer-spaced twin is only worth a pass where its sibling is too wide.
            if extents[index] > *target
                || (shapes[index].tight && index > 0 && extents[index - 1] <= *target)
            {
                continue;
            }
            solve(index, &mut solved)?;
            if width(index, &solved).is_some_and(|width| width <= *target) {
                fitting += 1;
                if pick.is_none_or(|best| quality(index, &solved) < quality(best, &solved)) {
                    pick = Some(index);
                }
                // A shape without detours or crossings needs no rival.
                if fitting >= 2
                    || quality(index, &solved)
                        .is_some_and(|(detours, cost)| detours == 0 && cost <= view.edges.len())
                {
                    break;
                }
            }
        }
        if let Some(index) = pick {
            if !chosen.contains(&index) {
                chosen.push(index);
            }
            narrow_met = narrow;
            if primary {
                break;
            }
        }
    }
    if chosen.is_empty() || (!primary && !narrow_met) {
        // No shape meets the narrowest width: keep the narrowest complete
        // drawing, looking at two more of the slimmest shapes first.
        let mut order: Vec<usize> = (0..shapes.len())
            .filter(|index| solved[*index].is_none())
            .collect();
        order.sort_by(|a, b| extents[*a].total_cmp(&extents[*b]).then(a.cmp(b)));
        for index in order.into_iter().take(2) {
            solve(index, &mut solved)?;
        }
        if (0..shapes.len()).all(|index| width(index, &solved).is_none()) {
            // Nothing routed yet: the authored shape at its generous measure gets its pass.
            passes.set(passes.get().min(13));
            solve(0, &mut solved)?;
        }
        let best = (0..shapes.len())
            .filter_map(|index| width(index, &solved).map(|width| (index, width)))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        if let Some((index, _)) = best
            && !chosen.contains(&index)
        {
            chosen.push(index);
        }
    }
    let mut picked: Vec<(usize, f64)> = chosen
        .iter()
        .filter_map(|&index| width(index, &solved).map(|width| (index, width)))
        .collect();
    picked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut result: Vec<Arrangement<'a>> = Vec::new();
    for (index, width) in picked {
        if result.last().is_none_or(|last| width < last.width)
            && let Some(Some(arrangement)) = solved[index].take()
        {
            result.push(arrangement);
        }
    }
    if result.is_empty() {
        result.push(last_resort()?);
    }
    if primary {
        result.truncate(1);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::{
        Cancellation,
        contracts::{Disposition, Limits},
    };
    use std::cell::Cell;

    #[test]
    fn cached_refusal_and_relaxed_fallback_observe_cancellation() -> Result<()> {
        struct Switch(Cell<bool>);
        impl Cancellation for Switch {
            fn is_cancelled(&self) -> bool {
                self.0.get()
            }
        }

        let view: View = serde_json::from_value(serde_json::json!({
            "id": "a", "title": "A", "description": "Cache test.", "size": "doc_inline",
            "layout": {"kind": "architecture", "direction": "right"},
            "nodes": [{"id": "a", "label": "A"}], "edges": []
        }))
        .map_err(|error| invalid(error.to_string()))?;
        let (model, _) = super::super::model(&view)?
            .ok_or_else(|| invalid("architecture test view has no graph model"))?;
        let limits = Limits::bounded();
        let cancel = Switch(Cell::new(false));
        let scratch = super::super::scratch(&view, &limits, &cancel)?;
        let kept = Passes::default();
        // Reject every candidate so selection also caches the relaxed fallback.
        let refused = arrangements(
            &view,
            &model,
            &scratch,
            &|_| ("", None, None),
            &[],
            Selection::Preset(&|_| false),
            &kept,
        );
        assert_eq!(
            refused.err().map(|error| error.disposition),
            Some(Disposition::InvalidInput)
        );
        let index = shapes(&model).len();
        assert!(kept.shape(index, &scratch, || Ok(None))?.is_none());

        cancel.0.set(true);
        for error in [
            kept.shape(index, &scratch, || {
                Err(invalid("expected a cached refusal"))
            })
            .err(),
            kept.last_resort(&scratch, || Err(invalid("expected a cached fallback")))
                .err(),
        ] {
            assert_eq!(
                error
                    .as_ref()
                    .map(|error| (error.disposition, error.code, error.message.as_str())),
                Some((
                    Disposition::Cancelled,
                    "cancelled",
                    "document operation cancelled"
                ))
            );
        }
        Ok(())
    }
}
