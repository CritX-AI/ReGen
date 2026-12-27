// SPDX-License-Identifier: Apache-2.0
//! Time-ordered messages, method steps, layer bands, bit rows and requirements.
use super::{canvas::*, graph_layout::index, label, model::*, object_id, text};
use regen_core::{Cancellation, Result, contracts::Limits};
use std::collections::BTreeSet;

pub(super) fn supports(layout: &Layout) -> bool {
    matches!(
        layout,
        Layout::Sequence { .. }
            | Layout::Steps { .. }
            | Layout::LayerStack { .. }
            | Layout::PacketStructure { .. }
            | Layout::RequirementTraceability {}
    )
}

pub(super) fn validate(view: &View) -> Result<()> {
    plan(view).map(|_| ())
}

enum Plan<'a> {
    Messages(Sequence<'a>),
    Steps(Steps),
    Layers { index_width: f64, axis_width: f64 },
    Packet(Packet<'a>),
    Trace { widths: [f64; 4], row_height: f64 },
}

fn plan(view: &View) -> Result<(GridSize, Plan<'_>)> {
    if !view.edges.is_empty()
        && !matches!(view.layout, Layout::Steps { .. } | Layout::Sequence { .. })
    {
        return Err(invalid("layer, bit and trace rows do not admit edges"));
    }
    if view.edges.iter().any(|e| e.relation != Relation::Flow) {
        return Err(invalid("steps and sequence messages require flow edges"));
    }
    match &view.layout {
        Layout::Sequence { fragments } => sequence(view, fragments),
        Layout::Steps { direction } => steps(view, *direction),
        Layout::LayerStack { axis_label, .. } => layers(view, axis_label),
        Layout::PacketStructure {
            bits_per_row,
            source,
        } => packet(view, *bits_per_row, source),
        Layout::RequirementTraceability {} => trace(view),
        _ => Err(invalid("unsupported systems layout")),
    }
}

pub(super) fn draw(
    view: &View,
    prefix: &str,
    limits: &Limits,
    cancel: &dyn Cancellation,
    mode: DrawMode<'_>,
) -> Result<Drawing> {
    let (sheet, plan) = plan(view)?;
    let mut c = sheet.canvas(view, prefix, limits, cancel, mode)?;
    match plan {
        Plan::Messages(seq) => seq.draw(&mut c, view, sheet)?,
        Plan::Steps(steps) => steps.draw(&mut c, view, sheet)?,
        Plan::Layers {
            index_width,
            axis_width,
        } => draw_layers(&mut c, view, sheet, index_width, axis_width)?,
        Plan::Packet(packet) => packet.draw(&mut c, sheet)?,
        Plan::Trace { widths, row_height } => draw_trace(&mut c, view, sheet, widths, row_height)?,
    }
    c.finish()
}

struct Message {
    from: usize,
    to: usize,
    y: f64,
    send_offset: f64,
    receive_offset: f64,
}

struct Fragment<'a> {
    data: &'a SequenceFragment,
    first: usize,
    last: usize,
    left: usize,
    right: usize,
    extra: f64,
}

struct Sequence<'a> {
    pitch: f64,
    header: f64,
    bottom: f64,
    messages: Vec<Message>,
    frames: Vec<Fragment<'a>>,
    activations: Vec<(usize, Rect)>,
    extra: f64,
    depth: f64,
}

pub(super) fn operator(op: FragmentOperator) -> &'static str {
    match op {
        FragmentOperator::Alt => "ALT",
        FragmentOperator::Opt => "OPT",
        FragmentOperator::Loop => "LOOP",
    }
}

