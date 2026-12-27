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
    Steps {
        direction: Direction,
        width: f64,
        copy: Vec<Vec<String>>,
    },
    Layers {
        index_width: f64,
        axis_width: f64,
    },
    Packet(Packet<'a>),
    Trace([f64; 4]),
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
        Plan::Steps {
            direction,
            width,
            copy,
        } => draw_steps(&mut c, view, sheet, direction, width, &copy)?,
        Plan::Layers {
            index_width,
            axis_width,
        } => draw_layers(&mut c, view, sheet, index_width, axis_width)?,
        Plan::Packet(packet) => packet.draw(&mut c, sheet)?,
        Plan::Trace(widths) => draw_trace(&mut c, view, sheet, widths)?,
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
        let space = text::width(&e.label, 9.) + if self_call { 56. } else { 24. };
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
            c.text(lx, ly, &e.label, "label", "start")?;
            c.raw("</g>")?;
        }
        Ok(())
    }
}

fn step_copy(node: &Node, right: bool) -> &str {
    if node.technical.is_empty() || (right && !node.description.is_empty()) {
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
    let mut width = if right { 120_f64 } else { 400. };
    for (i, node) in view.nodes.iter().enumerate() {
        let expected = format!("{:02}", i + 1);
        if !matches!(&node.data, NodeData::StageStep { number } if number == &expected) {
            return Err(invalid(
                "stage_step numbers must run from 01 in declaration order",
            ));
        }
        let copy = step_copy(node, right);
        label(copy, 512, false)?;
        let mut measure = text::width(&node.label, 12.);
        if right {
            let mut wrap = measure.max(96.);
            if view.size == Size::Fit {
                wrap = wrap.max(168.);
            }
            while text::lines(copy, wrap, 9., 2).is_err() && wrap < 1200. {
                wrap += 8.;
            }
            measure = measure.max(wrap);
        } else {
            measure = measure.max(text::width(copy, 9.));
        }
        width = width.max(measure + 32.);
    }
    width = 2. * snap(width / 2.);
    let height = if right { 224. } else { 80. * n as f64 - 16. };
    let sheet = GridSize::new(
        view,
        if right {
            n as f64 * width + 48.
        } else {
            width + 152.
        },
        height + 48.,
    )?;
    if right {
        width = width.max(((sheet.width - 48.) / n as f64 / 8.).floor().min(28.) * 8.);
    }
    let copy = view
        .nodes
        .iter()
        .map(|node| {
            text::lines(
                step_copy(node, right),
                width - 24.,
                9.,
                if right { 2 } else { 1 },
            )
        })
        .collect::<Result<_>>()?;
    Ok((
        sheet,
        Plan::Steps {
            direction,
            width,
            copy,
        },
    ))
}

fn draw_steps(
    c: &mut Canvas<'_>,
    view: &View,
    sheet: GridSize,
    direction: Direction,
    width: f64,
    copy: &[Vec<String>],
) -> Result<()> {
    let n = view.nodes.len();
    let right = direction == Direction::Right;
    let top = sheet.top(if right { 224. } else { 80. * n as f64 - 16. });
    let left = sheet.left(if right { width * n as f64 } else { width + 72. });
    for (i, node) in view.nodes.iter().enumerate() {
        let NodeData::StageStep { number } = &node.data else {
            return Err(invalid("missing step number"));
        };
        let edge = view.edges.iter().find(|e| e.from == node.id);
        c.node_open(node, "")?;
        if right {
            let b = box_at(left + width * i as f64, top, width, 224.);
            let cx = b.cx();
            c.bounds(box_at(b.x, top + 64., width, 48.), panel(node), 0.)?;
            c.rect(box_at(cx, top + 24., 0., 32.), "rgd-rule", 0.)?;
            c.text(cx, top + 16., number, "technical", "middle")?;
            c.oval(cx, top + 88., 32., 32., panel(node))?;
            c.shape_path(
                &format!(
                    "M{} {} L{} {} L{} {}",
                    cx - 8.,
                    top + 76.,
                    cx + 4.,
                    top + 88.,
                    cx - 8.,
                    top + 100.
                ),
                "rgd-connector rgd-accent",
                false,
                Marker::None,
            )?;
            c.name(cx, top + 152., &node.label, width - 24., "middle")?;
            for (j, line) in copy[i].iter().enumerate() {
                c.text(cx, top + 180. + 20. * j as f64, line, "technical", "middle")?;
            }
            c.finish_node(node, b)?;
        } else {
            let y = top + 80. * i as f64;
            let b = box_at(left, y, width + 72., 64.);
            c.bounds(box_at(left, y, 56., 64.), panel(node), 4.)?;
            c.text(left + 28., y + 36., number, "group", "middle")?;
            c.bounds(box_at(left + 72., y, width, 64.), panel(node), 4.)?;
            c.name(
                left + 88.,
                y + if copy[i].is_empty() { 36. } else { 28. },
                &node.label,
                width - 32.,
                "start",
            )?;
            if let Some(line) = copy[i].first() {
                c.text(left + 88., y + 48., line, "technical", "start")?;
            }
            c.finish_node(node, b)?;
            if i + 1 < n {
                c.polyline(
                    edge,
                    &[(left + 28., y + 64.), (left + 28., y + 80.)],
                    false,
                    Marker::Arrow,
                )?;
            } else if let Some(e) = edge {
                let x = b.right();
                c.polyline(
                    Some(e),
                    &[
                        (x, y + 32.),
                        (x + 28., y + 32.),
                        (x + 28., top + 32.),
                        (x, top + 32.),
                    ],
                    true,
                    Marker::Arrow,
                )?;
            }
        }
    }
    if right {
        for e in &view.edges {
            let x = left + (index(view, &e.from)? as f64 + 0.5) * width;
            c.polyline(
                Some(e),
                &[(x + 32., top + 88.), (x + width - 32., top + 88.)],
                false,
                Marker::None,
            )?;
        }
    }
    Ok(())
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
    let mut w = (f64::from(bits) * scale + 104.).max(text::width(source, 9.) + 48.);
    let mut keys = 0u8;
    for f in &mut fields {
        if text::width(&f.node.label, 12.) + 8. > f64::from(f.bits) * scale {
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
            let range = text::width(&f.range, 9.) + 8. <= b.width;
            c.node_open_titled(f.node, &format!("{}, {}", f.node.label, f.range))?;
            c.bounds(b, panel(f.node), 0.)?;
            let title = f.key.as_ref().unwrap_or(&f.node.label);
            c.name(
                snap(b.cx()),
                b.y + if range { 28. } else { 36. },
                title,
                (b.width - 8.).max(12.),
                "middle",
            )?;
            if range {
                c.text(snap(b.cx()), b.y + 48., &f.range, "technical", "middle")?;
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
    for node in &view.nodes {
        for (i, (id, name)) in cells(node)?.into_iter().enumerate() {
            if let Some(id) = id {
                label(id, 128, true)?;
            } else if !name.is_empty() {
                return Err(invalid("a trace label requires a linked element ID"));
            }
            label(name, 160, false)?;
            let id_width = text::width(id.unwrap_or(MISSING[i]), 9.);
            let text_width = text::width(name, if i == 1 { 12. } else { 9. });
            widths[i] = widths[i].max(snap(id_width.max(text_width) + 32.));
        }
    }
    let sheet = GridSize::new(
        view,
        widths.iter().sum::<f64>() + 48.,
        view.nodes.len() as f64 * 60. + 88.,
    )?;
    widths[1] += sheet.width - 48. - widths.iter().sum::<f64>();
    Ok((sheet, Plan::Trace(widths)))
}

fn draw_trace(c: &mut Canvas<'_>, view: &View, sheet: GridSize, widths: [f64; 4]) -> Result<()> {
    let top = sheet.top(view.nodes.len() as f64 * 60. + 40.);
    let mut x = 24.;
    for (i, title) in HEADINGS.iter().enumerate() {
        c.text(x + 16., top + 24., title, "group", "start")?;
        x += widths[i];
    }
    for (row, node) in view.nodes.iter().enumerate() {
        let b = box_at(24., top + 40. + 60. * row as f64, sheet.width - 48., 60.);
        c.node_open(node, "")?;
        c.bounds(b, panel(node), 0.)?;
        let mut x = b.x;
        for (i, (id, name)) in cells(node)?.into_iter().enumerate() {
            if i > 0 {
                c.rect(box_at(x, b.y, 0., b.height), "rgd-rule", 0.)?;
            }
            if let Some(id) = id {
                c.text(x + 16., b.y + 20., id, "technical", "start")?;
                if i == 1 {
                    c.name(x + 16., b.y + 44., name, widths[i] - 32., "start")?;
                } else {
                    c.text(x + 16., b.y + 44., name, "technical", "start")?;
                }
            } else {
                c.rect(
                    box_at(x + 8., b.y + 12., widths[i] - 16., 36.),
                    "rgd-zone rgd-boundary",
                    4.,
                )?;
                c.text(x + 16., b.y + 36., MISSING[i], "label", "start")?;
            }
            x += widths[i];
        }
        c.finish_node(node, b)?;
    }
    Ok(())
}
