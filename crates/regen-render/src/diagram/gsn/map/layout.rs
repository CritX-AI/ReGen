// SPDX-License-Identifier: Apache-2.0
//! Pack measured premises, then pack the finished cases. Each node has one
//! local position; the combined drawing only translates a case and adds joins.
use super::{BAND, GAP, Items, Link, Rect, Result, Side, missing, text};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(super) struct Map<'a> {
    pub order: Vec<&'a str>,
    pub frames: BTreeMap<&'a str, Frame>,
    pub width: f64,
    pub height: f64,
}

pub(super) struct Frame {
    pub zone: Rect,
    pub dx: f64,
}

struct Block<'a> {
    id: &'a str,
    rank: usize,
    rect: Rect,
}

// Keep a family intact. Only consecutive siblings in one rank can share a
// shelf. Its bottom margin is a clear channel even below a shorter sibling.
fn shelves(blocks: &mut [Block<'_>], limit: f64, gap: f64, place: bool) -> (f64, f64, usize) {
    let (mut width, mut height, mut rows) = (0.0_f64, 0.0, 0);
    let mut rest = blocks;
    while let Some(first) = rest.first() {
        let mut span = first.rect.width;
        let mut depth = first.rect.height;
        let mut count = 1;
        for b in rest.iter().skip(1) {
            if b.rank != first.rank || span + b.rect.width > limit {
                break;
            }
            span += b.rect.width;
            depth = depth.max(b.rect.height);
            count += 1;
        }
        let (row, tail) = rest.split_at_mut(count);
        if place {
            let mut x = (limit - span) / 2.0;
            for b in row {
                b.rect.x = x;
                b.rect.y = height;
                b.rect.height = depth;
                x += b.rect.width;
            }
        }
        width = width.max(span);
        height += depth + gap;
        rows += 1;
        rest = tail;
    }
    (width, (height - gap).max(0.0), rows)
}

// Minimize the limiting dimension of a landscape fit, then unused space.
// A geometric sweep bounds the work independently of the number of possible
// row breaks. Evaluate the full span and the axis boundary explicitly.
fn pack(blocks: &mut [Block<'_>], head: (f64, f64), aspect: f64, gap: f64) -> (f64, f64) {
    blocks.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then_with(|| b.rect.height.total_cmp(&a.rect.height))
    });
    let mut limit = head.0;
    let mut span = 0.0;
    for block in blocks.iter() {
        limit = limit.max(block.rect.width);
        span += block.rect.width;
    }
    // Wrapped families need a half-gap on each side for their own trunks.
    // Only three or more case bands can require a bypass around a frame.
    let cases = gap > 0.0;
    let margin = if cases { 2.0 * GAP } else { GAP };
    let end = span.min(text::MAX_COORDINATE);
    let boundary = end.min(text::MAX_COORDINATE - margin);
    let max_height = text::MAX_COORDINATE - if cases { 0.0 } else { BAND + GAP };
    let mut best = (true, f64::INFINITY, 0.0, 0.0, 0.0);
    loop {
        let (w, h, rows) = shelves(blocks, limit, gap, false);
        let pad = if rows > 1 + usize::from(cases) {
            margin
        } else {
            0.0
        };
        let inner = w.max(head.0);
        let width = inner + pad;
        let height = head.1 + h;
        let overflow = width > text::MAX_COORDINATE || height > max_height;
        let score = (width / aspect).max(height) + (width / aspect + height) / 8.0;
        if (overflow, score) < (best.0, best.1) {
            best = (overflow, score, inner, height, pad);
        }
        if limit >= end {
            break;
        }
        limit = if limit < boundary {
            (limit * 1.125).min(boundary)
        } else {
            end
        };
    }
    let (_, _, inner, height, pad) = best;
    shelves(blocks, inner, gap, true);
    for block in blocks {
        block.rect.x += pad / 2.0;
    }
    (inner + pad, height)
}

