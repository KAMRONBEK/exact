//! The driver's tables and its job written out whole, for a check that compares them
//! before and after a turn that is rolled back (LLP 1190 C5).
use super::*;
use core::fmt::Write;
use exact_core::SmallSort;

impl CoreLayoutDriver {
    /// The solver box for a mounted slot, for comparing its accepted layout with a fresh job.
    pub fn solver_box(&self, slot: SlotId) -> Option<(&LayoutJob, NodeKey)> {
        Some((&self.job, self.key_of(slot)?))
    }

    /// Every member of the driver, each named here so that a member added later is
    /// written or stated before this compiles: every box's record, the roots in order,
    /// the boxes placed outside their parent, the slots by key, the
    /// shared styles and the turn's own state; then the job. Not written: the text
    /// source and the count of host questions, each set anew by every flush.
    pub fn state_text(&self) -> String {
        let CoreLayoutDriver {
            job,
            key_to_slot,
            nodes,
            roots,
            top_layer: _, // Read from the boxes, and one that has left stays until a commit.
            abs_nodes,
            measurer: _,
            asked: _,
            txn_active,
            rollback_count: _,
            releafed,
            refixed: _,    // Read by the next flush.
            root_specs: _, // Empty between flushes.
            undo,
            meta_saved,
            text_saved,
            dirty_seen: _,
            styled,
            styled_before,
            default_viewport: _,
            intrinsic,
            reservations,
            face_rooms,
            names_titles: _,
            viewport_space,
            viewport_space_before,
            safe_area: _,
            safe_area_before: _,
            env: _,
            env_before: _,
            covered,
            #[cfg(all(target_vendor = "apple", not(exact_no_system_spacing)))]
            spacing,
            asides,
            math,
            math_slot: _,
            reads_insets: _,
            inset_changes: _,
            refused_style: _, // Read after the rollback, for the message of the turn.
            observations: _,
            observations_before: _,
            tables,
            tables_before,
            terminal_tables: _,
            native_button_sizing: _,
            dirty_buttons: _,
            title_insets: _,
            unmounting: _, // Complete before any other call.
            tracks: _,
            typography: _,
            text_edit: _,
            text_runs,
            late_shaper: _,
            inline,
        } = self;
        let mut out = String::new();
        let slot = |bits: u128| SlotId {
            slot: bits as u32,
            generation: (bits >> 32) as u32,
        };
        let mut nodes: Vec<_> = nodes
            .iter()
            .map(|(bits, value)| (slot(bits), value))
            .collect();
        nodes.small_sort_by_key(|(slot, _)| *slot);
        for (slot, n) in nodes {
            // The leaf's own cell holds its last measurement, kept or not: the box's
            // record holds the one a flush read.
            let first_line = n
                .key
                .and_then(|key| job.tree().measured_leaf(key))
                .map(|leaf| alloc::rc::Rc::as_ptr(leaf).cast::<()>());
            let first_line = (first_line, n.first_baseline);
            let _ = writeln!(
                out,
                "box {slot:?} key {:?} parent {:?} kind {:?} text {:?} space {:?} viewport {:?} caption {} children {:?} placed in {:?} at {:?} size {:?} baseline {:?} interior {:?} participates {} first line {first_line:?} reported {:?} published {:?}\n  {:?}",
                n.key,
                n.parent,
                n.kind,
                n.text,
                n.root_space(),
                n.viewport(),
                n.is_caption,
                n.captions,
                n.placed_parent,
                n.placed_offset,
                n.size,
                n.baseline,
                n.interior,
                n.participates,
                n.native_baseline,
                n.last_delta.as_ref().map(|d| d.to_delta(slot)),
                n.style,
            );
        }
        let mut slots: Vec<_> = key_to_slot
            .iter()
            .map(|(bits, slot)| {
                (
                    NodeKey {
                        index: bits as u32,
                        generation: (bits >> 32) as u32,
                    },
                    slot,
                )
            })
            .collect();
        slots.small_sort();
        let _ = writeln!(
            out,
            "roots {roots:?}\noutside parent {abs_nodes:?} aside {asides:?} covered {covered:?}\nslots {slots:?}\nturn {txn_active} releafed {releafed:?} undo {} saved {} labels {}",
            undo.len(),
            meta_saved.len(),
            text_saved.len(),
        );
        let _ = writeln!(
            out,
            "intrinsic {intrinsic:?} reservations {reservations:?} faces {face_rooms:?} viewport {viewport_space:?} kept {} tables {tables:?} kept {} text_runs {} styles kept {}",
            viewport_space_before.is_some(),
            tables_before.is_some(),
            text_runs.len(),
            styled_before.is_some()
        );
        if let Some(math) = math {
            let _ = writeln!(
                out,
                "box math root {:?} kept {:?} readers {:?}",
                math.root, math.before, math.nodes
            );
        }
        if let Some(inline) = inline {
            let _ = writeln!(
                out,
                "lines {:?} runs {:?}",
                inline.lines, inline.run_children
            );
        }
        system_spacing! {
            // A refused turn can leave the empty table of a column that is gone again.
            if let Some(spacing) = spacing.as_ref().filter(|s| !s.taken.is_empty()) {
                let _ = writeln!(out, "spaced {:?}", spacing.taken);
            }
        }
        for (kind, computed, solved) in styled {
            let _ = writeln!(out, "styled {kind:?} {computed:?}\n  {solved:?}");
        }
        out.push_str(&job.state_text());
        out
    }
}

