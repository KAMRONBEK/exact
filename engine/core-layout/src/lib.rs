//! Persistent LLP 1186 layout driver for `exact-core`.
//!
//! Each `CoreSession` owns one `CoreLayoutDriver` backed by a persistent
//! `exact_layout::LayoutJob`. Style, text and structural edits apply locally
//! inside the driver's transaction; `flush` revalidates only up to the lowest
//! unchanged relayout boundary and emits `LayoutDelta`s only for changed boxes.
#![cfg_attr(exact_core_no_std, no_std)]
#![forbid(unsafe_code)]
extern crate alloc;
use alloc::{boxed::Box, string::String, vec, vec::Vec};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};
use core::cell::{Cell, RefCell};
use exact_core::layout_seam::driver::{PlacedRuns, ViewRegions, ViewReport};
use exact_core::{
    layout_seam::{
        font_size, Constraints, DriverStats, LayoutDelta, LayoutDriver, LayoutFlush,
        LayoutInterior, LayoutKind, LayoutRefusalKey, OwnedTextRun, Rect, ScrollBounds, TextSource,
        BASELINE_NOT_KNOWN, BUTTON_SUBTITLES, FIELD_MARGINS, SIZING_TITLES,
    },
    style_ir::ComputedStyle,
    CoreFault, SlotId,
};
use exact_layout::no_std_collections::HashMap;
use exact_layout::*;

#[macro_use]
mod selected;

mod aside;
mod captions;
mod convert;
mod drivers;
mod inline;
mod job;
mod leaf;
pub mod math;
mod members;
mod modal;
system_spacing! { mod spacing; }
#[cfg(exact_native_slots)]
mod slots;
mod state;
mod styled;
mod table;
pub mod templates;
mod text_edit;
mod text_root;
mod undo;
mod unmount;
#[cfg(exact_view_that_fits)]
mod versions;
pub use drivers::*;
pub use inline::{
    attach_shaper, attach_shaper_with_label_breaks, driver_all_with_inline,
    driver_block_with_inline, with_run_fragments, Divide, LabelBreaks, DIVIDES_WORDS,
};
use job::DriverJob;
#[cfg(test)]
use leaf::CoreLeaf;
use leaf::{auto_ratio, field_padding};
pub use leaf::{with_text_fit, with_typography};
pub use math::{with_lines, with_math, MathResolver};
use members::{set_member, slot_key};
use modal::refused;
#[cfg(exact_native_slots)]
use modal::viewport_style;
use state::{FlushMarks, PublishedDelta, RootMeta};
#[cfg(test)]
use styled::style_candidate;
use styled::KEPT_STYLES;
pub use terminal::driver_terminal;
use text_edit::{DriverText, TextEdit};
pub use text_root::driver_text_root;
use undo::{DriverUndo, UndoLog};

#[derive(Clone)]
struct NodeMeta {
    key: Option<NodeKey>,
    parent: Option<SlotId>,
    kind: LayoutKind,
    /// Shared with every box styled alike (`CoreLayoutDriver::styled`).
    style: Rc<ComputedStyle>,
    text: DriverText,
    /// Held only by a root or a box told its space: most boxes are neither.
    root: Option<Box<RootMeta>>,
    is_caption: bool,
    markdown: bool,
    /// Children without solver boxes, in display order. Shared with the undo record.
    captions: Option<Rc<Vec<SlotId>>>,
    placed_parent: Option<NodeKey>,
    placed_offset: LayoutPoint,
    size: LayoutSize,
    baseline: LayoutUnit,
    interior: Option<Rc<LayoutInterior>>,
    participates: bool,
    /// Baseline published by the last flush, independent of later speculative measurements.
    first_baseline: i32,
    leaf_stale: bool,
    /// The first baseline that a native view reported, from its top.
    native_baseline: Option<LayoutUnit>,
    last_delta: Option<PublishedDelta>,
}
const _: () = assert!(core::mem::size_of::<NodeMeta>() <= 176);

/// A slot's box, optional root viewport and shared style.
type NewBox = (NodeKey, Option<NodeKey>, Rc<ComputedStyle>);

#[derive(Clone, Debug)]
struct Reservation {
    text: Rc<str>,
    #[cfg(all(
        exact_native,
        any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
    ))]
    hint_size: Option<u8>,
}

