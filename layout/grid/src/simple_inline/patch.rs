//! Lays out only the edited items of a grid, and the rest of their rows, where the grid's own
//! style shows that nothing else can change.
use super::placer::{Cell, Placer};
use super::support::{
    can_reuse_prebuilt, check_auto_min_col, col_span_area_x, exceeds_share, fit_read, fit_width,
    init_simple_cols, insert_or_reuse_childless, limits_read, own_minimum, positioned_item_offset,
    record_grid_child_obs, signed_h_margin, solve_childless_item,
};
use super::{is_flexible, publish_grid, ItemSolvers};
use crate::geometry::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::repeat::columns_in;
use crate::sizing::finalize_simple_tracks;
use crate::tracks::{unit, Breadth, SmallBuf, Track, ONE_FR};
use exact_layout::*;

const MAX_DIRTY: usize = 8;

/// An item laid out to measure its row: its fragment, the inline size its column fixed, and its
/// run.
type Prebuilt = (FragmentId, Option<(LayoutUnit, Definite)>, u64);

/// The row of an item, its first column and the one after its last.
#[derive(Clone, Copy, Default)]
struct ItemCell {
    row: u16,
    columns: [u8; 2],
}

/// What sizes the rows of a grid whose edited items are laid out alone.
#[derive(Clone, Copy, PartialEq)]
enum Rows {
    /// Each has a given height.
    Given,
    /// Each has a given height or that of its tallest item. The grid has no height or limit of
    /// one, so there is no space for them to share.
    Content,
}

/// The only grids that an edit lays out in part. `cols` receives their columns.
/// - The columns follow from the width of the grid: lengths, percentages and `minmax(0, 1fr)`.
///   So does `1fr` while no item is wider than its share. The second result says that there is
///   one, for `Patch::keeps_shares`.
/// - Each row has a given height, or follows its own items alone.
///
/// `place_items` then asks that the items fill the rows in order.
fn sizes_rows_apart(
    (s, columns): (&BoxStyle, &[GridTrackSize]),
    geom: &BoxGeometry,
    cols: &mut [Track],
    calc: &CalcTable,
) -> Option<(Rows, bool)> {
    let (reads_minimums, reads_widths) = init_simple_cols(columns, geom.basis[0], calc, cols)?;
    if reads_widths {
        return None;
    }
    // A flexible one can be lower than its items, by the rounding of its share.
    let mut rows = s.grid.rows.iter().chain(&s.grid_container.auto_tracks[1]);
    if rows.any(is_flexible) {
        return None;
    }
    let written = s.grid.rows.len() + s.grid_container.auto_tracks[1].len().max(1);
    let mut given = true;
    for row in 0..written {
        let track = geom.simple_row(s, row, calc)?;
        match track.max {
            Breadth::Fixed(_) if track.limit() == track.base => {}
            Breadth::Fixed(_) => return None,
            _ => given = false,
        }
    }
    if given {
        return Some((Rows::Given, reads_minimums));
    }
    let free = geom.basis[1].is_none() && geom.limits[1] == [LayoutUnit::ZERO, LayoutUnit::MAX];
    free.then_some((Rows::Content, reads_minimums))
}

/// `None` if an item names its row, or its cell takes a search, as behind one over several rows.
/// Every child must be an item in its place among the others. The earlier layout has no hidden one.
fn place_items(
    tree: &dyn LayoutTree,
    s: &BoxStyle,
    kids: &[NodeKey],
    ncols: usize,
    cells: &mut [ItemCell],
) -> Option<()> {
    let mut placer = Placer::new(s, ncols, kids.len(), true);
    for (&ch, cell) in kids.iter().zip(cells) {
        let cs = tree.style(ch);
        // Another item can give the grid its baseline instead of this one.
        if cs.grid_container.projected_subgrid || cs.order != 0 || !in_flow(cs) {
            return None;
        }
        let Cell::At(row, start, end) = placer.next(&cs.grid_item)? else {
            return None;
        };
        // A row below others can hold earlier items.
        if placer.names_rows() {
            return None;
        }
        *cell = ItemCell {
            row: row as u16,
            columns: [start as u8, end as u8],
        };
    }
    Some(())
}