pub(crate) struct FlushMarks(pub(crate) NodeMarks, pub(crate) FragmentArena);

impl FlushMarks {
    // Small flushes can search the output itself. Larger queues seed the
    // index in the budgeted pass over slots that preceded the receipts.
    pub(crate) const LIMIT: usize = 16;

    pub(crate) fn push(&mut self, slots: &mut Vec<SlotId>, slot: SlotId) {
        if self.0.is_empty() {
            if slots.contains(&slot) {
                return;
            }
            if slots.len() < Self::LIMIT {
                slots.push(slot);
                return;
            }
            debug_assert_eq!(slots.len(), Self::LIMIT);
            for &prev in slots.iter() {
                self.0.insert(slot_key(prev));
            }
        }
        if self.0.insert(slot_key(slot)) {
            slots.push(slot);
        }
    }
}

impl Drop for FlushMarks {
    fn drop(&mut self) {
        self.0.reclaim(&self.1);
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct PublishedDelta {
    pub(crate) rect: Rect,
    pub(crate) baseline: i32,
    pub(crate) first_line: i32,
    #[cfg(exact_text_fit)]
    pub(crate) shrunk: i32,
    pub(crate) interior: Option<Rc<LayoutInterior>>,
    pub(crate) participates: bool,
    /// Whether the children were published moved by `NodeMeta::travel_left`.
    pub(crate) left: bool,
}

const _: () = assert!(core::mem::size_of::<Option<PublishedDelta>>() <= 40);

impl PublishedDelta {
    pub(crate) fn to_delta(&self, id: SlotId) -> LayoutDelta {
        LayoutDelta {
            id,
            rect: self.rect,
            baseline: self.baseline,
            first_line: self.first_line,
            #[cfg(exact_text_fit)]
            shrunk: self.shrunk,
            participates: self.participates,
            interior: self.interior.as_deref().copied(),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct RootMeta {
    /// The top of an unassigned child in the fallback column.
    #[cfg(exact_native_slots)]
    pub(crate) slot_top: Option<LayoutUnit>,
    pub(crate) space: Option<Constraints>,
    /// A root's viewport: the box the solvers place it in, which no slot names.
    pub(crate) viewport: Option<NodeKey>,
}

impl super::NodeMeta {
    /// How far a scroll view's content continues to the left of its start, in 1/64 px. A box that
    /// no host scrolls keeps its start in view.
    pub(crate) fn travel_left(&self) -> Option<i32> {
        let Some(LayoutInterior::Scroll(bounds)) = self.interior.as_deref() else {
            return None;
        };
        let travel = bounds.overflow_width.saturating_sub(bounds.width);
        let scrolls = self.kind.is_scroll() && self.style.scrolls_left();
        (travel > 0 && scrolls).then_some(travel)
    }
    /// Where a scroll view that moves its content sideways shows it: the distance from the
    /// view's left side and the width, in 1/64 px.
    pub(crate) fn sideways(&self) -> Option<(i64, i64)> {
        let Some(LayoutInterior::Scroll(port)) = self.interior.as_deref() else {
            return None;
        };
        let across = port.overflow_width > port.width;
        let down = port.overflow_height > port.height;
        let sideways = if across == down {
            self.style.horizontal_scroll()
        } else {
            across
        };
        (self.kind.is_scroll() && sideways).then_some((port.left.into(), port.width.into()))
    }
    pub(crate) fn root(
        space: Option<Constraints>,
        viewport: Option<NodeKey>,
        _slotted: bool,
    ) -> Option<Box<RootMeta>> {
        (space.is_some() || viewport.is_some()).then(|| {
            Box::new(RootMeta {
                space,
                viewport,
                #[cfg(exact_native_slots)]
                slot_top: _slotted.then_some(LayoutUnit::ZERO),
            })
        })
    }
    pub(crate) fn root_space(&self) -> Option<Constraints> {
        self.root.as_ref().and_then(|root| root.space)
    }
    pub(crate) fn viewport(&self) -> Option<NodeKey> {
        self.root.as_ref().and_then(|root| root.viewport)
    }

    /// Whether this box is in the top layer: a root that still has a parent.
    pub(crate) fn in_top_layer(&self) -> bool {
        self.parent.is_some() && self.viewport().is_some()
    }
    pub(crate) fn root_mut(&mut self) -> &mut RootMeta {
        self.root.get_or_insert_with(Default::default)
    }
}