pub struct CoreLayoutDriver {
    job: DriverJob,
    key_to_slot: Pages<SlotId>,
    /// A record is held apart from the table, whose spare room is then a pointer wide.
    nodes: Pages<Box<NodeMeta>>,
    roots: Vec<SlotId>,
    /// The boxes of the top layer, which are roots with a parent. One that has left it stays here
    /// until the next commit.
    top_layer: Vec<SlotId>,
    /// The boxes whose containing block is not their parent: the frame of each is
    /// re-read when a box moves, because a box between the two may have.
    abs_nodes: BTreeSet<SlotId>,
    measurer: Rc<RefCell<TextSource>>,
    asked: Rc<leaf::Asked>,
    txn_active: bool,
    rollback_count: Option<usize>,
    /// Recheck these boxes even without a solver receipt. A new leaf can move
    /// its first line and a change of controller can move the local origin.
    releafed: Vec<SlotId>,
    /// Whether a box has begun or ceased to be fixed or to contain fixed boxes, a fixed box has
    /// gained or lost an inset, a box has shifted into a safe area or back, or a controller has
    /// come or gone. Boxes can stay where they are in the layout and still be published elsewhere
    /// (`moved_right`, `dom_offset`).
    refixed: bool,
    /// The list of roots a flush lays out, empty between flushes.
    root_specs: Vec<(NodeKey, ConstraintSpace, Solver)>,
    undo: UndoLog,
    text_edit: Option<TextEdit>,
    meta_saved: NodeMarks,
    text_saved: NodeMarks,
    dirty_seen: NodeMarks,
    /// The last eight entries survive commit. Hits in that group keep their order.
    styled: Vec<(LayoutKind, Rc<ComputedStyle>, Rc<BoxStyle>)>,
    /// Those styles as the turn found them, once it first changed them: a style the
    /// turn converted may name a calculation its rollback takes back.
    styled_before: Option<Vec<(LayoutKind, Rc<ComputedStyle>, Rc<BoxStyle>)>>,
    /// Cached `viewport_style(Constraints::default())` shared by orphaned roots.
    default_viewport: Option<Rc<BoxStyle>>,
    /// Host-reported natural sizes of replaced image boxes, in points.
    intrinsic: BTreeMap<SlotId, (f32, f32)>,
    /// Measurement candidates for live times and fallback titles for native pop-ups.
    reservations: BTreeMap<SlotId, Reservation>,
    /// For the symbol of each button that names other titles, the width its host last reported
    /// for the whole face, and how much of a face is not its title.
    face_rooms: [BTreeMap<SlotId, (f32, i32)>; SIZING_TITLES as usize],
    /// Whether a caption has had a reservation. Until then no button looks for one.
    names_titles: bool,
    /// Optional multi-run styled spans attached to Tier-1 text leaves (LLP 1186.005 D1).
    text_runs: BTreeMap<SlotId, Rc<[OwnedTextRun]>>,
    /// The document root viewport, mirrored into out-of-flow modal dialog blocks.
    viewport_space: Constraints,
    viewport_space_before: Option<Constraints>,
    safe_area: [i32; 4],
    safe_area_before: Option<[i32; 4]>,
    env: Option<Box<exact_core::layout_seam::LayoutEnv>>,
    env_before: Option<Option<Box<exact_core::layout_seam::LayoutEnv>>>,
    covered: BTreeSet<SlotId>,
    #[cfg(all(target_vendor = "apple", not(exact_no_system_spacing)))]
    spacing: Option<Box<spacing::Spacing>>,
    asides: Vec<aside::Aside>,
    math: Option<Box<math::BoxMath>>,
    math_slot: Option<(SlotId, bool)>,
    /// Whether a length of the style solved last has read an inset.
    reads_insets: bool,
    // `()`, and so unread, unless the core selects layout diagnostics.
    #[allow(dead_code)]
    inset_changes: exact_core::layout_seam::driver::InsetChanges,
    /// The box whose style this turn refused, before any solver ran.
    refused_style: Option<(SlotId, CoreFault)>,
    observations: Option<Rc<observations::Observations>>,
    observations_before: Option<Rc<observations::Observations>>,
    /// HTML table grids, allocated lazily only when a session mounts table parts.
    tables: Option<Box<table::Tables>>,
    tables_before: Option<Option<Box<table::Tables>>>,
    terminal_tables: bool,
    /// Opt-in native button caption sizing policy (`LLP 1258.003` D1).
    native_button_sizing: bool,
    /// Button owners whose caption subtree or style changed and need one coalesced leaf rebuild
    /// inside `flush_at` after `TextSource` is installed.
    dirty_buttons: BTreeSet<SlotId>,
    /// The distances on both sides of a button's title, in 1/64 px.
    title_insets: i32,
    /// An unmount some of whose box's children are still to be made roots.
    unmounting: Option<unmount::Unmounting>,
    tracks: Option<templates::Tracks>,
    typography: Option<leaf::Typography>,
    late_shaper: Option<inline::LateShaperSlot>,
    inline: Option<Box<inline::InlineState>>,
}

/// Asserts that the driver has no unmount unfinished (LLP 1186 §3.1).
macro_rules! unmounted {
    ($driver:expr, $call:literal) => {
        debug_assert!(
            $driver.unmounting.is_none(),
            concat!("`", $call, "` before the unmount is finished")
        );
        text_edit_call!($driver, $call)
    };
}

macro_rules! text_edit_call {
    ($driver:expr, $call:literal) => {
        #[cfg(debug_assertions)]
        if let Some(edit) = &$driver.text_edit {
            assert!(
                edit.call == $call,
                "`{}` before the {} is finished",
                $call,
                edit.call
            );
        }
    };
}

impl CoreLayoutDriver {
    /// Return the job and its driver records to a queue the closing host can poll.
    pub fn retire(mut self) -> LayoutReleases {
        self.detach().unwrap()
    }

    fn detach(&mut self) -> Option<LayoutReleases> {
        let job = self.job.0.take()?;
        let arena = job.arena();
        core::mem::take(&mut self.nodes).retire(arena);
        core::mem::take(&mut self.key_to_slot).retire(arena);
        core::mem::take(&mut self.undo).retire(arena);
        arena.retire_values(core::mem::take(&mut self.abs_nodes));
        if let Some(math) = self.math.take() {
            arena.retire_values(math.nodes);
        }
        if let Some(inline) = self.inline.take() {
            arena.retire_values(inline.lines);
            arena.retire_values(inline.run_children);
        }
        system_spacing! {
            if let Some(spacing) = self.spacing.take() {
                arena.retire_values(spacing.taken);
            }
        }
        self.meta_saved.reclaim(arena);
        self.text_saved.reclaim(arena);
        self.dirty_seen.reclaim(arena);
        if let Some(edit) = self.text_edit.take() {
            edit.retire(arena);
        }
        Some(job.retire())
    }

    /// Complete one part of a turn's commit without issuing another turn. The records
    /// that undo the turn are discarded once the job has kept it, 32 a charge.
    pub fn commit_step(&mut self, budget: &mut Budget) -> bool {
        unmounted!(self, "commit");
        debug_assert!(self.txn_active, "`commit` with no turn open");
        if !self.job.commit_txn(budget) {
            return false;
        }
        while !self.undo.is_empty() {
            if !budget.charge(1) {
                return false;
            }
            for _ in 0..32 {
                let Some(item) = self.undo.pop() else { break };
                #[cfg(exact_native_measure)]
                if let DriverUndo::Remove { slot, old, .. } = &item {
                    self.retire_native_offer(*slot, old.kind);
                }
                drop(item);
            }
        }
        self.styled
            .drain(..self.styled.len().saturating_sub(KEPT_STYLES));
        // The turn's end can release a calculation that only such a style names.
        let calc = self.job.tree().calc_table();
        self.styled
            .retain(|(_, _, solved)| !calc.can_release(solved));
        if self.styled.capacity() > KEPT_STYLES * 2 {
            self.styled.shrink_to(KEPT_STYLES);
        }
        if self.roots.capacity() > 64 && self.roots.len() * 4 <= self.roots.capacity() {
            self.roots.shrink_to(self.roots.len().max(16));
            self.root_specs = Vec::new();
        }
        let nodes = &self.nodes;
        let stays = |slot| {
            nodes
                .find(&slot_key(slot))
                .is_some_and(|m| m.in_top_layer())
        };
        self.top_layer.retain(|&slot| stays(slot));
        self.observations_before = None;
        self.styled_before = None;
        self.viewport_space_before = None;
        self.safe_area_before = None;
        self.env_before = None;
        self.tables_before = None;
        self.commit_math();
        self.finish_turn();
        true
    }