/// Lays out only what changed since `cold.prev`. The caller drops the observations of a
/// patch that returns `None`.
#[inline(never)]
pub(super) fn try_patch_prev_grid(
    kind: &QuestionKind,
    ctx: &StepContext<'_>,
    cold: &mut ColdContext<'_>,
    budget: &mut Budget,
) -> Option<FragmentId> {
    let (QuestionKind::Layout(sp) | QuestionKind::Measure(sp)) = kind else {
        return None;
    };
    let pf = cold.prev?;
    let (tree, arena, node) = (ctx.tree, ctx.arena, ctx.node);
    let info = tree.node_info(node);
    let (s, kids, calc) = (info.style, info.children, tree.calc_table());
    let geom = BoxGeometry::new(s, kind, calc).ok()?;
    let norm = sp.normalize_for(info.deps, info.hints);
    let ((key, laid_out), old_size, baselines, proof) = arena.with(pf, |f| {
        let stands = f.node == node
            && info.style_epoch <= f.key.1
            && f.children.len() == kids.len()
            && f.out_of_flow.is_empty()
            && f.scroll.is_none()
            && matches!(f.proof, HeightProof::Definite | HeightProof::Measured)
            && f.overflow == border_box(f.size);
        (
            (stands.then_some(f.key.0), f.key.1),
            f.size,
            f.baselines,
            f.proof,
        )
    });
    if arena.space(key?) != norm {
        return None;
    }
    let mut filled = Vec::new();
    let columns = columns_in(s, &geom, calc, &mut filled)?;
    let ncols = columns.len();
    let mut col_tracks = SmallBuf::<Track, 4>::from_elem(Track::collapsed(), ncols);
    let cols: &mut [Track] = &mut col_tracks;
    let (rows, reads_minimums) = sizes_rows_apart((s, columns), &geom, cols, calc)?;
    let [col_gap, row_gap] = geom.simple_gaps(s, calc)?;

    let (inner_x, _) = finalize_simple_tracks(cols, col_gap, &geom, 0);

    let mut dirty_buf = [0usize; MAX_DIRTY];
    let mut dirty_len = 0usize;
    cold.each_changed_child(ctx, pf, kids, |i| {
        *dirty_buf.get_mut(dirty_len)? = i;
        dirty_len += 1;
        Some(())
    })?;
    if dirty_len == 0 {
        return None;
    }
    // Its own style and its question have not changed, and no estimate is in its items.
    debug_assert!(arena.with(pf, |f| {
        (f.padding, f.border) == (geom.padding, s.border) && f.provisional.is_none()
    }));
    let prev_serial = match cold.recording_obs() {
        true => Some(cold.prev_serial(node)?),
        false => None,
    };
    let min_budget = (ncols + dirty_len) as u32 * 4 + 16;
    if budget.remaining < min_budget {
        return None;
    }
    let mut cells = SmallBuf::<ItemCell, 64>::from_elem(ItemCell::default(), kids.len());
    place_items(tree, s, kids, ncols, &mut cells)?;
    // No item is in a column after those of the style.
    debug_assert_eq!(old_size.width, inner_x + geom.edges[0]);
    let count = s
        .grid
        .rows
        .len()
        .max(usize::from(cells[kids.len() - 1].row) + 1);
    let count = if rows == Rows::Given { count } else { 0 };
    let mut given = SmallBuf::<Track, 4>::from_elem(Track::collapsed(), count);
    for (row, track) in given.iter_mut().enumerate() {
        *track = geom.simple_row(s, row, calc)?;
    }
    if rows == Rows::Given {
        finalize_simple_tracks(&mut given, row_gap, &geom, 1);
    }
    let list = arena.with(pf, |f| f.children.clone());
    let mut patch = Patch {
        ctx,
        s,
        geom: &geom,
        cols,
        given: &given,
        col_gap,
        row_gap: i64::from(row_gap.raw()),
        reads_minimums,
        pf,
        laid_out,
        solvers: ItemSolvers::new(cold, s, reads_minimums),
        prev_serial,
        kids,
        cells: &cells,
        dirty: &dirty_buf[..dirty_len],
        list,
        size: old_size,
        baselines,
    };
    if reads_minimums {
        patch.keeps_shares(cold)?;
    }
    let (mut touched, mut at, mut shrinks) = (0, 0, false);
    while at < dirty_len {
        let old = patch.size.height;
        touched += patch.lay_out_row(&mut at, cold, budget)?;
        shrinks |= patch.size.height < old;
    }
    let Patch {
        list,
        size,
        baselines,
        ..
    } = patch;
    if shrinks && !arena.holds_overflow(tree, &list, size.height) {
        return None;
    }
    debug_assert!(size == old_size || proof == HeightProof::Measured);
    budget.charge(touched * 3 + 3);
    let made = (size, list, baselines, border_box(size), None, proof);
    let id = publish_grid(ctx, sp, &info, geom.padding, made);
    if let Some(serial) = prev_serial {
        cold.set_last_serial(serial);
    }
    Some(id)
}