fn sequence<'a>(view: &'a View, fragments: &'a [SequenceFragment]) -> Result<(GridSize, Plan<'a>)> {
    let n = view.nodes.len();
    let m = view.edges.len();
    if !(2..=6).contains(&n) || !(1..=12).contains(&m) || fragments.len() > 2 {
        return Err(invalid(
            "sequence requires 2..6 participants, 1..12 messages and at most two fragments",
        ));
    }
    let mut header = 112_f64;
    for node in &view.nodes {
        let NodeData::Participant { actor } = node.data else {
            return Err(invalid("sequence requires participant nodes"));
        };
        header = header.max(text::width(&node.label, 12.) + if actor { 64. } else { 32. });
    }
    let header = 2. * snap(header / 2.);
    let mut starts = vec![0.; m];
    let mut ends = vec![false; m];
    let mut taken = vec![false; m];
    let mut frames = Vec::new();
    let mut ids = BTreeSet::new();
    let mut gap = 96_f64;
    for f in fragments {
        object_id(&f.id)?;
        if !ids.insert(&f.id)
            || f.regions.is_empty()
            || f.regions.len()
                > if f.operator == FragmentOperator::Alt {
                    2
                } else {
                    1
                }
        {
            return Err(invalid(
                "sequence fragments need distinct IDs, one guard for OPT/LOOP and one or two for ALT",
            ));
        }
        let mut next = None;
        let mut left = n;
        let mut right = 0;
        for (i, r) in f.regions.iter().enumerate() {
            label(&r.guard, 60, true)?;
            if r.start_message == 0
                || r.end_message < r.start_message
                || r.end_message as usize > m
                || next.is_some_and(|j| j != r.start_message)
            {
                return Err(invalid(
                    "fragment regions must be contiguous, ordered and within the one-based message range",
                ));
            }
            next = Some(r.end_message + 1);
            let start = r.start_message as usize - 1;
            starts[start] = if i == 0 { 64. } else { 40. };
            gap = gap.max(text::width(&format!("[{}]", r.guard), 9.) + 24.);
            for j in start..r.end_message as usize {
                if std::mem::replace(&mut taken[j], true) {
                    return Err(invalid("sequence fragments cannot overlap"));
                }
                let e = &view.edges[j];
                for id in [&e.from, &e.to] {
                    let k = index(view, id)?;
                    left = left.min(k);
                    right = right.max(k);
                }
            }
        }
        let first = f.regions[0].start_message as usize - 1;
        let last = f.regions[f.regions.len() - 1].end_message as usize - 1;
        ends[last] = true;
        frames.push(Fragment {
            data: f,
            first,
            last,
            left,
            right,
            extra: 0.,
        });
    }
    let mut y = 72.;
    let mut messages = Vec::new();
    let mut stacks = vec![Vec::<f64>::new(); n];
    let mut activations = Vec::new();
    let mut depth = 0_f64;
    let mut extra = 0_f64;
    for (i, e) in view.edges.iter().enumerate() {
        let (from, to) = (index(view, &e.from)?, index(view, &e.to)?);
        label(&e.label, 14, true)?;
        y += starts[i] + 40.;
        let offset = |count: usize| count as f64 * 4.;
        let send_offset = offset(stacks[from].len());
        if e.deactivate {
            let at = stacks[from]
                .pop()
                .ok_or_else(|| invalid("deactivate requires an open activation on the sender"))?;
            activations.push((from, box_at(send_offset - 8., at, 8., y - at)));
        }
        let self_call = from == to;
        let arrival = if self_call { y + 24. } else { y };
        if e.activate {
            stacks[to].push(arrival);
        }
        let receive_offset = offset(stacks[to].len());
        depth = depth.max(receive_offset);
        let space = text::width(&e.label, 9.) + if self_call { 56. } else { 32. };
        gap = gap.max(space);
        if self_call && from == n - 1 {
            extra = extra.max(space);
        }
        messages.push(Message {
            from,
            to,
            y,
            send_offset,
            receive_offset,
        });
        y = arrival + if ends[i] { 24. } else { 0. };
    }
    let bottom = y + 32.;
    for (i, stack) in stacks.iter().enumerate() {
        for (level, &at) in stack.iter().enumerate() {
            activations.push((i, box_at(level as f64 * 4. - 4., at, 8., bottom - at)));
        }
    }
    activations.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
    for frame in &mut frames {
        let last_loop = messages[frame.first..=frame.last]
            .iter()
            .any(|m| m.from == frame.right && m.to == frame.right);
        if frame.left == frame.right || last_loop {
            frame.extra = snap(gap);
            if frame.right == n - 1 {
                extra = extra.max(frame.extra);
            }
        }
    }
    let pitch = snap((header + 24.).max(gap + depth + 20.));
    let extra = snap((extra + depth + 16. - header / 2.).max(0.));
    let sheet = GridSize::new(
        view,
        48. + header + pitch * (n - 1) as f64 + extra,
        bottom + 24.,
    )?;
    Ok((
        sheet,
        Plan::Messages(Sequence {
            pitch,
            header,
            bottom,
            messages,
            frames,
            activations,
            extra,
            depth,
        }),
    ))
}