    pub fn rollback_step(&mut self, budget: &mut Budget) -> Option<u64> {
        unmounted!(self, "rollback");
        debug_assert!(self.txn_active, "`rollback` with no turn open");
        if self.rollback_count.is_none() {
            self.rollback_count = Some(self.job.rollback_txn(budget)? + self.undo.len());
        }
        while !self.undo.is_empty() {
            if !budget.charge(1) {
                return None;
            }
            for _ in 0..32 {
                let Some(item) = self.undo.pop() else { break };
                self.undo_one(item);
            }
        }
        self.observations = self.observations_before.take();
        // A leaf the turn replaced is put back: nothing is to be published again.
        self.releafed.clear();
        if self.releafed.capacity() > 256 {
            self.releafed.shrink_to(64);
        }
        macro_rules! restore {
            ($($field:ident <- $before:ident),* $(,)?) => {
                $(if let Some(prev) = self.$before.take() { self.$field = prev; })*
            };
        }
        restore!(
            styled <- styled_before,
            viewport_space <- viewport_space_before,
            safe_area <- safe_area_before,
            env <- env_before,
            tables <- tables_before,
        );
        self.rollback_math();
        self.finish_turn();
        self.rollback_count.take().map(|n| n as u64)
    }

    #[cfg(exact_native_measure)]
    fn retire_native_offer(&self, id: SlotId, kind: LayoutKind) {
        if kind == LayoutKind::NativeView {
            if let Some(measure) = &self.measurer.borrow().native_measure {
                if let Some(host) = measure.destination.borrow().as_deref() {
                    host.retire(id);
                }
            }
        }
    }

    fn undo_one(&mut self, item: DriverUndo) {
        fn restore<T>(map: &mut BTreeMap<SlotId, T>, slot: SlotId, old: Option<T>) {
            if let Some(value) = old {
                map.insert(slot, value);
            } else {
                map.remove(&slot);
            }
        }

        match item {
            DriverUndo::Insert {
                slot,
                key,
                was_root,
                was_abs,
            } => {
                if let Some(_old) = self.nodes.remove(&slot_key(slot)) {
                    #[cfg(exact_native_measure)]
                    self.retire_native_offer(slot, _old.kind);
                }
                if let Some(k) = key {
                    self.key_to_slot.remove(&k);
                }
                if was_root {
                    self.roots.retain(|&r| r != slot);
                }
                if was_abs {
                    self.abs_nodes.remove(&slot);
                }
            }
            DriverUndo::Text { slot, text, stale } => {
                let meta = self.nodes.find_mut(&slot_key(slot)).unwrap();
                meta.text = text;
                meta.leaf_stale = stale;
            }
            DriverUndo::Meta { slot, old } => {
                self.nodes.insert(slot_key(slot), old);
            }
            DriverUndo::Remove {
                slot,
                old,
                root_at,
                was_abs,
            } => {
                if let Some(k) = old.key {
                    self.key_to_slot.insert(k, slot);
                }
                self.nodes.insert(slot_key(slot), old);
                if let Some(at) = root_at.filter(|_| !self.roots.contains(&slot)) {
                    self.roots.insert(at.min(self.roots.len()), slot);
                }
                if was_abs {
                    self.abs_nodes.insert(slot);
                }
            }
            DriverUndo::RootAdded(slot) => self.roots.retain(|&r| r != slot),
            DriverUndo::RootRemoved { slot, at } if !self.roots.contains(&slot) => {
                self.roots.insert(at.min(self.roots.len()), slot);
            }
            DriverUndo::RootRemoved { .. } => {}
            DriverUndo::Absolute(slot, was) => {
                set_member(&mut self.abs_nodes, slot, was);
            }
            DriverUndo::MathReader(slot, present) => {
                set_member(&mut self.math.as_mut().unwrap().nodes, slot, present);
            }
            DriverUndo::InlineLines(slot, old) => {
                restore(&mut self.inline.as_mut().unwrap().lines, slot, old);
            }
            DriverUndo::Letters(old) => self.inline.as_mut().unwrap().letters = old,
            DriverUndo::RunChildren(slot, old) => {
                restore(&mut self.inline.as_mut().unwrap().run_children, slot, old);
            }
            DriverUndo::Intrinsic(slot, old) => restore(&mut self.intrinsic, slot, old),
            DriverUndo::Reservation(slot, old) => restore(&mut self.reservations, slot, old),
            DriverUndo::FaceRoom(slot, old) => {
                let rooms = self.face_rooms.first_mut();
                rooms.into_iter().for_each(|map| restore(map, slot, old));
            }
            DriverUndo::TextRuns(slot, old) => restore(&mut self.text_runs, slot, old),
            DriverUndo::Covered(slot, was) => {
                set_member(&mut self.covered, slot, was);
            }
            #[cfg(all(target_vendor = "apple", not(exact_no_system_spacing)))]
            DriverUndo::Spaced(slot, old) => {
                restore(&mut self.spacing.as_mut().unwrap().taken, slot, old);
            }
            DriverUndo::Asides(old) => self.asides = old,
            DriverUndo::DirtyButton(slot, was) => {
                set_member(&mut self.dirty_buttons, slot, was);
            }
            #[cfg(any(target_os = "ios", test))]
            DriverUndo::TitleInsets(old) => self.title_insets = old,
            DriverUndo::Keyed(key) => {
                self.key_to_slot.remove(&key);
            }
        }
    }

    /// Each checkpoint can reclaim one batch. Any remainder stays with the session.
    fn poll_releases(&mut self) {
        self.job.releases().step(&mut Budget::new(1));
        self.job.drain_releases(32);
    }