/// The layouts that measured the items of a row.
struct PrebuiltsGuard<'a> {
    arena: &'a FragmentArena,
    slots: SmallBuf<Option<Prebuilt>, 4>,
}

impl Drop for PrebuiltsGuard<'_> {
    fn drop(&mut self) {
        for (id, ..) in self.slots.iter_mut().filter_map(Option::take) {
            self.arena.release(id);
        }
    }
}

struct Patch<'a, 'b> {
    ctx: &'a StepContext<'b>,
    s: &'a BoxStyle,
    geom: &'a BoxGeometry,
    cols: &'a [Track],
    /// Every row, where each has a given height.
    given: &'a [Track],
    col_gap: LayoutUnit,
    row_gap: i64,
    /// Whether the least width of an item can widen a column.
    reads_minimums: bool,
    pf: FragmentId,
    /// The turn of that layout.
    laid_out: Epoch,
    solvers: ItemSolvers,
    prev_serial: Option<u64>,
    kids: &'a [NodeKey],
    cells: &'a [ItemCell],
    dirty: &'a [usize],
    /// The grid as it is with the rows above the next one laid out again.
    list: ChildList,
    size: LayoutSize,
    baselines: Baselines,
}

impl Patch<'_, '_> {
    /// Whether the flexible columns were as wide in the earlier layout as with no item in them, and
    /// would be so without the changed items. `lay_out_item` asks the same of each as it is now.
    fn keeps_shares(&self, cold: &ColdContext<'_>) -> Option<()> {
        // In columns of `1fr`, one that an item holds at its rounded share leaves the others at least
        // theirs, rounded down. Other factors can leave less: the sum can fall below 1, and the
        // products of the general solver are rounded.
        for (at, col) in self.cols.iter().enumerate() {
            if let Breadth::Flex(_) = col.max {
                if col.weight() != ONE_FR {
                    return None;
                }
                let shown = |i: usize| {
                    let alone = self.cells[i].columns.map(usize::from) == [at, at + 1];
                    alone.then(|| self.shows_width(i)).flatten()
                };
                if !(0..self.kids.len()).find_map(shown)? {
                    return None;
                }
            }
        }
        // An item as wide as a column that is rounded up holds it, and the others share what it
        // leaves (CSS Grid 2 §12.7.1). Once it is narrower, they can be a unit narrower too.
        let (tree, calc) = (self.ctx.tree, self.ctx.tree.calc_table());
        for &i in self.dirty {
            let [start, end] = self.cells[i].columns.map(usize::from);
            if !exceeds_share(self.cols, &self.cols[start..end], 0) {
                continue;
            }
            let info = tree.node_info(self.kids[i]);
            if info.style_epoch > self.laid_out {
                return None;
            }
            // Its content does not count over several columns, nor beside a minimum of its own.
            if end - start > 1 || own_minimum(info.style, calc)?.is_some() {
                continue;
            }
            let room = self.cols[start].base - signed_h_margin(info.style, calc)?;
            // Without a serial, the record can be older than the layout.
            if self.prev_serial.is_none() || !cold.was_narrower(self.kids[i], info.epoch, room) {
                return None;
            }
        }
        Some(())
    }