// Longest paths in the admitted acyclic support and module graphs. A shared
// premise gets a separate band below every argument that needs it; ordinary
// premises stay in the same band as their parent, inside its subtree.
fn ranks<'a>(
    edges: impl Iterator<Item = (&'a str, &'a str)>,
    separate: impl Fn(&str) -> bool,
) -> BTreeMap<&'a str, usize> {
    let mut next = BTreeMap::<_, Vec<_>>::new();
    let mut incoming = BTreeMap::new();
    for (from, to) in edges {
        next.entry(from).or_default().push(to);
        *incoming.entry(to).or_insert(0_usize) += 1;
    }
    let mut queue: VecDeque<_> = next
        .keys()
        .copied()
        .filter(|id| !incoming.contains_key(id))
        .collect();
    let mut rank = BTreeMap::new();
    let shared: BTreeSet<_> = incoming.keys().copied().filter(|id| separate(id)).collect();
    while let Some(id) = queue.pop_front() {
        let level = rank.get(id).copied().unwrap_or(0);
        for child in next.remove(id).into_iter().flatten() {
            let r = rank.entry(child).or_insert(0);
            *r = (*r).max(level + usize::from(shared.contains(child)));
            if let Some(count) = incoming.get_mut(child) {
                *count -= 1;
                if *count == 0 {
                    queue.push_back(child);
                }
            }
        }
    }
    rank.retain(|id, _| shared.contains(id));
    rank
}

type Children<'a> = BTreeMap<&'a str, Vec<(&'a str, &'static str, bool)>>;

// A qualifier can carry a stack of objections on its outward side. Only
// exclusive leaves can move with it; developed arguments keep their shelves.
fn flank_height(
    items: &Items<'_>,
    next: &Children<'_>,
    incoming: &BTreeMap<&str, usize>,
    id: &str,
    kind: &str,
) -> Option<f64> {
    let height = items.get(id)?.area.height;
    let Some(children) = next.get(id) else {
        return Some(height);
    };
    if kind != "in_context_of" || incoming.get(id) != Some(&1) {
        return None;
    }
    let mut depth = 0.0;
    let mut attached = false;
    for &(child, relation, on_link) in children {
        if relation != "challenges"
            || next.contains_key(child)
            || incoming.get(child) != Some(&1)
            || (attached && on_link)
        {
            return None;
        }
        attached |= on_link;
        depth += items.get(child)?.area.height + GAP / 2.0;
    }
    Some(height.max(depth - GAP / 2.0))
}

