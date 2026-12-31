// SPDX-License-Identifier: Apache-2.0
use super::{Context, Scene, Styles, Target, geometry, name, number, translation};
use crate::{
    diagram::{Layout, NodeData},
    html::{DomNode, NodeValue},
};
use regen_core::Result;
use std::borrow::Cow;

pub(super) fn attr<'a>(dom: &'a DomNode, key: &str) -> &'a str {
    if let NodeValue::Element { attributes, .. } = &dom.value {
        attributes
            .iter()
            .find(|(_, k, _)| k == key)
            .map_or("", |(_, _, v)| v.as_str())
    } else {
        ""
    }
}

#[derive(Default)]
pub(super) struct FrameBox {
    pub cx: f64,
    pub cy: f64,
    pub width: f64,
    pub height: f64,
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub title_width: f64,
}
impl FrameBox {
    // Keep details above/below the title attached to the respective edge when it grows.
    pub fn fraction(&self, y: f64) -> f64 {
        ((y - self.top) / (self.bottom - self.top)).clamp(0., 1.)
    }
}

// The first run of name lines is the node title. A table column or deployed artifact
// can also have the name style, but starts a separate run below a row decoration.
fn title_run(dom: &DomNode) -> Option<&[DomNode]> {
    let mut children = dom.children.as_slice();
    while let Some((child, rest)) = children.split_first() {
        if attr(child, "class") == "rgd-name" {
            let count = children
                .iter()
                .take_while(|c| attr(c, "class") == "rgd-name")
                .count();
            return children.get(..count);
        }
        if let Some(run) = title_run(child) {
            return Some(run);
        }
        children = rest;
    }
    None
}

impl Scene<'_> {
    pub(super) fn frames<'b>(
        &mut self,
        dom: &'b DomNode,
        mut ctx: Context<'b>,
        styles: &Styles<'_>,
    ) -> Result<()> {
        let snapshot = attr(dom, "data-snapshot");
        if !snapshot.is_empty() {
            ctx.snapshot = snapshot;
            ctx.origin = translation(attr(dom, "transform"))?;
        }
        let id = attr(dom, "data-node");
        if id.is_empty() {
            for c in &dom.children {
                self.frames(c, ctx, styles)?;
            }
            return Ok(());
        }
        let run = title_run(dom).ok_or_else(geometry)?;
        let first = run.first().ok_or_else(geometry)?;
        // A disk's frame contains just its first fitted line. Leave any
        // second line outside the title so the writer emits it at its own baseline.
        let last = if matches!(self.view.layout, Layout::BubbleGraph { .. }) {
            first
        } else {
            run.last().ok_or_else(geometry)?
        };
        let node = self
            .view
            .nodes
            .iter()
            .find(|n| n.id == id)
            .ok_or_else(geometry)?;
        let n = name(ctx.snapshot, id);
        let b = self.boxes.get_mut(&n).ok_or_else(geometry)?;
        b.top = number(attr(first, "y"))? + ctx.origin.1 - 10.;
        b.bottom = number(attr(last, "y"))? + ctx.origin.1 + 4.;
        let x = number(attr(first, "x"))? + ctx.origin.0;
        let centered = attr(first, "text-anchor") == "middle";
        let width = if !attr(first, "data-title-width").is_empty() {
            number(attr(first, "data-title-width"))?
        } else if centered {
            b.width
                * if matches!(node.data, NodeData::Decision {} | NodeData::Merge {}) {
                    0.5
                } else if node.data.case().is_some() {
                    0.66
                } else {
                    0.88
                }
        } else if x < b.cx && x >= b.cx - b.width / 2. {
            // The type icon reserves space on the left only. Mirroring that
            // inset at the right makes short words overflow otherwise roomy boxes.
            let right_inset = if node.data.case().is_some() {
                x - (b.cx - b.width / 2.)
            } else {
                16.
            };
            b.cx + b.width / 2. - right_inset - x
        } else {
            b.width
        };
        b.title_width = width.max(12.);
        b.left = match attr(first, "text-anchor") {
            "middle" => x - width / 2.,
            "end" => x - width,
            _ => x,
        };
        let label = match &node.data {
            NodeData::Delta { before, after } => Cow::Borrowed(
                (if ctx.snapshot == "before" {
                    before
                } else {
                    after
                })
                .as_ref()
                .ok_or_else(geometry)?
                .label
                .as_str(),
            ),
            // Preserve the short name that fits the flag or disk.
            _ if matches!(node.data, NodeData::BitField { .. })
                || matches!(self.view.layout, Layout::BubbleGraph { .. }) =>
            {
                Cow::Borrowed(
                    first
                        .children
                        .iter()
                        .find_map(|child| match &child.value {
                            NodeValue::Text { text } => Some(text.as_str()),
                            _ => None,
                        })
                        .ok_or_else(geometry)?,
                )
            }
            NodeData::Table { schema, .. } => Cow::Owned(format!("{schema}.{}", node.label)),
            _ => Cow::Borrowed(
                node.data
                    .case()
                    .filter(|_| node.label.ends_with('…'))
                    .map_or(node.label.as_str(), |c| c.statement),
            ),
        };
        self.writer.comment(&format!("Node {id}"))?;
        self.writer.frame(
            &n,
            b,
            attr(first, "text-anchor"),
            &label,
            styles.get(&(Target::Node, id)).ok_or_else(geometry)?,
        )
    }
}