    fn new(registry: SolverRegistry) -> Self {
        Self {
            job: DriverJob(Some(LayoutReleases::default().into_job(
                1,
                1,
                SimpleTree::default(),
                registry,
            ))),
            key_to_slot: Pages::default(),
            nodes: Pages::default(),
            roots: Vec::new(),
            top_layer: Vec::new(),
            abs_nodes: BTreeSet::new(),
            measurer: Rc::new(RefCell::new(TextSource::default())),
            asked: Rc::default(),
            txn_active: false,
            rollback_count: None,
            releafed: Vec::new(),
            refixed: false,
            root_specs: Vec::new(),
            undo: UndoLog::default(),
            text_edit: None,
            meta_saved: NodeMarks::default(),
            text_saved: NodeMarks::default(),
            dirty_seen: NodeMarks::default(),
            styled: Vec::new(),
            styled_before: None,
            default_viewport: None,
            intrinsic: BTreeMap::new(),
            reservations: BTreeMap::new(),
            face_rooms: Default::default(),
            names_titles: false,
            text_runs: BTreeMap::new(),
            viewport_space: Constraints::default(),
            viewport_space_before: None,
            safe_area: [0; 4],
            safe_area_before: None,
            env: None,
            env_before: None,
            covered: BTreeSet::new(),
            #[cfg(all(target_vendor = "apple", not(exact_no_system_spacing)))]
            spacing: None,
            asides: Vec::new(),
            math: None,
            math_slot: None,
            reads_insets: false,
            inset_changes: Default::default(),
            refused_style: None,
            observations: None,
            observations_before: None,
            tables: None,
            tables_before: None,
            terminal_tables: false,
            native_button_sizing: false,
            dirty_buttons: BTreeSet::new(),
            title_insets: flush::title_insets(0.),
            unmounting: None,
            tracks: None,
            typography: None,
            late_shaper: None,
            inline: None,
        }
    }

    /// A box of the solvers for a slot: under `parent`, or a root in a viewport of its
    /// own, with its measured leaf and its button rule.
    fn new_box(
        &mut self,
        id: SlotId,
        kind: LayoutKind,
        style: &ComputedStyle,
        text: &DriverText,
        markdown: bool,
        parent: Option<NodeKey>,
        space: Constraints,
    ) -> Result<NewBox, CoreFault> {
        let modal = kind.is_top_layer() && parent.is_some();
        let (shared, box_style) = self.styled(id, kind, style, space)?;
        let viewport = (parent.is_none() || modal).then(|| {
            let vp = self.viewport_box_style(space);
            self.job.txn_insert_shared(None, vp)
        });
        let host = if modal { viewport } else { parent.or(viewport) };
        let key = self.job.txn_insert_shared(host, box_style.clone());
        if self.uses_measured_leaf(kind, style) {
            let leaf = self.leaf_of(id, kind, style, text, markdown);
            self.job.txn_set_leaf(key, leaf);
        } else if kind == LayoutKind::Canvas {
            self.set_canvas_leaf(key);
        } else {
            self.sync_inline_text(key, kind, style, text);
        }
        Ok((key, viewport, shared))
    }

    /// The solvers' key of a slot's box; a caption has none.
    fn key_of(&self, slot: SlotId) -> Option<NodeKey> {
        self.nodes.find(&slot_key(slot)).and_then(|meta| meta.key)
    }

    fn set_abs(&mut self, slot: SlotId, is_abs: bool) {
        if set_member(&mut self.abs_nodes, slot, is_abs) && self.txn_active {
            self.undo.push(DriverUndo::Absolute(slot, !is_abs));
        }
    }

    fn finish_turn(&mut self) {
        self.txn_active = false;
        self.meta_saved.reclaim(self.job.arena());
        self.text_saved.reclaim(self.job.arena());
        self.undo.settle();
        self.poll_releases();
    }
}

impl LayoutDriver for CoreLayoutDriver {
    exact_core::layout_diagnostics! {
        fn inset_changes(&self) -> &[exact_core::layout_seam::driver::InsetChange] {
            &self.inset_changes.changes
        }
    }
    fn refused(&self) -> Option<exact_core::layout_seam::driver::RefusedBox> {
        if let Some((id, fault)) = self.refused_style {
            return Some((id, fault, ""));
        }
        let (node, refusal) = self.job.refused()?;
        let id = *self.key_to_slot.find(&node)?;
        Some((id, refused(refusal), refusal.words()))
    }
    fn retire(self: Box<Self>) -> exact_core::layout_seam::LayoutRetirement {
        let owner = (*self).retire();
        Box::new(move || owner.step(&mut Budget::new(1)))
    }

    fn set_text_source(&mut self, source: &TextSource) {
        unmounted!(self, "set_text_source");
        debug_assert!(!self.txn_active, "install the text source before the turn");
        *self.measurer.borrow_mut() = source.clone();
    }

    fn begin(&mut self) {
        unmounted!(self, "begin");
        // The job's own turn can have ended while the driver still holds its records.
        debug_assert!(!self.txn_active, "`begin` before the turn is finished");
        exact_core::layout_diagnostics! { self.inset_changes.changes.clear(); }
        self.refused_style = None;
        self.observations_before = self.observations.clone();
        self.job.begin_txn();
        self.txn_active = true;
        self.releafed.clear();
        self.refixed = false;
        debug_assert!(self.undo.is_empty());
        debug_assert!(self.meta_saved.is_empty());
        debug_assert!(self.text_saved.is_empty());
    }

    fn settle(&mut self) {
        self.job.settle();
    }

    fn commit(&mut self) -> bool {
        self.commit_step(&mut Budget::new(1))
    }

    fn rollback(&mut self) -> Option<u64> {
        self.rollback_step(&mut Budget::new(1))
    }