// Iterative traversal: an input chain never consumes the Rust call stack.
fn forest<'a>(
    items: &mut Items<'a>,
    links: &[Link<'a>],
    roots: &[&'a str],
    shared: &BTreeMap<&str, usize>,
    incoming: &BTreeMap<&str, usize>,
) -> Result<Vec<&'a str>> {
    let ends: BTreeMap<_, _> = links
        .iter()
        .filter_map(|l| l.edge.map(|(_, e)| (e.id.as_str(), l.ends().1)))
        .collect();
    let mut next = Children::new();
    for link in links {
        let (owner, child) = link.ends();
        if link.kind == "join" {
            // Reserve top and bottom access even for an away goal that
            // also raises an objection. It cannot be a stacked qualifier.
            next.entry(owner).or_default();
            next.entry(child).or_default();
        } else {
            let parent = ends.get(owner).copied().unwrap_or(owner);
            next.entry(parent)
                .or_default()
                .push((child, link.kind, parent != owner));
        }
    }
    let mut products = BTreeMap::new();
    for &id in roots {
        products.insert(items.get(id).ok_or_else(missing)?.case, id);
    }
    let mut order = roots.to_vec();
    let mut seen = BTreeSet::from_iter(roots.iter().copied());
    let mut cursor = 0;
    while let Some(&id) = order.get(cursor) {
        let item = items.get(id).ok_or_else(missing)?;
        let case = item.case;
        let Some(mut children) = next.remove(id) else {
            cursor += 1;
            continue;
        };
        // Link attachments need clear access from above the row.
        children.sort_by_key(|(_, kind, on_link)| match *kind {
            "in_context_of" => 0,
            _ if *on_link => 1,
            "challenges" | "confidence" => 2,
            _ => 3,
        });
        let start = order.len();
        let outward = item.beside;
        let budget = item.area.width.max(item.area.height) * 2.5;
        let (mut right, mut left) = (0.0, 0.0);
        for (child, kind, on_link) in children {
            if seen.insert(child) {
                let parent = if shared.contains_key(child) {
                    *products.get(case).ok_or_else(missing)?
                } else {
                    id
                };
                items.get_mut(child).ok_or_else(missing)?.parent = Some(parent);
                if kind != "supported_by"
                    && !shared.contains_key(child)
                    && let Some(height) = flank_height(items, &next, incoming, child, kind)
                {
                    let side = outward.unwrap_or(if right <= left {
                        Side::Right
                    } else {
                        Side::Left
                    });
                    let used = if side == Side::Right {
                        &mut right
                    } else {
                        &mut left
                    };
                    if outward.is_some()
                        || (*used == 0.0 && (!next.contains_key(child) || height <= budget))
                        || (!on_link
                            && !next.contains_key(child)
                            && incoming.get(child) == Some(&1)
                            && *used + height <= budget)
                    {
                        let sub = items.get_mut(child).ok_or_else(missing)?;
                        sub.beside = Some(side);
                        sub.branch.y = *used;
                        *used += height + GAP / 2.0;
                    }
                }
                items
                    .get_mut(parent)
                    .ok_or_else(missing)?
                    .children
                    .push(child);
                order.push(child);
            }
        }
        let item = items.get_mut(id).ok_or_else(missing)?;
        let row = item.area.height.max(left.max(right) - GAP / 2.0);
        item.row = row;
        for child in order.get(start..).ok_or_else(missing)? {
            let sub = items.get_mut(child).ok_or_else(missing)?;
            if let Some(side) = sub.beside {
                let depth = if side == Side::Right { right } else { left } - GAP / 2.0;
                sub.branch.y += (row - depth) / 2.0;
            }
        }
        cursor += 1;
    }
    if order.len() != items.len() {
        return Err(missing());
    }
    Ok(order)
}

fn measure(items: &mut Items<'_>, order: &[&str], shared: &BTreeMap<&str, usize>) -> Result<()> {
    let mut blocks = Vec::new();
    for &id in order.iter().rev() {
        let item = items.get(id).ok_or_else(missing)?;
        let mut flank = 0.0_f64;
        blocks.clear();
        for &child in &item.children {
            let sub = items.get(child).ok_or_else(missing)?;
            if sub.beside.is_some() {
                flank = flank.max(sub.area.width.midpoint(sub.branch.width));
            } else {
                blocks.push(Block {
                    id: child,
                    rank: shared.get(child).copied().unwrap_or(0),
                    rect: sub.branch,
                });
            }
        }
        let head = (item.area.width + 2.0 * (GAP + flank), item.row + GAP);
        // A leading strategy has the same room as its goal. Leave a
        // separate gutter on wrapped families so nested trunks never merge.
        let leading = item
            .parent
            .is_none_or(|parent| items.get(parent).is_some_and(|p| p.product.is_some()));
        let (width, height) = pack(&mut blocks, head, if leading { 2.0 } else { 1.4 }, 0.0);
        let item = items.get_mut(id).ok_or_else(missing)?;
        item.branch.width = width;
        item.branch.height = height;
        for block in &blocks {
            let sub = items.get_mut(block.id).ok_or_else(missing)?;
            sub.branch = block.rect;
            sub.branch.y += head.1;
        }
    }
    Ok(())
}

fn place(items: &mut Items<'_>, order: &[&str]) -> Result<()> {
    for &id in order {
        let item = items.get_mut(id).ok_or_else(missing)?;
        if item.product.is_some() {
            item.branch.y = GAP;
        }
        let r = item.branch;
        item.area.x = r.cx() - item.area.width / 2.0;
        item.area.y = r.y + (item.row - item.area.height) / 2.0;
        let area = item.area;
        for child in std::mem::take(&mut item.children) {
            let sub = items.get_mut(child).ok_or_else(missing)?;
            if let Some(side) = sub.beside {
                let x = if side == Side::Right {
                    area.right() + GAP
                } else {
                    area.x - GAP - sub.area.width
                };
                sub.branch.x = x - (sub.branch.width - sub.area.width) / 2.0;
            } else {
                sub.branch.x += r.x;
            }
            sub.branch.y += r.y;
        }
    }
    Ok(())
}