    /// Whether an unchanged item was offered the width that its column has now. `None` if its layout
    /// does not show the width it was offered.
    fn shows_width(&self, i: usize) -> Option<bool> {
        if self.dirty.contains(&i) {
            return None;
        }
        let (tree, calc) = (self.ctx.tree, self.ctx.tree.calc_table());
        let info = tree.node_info(self.kids[i]);
        let is_leaf = info.children.is_empty() && info.has_leaf;
        let parent = (self.geom, self.s);
        let (x, width) = self.area_x(i);
        let widths =
            |space: &ConstraintSpace| (space.fixed[0], space.available[0], space.percent_basis[0]);
        let offered = |width| {
            let area = [(x, width), (0, LayoutUnit::ZERO)];
            let geometry = ItemGeometry::new(parent, (info.style, is_leaf), area, false, calc);
            Some(widths(
                &geometry.ok()?.space.normalize_for(info.deps, info.hints),
            ))
        };
        let now = offered(width)?;
        // One that a narrower column would leave as wide holds its column at that width itself.
        if offered(width + LayoutUnit::from_raw(1))? == now {
            return None;
        }
        let old = self.list.get(i)?.fragment;
        Some(self.ctx.arena.with_space(old, |_, space| widths(space)) == now)
    }

    /// Lays out the row of the changed item `at`, and steps past those in it. Returns how many
    /// items it laid out.
    fn lay_out_row(
        &mut self,
        at: &mut usize,
        cold: &mut ColdContext<'_>,
        budget: &mut Budget,
    ) -> Option<u32> {
        let (arena, calc) = (self.ctx.arena, self.ctx.tree.calc_table());
        let first = self.dirty[*at];
        let row = self.cells[first].row;
        let in_row = |cell: &&ItemCell| cell.row == row;
        let lo = first - self.cells[..first].iter().rev().take_while(in_row).count();
        let hi = first + self.cells[first..].iter().take_while(in_row).count();
        let changed = self.dirty[*at..].iter().take_while(|&&i| i < hi).count();
        let dirty = &self.dirty[*at..*at + changed];
        *at += changed;
        // One on a baseline of the first or the last row gives the grid its own, whichever item of
        // the row has changed.
        if (lo..hi).any(|i| self.aligns_to_baseline(i)) {
            return None;
        }

        let mut prebuilts = PrebuiltsGuard {
            arena,
            slots: SmallBuf::from_elem(None, hi - lo),
        };
        let track = self.geom.simple_row(self.s, usize::from(row), calc)?;
        let follows_items = track.max == Breadth::Auto;
        let (y, old_height) = match self.given.get(usize::from(row)) {
            Some(track) => (
                i64::from(self.geom.start[1].raw()) + track.start,
                track.base,
            ),
            None => self.old_row([lo, hi])?,
        };
        let mut height = track.base;
        if follows_items {
            // Where the changed items are lower than the row was, one of them can have made it that
            // tall, and the others are measured.
            for &i in dirty {
                let slot = &mut prebuilts.slots[i - lo];
                height = height.max(self.natural_height(i, slot, cold, budget)?);
            }
            if height < old_height {
                for i in (lo..hi).filter(|i| !dirty.contains(i)) {
                    let slot = &mut prebuilts.slots[i - lo];
                    height = height.max(self.natural_height(i, slot, cold, budget)?);
                    #[cfg(debug_assertions)]
                    if let Some((id, _, run)) = *slot {
                        let [now, placed] = [id, self.list.get(i)?.fragment]
                            .map(|id| arena.with_space(id, |_, space| *space));
                        assert!(run == 0 || now != placed, "a placed item is laid out again");
                    }
                }
            }
        }

        let grows = i64::from(height.raw()) - i64::from(old_height.raw());
        let total = i64::from(self.size.height.raw()) + grows;
        if total < 0 || total >= i64::from(LayoutUnit::MAX.raw()) {
            return None;
        }
        self.size.height = unit(total);
        let mut touched = 0;
        for i in (lo..hi).filter(|i| grows != 0 || dirty.contains(i)) {
            let slot = &mut prebuilts.slots[i - lo];
            self.lay_out_item(i, (y, height), follows_items, slot, cold, budget)?;
            touched += 1;
        }
        if grows != 0 {
            let shift = unit(grows);
            self.list.shift_y_from(arena, hi, shift);
            if hi < self.kids.len() {
                self.baselines.last = self.baselines.last.map(|line| line + shift);
            }
        }
        Some(touched)
    }

