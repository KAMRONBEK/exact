//! `gap="-exact-system"` on a column: the distance between two boxes depends on both.
//!
//! The solver adds the gap of two boxes that are not text. The lower box of each pair takes
//! the rest of its distance as margin, which can be negative.
use super::*;
use exact_core::style_ir::{FlexDirection, StyleValue};
use exact_schema::spacing::{Edge, Face, BETWEEN_BOXES, IOS, MACOS};

const FACE: Face = if cfg!(exact_host_appkit) { MACOS } else { IOS };

/// Allocated with the first such column of a session.
#[derive(Default)]
pub(crate) struct Spacing {
    /// The columns whose children or styles changed since the last flush.
    stale: BTreeSet<SlotId>,
    /// What each box takes above and below its own margins, in points.
    pub(super) taken: BTreeMap<SlotId, [f32; 2]>,
}

/// The gaps that the solver adds itself. Every pair in a row has this one.
pub(crate) fn gaps(gap: [StyleValue; 2]) -> [StyleValue; 2] {
    gap.map(|gap| match gap {
        StyleValue::Keyword(_) => StyleValue::Points(BETWEEN_BOXES.to_bits()),
        gap => gap,
    })
}

/// `margin` and `points` more, unless it is `auto` or a calculation of the host's.
fn longer(margin: StyleValue, points: f32) -> Option<StyleValue> {
    // `f32::round` is not in `core`.
    let half = if points < 0. { -0.5 } else { 0.5 };
    let units = |length: i32| length.checked_add((points * 64. + half) as i32);
    Some(match margin {
        StyleValue::Length(length) => StyleValue::Points((length as f32 / 64. + points).to_bits()),
        StyleValue::Points(bits) => StyleValue::Points((f32::from_bits(bits) + points).to_bits()),
        StyleValue::Percent(basis_points) => StyleValue::Calc(exact_core::style_ir::CalcExpr {
            length: units(0)?,
            basis_points,
        }),
        StyleValue::Calc(mut sum) => {
            sum.length = units(sum.length)?;
            StyleValue::Calc(sum)
        }
        _ => return None,
    })
}

fn zero(length: StyleValue) -> bool {
    match length {
        StyleValue::Length(n) | StyleValue::Percent(n) => n == 0,
        StyleValue::Points(bits) => f32::from_bits(bits) == 0.,
        _ => false,
    }
}

/// Whether what `meta` contains can meet the box above it and the box below it. To SwiftUI, a frame
/// with a height is a box, and padding makes one on the side that has it.
fn open(meta: &NodeMeta) -> [bool; 2] {
    let style = &meta.style;
    let [min, max] = style.limits;
    let high = [style.height, min[1], max[1]] != [StyleValue::Auto; 3];
    let bare = |side: usize| zero(style.padding[side]) && style.painted_border()[side] == 0.;
    [0, 2].map(|side| !high && bare(side))
}

/// What text shows the box above it and the box below it.
fn text_edges(meta: &NodeMeta) -> [Edge; 2] {
    let style = &meta.style;
    [0, 2].map(|side| {
        let size = style.text.size(style.font_size);
        let [line, laid] = style.system_lines();
        // `text-box-trim` takes the leading off the first line's top and the last one's bottom.
        let trimmed = style.typography().text_box_trim() & (side as u8).max(1) != 0;
        let laid = laid.filter(|_| !trimmed);
        Edge::Text { size, line, laid }
    })
}

/// Whether a row or a column shows its neighbors what it contains, as SwiftUI's stacks do. They do
/// not wrap.
fn stack(meta: &NodeMeta) -> bool {
    let style = &meta.style;
    meta.kind == LayoutKind::Container
        && style.display.blockified() == exact_core::style_ir::Display::Flex
        && style.wrap == 0
}

impl CoreLayoutDriver {
    /// The children of a stack that take room in it, from the top of a column to its bottom.
    fn stacked(&self, meta: &NodeMeta) -> impl DoubleEndedIterator<Item = (SlotId, &NodeMeta)> {
        let children = meta
            .key
            .map_or(&[][..], |key| self.job.tree().children(key));
        let shown = |child: &_| {
            let solved = self.job.tree().style(*child);
            let out = solved.display == Display::None
                || matches!(solved.position, Position::Absolute | Position::Fixed);
            let id = *self.key_to_slot.find(child).filter(|_| !out)?;
            let meta: &NodeMeta = self.nodes.find(&slot_key(id))?;
            Some((id, meta))
        };
        children.iter().filter_map(shown)
    }

    /// What `meta` shows the box above it and the box below it, `down` a column or in a row. A
    /// column shows what its first and last box show, and a row what its boxes show together.
    fn edges(&self, meta: &NodeMeta, down: bool) -> [Edge; 2] {
        let mut edges = [Edge::Box; 2];
        if matches!(meta.kind, LayoutKind::Text | LayoutKind::AbsentText) {
            edges = text_edges(meta);
        } else if stack(meta) && open(meta) != [false; 2] && !(down && meta.style.grow() > 0.) {
            let direction = meta.style.flex_direction;
            let row = matches!(direction, FlexDirection::Row | FlexDirection::RowReverse);
            let inside = |(_, child): (_, &NodeMeta)| {
                let edges = self.edges(child, !row);
                [0, 1].map(|end| match zero(child.style.margin[2 * end]) {
                    true => edges[end],
                    false => Edge::Box,
                })
            };
            let mut boxes = self.stacked(meta).map(inside);
            let shown = if row {
                boxes.reduce(|a, b| [0, 1].map(|end| a[end].beside(b[end])))
            } else {
                boxes.next().map(|first| {
                    let last = boxes.next_back().unwrap_or(first);
                    match direction {
                        FlexDirection::ColumnReverse => [last[0], first[1]],
                        _ => [first[0], last[1]],
                    }
                })
            };
            edges = shown.unwrap_or(edges);
        }
        let open = open(meta);
        [0, 1].map(|end| if open[end] { edges[end] } else { Edge::Box })
    }