    fn mount(
        &mut self,
        id: SlotId,
        parent: Option<SlotId>,
        kind: LayoutKind,
        style: &ComputedStyle,
        text: &str,
        root_space: Option<Constraints>,
    ) -> Result<bool, CoreFault> {
        unmounted!(self, "mount");
        if !cfg!(exact_grid_solver) && kind.is_table_part() {
            return Err(CoreFault::InvalidPlan);
        }
        #[cfg(debug_assertions)]
        if let Some(edit) = &self.text_edit {
            let held = edit.mount.as_ref().unwrap();
            assert!(
                (held.parent, held.kind, &held.style, held.space)
                    == (parent, kind, style, root_space),
                "pending mount arguments changed"
            );
        }
        let parent_meta = parent.and_then(|p| self.nodes.find(&slot_key(p)));
        let slotted = cfg!(exact_native_slots)
            && !kind.is_top_layer()
            && parent_meta.is_some_and(|p| p.kind == LayoutKind::NativeView);
        let is_caption = kind == LayoutKind::Metadata
            || parent_meta.is_some_and(|p| {
                captions::captions_children(p.kind)
                    || (matches!(p.kind, LayoutKind::Text | LayoutKind::AbsentText)
                        && matches!(
                            kind,
                            LayoutKind::Text | LayoutKind::AbsentText | LayoutKind::Image
                        ))
                    || p.is_caption
            });
        let in_canvas = parent_meta.is_some_and(|p| p.kind == LayoutKind::Canvas);
        let grid = !is_caption && self.keeps_line_lengths(kind, style);
        let core::task::Poll::Ready(text) =
            TextEdit::poll(&mut self.text_edit, "mount", id, text, None, grid)?
        else {
            #[cfg(debug_assertions)]
            self.text_edit
                .as_mut()
                .unwrap()
                .mount
                .get_or_insert_with(|| {
                    Box::new(text_edit::MountIdentity {
                        parent,
                        kind,
                        style: style.clone(),
                        space: root_space,
                    })
                });
            return Ok(false);
        };
        let text = text.expect("a mount has no previous text");
        let (key, viewport, shared, meta_space) = if is_caption {
            (None, None, Rc::new(style.clone()), root_space)
        } else {
            let parent_key = parent
                .map(|_| parent_meta.and_then(|p| p.key).ok_or(CoreFault::StaleSlot))
                .transpose()?;
            let meta_space = match parent {
                Some(p) if kind.is_top_layer() => {
                    Some(self.document(p).ok_or(CoreFault::StaleSlot)?.1)
                }
                _ => root_space,
            };
            let space = meta_space.unwrap_or_default();
            if parent.is_none() {
                self.set_viewport_space(space);
            }
            let (key, viewport, shared) = self.new_box(
                id,
                kind,
                style,
                &text,
                false,
                parent_key.filter(|_| !slotted),
                space,
            )?;
            if viewport.is_some() {
                self.roots.push(id);
                if !slotted {
                    self.top_layer.extend(parent.map(|_| id));
                }
            }
            self.key_to_slot.insert(key, id);
            (Some(key), viewport, shared, meta_space)
        };
        let was_root = viewport.is_some();
        self.nodes.insert(
            slot_key(id),
            Box::new(NodeMeta {
                key,
                parent,
                kind,
                style: shared,
                text,
                root: NodeMeta::root(meta_space, viewport, slotted),
                is_caption,
                markdown: false,
                captions: None,
                placed_parent: None,
                placed_offset: LayoutPoint::default(),
                size: LayoutSize::default(),
                baseline: LayoutUnit::ZERO,
                interior: None,
                participates: false,
                first_baseline: 0,
                leaf_stale: false,
                native_baseline: None,
                last_delta: None,
            }),
        );
        if self.txn_active {
            self.meta_saved.insert(slot_key(id));
            self.undo.push(DriverUndo::Insert {
                slot: id,
                key,
                was_root,
                was_abs: false,
            });
        }
        if is_caption {
            if let Some(p) = parent {
                self.captions_mut(p)?.push(id);
                self.mark_button_dirty(p);
            }
        } else {
            if kind == LayoutKind::Button {
                self.mark_button_dirty(id);
            }
            self.table_on_mount(id, parent, kind);
            if let Some(canvas) = parent.filter(|_| in_canvas) {
                self.refit_canvas(canvas)?;
            }
            system_spacing! { self.mark_spacing(id); }
        }
        Ok(true)
    }

    fn unmount(&mut self, id: SlotId) -> Result<bool, CoreFault> {
        text_edit_call!(self, "unmount");
        system_spacing! { self.unmount_spacing(id); }
        self.unmount_step(id)
    }