pub(super) fn arrange<'a>(
    items: &mut Items<'a>,
    links: &[Link<'a>],
    root: &'a str,
) -> Result<Map<'a>> {
    let mut roots = vec![root];
    roots.extend(
        items
            .iter()
            .filter_map(|(&id, item)| (item.product.is_some() && id != root).then_some(id)),
    );
    // A premise can also raise an objection. Its support rank must not
    // depend on which of those two references the traversal sees first.
    let mut incoming = BTreeMap::<_, usize>::new();
    for link in links.iter().filter(|l| l.kind != "join") {
        *incoming.entry(link.ends().1).or_default() += 1;
    }
    let shared = ranks(
        links
            .iter()
            .filter(|l| l.kind == "supported_by")
            .map(Link::ends),
        |id| incoming.get(id).is_some_and(|&n| n > 1),
    );
    let order = forest(items, links, &roots, &shared, &incoming)?;
    measure(items, &order, &shared)?;
    place(items, &order)?;
    let mut joins = Vec::new();
    for link in links.iter().filter(|l| l.kind == "join") {
        joins.push((
            items.get(link.from).ok_or_else(missing)?.case,
            items.get(link.to).ok_or_else(missing)?.case,
        ));
    }
    let levels = ranks(joins.into_iter(), |_| true);
    let mut cases = Vec::with_capacity(roots.len());
    for id in roots {
        let item = items.get(id).ok_or_else(missing)?;
        let mut rect = item.branch;
        let title = text::width(item.case, 36.0) + GAP * 2.0;
        rect.width = rect.width.max(title);
        rect.height = item.branch.bottom() + BAND;
        cases.push(Block {
            id,
            rank: levels.get(item.case).copied().unwrap_or(0),
            rect,
        });
    }
    let (width, height) = pack(&mut cases, (0.0, 0.0), 1.8, GAP);
    if ![width, height]
        .into_iter()
        .all(|n| (0.0..=text::MAX_COORDINATE).contains(&n))
    {
        return Err(regen_core::Error::limit(
            "GSN map: split the argument to fit 16384 units on each axis",
        ));
    }
    let mut frames = BTreeMap::new();
    for b in cases {
        let item = items.get(b.id).ok_or_else(missing)?;
        let dx = b.rect.cx() - item.branch.width / 2.0;
        frames.insert(item.case, Frame { zone: b.rect, dx });
    }
    Ok(Map {
        order,
        frames,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::{Block, GAP, Rect, pack, text};

    fn block(width: f64, height: f64) -> Block<'static> {
        Block {
            id: "branch",
            rank: 0,
            rect: Rect {
                x: 0.0,
                y: 0.0,
                width,
                height,
            },
        }
    }

    #[test]
    fn fit_takes_priority_over_aspect_and_includes_wrapped_rails() {
        // The narrow two-band arrangement scores better but is 64 units too tall.
        let mut cases = [
            block(12000.0, 16200.0),
            block(4000.0, 200.0),
            block(4000.0, 100.0),
        ];
        let size = pack(&mut cases, (0.0, 0.0), 1.8, GAP);
        assert_eq!(size, (16000.0, 16348.0));

        for extra in [0.0, 1.0] {
            let mut family = [
                block(8200.0, 8000.0),
                block(8136.0 + extra, 7000.0),
                block(1000.0, 6000.0),
            ];
            let (width, height) = pack(&mut family, (300.0, 150.0), 1.4, 0.0);
            assert!(width <= text::MAX_COORDINATE && height <= text::MAX_COORDINATE);
            let expected = if extra > 0.0 { 15150.0 } else { 14150.0 };
            assert!((height - expected).abs() < 0.01);
            for b in family {
                assert!(b.rect.x >= GAP / 2.0 && b.rect.right() <= width - GAP / 2.0);
            }
        }
    }
}