    /// Space `id`'s children, and those of each column that can see it, again at the next flush.
    /// Called on each side of an edit, so that a column that stops being one gives its space back.
    pub(crate) fn mark_spacing(&mut self, id: SlotId) {
        let mut next = Some(id);
        while let Some(at) = next {
            let Some(meta) = self.nodes.find(&slot_key(at)) else {
                return;
            };
            if meta.style.system_gap() {
                self.spacing.get_or_insert_default().stale.insert(at);
            } else if self.spacing.is_none() {
                return;
            }
            let through = at == id || stack(meta) && open(meta) != [false; 2];
            next = meta.parent.filter(|_| through);
        }
    }

    /// Space every such column again, at another number of pixels to a point.
    #[cfg(exact_host_appkit)]
    pub(crate) fn mark_all_spacing(&mut self) {
        if let Some(spacing) = &mut self.spacing {
            let columns = self.nodes.iter().filter(|(_, m)| m.style.system_gap());
            let slots = &self.key_to_slot;
            let columns = columns.filter_map(|(_, m)| slots.find(&m.key?).copied());
            spacing.stale.extend(columns);
        }
    }

    /// The style that the solver gets for a box in such a column.
    pub(crate) fn spaced(&self, id: SlotId, mut style: Rc<ComputedStyle>) -> Rc<ComputedStyle> {
        let taken = self.spacing.as_ref().and_then(|s| s.taken.get(&id));
        let Some(&[above, below]) = taken else {
            return style;
        };
        let margin = &mut Rc::make_mut(&mut style).margin;
        for (side, points) in [(0, above), (2, below)] {
            if points != 0. {
                margin[side] = longer(margin[side], points).unwrap_or(margin[side]);
            }
        }
        style
    }

    /// Hold the points that a box takes above and below its margins, and lay it out with them.
    fn take_space(&mut self, id: SlotId, points: [f32; 2]) -> Result<(), CoreFault> {
        let taken = &mut self.spacing.as_mut().unwrap().taken;
        let new = Some(points).filter(|p| *p != [0.; 2]);
        let old = match new {
            Some(points) => taken.insert(id, points),
            None => taken.remove(&id),
        };
        if old != new && self.txn_active {
            self.undo.push(DriverUndo::Spaced(id, old));
        }
        // A box that was styled since the last flush lost its distance with its old style.
        if old.or(new).is_some() {
            self.restyle_slot(id)?;
        }
        Ok(())
    }

    pub(crate) fn unmount_spacing(&mut self, id: SlotId) {
        self.mark_spacing(id);
        let taken = self.spacing.as_mut().and_then(|s| s.taken.remove(&id));
        if taken.is_some() && self.txn_active {
            self.undo.push(DriverUndo::Spaced(id, taken));
        }
    }

    /// Give the boxes of each changed column their distances.
    pub(crate) async fn space_columns(
        &mut self,
        text: &TextSource,
        slices: &LayoutCheckpoints,
    ) -> Result<(), CoreFault> {
        let Some(spacing) = &mut self.spacing else {
            return Ok(());
        };
        let stale = core::mem::take(&mut spacing.stale);
        let scale = text.pixels();
        for column in stale {
            let Some(meta) = self.nodes.find(&slot_key(column)) else {
                continue;
            };
            let Some(key) = meta.key else { continue };
            let direction = meta.style.flex_direction;
            let spaced = meta.style.system_gap()
                && matches!(
                    direction,
                    FlexDirection::Column | FlexDirection::ColumnReverse
                );
            let mut children = self.job.tree().children(key).to_vec();
            if direction == FlexDirection::ColumnReverse {
                children.reverse();
            }
            // The box above, its lower edge and what it takes so far.
            let mut above: Option<(SlotId, Edge, [f32; 2])> = None;
            for child in children {
                slices.charge().await;
                let solved = self.job.tree().style(child);
                let out = solved.display == Display::None
                    || matches!(solved.position, Position::Absolute | Position::Fixed);
                let Some(&id) = self.key_to_slot.find(&child) else {
                    continue;
                };
                let Some(meta) = self.nodes.find(&slot_key(id)).filter(|_| !out) else {
                    self.take_space(id, [0.; 2])?;
                    continue;
                };
                let ([top, bottom], margin) = (self.edges(meta, true), meta.style.margin[0]);
                let mut taken = [0.; 2];
                if let Some((upper, edge, mut given)) = above.take() {
                    if spaced {
                        let inside = FACE.half_leading(edge, scale) + FACE.half_leading(top, scale);
                        let rest = FACE.distance(edge, top, scale) - inside - BETWEEN_BOXES;
                        // An `auto` margin takes the free space: the other box gives the rest.
                        if longer(margin, rest).is_some() {
                            taken[0] = rest;
                        } else {
                            given[1] = rest;
                        }
                    }
                    self.take_space(upper, given)?;
                }
                above = Some((id, bottom, taken));
            }
            if let Some((last, _, given)) = above {
                self.take_space(last, given)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "spacing_tests.rs"]
mod tests;