impl Sequence<'_> {
    fn draw(&self, c: &mut Canvas<'_>, view: &View, sheet: GridSize) -> Result<()> {
        let n = view.nodes.len();
        let pitch = self
            .pitch
            .max(
                ((sheet.width - 64. - self.extra - self.header) / (n - 1) as f64 / 4.).floor() * 4.,
            )
            .min(self.pitch.max(280.));
        let x0 = sheet.left(pitch * (n - 1) as f64 + self.extra);
        let x = |i: usize| x0 + i as f64 * pitch;
        let dy = sheet.top(self.bottom - 24.) - 24.;
        for f in &self.frames {
            let first = &self.messages[f.first];
            let last = &self.messages[f.last];
            let top = dy + first.y - 88.;
            let bottom = dy + last.y + if last.from == last.to { 44. } else { 20. };
            let left = x(f.left) - 16.;
            let width = x(f.right) - left + 16. + self.depth + f.extra;
            c.rect(box_at(left, top, width, bottom - top), "rgd-zone", 0.)?;
            for (i, r) in f.data.regions.iter().enumerate() {
                let y = dy + self.messages[r.start_message as usize - 1].y;
                if i > 0 {
                    c.shape_path(
                        &format!("M{left} {} H{}", y - 60., left + width),
                        "rgd-connector rgd-soft",
                        true,
                        Marker::None,
                    )?;
                }
                c.text(
                    x(f.left) + self.depth + 12.,
                    y - 36.,
                    &format!("[{}]", r.guard),
                    "technical",
                    "start",
                )?;
            }
        }
        for (i, node) in view.nodes.iter().enumerate() {
            let cx = x(i);
            let b = box_at(cx - self.header / 2., dy + 24., self.header, 48.);
            c.shape_path(
                &format!("M{cx} {} V{}", b.bottom(), dy + self.bottom),
                "rgd-connector rgd-soft",
                true,
                Marker::None,
            )?;
            c.node_open(node, "")?;
            c.bounds(b, panel(node), 4.)?;
            let actor = matches!(node.data, NodeData::Participant { actor: true });
            if actor {
                let a = b.x + 20.;
                c.oval(a, b.y + 16., 4., 4., "rgd-box")?;
                c.shape_path(
                    &format!(
                        "M{} {} Q{a} {} {} {} M{a} {} V{} M{} {} L{a} {} L{} {}",
                        a - 8.,
                        b.y + 28.,
                        b.y + 20.,
                        a + 8.,
                        b.y + 28.,
                        b.y + 20.,
                        b.y + 32.,
                        a - 8.,
                        b.y + 40.,
                        b.y + 32.,
                        a + 8.,
                        b.y + 40.
                    ),
                    "rgd-connector rgd-muted",
                    false,
                    Marker::None,
                )?;
            }
            let inset = if actor { 16. } else { 0. };
            c.name(
                cx + inset,
                b.y + 28.,
                &node.label,
                self.header - 24. - 2. * inset,
                "middle",
            )?;
            c.finish_node(node, b)?;
        }
        for &(i, mut b) in &self.activations {
            b.x += x(i);
            b.y += dy;
            c.rect(b, "rgd-surface", 0.)?;
        }
        for f in &self.frames {
            let left = x(f.left) - 16.;
            let top = dy + self.messages[f.first].y - 88.;
            c.rect(box_at(left, top, 48., 24.), "rgd-surface", 0.)?;
            c.text(
                left + 24.,
                top + 16.,
                operator(f.data.operator),
                "label",
                "middle",
            )?;
        }
        for (e, m) in view.edges.iter().zip(&self.messages) {
            let y = dy + m.y;
            let (a, b) = (x(m.from), x(m.to));
            let left_side = |offset: f64| if offset > 0. { offset - 8. } else { 0. };
            let kind = e.message_kind.unwrap_or_default();
            let end = if kind == MessageKind::Async {
                Marker::Open
            } else {
                Marker::Arrow
            };
            let (corners, lx, ly) = if m.from == m.to {
                let turn = a + self.depth + 32.;
                (
                    vec![
                        (a + m.send_offset, y),
                        (turn, y),
                        (turn, y + 24.),
                        (b + m.receive_offset, y + 24.),
                    ],
                    turn + 12.,
                    y + 16.,
                )
            } else {
                let (start, finish) = if a < b {
                    (a + m.send_offset, b + left_side(m.receive_offset))
                } else {
                    (a + left_side(m.send_offset), b + m.receive_offset)
                };
                (
                    vec![(start, y), (finish, y)],
                    a.min(b) + self.depth + 12.,
                    y - 12.,
                )
            };
            c.polyline(Some(e), &corners, kind != MessageKind::Sync, end)?;
            c.edge_label_open(&e.id)?;
            c.rect(
                box_at(lx - 4., ly - 12., text::width(&e.label, 9.) + 8., 16.),
                "rgd-label-mask",
                0.,
            )?;
            c.text(lx, ly, &e.label, "label", "start")?;
            c.raw("</g>")?;
        }
        Ok(())
    }
}

