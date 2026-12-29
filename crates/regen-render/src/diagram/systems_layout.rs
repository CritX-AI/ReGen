// SPDX-License-Identifier: Apache-2.0
//! Time-ordered messages, method steps, layer bands, bit rows and requirements.
use super::{
    canvas::{
        Canvas, DrawMode, Drawing, GridSize, Marker, Rect, box_at, grid_count, invalid, panel, snap,
    },
    graph_layout::index,
    label,
    model::{
        Direction, Edge, FragmentOperator, LayerAxisDirection, Layout, MessageKind, Node, NodeData,
        Relation, SequenceFragment, Size, View,
    },
    object_id, text,
};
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

#[derive(Clone, Copy, Default)]
struct MessageSpacing {
    before: f64,
    taken: bool,
    ends_frame: bool,
}

fn missing_message() -> regen_core::Error {
    invalid("missing sequence message")
}

fn sequence_frames<'a>(
    view: &View,
    fragments: &'a [SequenceFragment],
    spacing: &mut [MessageSpacing],
    gap: &mut f64,
) -> Result<Vec<Fragment<'a>>> {
    let mut frames = Vec::new();
    let mut ids = BTreeSet::new();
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
        let mut left = view.nodes.len();
        let mut right = 0;
        for (i, r) in f.regions.iter().enumerate() {
            label(&r.guard, 60, true)?;
            if r.start_message == 0
                || r.end_message < r.start_message
                || r.end_message as usize > spacing.len()
                || next.is_some_and(|j| j != r.start_message)
            {
                return Err(invalid(
                    "fragment regions must be contiguous, ordered and within the one-based message range",
                ));
            }
            next = Some(r.end_message + 1);
            let start = r.start_message as usize - 1;
            let end = r.end_message as usize;
            *gap = gap.max(text::width(&format!("[{}]", r.guard), 9.) + 24.);
            let slots = spacing.get_mut(start..end).ok_or_else(missing_message)?;
            let edges = view.edges.get(start..end).ok_or_else(missing_message)?;
            slots.first_mut().ok_or_else(missing_message)?.before = if i == 0 { 64. } else { 40. };
            for (slot, e) in slots.iter_mut().zip(edges) {
                if std::mem::replace(&mut slot.taken, true) {
                    return Err(invalid("sequence fragments cannot overlap"));
                }
                for id in [&e.from, &e.to] {
                    let k = index(view, id)?;
                    left = left.min(k);
                    right = right.max(k);
                }
            }
        }
        let first = f.regions.first().ok_or_else(missing_message)?.start_message as usize - 1;
        let last = f.regions.last().ok_or_else(missing_message)?.end_message as usize - 1;
        spacing
            .get_mut(last)
            .ok_or_else(missing_message)?
            .ends_frame = true;
        frames.push(Fragment {
            data: f,
            first,
            last,
            left,
            right,
            extra: 0.,
        });
    }
    Ok(frames)
}

fn participant_width(nodes: &[Node]) -> Result<f64> {
    let mut header = 112_f64;
    for node in nodes {
        let NodeData::Participant { actor } = node.data else {
            return Err(invalid("sequence requires participant nodes"));
        };
        header = header.max(text::width(&node.label, 12.) + if actor { 64. } else { 32. });
    }
    Ok(2. * snap(header / 2.))
}

