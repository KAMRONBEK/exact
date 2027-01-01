use super::{slot_key, CoreLayoutDriver, NodeMeta, OwnedTextRun, Rc, SlotId};
use alloc::{boxed::Box, vec::Vec};
use exact_layout::{FragmentArena, LinesId, NodeKey};

pub(super) enum DriverUndo {
    Insert {
        slot: SlotId,
        key: Option<NodeKey>,
        was_root: bool,
        was_abs: bool,
    },
    Text {
        slot: SlotId,
        text: super::DriverText,
        stale: bool,
    },
    Meta {
        slot: SlotId,
        old: Box<NodeMeta>,
    },
    Remove {
        slot: SlotId,
        old: Box<NodeMeta>,
        /// Its place among the roots, which the undo puts it back at.
        root_at: Option<usize>,
        was_abs: bool,
    },
    RootAdded(SlotId),
    RootRemoved {
        slot: SlotId,
        at: usize,
    },
    Absolute(SlotId, bool),
    MathReader(SlotId, bool),
    InlineLines(SlotId, Option<LinesId>),
    Letters(u64),
    RunChildren(SlotId, Option<Vec<NodeKey>>),
    Intrinsic(SlotId, Option<(f32, f32)>),
    Reservation(SlotId, Option<super::Reservation>),
    FaceRoom(SlotId, Option<(f32, i32)>),
    TextRuns(SlotId, Option<Rc<[OwnedTextRun]>>),
    Covered(SlotId, bool),
    /// What a box of a column had taken as distance.
    #[cfg(all(target_vendor = "apple", not(exact_no_system_spacing)))]
    Spaced(SlotId, Option<[f32; 2]>),
    Asides(Vec<super::aside::Aside>),
    DirtyButton(SlotId, bool),
    #[cfg(any(target_os = "ios", test))]
    TitleInsets(i32),
    /// A caption made a box of its own was given this key.
    Keyed(NodeKey),
}

const CHUNK: usize = 64;

/// The undo log grows a chunk at a time, keeping each record in its original allocation.
#[derive(Default)]
pub(super) struct UndoLog {
    full: Vec<Vec<DriverUndo>>,
    last: Vec<DriverUndo>,
}

impl UndoLog {
    pub(super) fn len(&self) -> usize {
        self.full.len() * CHUNK + self.last.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.full.is_empty() && self.last.is_empty()
    }

    pub(super) fn push(&mut self, undo: DriverUndo) {
        if self.last.len() == CHUNK {
            self.full.push(core::mem::replace(
                &mut self.last,
                Vec::with_capacity(CHUNK),
            ));
        }
        self.last.push(undo);
    }

    pub(super) fn pop(&mut self) -> Option<DriverUndo> {
        if self.last.is_empty() {
            self.last = self.full.pop()?;
        }
        self.last.pop()
    }

    pub(super) fn settle(&mut self) {
        debug_assert!(self.is_empty());
        if self.full.capacity() > CHUNK {
            self.full = Vec::new();
        }
    }

    pub(super) fn retire(self, arena: &FragmentArena) {
        arena.retire_values(self.full.into_iter().chain([self.last]).flatten());
    }
}

impl CoreLayoutDriver {
    /// Keep a box's record as it stood before the turn first changed it. A box the turn
    /// inserted keeps none: undoing the insertion drops it.
    pub(super) fn save_meta(&mut self, slot: SlotId) {
        if !self.txn_active || !self.meta_saved.insert(slot_key(slot)) {
            return;
        }
        if let Some(old) = self.nodes.find(&slot_key(slot)).cloned() {
            self.undo.push(DriverUndo::Meta { slot, old });
        }
    }
}