const NUMBER_WIDTH: f64 = 56.;
const STEP_GUTTER: f64 = 16.;

struct Steps {
    right: bool,
    width: f64,
    height: f64,
    gap: f64,
    extent: (f64, f64),
    copy: Vec<Vec<String>>,
}

fn step_copy(node: &Node) -> &str {
    if node.technical.is_empty() {
        &node.description
    } else {
        &node.technical
    }
}

fn steps(view: &View, direction: Direction) -> Result<(GridSize, Plan<'_>)> {
    let n = view.nodes.len();
    if !(3..=7).contains(&n) {
        return Err(invalid("steps requires 3..7 numbered stages"));
    }
    if !view.edges.is_empty() {
        let count = view.edges.len();
        if !(count == n - 1 || (direction == Direction::Down && count == n))
            || view.nodes.iter().enumerate().take(count).any(|(i, node)| {
                view.edges
                    .iter()
                    .filter(|e| e.from == node.id && e.to == view.nodes[(i + 1) % n].id)
                    .count()
                    != 1
            })
        {
            return Err(invalid(
                "step edges must follow declaration order, with an optional last-to-first return in a downward sequence",
            ));
        }
    }
    let right = direction == Direction::Right;
    let mut measure = if !right {
        368_f64
    } else if view.size == Size::Fit {
        144.
    } else {
        80.
    };
    for (i, node) in view.nodes.iter().enumerate() {
        let expected = format!("{:02}", i + 1);
        if !matches!(&node.data, NodeData::StageStep { number } if number == &expected) {
            return Err(invalid(
                "stage_step numbers must run from 01 in declaration order",
            ));
        }
        let copy = step_copy(node);
        label(copy, 512, false)?;
        measure = measure.max(text::width(&node.label, 12.));
        // Widen for indivisible identifiers. Ordinary prose may wrap below the title.
        for word in copy.split_whitespace() {
            measure = measure.max(text::width(word, 9.));
        }
        while measure < 1200. && text::lines(copy, measure, 9., 3).is_err() {
            measure += 16.;
        }
    }
    let measure = snap(measure);
    let copy = view
        .nodes
        .iter()
        .map(|node| text::lines(step_copy(node), measure, 9., 3))
        .collect::<Result<Vec<_>>>()?;
    let lines = copy.iter().map(Vec::len).max().unwrap_or(0);
    let height = 64. + 20. * lines.saturating_sub(1) as f64;
    let width = NUMBER_WIDTH + STEP_GUTTER + measure + 32.;
    let label_width = view
        .edges
        .iter()
        .map(|e| text::width(&e.label, 9.))
        .fold(0., f64::max);
    let gap = if right {
        snap(label_width + 32.)
    } else if label_width > 0. {
        32.
    } else {
        16.
    };
    let extent = if right {
        (width * n as f64 + gap * (n - 1) as f64, height)
    } else {
        let turn = if view.edges.len() == n {
            32. + snap(label_width)
        } else {
            0.
        };
        (width + turn, height * n as f64 + gap * (n - 1) as f64)
    };
    Ok((
        GridSize::new(view, extent.0 + 48., extent.1 + 48.)?,
        Plan::Steps(Steps {
            right,
            width,
            height,
            gap,
            extent,
            copy,
        }),
    ))
}