    /// Where a row began and how tall it was. Only the gap separates the rows.
    fn old_row(&self, [lo, hi]: [usize; 2]) -> Option<(i64, LayoutUnit)> {
        let row = self.cells[lo].row;
        let y = match row {
            0 => i64::from(self.geom.start[1].raw()),
            _ => (lo..hi).find_map(|i| self.row_start(i))?,
        };
        let below = |i: &usize| self.cells[*i].row == row + 1;
        let end = if hi < self.kids.len() {
            let mut below = (hi..self.kids.len()).take_while(below);
            below.find_map(|i| self.row_start(i))? - self.row_gap
        } else if usize::from(row) + 1 >= self.s.grid.rows.len() {
            let after = self.geom.edges[1] - self.geom.start[1];
            i64::from(self.size.height.raw()) - i64::from(after.raw())
        } else {
            return None;
        };
        debug_assert!(end >= y);
        Some((y, unit(end - y)))
    }

    fn aligns_to_baseline(&self, i: usize) -> bool {
        let align = item_alignment(self.s, self.ctx.tree.style(self.kids[i]), 1).0;
        matches!(align, AlignSelf::Baseline | AlignSelf::LastBaseline)
    }

    /// Where the row of an item begins, if the item stands at the same distance from there in a row
    /// of any height, and in the style that it was placed in.
    fn row_start(&self, i: usize) -> Option<i64> {
        let (tree, calc) = (self.ctx.tree, self.ctx.tree.calc_table());
        let info = tree.node_info(self.kids[i]);
        if info.style_epoch > self.laid_out || self.aligns_to_baseline(i) {
            return None;
        }
        let placed = self.list.get(i)?;
        let size = self.ctx.arena.with(placed.fragment, |f| f.size);
        let is_leaf = info.children.is_empty() && info.has_leaf;
        let parent = (self.geom, self.s);
        let place = |height| {
            let area = [self.area_x(i), (0, height)];
            let geometry = ItemGeometry::new(parent, (info.style, is_leaf), area, false, calc);
            let place = positioned_item_offset(&geometry.ok()?, info.style, size, calc)?;
            Some(place.0.y)
        };
        let y = place(LayoutUnit::ZERO)?;
        (place(size.height + LayoutUnit::from_raw(1 << 16)) == Some(y))
            .then(|| i64::from(placed.offset.y.raw()) - i64::from(y.raw()))
    }

    fn area_x(&self, i: usize) -> (i64, LayoutUnit) {
        let [start, end] = self.cells[i].columns.map(usize::from);
        col_span_area_x(self.cols, self.geom.start[0], start, end)
    }

    /// The height with margins that an item gives an automatic row. `slot` receives its layout.
    fn natural_height(
        &self,
        i: usize,
        slot: &mut Option<Prebuilt>,
        cold: &mut ColdContext<'_>,
        budget: &mut Budget,
    ) -> Option<LayoutUnit> {
        let (tree, arena, calc) = (self.ctx.tree, self.ctx.arena, self.ctx.tree.calc_table());
        let ch = self.kids[i];
        let info = tree.node_info(ch);
        let cs = info.style;
        let ((has_kids, is_leaf), _) =
            self.solvers
                .eligible((tree, arena), self.s, calc, ch, &info)?;
        let area = [self.area_x(i), (0, LayoutUnit::ZERO)];
        let parent = (self.geom, self.s);
        let mut geometry = ItemGeometry::new(parent, (cs, is_leaf), area, true, calc).ok()?;
        let [before, after] = geometry.margin[1].map(Option::unwrap_or_default);
        let height = if has_kids {
            if geometry.fit_inline {
                fit_width(self.ctx, (ch, cs), &mut geometry, cold, budget)?;
            }
            // The placed layout answers first. The cache can have lost it, as after a turn that was
            // rolled back, and an item laid out again for the same question would give the boxes in
            // it the records of a layout that is not placed.
            let placed = Some((self.pf, i));
            let (space, child) = (geometry.space, (ch, &info));
            let (id, run, _) = cold.layout_child(self.ctx, child, &space, placed, None, budget)?;
            // This releases one that it refuses.
            let height = arena.read_child(id, cs)?.size.height;
            *slot = Some((id, space.fixed[0], run));
            height
        } else {
            solve_childless_item(tree, (ch, &info), &mut geometry, cold.leaf_memos)?.1
        };
        Some(height + before + after)
    }