    fn place_before(
        &mut self,
        id: SlotId,
        parent: SlotId,
        before: Option<SlotId>,
    ) -> Result<(), CoreFault> {
        unmounted!(self, "place_before");
        let Some(key) = self.key_of(id) else {
            // A caption keeps its place in its button's list, which orders it when it
            // leaves the button.
            if self
                .nodes
                .find(&slot_key(id))
                .is_some_and(|m| m.parent == Some(parent))
            {
                let list = self.captions_mut(parent)?;
                list.retain(|&child| child != id);
                let at = before.and_then(|b| list.iter().position(|&child| child == b));
                list.insert(at.unwrap_or(list.len()), id);
                self.mark_button_dirty(parent);
            }
            return Ok(());
        };
        if let Some(_root) = self
            .nodes
            .find(&slot_key(id))
            .and_then(|m| m.root.as_deref())
            .filter(|r| r.viewport.is_some())
        {
            #[cfg(exact_native_slots)]
            if _root.slot_top.is_some() {
                let at = self
                    .roots
                    .iter()
                    .position(|&r| r == id)
                    .ok_or(CoreFault::StaleSlot)?;
                self.roots.remove(at);
                let to = before
                    .and_then(|b| self.roots.iter().position(|&r| r == b))
                    .unwrap_or(self.roots.len());
                self.roots.insert(to, id);
                if self.txn_active && at != to {
                    self.undo.push(DriverUndo::RootRemoved { slot: id, at });
                    self.undo.push(DriverUndo::RootAdded(id));
                }
            }
            return Ok(());
        }
        if cfg!(exact_grid_solver) && self.table_place_before(id, parent, before) {
            return Ok(());
        }
        let parent_key = self.key_of(parent).ok_or(CoreFault::StaleSlot)?;
        let children = self.job.tree().children(parent_key);
        let index = |key| {
            self.job
                .tree()
                .child_index(key)
                .filter(|&i| children.get(i) == Some(&key))
                .ok_or(CoreFault::StaleBase)
        };
        let old_idx = index(key)?;
        let post_removal_idx = match before {
            None => children.len() - 1,
            Some(b) => {
                let b_key = self.key_of(b).ok_or(CoreFault::StaleBase)?;
                let b_idx = index(b_key)?;
                b_idx - usize::from(b_idx > old_idx)
            }
        };
        if post_removal_idx != old_idx {
            self.job.txn_reparent(key, parent_key, post_removal_idx);
            system_spacing! { self.mark_spacing(id); }
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn scroll_gutters(&self, id: SlotId) -> [u8; 2] {
        let Some(key) = self.nodes.find(&slot_key(id)).and_then(|meta| meta.key) else {
            return [0; 2];
        };
        let g = self.job.tree().style(key).scrollbar_gutter;
        [g.right, g.bottom].map(|v| (v.raw() / 32) as u8)
    }

    #[cfg(target_os = "macos")]
    fn set_scroll_gutters(&mut self, id: SlotId, gutters: [u8; 2]) -> Result<(), CoreFault> {
        let key = self
            .nodes
            .find(&slot_key(id))
            .and_then(|meta| meta.key)
            .ok_or(CoreFault::StaleSlot)?;
        let mut style = self.job.tree().style(key).clone();
        [style.scrollbar_gutter.right, style.scrollbar_gutter.bottom] =
            gutters.map(|v| LayoutUnit::from_raw(i32::from(v) * 32));
        self.job.txn_set_shared_style(key, Rc::new(style));
        Ok(())
    }

    fn set_style(&mut self, id: SlotId, style: &ComputedStyle) -> Result<(), CoreFault> {
        self.set_and_retain_style(id, style).map(drop)
    }

    fn set_and_retain_style(
        &mut self,
        id: SlotId,
        style: &ComputedStyle,
    ) -> Result<Option<Rc<ComputedStyle>>, CoreFault> {
        unmounted!(self, "set_style");
        let Some(meta) = self.nodes.find(&slot_key(id)) else {
            return Ok(None);
        };
        if meta.is_caption {
            self.mark_button_dirty(id);
            self.save_meta(id);
            self.nodes.find_mut(&slot_key(id)).unwrap().style = Rc::new(style.clone());
            return Ok(None);
        }
        let key = meta.key.ok_or(CoreFault::StaleSlot)?;
        let kind = meta.kind;
        let was_baseline = meta.style.align == exact_core::style_ir::Align::Baseline;
        let turned = meta.style.scrolls_left() != style.scrolls_left();
        let switched = self.is_tier2_text(kind, &meta.style) != self.is_tier2_text(kind, style);
        let recased = meta.style.text_transform() != style.text_transform()
            || self.dividing(&meta.style).map(|(_, language)| language)
                != self.dividing(style).map(|(_, language)| language);
        // A native offer uses its provider's font. The host invalidates it
        // separately when the destination changes the traits it used.
        let native_offer = cfg!(exact_native_measure) && kind == LayoutKind::NativeView;
        let remeasure = self.uses_measured_leaf(kind, style)
            && (meta.leaf_stale
                || exact_core::style_ir::ANDROID_IMAGE_SIZES
                    && kind == LayoutKind::Image
                    && meta.style.needs_image_size() != style.needs_image_size()
                || meta.style.content_sized_field() != style.content_sized_field()
                || auto_ratio(kind, &meta.style) != auto_ratio(kind, style)
                || !native_offer && font_size(kind, &meta.style) != font_size(kind, style)
                || cfg!(exact_button_metrics)
                    && (matches!(
                        kind,
                        LayoutKind::Date | LayoutKind::Checkbox | LayoutKind::Select
                    ) && meta.style.text_limit() != style.text_limit()
                        || kind == LayoutKind::Select
                            && (meta.style.direction != style.direction
                                || meta.style.button_configuration()[1]
                                    != style.button_configuration()[1]))
                || cfg!(exact_host_appkit)
                    && (field_padding(kind, &meta.style) != field_padding(kind, style)
                        || matches!(
                            kind,
                            LayoutKind::Field
                                | LayoutKind::Select
                                | LayoutKind::Switch
                                | LayoutKind::Checkbox
                        ) && meta.style.button_configuration()[1]
                            != style.button_configuration()[1])
                || if !native_offer && self.typography.is_some() {
                    !meta.style.measures_text_as(style)
                } else {
                    matches!(kind, LayoutKind::Text | LayoutKind::AbsentText)
                        && meta.style.text_transform() != style.text_transform()
                });
        self.save_meta(id);
        #[cfg(exact_view_that_fits)]
        self.forget_width(id);
        // Once for the column that the old style made, and once for the new one's.
        system_spacing! { self.mark_spacing(id); }
        let restyled = self.restyle_reader(id, kind, style);
        let (shared, box_style) =
            restyled.inspect_err(|&fault| self.refused_style = Some((id, fault)))?;
        self.nodes.find_mut(&slot_key(id)).unwrap().style = shared.clone();
        system_spacing! { self.mark_spacing(id); }
        let old = self.job.tree().style(key);
        let redisplayed = old.display != box_style.display;
        let contained = |style: &BoxStyle| {
            let fixed = style.position == Position::Fixed;
            let insets = fixed.then(|| style.inset.map(|inset| inset.is_auto()));
            (style.position, style.contains_fixed, insets)
        };
        let refixed = contained(&old) != contained(&box_style);
        self.refixed |= refixed;
        let renested = redisplayed || refixed;
        self.set_solver_style(key, box_style);
        self.releafed.extend(turned.then_some(id));
        if !was_baseline && style.align == exact_core::style_ir::Align::Baseline {
            self.releaf_stale_children(key);
        }
        if switched {
            self.switch_paragraph(id, key, kind, style)?;
        } else if remeasure {
            self.refresh_leaf(id, key);
        } else if recased {
            // The solver of lines holds the text in its shown case, with the places where words
            // may be divided.
            self.sync_slot_inline_text(id)?;
        } else {
            self.sync_inline_style(id, key, kind, style);
        }
        if kind == LayoutKind::Button {
            self.mark_button_dirty(id);
        }
        if cfg!(exact_grid_solver) {
            self.table_on_style(id, kind);
            if renested {
                self.mark_nested_tables();
            }
        }
        Ok(Some(shared))
    }

    fn move_box(
        &mut self,
        id: SlotId,
        from: &ComputedStyle,
        to: &Rc<ComputedStyle>,
    ) -> Result<bool, CoreFault> {
        unmounted!(self, "move_box");
        let Some((key, solved)) = self.moved(id, from, to) else {
            return Ok(false);
        };
        self.save_meta(id);
        self.nodes.find_mut(&slot_key(id)).unwrap().style = to.clone();
        system_spacing! { self.mark_spacing(id); }
        self.set_solver_style(key, Rc::new(solved));
        if cfg!(exact_grid_solver) {
            self.table_on_style(id, LayoutKind::Container);
        }
        Ok(true)
    }

    #[cfg(any(
        not(exact_core_product),
        exact_native,
        exact_button_metrics,
        exact_canvas_images
    ))]
    fn set_button_symbol(&mut self, id: SlotId, source: &str) -> Result<bool, CoreFault> {
        let Some(meta) = self.nodes.find(&slot_key(id)) else {
            return Ok(false);
        };
        let symbol = |source: &str| source.starts_with("symbol:");
        let measured = meta.is_caption || symbol(source) || symbol(&meta.text);
        if !measured || meta.kind != LayoutKind::Image || &*meta.text == source {
            return Ok(false);
        }
        let key = meta.leaf_key()?;
        self.save_meta(id);
        self.nodes.find_mut(&slot_key(id)).unwrap().text = DriverText::from_owned(source.into());
        match key {
            Some(key) => self.refresh_leaf(id, key),
            None => self.mark_button_dirty(id),
        }
        self.restyle_slot(id)?;
        Ok(true)
    }

    fn set_text(&mut self, id: SlotId, text: &str) -> Result<bool, CoreFault> {
        unmounted!(self, "set_text");
        let Some(meta) = self.nodes.find(&slot_key(id)) else {
            return Ok(true);
        };
        let grid = !meta.is_caption && self.keeps_line_lengths(meta.kind, &meta.style);
        let result = TextEdit::poll(
            &mut self.text_edit,
            "set_text",
            id,
            text,
            Some(&meta.text),
            grid,
        )?;
        let changed = match result {
            core::task::Poll::Pending => return Ok(false),
            core::task::Poll::Ready(None) => return Ok(true),
            core::task::Poll::Ready(Some(text)) => text,
        };
        let had_runs = self.text_runs.contains_key(&id);
        self.clear_text_runs(id);
        self.apply_text_leaf(id, changed, had_runs)?;
        Ok(true)
    }

    fn set_kind(&mut self, id: SlotId, kind: LayoutKind) -> Result<(), CoreFault> {
        unmounted!(self, "set_kind");
        if !cfg!(exact_grid_solver) && kind.is_table_part() {
            return Err(CoreFault::InvalidPlan);
        }
        let Some(meta) = self.nodes.find(&slot_key(id)) else {
            return Ok(());
        };
        if meta.kind == kind {
            return Ok(());
        }
        if meta.is_caption {
            self.save_meta(id);
            self.nodes.find_mut(&slot_key(id)).unwrap().kind = kind;
            return Ok(());
        }
        let key = meta.key.ok_or(CoreFault::StaleSlot)?;
        let old_kind = meta.kind;
        let markdown = meta.markdown;
        let style = meta.style.clone();
        let text = meta.text.clone();
        self.save_meta(id);
        self.nodes.find_mut(&slot_key(id)).unwrap().kind = kind;
        if old_kind.is_top_layer() || kind.is_top_layer() {
            self.reparent_modal(id, key, old_kind, kind)?;
        }
        let (_, box_style) = self.styled_for(id, kind, &style)?;
        self.set_solver_style(key, box_style);
        self.clear_inline_on_kind(id, key, kind, &style);
        if self.uses_measured_leaf(kind, &style) {
            let leaf = self.leaf_of(id, kind, &style, &text, markdown);
            self.job.txn_set_leaf(key, leaf);
        } else if kind == LayoutKind::Canvas {
            self.set_canvas_leaf(key);
        } else {
            self.job.txn_set_leaf(key, None);
            self.sync_slot_inline_text(id)?;
        }
        let meta = self.nodes.find_mut(&slot_key(id)).unwrap();
        meta.leaf_stale = false;
        self.releafed.push(id);
        if cfg!(exact_grid_solver) {
            self.table_on_kind(id, old_kind, kind);
        }
        system_spacing! { self.mark_spacing(id); }
        Ok(())
    }

    fn set_markdown(&mut self, id: SlotId, enabled: bool) -> Result<bool, CoreFault> {
        unmounted!(self, "set_markdown");
        let Some(meta) = self.nodes.find(&slot_key(id)) else {
            return Ok(false);
        };
        if meta.markdown == enabled
            || !matches!(meta.kind, LayoutKind::Text | LayoutKind::AbsentText)
        {
            return Ok(false);
        }
        let key = meta
            .key
            .filter(|_| self.uses_measured_leaf(meta.kind, &meta.style));
        self.save_meta(id);
        self.nodes.find_mut(&slot_key(id)).unwrap().markdown = enabled;
        if let Some(key) = key {
            self.refresh_leaf(id, key);
        }
        Ok(key.is_some())
    }

    fn set_text_runs(
        &mut self,
        id: SlotId,
        runs: Option<alloc::boxed::Box<[OwnedTextRun]>>,
    ) -> Result<(), CoreFault> {
        unmounted!(self, "set_text_runs");
        self.set_slot_text_runs(id, runs)
    }

    #[cfg(all(exact_host_appkit, any(not(exact_core_product), exact_canvas_images)))]
    fn button_symbol_missing(&self, id: SlotId) -> bool {
        self.intrinsic.get(&id) == Some(&(0., 0.))
    }

    fn set_intrinsic_size(
        &mut self,
        id: SlotId,
        size: Option<(f32, f32)>,
    ) -> Result<(), CoreFault> {
        unmounted!(self, "set_intrinsic_size");
        self.set_image_intrinsic(id, size)
    }

    #[cfg(any(not(exact_core_product), exact_native))]
    fn set_native_baseline(&mut self, id: SlotId, baseline: Option<f32>) -> Result<(), CoreFault> {
        unmounted!(self, "set_native_baseline");
        self.set_leaf_baseline(id, baseline)
    }

    #[cfg(all(
        exact_native,
        any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
    ))]
    fn set_hint_size(&mut self, id: SlotId, size: Option<u8>) -> Result<(), CoreFault> {
        unmounted!(self, "set_hint_size");
        let old = self.reservations.get(&id);
        if old.and_then(|r| r.hint_size) == size {
            return Ok(());
        }
        let text = old.map(|r| r.text.clone()).unwrap_or_default();
        self.set_leaf_reservation(id, Some(&text), size)
    }

    fn set_text_reservation(
        &mut self,
        id: SlotId,
        reservation: Option<&str>,
    ) -> Result<(), CoreFault> {
        unmounted!(self, "set_text_reservation");
        self.set_leaf_reservation(
            id,
            reservation,
            #[cfg(all(
                exact_native,
                any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
            ))]
            self.reservations.get(&id).and_then(|r| r.hint_size),
        )
    }

    fn set_table_span(
        &mut self,
        id: SlotId,
        row: bool,
        span: Option<u32>,
    ) -> Result<(), CoreFault> {
        unmounted!(self, "set_table_span");
        if !cfg!(exact_grid_solver) {
            return Err(CoreFault::InvalidPlan);
        }
        self.table_set_span(id, row, span);
        Ok(())
    }

    fn set_insets(&mut self, values: [i32; 4]) -> Result<(), CoreFault> {
        unmounted!(self, "set_insets");
        self.update_safe_area(values)
    }

    fn set_root_font(&mut self, body: exact_core::style_ir::BodyFont) -> Result<bool, CoreFault> {
        unmounted!(self, "set_root_font");
        #[cfg(target_os = "ios")]
        let retitled = self.set_title_insets(flush::title_insets(body.points()));
        #[cfg(not(target_os = "ios"))]
        let retitled = false;
        Ok(self.update_root_font(body)? | retitled)
    }
    fn set_env(&mut self, env: &exact_core::layout_seam::LayoutEnv) -> Result<(), CoreFault> {
        unmounted!(self, "set_env");
        self.update_env(env)
    }

    fn scroll_padding(&self, id: SlotId) -> ([i32; 4], [Option<i32>; 4]) {
        self.settled_padding(id).unwrap_or_default()
    }

    fn pane_size(&self, id: SlotId) -> Option<(i32, Option<i32>)> {
        self.observations.as_ref()?.containers.get(&id).copied()
    }

    fn set_owner(
        &mut self,
        id: SlotId,
        owner: Option<exact_core::layout_seam::OwnerBlock>,
        container: Option<(i32, Option<i32>)>,
    ) {
        self.record_owner(id, owner, container)
    }
    fn view_regions(&self) -> Option<&BTreeMap<SlotId, ViewRegions>> {
        Some(&self.observations.as_ref()?.views)
    }
    fn set_view_regions(&mut self, id: SlotId, report: ViewReport) {
        self.record_view_regions(id, report)
    }

    fn set_covered(&mut self, id: SlotId, covered: bool) -> Result<(), CoreFault> {
        unmounted!(self, "set_covered");
        self.apply_covered(id, covered)
    }
    fn set_aside(&mut self, page: SlotId, aside: bool) -> Result<(), CoreFault> {
        unmounted!(self, "set_aside");
        self.apply_aside(page, aside)
    }

    #[cfg(any(exact_host_appkit, exact_button_metrics))]
    fn remeasure_text(&mut self) {
        #[cfg(exact_host_appkit)]
        system_spacing! { self.mark_all_spacing(); }
        self.refresh_text_leaves::<{ cfg!(exact_host_appkit) }>();
        self.restyle_lines();
    }

    fn set_native_button_sizing(&mut self, enabled: bool) {
        self.native_button_sizing = enabled;
    }

    fn constrain_root(&mut self, id: SlotId, space: Constraints) -> Result<(), CoreFault> {
        unmounted!(self, "constrain_root");
        let Some(meta) = self.nodes.find(&slot_key(id)) else {
            return Ok(());
        };
        if meta.parent.is_some() {
            // A promoted top-layer child already had its own solver viewport. Its place was
            // told from the boxes around it, which can go without a box laid out anew.
            self.save_meta(id);
            self.nodes.find_mut(&slot_key(id)).unwrap().parent = None;
            self.releafed.push(id);
        } else if meta.root_space() == Some(space) {
            return Ok(());
        }
        self.set_viewport_space(space);
        self.resize_root(id, space)?;
        for i in 0..self.top_layer.len() {
            let slot = self.top_layer[i];
            let meta = self.nodes.find(&slot_key(slot));
            if meta.is_some_and(|m| m.in_top_layer())
                && self.document(slot).is_some_and(|(root, _)| root == id)
            {
                self.resize_root(slot, space)?;
            }
        }
        self.restyle_math_nodes()?;
        Ok(())
    }

    fn flush<'a>(
        &'a mut self,
        text: &'a TextSource,
        emit: &'a mut dyn FnMut(LayoutDelta) -> Result<(), CoreFault>,
    ) -> LayoutFlush<'a> {
        Box::pin(async move {
            let slices = LayoutCheckpoints::default();
            let mut work = core::pin::pin!(self.flush_at(text, emit, &slices));
            core::future::poll_fn(|cx| {
                let poll = slices.poll(work.as_mut(), &mut Budget::new(1));
                if poll.is_pending() {
                    cx.waker().wake_by_ref();
                }
                poll
            })
            .await
        })
    }

    fn flush_sync(
        &mut self,
        text: &TextSource,
        emit: &mut dyn FnMut(LayoutDelta) -> Result<(), CoreFault>,
    ) -> Result<DriverStats, CoreFault> {
        let slices = LayoutCheckpoints::default();
        let mut work = core::pin::pin!(self.flush_at(text, emit, &slices));
        slices.run_to_completion(work.as_mut(), &mut Budget::new(u32::MAX))
    }

    fn glyph_lines(&self, id: SlotId) -> Option<String> {
        self.glyph_lines_styled(id, 0)
    }

    fn glyph_lines_styled(&self, id: SlotId, default_decorations: u8) -> Option<String> {
        (self.inline.as_ref()?.glyph_lines)(self, id, default_decorations)
    }

    fn run_fragments(
        &self,
        paragraph: SlotId,
        runs: &[(SlotId, core::ops::Range<usize>)],
    ) -> Result<PlacedRuns, CoreFault> {
        let Some(inline) = self.inline.as_ref() else {
            return Ok(PlacedRuns::new());
        };
        let fragments = inline.run_fragments;
        debug_assert!(fragments.is_some(), "needs `with_run_fragments`");
        let fragments = fragments.ok_or(CoreFault::InvalidPhase)?;
        Ok(fragments(self, paragraph, runs).unwrap_or_default())
    }

    #[cfg(any(not(exact_core_product), exact_geometry_observers))]
    fn cuts_text(&self, id: SlotId) -> bool {
        self.text_is_cut(id)
    }

    #[cfg(any(not(exact_core_product), exact_geometry_observers))]
    fn text_baseline(&self, id: SlotId) -> Option<i32> {
        self.first_line_in_box(id)
    }

    fn expect_env_revision(&mut self, rev: u64) {
        // Without a shaper, every layout keeps the first revision.
        if self.inline.is_some() {
            self.job.set_environment(EnvRevision(rev));
        }
    }

    fn set_env_revision(&mut self, rev: u64) {
        self.set_inline_env_revision(rev);
        #[cfg(exact_view_that_fits)]
        self.forget_widths();
        self.restyle_lines();
    }

    fn tight_text_width(&mut self, id: SlotId, max_width: i32, precision: i32) -> Option<i32> {
        (self.inline.as_ref()?.tight_width)(self, id, max_width, precision)
    }
}

mod flush;
mod observations;

impl Drop for CoreLayoutDriver {
    fn drop(&mut self) {
        drop(self.detach());
    }
}

pub mod terminal;