impl Steps {
    fn draw(&self, c: &mut Canvas<'_>, view: &View, sheet: GridSize) -> Result<()> {
        let left = sheet.left(self.extent.0);
        let top = sheet.top(self.extent.1);
        for (i, (node, copy)) in view.nodes.iter().zip(&self.copy).enumerate() {
            let NodeData::StageStep { number } = &node.data else {
                return Err(invalid("missing step number"));
            };
            let (x, y) = if self.right {
                (left + (self.width + self.gap) * i as f64, top)
            } else {
                (left, top + (self.height + self.gap) * i as f64)
            };
            let b = box_at(x, y, self.width, self.height);
            let number_box = box_at(x, y, NUMBER_WIDTH, b.height);
            let start = number_box.right() + STEP_GUTTER;
            let body = box_at(start, y, b.right() - start, b.height);
            c.node_open(node, "")?;
            c.bounds(number_box, panel(node), 4.)?;
            c.text(
                number_box.cx(),
                number_box.cy() + 4.,
                number,
                "group",
                "middle",
            )?;
            c.bounds(body, panel(node), 4.)?;
            let baseline = body.cy() + 4. - 10. * copy.len() as f64;
            c.name(
                start + 16.,
                baseline,
                &node.label,
                body.width - 32.,
                "start",
            )?;
            for (j, line) in copy.iter().enumerate() {
                c.text(
                    start + 16.,
                    baseline + 20. * (j + 1) as f64,
                    line,
                    "technical",
                    "start",
                )?;
            }
            c.finish_node(node, b)?;

            let edge = view.edges.iter().find(|e| e.from == node.id);
            let (lx, ly, anchor) = if i + 1 == view.nodes.len() {
                let Some(e) = edge else { continue };
                let turn = b.right() + 24.;
                let first = top + self.height / 2.;
                c.polyline(
                    Some(e),
                    &[
                        (b.right(), b.cy()),
                        (turn, b.cy()),
                        (turn, first),
                        (b.right(), first),
                    ],
                    true,
                    Marker::Arrow,
                )?;
                (turn + 8., first.midpoint(b.cy()) + 4., "start")
            } else if self.right {
                c.polyline(
                    edge,
                    &[(b.right(), b.cy()), (b.right() + self.gap, b.cy())],
                    false,
                    Marker::Arrow,
                )?;
                (b.right() + self.gap / 2., b.cy() - 12., "middle")
            } else {
                let cx = number_box.cx();
                c.polyline(
                    edge,
                    &[(cx, b.bottom()), (cx, b.bottom() + self.gap)],
                    false,
                    Marker::Arrow,
                )?;
                (start, b.bottom() + self.gap / 2. + 4., "start")
            };
            if let Some(e) = edge.filter(|e| !e.label.is_empty()) {
                c.edge_label_open(&e.id)?;
                c.text(lx, ly, &e.label, "label", anchor)?;
                c.raw("</g>")?;
            }
        }
        Ok(())
    }
}

fn layers<'a>(view: &'a View, axis: &str) -> Result<(GridSize, Plan<'a>)> {
    if !(3..=7).contains(&view.nodes.len()) {
        return Err(invalid("layer_stack requires 3..7 bands"));
    }
    label(axis, 60, false)?;
    let axis_width = if axis.is_empty() {
        0.
    } else {
        snap(text::width(axis, 9.)) + 44.
    };
    let mut index_width = 56_f64;
    let mut body = 400_f64;
    let mut indices = BTreeSet::new();
    for node in &view.nodes {
        let NodeData::LayerBand { index, note } = &node.data else {
            return Err(invalid("layer_stack requires layer_band nodes"));
        };
        label(index, 12, true)?;
        label(note, 160, false)?;
        if !indices.insert(index) {
            return Err(invalid("repeated layer index"));
        }
        index_width = index_width.max(2. * snap((text::width(index, 9.) + 24.) / 2.));
        let note = if note.is_empty() {
            &node.technical
        } else {
            note
        };
        body = body.max(text::width(&node.label, 12.) + text::width(note, 9.) + 64.);
    }
    let h = view.nodes.len() as f64 * 64.;
    Ok((
        GridSize::new(view, 48. + axis_width + index_width + body, h + 48.)?,
        Plan::Layers {
            index_width,
            axis_width,
        },
    ))
}