fn sequence<'a>(view: &'a View, fragments: &'a [SequenceFragment]) -> Result<(GridSize, Plan<'a>)> {
    let n = view.nodes.len();
    let m = view.edges.len();
    if !(2..=6).contains(&n) || !(1..=12).contains(&m) || fragments.len() > 2 {
        return Err(invalid(
            "sequence requires 2..6 participants, 1..12 messages and at most two fragments",
        ));
    }
    let header = participant_width(&view.nodes)?;
    let mut spacing = vec![MessageSpacing::default(); m];
    let mut gap = 96_f64;
    let mut frames = sequence_frames(view, fragments, &mut spacing, &mut gap)?;
    let mut y = 72.;
    let mut messages = Vec::new();
    let mut stacks = vec![Vec::<f64>::new(); n];
    let mut activations = Vec::new();
    let mut depth = 0_f64;
    let mut extra = 0_f64;
    for (e, slot) in view.edges.iter().zip(spacing) {
        let (from, to) = (index(view, &e.from)?, index(view, &e.to)?);
        label(&e.label, 14, true)?;
        y += slot.before + 40.;
        let sender = stacks
            .get_mut(from)
            .ok_or_else(|| invalid("missing sequence sender"))?;
        let send_offset = grid_count(sender.len())? * 4.;
        if e.deactivate {
            let at = sender
                .pop()
                .ok_or_else(|| invalid("deactivate requires an open activation on the sender"))?;
            activations.push((from, box_at(send_offset - 8., at, 8., y - at)));
        }
        let self_call = from == to;
        let arrival = if self_call { y + 24. } else { y };
        let recipient = stacks
            .get_mut(to)
            .ok_or_else(|| invalid("missing sequence recipient"))?;
        if e.activate {
            recipient.push(arrival);
        }
        let receive_offset = grid_count(recipient.len())? * 4.;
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
        y = arrival + if slot.ends_frame { 24. } else { 0. };
    }
    let bottom = y + 32.;
    for (i, stack) in stacks.iter().enumerate() {
        for (level, &at) in stack.iter().enumerate() {
            activations.push((i, box_at(grid_count(level)? * 4. - 4., at, 8., bottom - at)));
        }
    }
    activations.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
    for frame in &mut frames {
        let last_loop = messages
            .get(frame.first..=frame.last)
            .ok_or_else(missing_message)?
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
        48. + header + pitch * grid_count(n - 1)? + extra,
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
    fn participant(&self, canvas: &mut Canvas<'_>, node: &Node, cx: f64, dy: f64) -> Result<()> {
        let bounds = box_at(cx - self.header / 2., dy + 24., self.header, 48.);
        canvas.shape_path(
            &format!("M{cx} {} V{}", bounds.bottom(), dy + self.bottom),
            "rgd-connector rgd-soft",
            true,
            Marker::None,
        )?;
        canvas.node_open(node, "")?;
        canvas.bounds(bounds, panel(node), 4.)?;
        let actor = matches!(node.data, NodeData::Participant { actor: true });
        if actor {
            let actor_x = bounds.x + 20.;
            canvas.circle(actor_x, bounds.y + 16., 4., "rgd-box")?;
            canvas.shape_path(
                &format!(
                    "M{} {} Q{actor_x} {} {} {} M{actor_x} {} V{} M{} {} L{actor_x} {} L{} {}",
                    actor_x - 8.,
                    bounds.y + 28.,
                    bounds.y + 20.,
                    actor_x + 8.,
                    bounds.y + 28.,
                    bounds.y + 20.,
                    bounds.y + 32.,
                    actor_x - 8.,
                    bounds.y + 40.,
                    bounds.y + 32.,
                    actor_x + 8.,
                    bounds.y + 40.
                ),
                "rgd-connector rgd-muted",
                false,
                Marker::None,
            )?;
        }
        let inset = if actor { 16. } else { 0. };
        canvas.name(
            cx + inset,
            bounds.y + 28.,
            &node.label,
            self.header - 24. - 2. * inset,
            "middle",
        )?;
        canvas.finish_node(node, bounds)?;
        Ok(())
    }

    fn draw_message(
        &self,
        canvas: &mut Canvas<'_>,
        edge: &Edge,
        message: &Message,
        from: f64,
        to: f64,
        dy: f64,
    ) -> Result<()> {
        let y = dy + message.y;
        let left_side = |offset: f64| if offset > 0. { offset - 8. } else { 0. };
        let kind = edge.message_kind.unwrap_or_default();
        let end = if kind == MessageKind::Async {
            Marker::Open
        } else {
            Marker::Arrow
        };
        let (corners, lx, ly) = if message.from == message.to {
            let turn = from + self.depth + 32.;
            (
                vec![
                    (from + message.send_offset, y),
                    (turn, y),
                    (turn, y + 24.),
                    (to + message.receive_offset, y + 24.),
                ],
                turn + 12.,
                y + 16.,
            )
        } else {
            let (start, finish) = if from < to {
                (
                    from + message.send_offset,
                    to + left_side(message.receive_offset),
                )
            } else {
                (
                    from + left_side(message.send_offset),
                    to + message.receive_offset,
                )
            };
            (
                vec![(start, y), (finish, y)],
                from.min(to) + self.depth + 12.,
                y - 12.,
            )
        };
        canvas.polyline(Some(edge), &corners, kind != MessageKind::Sync, end)?;
        canvas.edge_label_open(&edge.id)?;
        canvas.rect(
            box_at(lx - 4., ly - 12., text::width(&edge.label, 9.) + 8., 16.),
            "rgd-label-mask",
            0.,
        )?;
        canvas.text(lx, ly, &edge.label, "label", "start")?;
        canvas.raw("</g>")?;
        Ok(())
    }

    fn draw(&self, canvas: &mut Canvas<'_>, view: &View, sheet: GridSize) -> Result<()> {
        let intervals = grid_count(view.nodes.len() - 1)?;
        let pitch = self
            .pitch
            .max(((sheet.width - 64. - self.extra - self.header) / intervals / 4.).floor() * 4.)
            .min(self.pitch.max(280.));
        let x0 = sheet.left(pitch * intervals + self.extra);
        let x = |i: usize| -> Result<f64> { Ok(x0 + grid_count(i)? * pitch) };
        let dy = sheet.top(self.bottom - 24.) - 24.;
        for f in &self.frames {
            let first = self.messages.get(f.first).ok_or_else(missing_message)?;
            let last = self.messages.get(f.last).ok_or_else(missing_message)?;
            let top = dy + first.y - 88.;
            let bottom = dy + last.y + if last.from == last.to { 44. } else { 20. };
            let left = x(f.left)? - 16.;
            let width = x(f.right)? - left + 16. + self.depth + f.extra;
            canvas.rect(box_at(left, top, width, bottom - top), "rgd-zone", 0.)?;
            for (i, r) in f.data.regions.iter().enumerate() {
                let y = dy
                    + self
                        .messages
                        .get(r.start_message as usize - 1)
                        .ok_or_else(missing_message)?
                        .y;
                if i > 0 {
                    canvas.shape_path(
                        &format!("M{left} {} H{}", y - 60., left + width),
                        "rgd-connector rgd-soft",
                        true,
                        Marker::None,
                    )?;
                }
                canvas.text(
                    x(f.left)? + self.depth + 12.,
                    y - 36.,
                    &format!("[{}]", r.guard),
                    "technical",
                    "start",
                )?;
            }
        }
        for (i, node) in view.nodes.iter().enumerate() {
            self.participant(canvas, node, x(i)?, dy)?;
        }
        for &(i, mut bounds) in &self.activations {
            bounds.x += x(i)?;
            bounds.y += dy;
            canvas.rect(bounds, "rgd-surface", 0.)?;
        }
        for f in &self.frames {
            let left = x(f.left)? - 16.;
            let top = dy + self.messages.get(f.first).ok_or_else(missing_message)?.y - 88.;
            canvas.rect(box_at(left, top, 48., 24.), "rgd-surface", 0.)?;
            canvas.text(
                left + 24.,
                top + 16.,
                operator(f.data.operator),
                "label",
                "middle",
            )?;
        }
        for (e, m) in view.edges.iter().zip(&self.messages) {
            self.draw_message(canvas, e, m, x(m.from)?, x(m.to)?, dy)?;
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
            || view
                .nodes
                .iter()
                .zip(view.nodes.iter().cycle().skip(1))
                .take(count)
                .any(|(node, next)| {
                    view.edges
                        .iter()
                        .filter(|e| e.from == node.id && e.to == next.id)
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
    let height = 64. + 20. * grid_count(lines.saturating_sub(1))?;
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
    let count = grid_count(n)?;
    let extent = if right {
        (width * count + gap * (count - 1.), height)
    } else {
        let turn = if view.edges.len() == n {
            32. + snap(label_width)
        } else {
            0.
        };
        (width + turn, height * count + gap * (count - 1.))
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
    fn draw(&self, canvas: &mut Canvas<'_>, view: &View, sheet: GridSize) -> Result<()> {
        let left = sheet.left(self.extent.0);
        let top = sheet.top(self.extent.1);
        for (i, (node, copy)) in view.nodes.iter().zip(&self.copy).enumerate() {
            let NodeData::StageStep { number } = &node.data else {
                return Err(invalid("missing step number"));
            };
            let (x, y) = if self.right {
                (left + (self.width + self.gap) * grid_count(i)?, top)
            } else {
                (left, top + (self.height + self.gap) * grid_count(i)?)
            };
            let bounds = box_at(x, y, self.width, self.height);
            let number_box = box_at(x, y, NUMBER_WIDTH, bounds.height);
            let start = number_box.right() + STEP_GUTTER;
            let body = box_at(start, y, bounds.right() - start, bounds.height);
            canvas.node_open(node, "")?;
            canvas.bounds(number_box, panel(node), 4.)?;
            canvas.text(
                number_box.cx(),
                number_box.cy() + 4.,
                number,
                "group",
                "middle",
            )?;
            canvas.bounds(body, panel(node), 4.)?;
            let baseline = body.cy() + 4. - 10. * grid_count(copy.len())?;
            canvas.name(
                start + 16.,
                baseline,
                &node.label,
                body.width - 32.,
                "start",
            )?;
            for (j, line) in copy.iter().enumerate() {
                canvas.text(
                    start + 16.,
                    baseline + 20. * grid_count(j + 1)?,
                    line,
                    "technical",
                    "start",
                )?;
            }
            canvas.finish_node(node, bounds)?;

            let edge = view.edges.iter().find(|e| e.from == node.id);
            let (lx, ly, anchor) = if i + 1 == view.nodes.len() {
                let Some(e) = edge else { continue };
                let turn = bounds.right() + 24.;
                let first = top + self.height / 2.;
                canvas.polyline(
                    Some(e),
                    &[
                        (bounds.right(), bounds.cy()),
                        (turn, bounds.cy()),
                        (turn, first),
                        (bounds.right(), first),
                    ],
                    true,
                    Marker::Arrow,
                )?;
                (turn + 8., first.midpoint(bounds.cy()) + 4., "start")
            } else if self.right {
                canvas.polyline(
                    edge,
                    &[
                        (bounds.right(), bounds.cy()),
                        (bounds.right() + self.gap, bounds.cy()),
                    ],
                    false,
                    Marker::Arrow,
                )?;
                (bounds.right() + self.gap / 2., bounds.cy() - 12., "middle")
            } else {
                let cx = number_box.cx();
                canvas.polyline(
                    edge,
                    &[(cx, bounds.bottom()), (cx, bounds.bottom() + self.gap)],
                    false,
                    Marker::Arrow,
                )?;
                (start, bounds.bottom() + self.gap / 2. + 4., "start")
            };
            if let Some(e) = edge.filter(|e| !e.label.is_empty()) {
                canvas.edge_label_open(&e.id)?;
                canvas.text(lx, ly, &e.label, "label", anchor)?;
                canvas.raw("</g>")?;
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
        index_width = index_width.max(2. * snap(text::width(index, 9.).midpoint(24.)));
        let note = if note.is_empty() {
            &node.technical
        } else {
            note
        };
        body = body.max(text::width(&node.label, 12.) + text::width(note, 9.) + 64.);
    }
    let h = grid_count(view.nodes.len())? * 64.;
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
    let h = grid_count(view.nodes.len())? * 64.;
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
        let b = box_at(left, top + grid_count(i)? * 64., width, 64.);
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
        for (i, (((id, name), width), missing)) in cells(node)?
            .into_iter()
            .zip(&mut widths)
            .zip(MISSING)
            .enumerate()
        {
            if let Some(id) = id {
                label(id, 128, true)?;
            } else if !name.is_empty() {
                return Err(invalid("a trace label requires a linked element ID"));
            }
            label(name, 160, false)?;
            let id_width = text::width(id.unwrap_or(missing), 9.);
            // Keep each ID on one line. Wrap the explanation below it at
            // word boundaries before widening the entire trace matrix.
            let size = if i == 1 { 12. } else { 9. };
            let mut measure = id_width.max(*width - 32.);
            while measure < 1200. && text::lines(name, measure, size, 3).is_err() {
                measure += 16.;
            }
            let lines = text::lines(name, measure, size, 3)?;
            *width = snap(measure + 32.);
            row_height = row_height.max(44. + 16. * grid_count(lines.len())?);
        }
    }
    let sheet = GridSize::new(
        view,
        widths.iter().sum::<f64>() + 48.,
        grid_count(view.nodes.len())? * row_height + 88.,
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
    let top = sheet.top(grid_count(view.nodes.len())? * row_height + 40.);
    let mut x = 24.;
    for (title, width) in HEADINGS.iter().zip(widths) {
        c.text(x + 16., top + 24., title, "group", "start")?;
        x += width;
    }
    for (row, node) in view.nodes.iter().enumerate() {
        let b = box_at(
            24.,
            top + 40. + row_height * grid_count(row)?,
            sheet.width - 48.,
            row_height,
        );
        c.node_open(node, "")?;
        c.bounds(b, panel(node), 0.)?;
        let mut x = b.x;
        for (i, (((id, name), width), missing)) in cells(node)?
            .into_iter()
            .zip(widths)
            .zip(MISSING)
            .enumerate()
        {
            if i > 0 {
                c.rect(box_at(x, b.y, 0., b.height), "rgd-rule", 0.)?;
            }
            if let Some(id) = id {
                c.text(x + 16., b.y + 20., id, "technical", "start")?;
                let size = if i == 1 { 12. } else { 9. };
                for (line, text) in text::lines(name, width - 32., size, 3)?.iter().enumerate() {
                    let y = b.y + 44. + 16. * grid_count(line)?;
                    if i == 1 {
                        c.name(x + 16., y, text, width - 32., "start")?;
                    } else {
                        c.text(x + 16., y, text, "technical", "start")?;
                    }
                }
            } else {
                c.rect(
                    box_at(x + 8., b.cy() - 18., width - 16., 36.),
                    "rgd-zone rgd-boundary",
                    4.,
                )?;
                c.text(x + 16., b.cy() + 4., missing, "label", "start")?;
            }
            x += width;
        }
        c.finish_node(node, b)?;
    }
    Ok(())
}