    /// Lays out an item in its row and puts it in its place.
    fn lay_out_item(
        &mut self,
        i: usize,
        row: (i64, LayoutUnit),
        follows_items: bool,
        prebuilt: &mut Option<Prebuilt>,
        cold: &mut ColdContext<'_>,
        budget: &mut Budget,
    ) -> Option<()> {
        let (tree, arena, calc) = (self.ctx.tree, self.ctx.arena, self.ctx.tree.calc_table());
        let ch = self.kids[i];
        let info = tree.node_info(ch);
        let cs = info.style;
        let ((has_kids, is_leaf), _) =
            self.solvers
                .eligible((tree, arena), self.s, calc, ch, &info)?;
        let [start, end] = self.cells[i].columns.map(usize::from);
        let mut most = None;
        if self.reads_minimums {
            let (cols, gap, env) = (self.cols, self.col_gap, self.geom.env);
            most = check_auto_min_col(self.ctx, ch, start, end, cols, gap, env, cold, budget)?;
        }
        let area = [self.area_x(i), row];
        let parent = (self.geom, self.s);
        let mut geometry = ItemGeometry::new(parent, (cs, is_leaf), area, false, calc).ok()?;
        let slot = Some((self.pf, i));
        let fitted = geometry.fit_inline;
        let mut fit = None;
        let (id, run, in_slot, child) = if has_kids {
            if fitted {
                fit = Some(fit_width(self.ctx, (ch, cs), &mut geometry, cold, budget)?);
            }
            let space = geometry.space;
            let fits = prebuilt.take_if(|&mut (id, fixed_x, _)| {
                let found = arena.with(id, |f| (f.size.height, f.proof));
                can_reuse_prebuilt((tree, arena), ch, &info, fixed_x, &space, found)
            });
            let (id, run, in_slot) = if let Some((id, _, run)) = fits {
                #[cfg(debug_assertions)]
                cold.assert_stands(tree, ch, &space, id);
                (id, run, false)
            } else {
                if let Some((measured, _, run)) = prebuilt.filter(|_| cold.recording_obs()) {
                    cold.keep_layout(ch, cs.display.child_solver(), measured);
                    cold.note_measured(tree, measured, run);
                }
                let old = Some(self.list.get(i)?.fragment);
                cold.layout_child(self.ctx, (ch, &info), &space, slot, old, budget)?
            };
            (id, run, in_slot, arena.read_child(id, cs)?)
        } else {
            let solved = solve_childless_item(tree, (ch, &info), &mut geometry, cold.leaf_memos)?;
            insert_or_reuse_childless(self.ctx, cold, slot, (ch, &info), &geometry.space, solved)
        };
        let placed = positioned_item_offset(&geometry, cs, child.size, calc)
            .filter(|_| child.proof != HeightProof::Unproved)
            .filter(|&(offset, _)| rect_fits_in_box(child.overflow, offset, self.size));
        let Some((offset, flow)) = placed else {
            arena.release(id);
            return None;
        };
        // Removing a projection can change the exported line without resizing the item.
        let (height, lines) = (child.size.height, child.baselines);
        let ends = [0, self.kids.len() - 1];
        super::record_baselines(&mut self.baselines, i, ends, flow[1], height, lines);
        if let Some(serial) = self.prev_serial.filter(|_| !in_slot) {
            let read = most.filter(|_| end - start == 1 && (has_kids || is_leaf && !fitted));
            record_grid_child_obs(
                self.ctx,
                cold,
                (self.ctx.node, serial),
                ch,
                self.cols,
                (start, end, follows_items),
                (id, run),
                (fitted, fit, false),
                read.and_then(|most| match fit {
                    Some(fit) => fit_read(fit, Some(most), cs, calc),
                    None => limits_read(most, cs, calc),
                }),
            );
        }
        let fragment = id;
        self.list
            .replace(arena, i, PlacedChild { offset, fragment });
        arena.release(id);
        Some(())
    }
}