fn draw_layers(
    c: &mut Canvas<'_>,
    view: &View,
    sheet: GridSize,
    index_width: f64,
    axis_width: f64,
) -> Result<()> {
    let h = view.nodes.len() as f64 * 64.;
    let top = sheet.top(h);
    let left = 24. + axis_width;
    let width = sheet.width - left - 24.;
    if let Layout::LayerStack {
        axis_label,
        axis_direction,
    } = &view.layout
        && !axis_label.is_empty()
    {
        let (a, b) = if *axis_direction == LayerAxisDirection::Down {
            (top, top + h)
        } else {
            (top + h, top)
        };
        c.polyline(
            None,
            &[(left - 24., a), (left - 24., b)],
            false,
            Marker::Arrow,
        )?;
        c.text(
            left - 40.,
            top + h / 2. + 4.,
            axis_label,
            "technical",
            "end",
        )?;
    }
    for (i, node) in view.nodes.iter().enumerate() {
        let NodeData::LayerBand { index, note } = &node.data else {
            return Err(invalid("missing layer band"));
        };
        let b = box_at(left, top + i as f64 * 64., width, 64.);
        let note = if note.is_empty() {
            &node.technical
        } else {
            note
        };
        c.node_open(node, "")?;
        c.bounds(b, panel(node), 0.)?;
        c.rect(box_at(left + index_width, b.y, 0., 64.), "rgd-rule", 0.)?;
        c.text(
            left + index_width / 2.,
            b.cy() + 4.,
            index,
            "technical",
            "middle",
        )?;
        c.name(
            left + index_width + 16.,
            b.cy() + 4.,
            &node.label,
            width - index_width - snap(text::width(note, 9.)) - 48.,
            "start",
        )?;
        c.text(b.right() - 16., b.cy() + 4., note, "technical", "end")?;
        c.finish_node(node, b)?;
    }
    Ok(())
}

pub(super) fn bit_range(offset: u32, width: u32) -> String {
    format!("{}–{} / {}b", offset, offset + width - 1, width)
}

struct Field<'a> {
    node: &'a Node,
    offset: u32,
    bits: u32,
    key: Option<String>,
    range: String,
}
struct Packet<'a> {
    fields: Vec<Field<'a>>,
    bits: u32,
    scale: f64,
    source: &'a str,
    rows: u32,
    height: f64,
}

