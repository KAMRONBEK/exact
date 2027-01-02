//! Pages that another page covers. Each leaves the flow of its outlet and keeps the box it had,
//! so that its lists and scrollers keep theirs and a back gesture shows it where it was.
use super::*;

/// A box held where the last layout placed it, whatever its style says.
#[derive(Clone, Debug)]
pub(super) struct Aside {
    pub(super) id: SlotId,
    /// The covered page: this box or one around it. Out of the flow, the page contains its
    /// absolute boxes. One that was placed from outside is held as well, so that it stays there.
    page: SlotId,
    /// Its place in the containing block of a fixed box, and its size, which is zero where its
    /// content decides. `None` for a page that was never laid out: it fills the window.
    held: Option<(LayoutPoint, LayoutSize)>,
    /// The least size of a page that was empty, so that a list which arrives in it and would have
    /// filled a box around the page finds that room.
    room: [LengthValue; 2],
}

impl CoreLayoutDriver {
    pub(crate) fn apply_aside(&mut self, page: SlotId, aside: bool) -> Result<(), CoreFault> {
        if !OUT_OF_FLOW {
            return if aside {
                Err(CoreFault::LayoutRefused(LayoutRefusalKey::UnlinkedSolver))
            } else {
                Ok(())
            };
        }
        if aside == self.asides.iter().any(|held| held.id == page) {
            return Ok(());
        }
        let before = self.asides.clone();
        let mut boxes = Vec::new();
        if aside {
            boxes.push(page);
            boxes.extend(self.abs_nodes.iter().filter(|&&id| {
                self.placed_from_outside(page, id) && self.asides.iter().all(|held| held.id != id)
            }));
            let fits = self.fits_content(page);
            for &id in &boxes {
                let mut held = self.held_box(id);
                let mut room = [LengthValue::Auto; 2];
                if let Some((at, size)) = held.as_mut().filter(|_| id == page) {
                    if size.height == LayoutUnit::ZERO {
                        room = self.room(page, *at);
                    } else if fits {
                        size.height = LayoutUnit::ZERO;
                    }
                }
                self.asides.push(Aside {
                    id,
                    page,
                    held,
                    room,
                });
            }
        } else {
            self.asides.retain(|held| {
                if held.page == page {
                    boxes.push(held.id);
                }
                held.page != page
            });
        }
        if self.txn_active {
            self.undo.push(DriverUndo::Asides(before));
        }
        for id in boxes {
            self.restyle_slot(id)?;
            // A version that is set aside had no natural width to measure.
            #[cfg(exact_view_that_fits)]
            self.forget_width(id);
            system_spacing! { self.mark_spacing(id); }
        }
        Ok(())
    }

    pub(super) fn forget_aside(&mut self, id: SlotId) {
        if self.asides.iter().any(|held| held.id == id) {
            if self.txn_active {
                self.undo.push(DriverUndo::Asides(self.asides.clone()));
            }
            self.asides.retain(|held| held.id != id);
        }
    }

    /// Whether the containing block of `id`, a box in `page`, is outside.
    fn placed_from_outside(&self, page: SlotId, id: SlotId) -> bool {
        let find = |slot: SlotId| self.nodes.find(&slot_key(slot));
        let Some(mut above) = find(id) else {
            return false;
        };
        let (placed, _) = self.placement_past_tables(above);
        while let Some(parent) = above.parent.filter(|_| above.viewport().is_none()) {
            let Some(next) = find(parent).filter(|next| next.key != placed) else {
                return false;
            };
            if parent == page {
                return true;
            }
            above = next;
        }
        false
    }

    /// Whether a page is as high as its content, and can grow with what arrives in it. In a small
    /// outlet its automatic minimum height keeps it from shrinking.
    fn fits_content(&self, page: SlotId) -> bool {
        let tree = self.job.tree();
        let key = self.key_of(page);
        key.and_then(|key| Some((tree.style(key), tree.style(tree.parent(key)?))))
            .is_some_and(|(style, around)| {
                let given = [
                    style.size[1],
                    style.min_size[1],
                    style.max_size[1],
                    style.flex_basis,
                ];
                let stacked = around.display == Display::Block
                    || matches!(around.display, Display::Flex | Display::InlineFlex)
                        && around.flex_direction.is_column();
                given == [LengthValue::Auto; 4]
                    && style.flex_grow == 0.
                    && !style.is_scroll_container()
                    && stacked
            })
    }

    /// The space from a place in a page to the end of the containing block that the page has for
    /// its absolute boxes, if that is an element.
    fn room(&self, page: SlotId, at: LayoutPoint) -> [LengthValue; 2] {
        let parent = |slot: SlotId| {
            self.nodes
                .find(&slot_key(slot))
                .and_then(|meta| meta.parent)
        };
        let mut above = parent(page);
        while let Some((slot, key)) = above.and_then(|slot| Some((slot, self.key_of(slot)?))) {
            let style = self.job.tree().style(key);
            if style.contains_positioned(Position::Absolute) {
                return self
                    .held_box(slot)
                    .map_or([LengthValue::Auto; 2], |(start, size)| {
                        let right = start.x + size.width - style.border.right;
                        let bottom = start.y + size.height - style.border.bottom;
                        [px(right - at.x), px(bottom - at.y)]
                    });
            }
            above = parent(slot);
        }
        [LengthValue::Auto; 2]
    }

    /// Where a fixed box has to stand to cover this one, and its size.
    fn held_box(&self, id: SlotId) -> Option<(LayoutPoint, LayoutSize)> {
        let find = |slot: SlotId| self.nodes.find(&slot_key(slot));
        let meta = find(id).filter(|meta| meta.participates)?;
        let (mut parent, mut at) = self.placement_past_tables(meta);
        // The walk ends at a viewport, also at one that this turn has removed.
        let slot = |key| self.key_to_slot.find(&key).and_then(|&slot| find(slot));
        while let Some((key, above)) = parent.and_then(|key| Some((key, slot(key)?))) {
            let style = self.job.tree().style(key);
            if style.contains_fixed {
                at.x = at.x - style.border.left;
                at.y = at.y - style.border.top;
                break;
            }
            let (next, step) = self.placement_past_tables(above);
            at.x = at.x + step.x;
            at.y = at.y + step.y;
            parent = next;
        }
        Some((at, meta.size))
    }

    /// The page becomes a fixed box: an absolute one would still extend a scroller around it.
    pub(super) fn stand_aside(&self, id: SlotId, out: &mut BoxStyle) {
        use LengthValue::{Auto, Percent, Px};
        let Some(aside) = self.asides.iter().find(|held| held.id == id) else {
            return;
        };
        out.position = Position::Fixed;
        let Some((at, size)) = aside.held else {
            out.inset = [Auto, Px(0.), Auto, Px(0.)];
            if [out.size[1], out.min_size[1]] == [Auto; 2] {
                out.min_size[1] = Percent(1.);
            }
            return;
        };
        out.inset = [px(at.y), Auto, Auto, px(at.x)];
        out.margin = [Px(0.); 4];
        out.box_sizing = BoxSizing::BorderBox;
        for (axis, held) in [size.width, size.height].into_iter().enumerate() {
            if held > LayoutUnit::ZERO {
                out.size[axis] = px(held);
                (out.min_size[axis], out.max_size[axis]) = (Auto, Auto);
            } else if aside.room[axis] != Auto {
                out.min_size[axis] = aside.room[axis];
            }
        }
    }
}

fn px(units: LayoutUnit) -> LengthValue {
    LengthValue::Px(units.raw() as f32 / 64.)
}