fn packet<'a>(view: &'a View, bits: u32, source: &'a str) -> Result<(GridSize, Plan<'a>)> {
    if !matches!(bits, 8 | 16 | 32 | 64) || !(1..=16).contains(&view.nodes.len()) {
        return Err(invalid(
            "packet_structure needs 8, 16, 32 or 64 bits per row and 1..16 fields",
        ));
    }
    label(source, 160, false)?;
    let mut fields = Vec::new();
    for node in &view.nodes {
        let NodeData::BitField {
            bit_offset: offset,
            bit_width: width,
        } = node.data
        else {
            return Err(invalid("packet_structure requires bit_field nodes"));
        };
        if width == 0 || width > bits || offset >= bits * 6 || offset % bits + width > bits {
            return Err(invalid(
                "positive fields must fit within six complete rows. Split row-spanning fields and name reserved bits explicitly",
            ));
        }
        fields.push(Field {
            node,
            offset,
            bits: width,
            key: None,
            range: bit_range(offset, width),
        });
    }
    fields.sort_by_key(|f| f.offset);
    let mut next = 0;
    for f in &fields {
        if next != f.offset {
            return Err(invalid(
                "packet gap or overlap. Name reserved bits explicitly and split row-spanning fields",
            ));
        }
        next += f.bits;
    }
    if next % bits != 0 {
        return Err(invalid(
            "incomplete packet row. Name reserved bits explicitly",
        ));
    }
    let rows = next / bits;
    let available = if view.size == Size::Fit {
        768.
    } else {
        f64::from(view.size.dimensions().0) - 104.
    };
    let mut scale = (available / f64::from(bits) / 4.).floor() * 4.;
    for f in &fields {
        let label_width = text::width(&f.node.label, 12.) + 12.;
        if f.bits > 2 {
            scale = scale.max(snap(
                label_width.max(text::width(&f.range, 9.) + 12.) / f64::from(f.bits),
            ));
        }
    }
    let mut height = 48. + 64. * f64::from(rows);
    let mut w = (f64::from(bits) * scale + 104.).max(text::width(source, 9.) + 64.);
    let mut keys = 0u8;
    for f in &mut fields {
        // A short flag name can fit while its bit range does not. Move both
        // to the key in that case, so every field still has a visible range.
        let needed = text::width(&f.node.label, 12.).max(text::width(&f.range, 9.)) + 12.;
        if needed > f64::from(f.bits) * scale {
            f.key = Some(char::from(b'A' + keys + u8::from(keys >= 12)).to_string());
            keys += 1;
            w = w.max(text::width(&f.node.label, 12.) + text::width(&f.range, 9.) + 128.);
        }
    }
    height += 24. * f64::from(keys) + if source.is_empty() { 0. } else { 32. };
    let sheet = GridSize::new(view, w, height + 48.)?;
    Ok((
        sheet,
        Plan::Packet(Packet {
            fields,
            bits,
            scale,
            source,
            rows,
            height,
        }),
    ))
}

impl Packet<'_> {
    fn draw(&self, c: &mut Canvas<'_>, sheet: GridSize) -> Result<()> {
        let top = sheet.top(self.height);
        let width = f64::from(self.bits) * self.scale;
        let x = sheet.left(width) + 20.;
        let y = top + 48.;
        let grid = |bit| x + f64::from(bit) * self.scale;
        let stride = if self.scale >= 24. { 1 } else { 2 };
        c.rect(box_at(x, y - 8., width, 0.), "rgd-rule", 0.)?;
        for i in 0..=self.bits {
            let major = i % stride == 0;
            let tick = if major { 12. } else { 4. };
            c.rect(box_at(grid(i), y - 8. - tick, 0., tick), "rgd-rule", 0.)?;
            if major {
                c.text(grid(i), top + 16., &i.to_string(), "technical", "middle")?;
            }
        }
        for row in 0..self.rows {
            c.text(
                x - 16.,
                y + 64. * f64::from(row) + 36.,
                &(row * self.bits).to_string(),
                "technical",
                "end",
            )?;
        }
        let mut footer = y + 64. * f64::from(self.rows);
        for f in &self.fields {
            let b = box_at(
                grid(f.offset % self.bits),
                y + 64. * f64::from(f.offset / self.bits),
                self.scale * f64::from(f.bits),
                64.,
            );
            let range = f.key.is_none();
            c.node_open_titled(f.node, &format!("{}, {}", f.node.label, f.range))?;
            c.bounds(b, panel(f.node), 0.)?;
            let title = f.key.as_ref().unwrap_or(&f.node.label);
            c.name(
                b.cx(),
                b.y + if range { 28. } else { 36. },
                title,
                (b.width - 8.).max(12.),
                "middle",
            )?;
            if range {
                c.text(b.cx(), b.y + 48., &f.range, "technical", "middle")?;
            }
            c.finish_node(f.node, b)?;
            if let Some(key) = &f.key {
                footer += 24.;
                c.text(32., footer, key, "technical", "start")?;
                c.text(64., footer, &f.node.label, "prose", "start")?;
                c.text(sheet.width - 32., footer, &f.range, "technical", "end")?;
            }
        }
        if !self.source.is_empty() {
            c.text(32., footer + 28., self.source, "technical", "start")?;
        }
        Ok(())
    }
}

pub(super) const HEADINGS: [&str; 4] = ["Source", "Requirement", "Satisfied by", "Verified by"];
pub(super) const MISSING: [&str; 4] = ["", "", "No linked element", "No verification"];

pub(super) fn cells(node: &Node) -> Result<[(Option<&str>, &str); 4]> {
    let NodeData::TraceRow {
        source_id,
        source_label,
        satisfied_by_id,
        satisfied_by_label,
        verified_by_id,
        verified_by_label,
    } = &node.data
    else {
        return Err(invalid("requirement_traceability requires trace_row nodes"));
    };
    Ok([
        (Some(source_id), source_label),
        (Some(&node.id), &node.label),
        (satisfied_by_id.as_deref(), satisfied_by_label),
        (verified_by_id.as_deref(), verified_by_label),
    ])
}

fn trace(view: &View) -> Result<(GridSize, Plan<'_>)> {
    if !(1..=8).contains(&view.nodes.len()) {
        return Err(invalid("requirement_traceability requires 1..8 rows"));
    }
    let mut widths = [144_f64, 208., 160., 144.];
    let mut row_height = 60_f64;
    for node in &view.nodes {
        for (i, (id, name)) in cells(node)?.into_iter().enumerate() {
            if let Some(id) = id {
                label(id, 128, true)?;
            } else if !name.is_empty() {
                return Err(invalid("a trace label requires a linked element ID"));
            }
            label(name, 160, false)?;
            let id_width = text::width(id.unwrap_or(MISSING[i]), 9.);
            // Keep each ID on one line. Wrap the explanation below it at
            // word boundaries before widening the entire trace matrix.
            let size = if i == 1 { 12. } else { 9. };
            let mut measure = id_width.max(widths[i] - 32.);
            while measure < 1200. && text::lines(name, measure, size, 3).is_err() {
                measure += 16.;
            }
            let lines = text::lines(name, measure, size, 3)?;
            widths[i] = snap(measure + 32.);
            row_height = row_height.max(44. + 16. * lines.len() as f64);
        }
    }
    let sheet = GridSize::new(
        view,
        widths.iter().sum::<f64>() + 48.,
        view.nodes.len() as f64 * row_height + 88.,
    )?;
    widths[1] += sheet.width - 48. - widths.iter().sum::<f64>();
    Ok((sheet, Plan::Trace { widths, row_height }))
}

fn draw_trace(
    c: &mut Canvas<'_>,
    view: &View,
    sheet: GridSize,
    widths: [f64; 4],
    row_height: f64,
) -> Result<()> {
    let top = sheet.top(view.nodes.len() as f64 * row_height + 40.);
    let mut x = 24.;
    for (i, title) in HEADINGS.iter().enumerate() {
        c.text(x + 16., top + 24., title, "group", "start")?;
        x += widths[i];
    }
    for (row, node) in view.nodes.iter().enumerate() {
        let b = box_at(
            24.,
            top + 40. + row_height * row as f64,
            sheet.width - 48.,
            row_height,
        );
        c.node_open(node, "")?;
        c.bounds(b, panel(node), 0.)?;
        let mut x = b.x;
        for (i, (id, name)) in cells(node)?.into_iter().enumerate() {
            if i > 0 {
                c.rect(box_at(x, b.y, 0., b.height), "rgd-rule", 0.)?;
            }
            if let Some(id) = id {
                c.text(x + 16., b.y + 20., id, "technical", "start")?;
                let size = if i == 1 { 12. } else { 9. };
                for (line, text) in text::lines(name, widths[i] - 32., size, 3)?
                    .iter()
                    .enumerate()
                {
                    let y = b.y + 44. + 16. * line as f64;
                    if i == 1 {
                        c.name(x + 16., y, text, widths[i] - 32., "start")?;
                    } else {
                        c.text(x + 16., y, text, "technical", "start")?;
                    }
                }
            } else {
                c.rect(
                    box_at(x + 8., b.cy() - 18., widths[i] - 16., 36.),
                    "rgd-zone rgd-boundary",
                    4.,
                )?;
                c.text(x + 16., b.cy() + 4., MISSING[i], "label", "start")?;
            }
            x += widths[i];
        }
        c.finish_node(node, b)?;
    }
    Ok(())
}
