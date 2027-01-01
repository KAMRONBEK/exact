//! Parent-observed answers and per-node observation recording for incremental revalidation.
use super::*;
use crate::fragment::CompactIntrinsicKey;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;

/// Each run of a parent under one serial can add some, and those runs multiply with depth.
const MAX_QUESTIONS: usize = 12;
/// A later turn adds none past this. Each width of a resize adds one or two, and an edit asks
/// them all again. With fewer, more edits after a resize go on to the parent.
const MAX_LATER: usize = 6;
/// The children that a question brings up to date before the box is laid out again instead.
pub const RENEWED_CHILDREN: usize = 2048;
const NO_FRAGMENT: FragmentId = FragmentId(u32::MAX);

/// The run of a box's solver that asks a question.
#[derive(Clone, Copy)]
pub(crate) struct Caller {
    pub(crate) node: NodeKey,
    pub(crate) solver: Solver,
    pub(crate) epoch: Epoch,
    /// 0 in a measuring frame that joins no run.
    pub(crate) run: u64,
    /// The run shares its serial with an earlier one whose answer the box above still
    /// holds: the children keep what that one asked.
    pub(crate) joined: bool,
    /// The run is of an earlier turn. It vouches only for the children whose records are of it:
    /// what became of another's is not known.
    pub(crate) earlier: bool,
    pub(crate) measuring: bool,
}

struct Kept {
    /// How many of the recorded questions stay, from the first.
    questions: usize,
    /// Those questions are of the caller's run, or of one that shares its serial.
    same_run: bool,
    /// Another run or parent replaced what an earlier run of the caller's serial asked.
    replaced: bool,
}

/// Whether a boundary held below a box since the box was laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Held {
    #[default]
    Nothing,
    /// The box's answers hold the layout that the boundary replaced.
    Below,
    /// As `Below`, but the cache has been emptied since: all it has is new.
    Forgotten,
    /// Its accepted layout and its cache have what the boundary answered. A layout of its
    /// parent can still hold an earlier one.
    Renewed,
}

impl Held {
    /// Whether the box's accepted layout holds one that a boundary replaced.
    #[inline]
    pub(crate) fn below(self) -> bool {
        matches!(self, Self::Below | Self::Forgotten)
    }
}

/// Whether the recorded questions are all that the parent asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Missed {
    #[default]
    Nothing,
    /// But for the height of the content, which the parent read from the layout that it placed. An
    /// edit cannot end at this box. It can end inside, which leaves the height as it is: a box
    /// that gives its own content's height to it has this mark too, or a question about that.
    ///
    /// The record is otherwise complete, which these keep so:
    /// - `apply_records` alone sets the mark, on a complete record, after all that the pass asked.
    /// - Where the same run of the parent asks more, `miss` makes it `Asked` or `Standing`. For
    ///   another run the record starts anew.
    /// - `ColdContext::observed` leaves the record as it is only where the parent reads nothing
    ///   that is neither recorded nor this height.
    ///
    /// Only the walk of `LayoutJob::isolates` goes through a box with this mark. All else that
    /// reads `missed` takes it for a gap.
    Height,
    /// A run asked more than is recorded.
    Asked,
    /// So did a fast run, which measured the height of the box in one layout and placed another:
    /// the records below the box cover only one of the two. The general solver records both, and
    /// answers the parent once an edit comes up from here.
    Unmatched,
    /// So did a measuring frame: a later run's list is not complete either.
    Standing,
}

/// The space of a recorded question: that of the layout which answered it, or else a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Asked(SpaceName);

impl Asked {
    const OWN: Self = Self(SpaceName(u32::MAX));
    /// Holds a reference to the name, if it needs one.
    #[inline(always)]
    pub(crate) fn new(arena: &FragmentArena, space: SpaceId, answer: FragmentId) -> Self {
        if arena.with(answer, |f| f.key.0 == space) {
            Self::OWN
        } else {
            Self(arena.name_space(space))
        }
    }
    #[inline(always)]
    fn name(self) -> Option<SpaceName> {
        (self != Self::OWN).then_some(self.0)
    }
    #[inline(always)]
    pub(crate) fn space(self, arena: &FragmentArena, answer: FragmentId) -> SpaceId {
        match self.name() {
            None => arena.with(answer, |f| f.key.0),
            Some(name) => arena.named_space(name),
        }
    }
}

/// One question a parent solver asked a child during the parent's most recent run,
/// together with the answer the parent observed. Packs `Solver` into the variant so
/// each entry stays 16 bytes on 64-bit targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ObservedEntry {
    Box(CacheKind, Solver, Asked, FragmentId),
    Intrinsic(Solver, alloc::rc::Rc<IntrinsicAnswer>),
    /// The parent read only that the widths allow one it gave: the sizes are the most the
    /// minimum and the least the maximum can be.
    Allows(Solver, alloc::rc::Rc<IntrinsicAnswer>),
}

/// Whether a box of this style in a container of `parent` leaves its answers to the boxes around it,
/// as the words of an inline box stand in their lines.
#[inline]
pub(super) fn has_no_record(parent: Solver, s: &BoxStyle) -> bool {
    s.display == Display::Contents
        || (s.display == Display::Inline
            && !matches!(s.position, Position::Absolute | Position::Fixed)
            && (s.float, s.clear) == (FloatSide::None, ClearSide::None)
            && !matches!(parent, Solver::Flex | Solver::Grid))
}

/// Whether the widths `now`, or other limits, are within `limits`.
pub(crate) fn within(now: MinMaxSizes, limits: MinMaxSizes) -> bool {
    now.min_content <= limits.min_content && now.max_content >= limits.max_content
}

impl Missed {
    /// Whether the record names each question, but for the height that [`Missed::Height`] is about.
    #[inline(always)]
    pub(crate) fn nothing_but_height(self) -> bool {
        matches!(self, Self::Nothing | Self::Height)
    }
}

/// How a record holds the answer that the parent read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reads {
    Answer,
    /// As [`ObservedEntry::Allows`] does.
    Limits,
    /// The parent read more than the record holds.
    More,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct IntrinsicAnswer {
    pub(super) input: CompactIntrinsicKey,
    pub(crate) sizes: MinMaxSizes,
}

impl IntrinsicAnswer {
    #[inline(always)]
    pub(crate) fn new(solver: Solver, input: IntrinsicInput, sizes: MinMaxSizes) -> Self {
        Self {
            input: CompactIntrinsicKey::pack(solver, input),
            sizes,
        }
    }
    #[inline(always)]
    pub(crate) fn input(&self) -> IntrinsicInput {
        self.input.unpack_input()
    }
    /// Whether `now` is the same answer. Of a question for the maximum alone, the minimum is none.
    pub(crate) fn agrees(&self, now: MinMaxSizes) -> bool {
        now.max_content == self.sizes.max_content
            && (self.input().max_content_only || now.min_content == self.sizes.min_content)
    }
    /// Whether `now` is within the sizes, which are limits.
    pub(crate) fn allows(&self, now: MinMaxSizes) -> bool {
        within(now, self.sizes)
    }
}

const _: () = assert!(core::mem::size_of::<ObservedEntry>() <= 16);
const _: () = assert!(core::mem::size_of::<IntrinsicAnswer>() <= 40);

impl ObservedEntry {
    #[inline(always)]
    pub(crate) fn solver(&self) -> Solver {
        match *self {
            Self::Box(_, solver, _, _) | Self::Intrinsic(solver, _) | Self::Allows(solver, _) => {
                solver
            }
        }
    }
    pub(crate) fn retain(&self, arena: &FragmentArena) {
        if let Self::Box(_, _, asked, fragment) = *self {
            if let Some(name) = asked.name() {
                arena.retain_name(name);
            }
            arena.retain(fragment);
        }
    }
    pub(crate) fn release(&self, arena: &FragmentArena) {
        if let Self::Box(_, _, asked, fragment) = *self {
            if let Some(name) = asked.name() {
                arena.release_name(name);
            }
            arena.release(fragment);
        }
    }
    /// The same question at one epoch has one answer. A run that has not read the minimum says so
    /// in its question.
    #[cfg(debug_assertions)]
    fn assert_same(
        &self,
        arena: &FragmentArena,
        node: NodeKey,
        question: CacheInput,
        answer: FrameAnswer,
    ) {
        match (self, question, answer) {
            (
                Self::Intrinsic(_, old),
                CacheInput::Intrinsic(asked),
                FrameAnswer::Intrinsic(new),
            ) => {
                assert!(
                    old.input().epoch != asked.epoch || old.agrees(new),
                    "{node:?} has two widths: {:?} and {new:?}",
                    old.sizes
                );
            }
            (Self::Box(.., old), CacheInput::Box(.., epoch), FrameAnswer::Layout(new)) => {
                arena.with_pair(*old, new, |old, new| {
                    assert!(
                        old.key.1 != epoch || new.key.1 != epoch || old.size == new.size,
                        "{node:?} has two sizes: {:?} and {:?}",
                        old.size,
                        new.size
                    );
                });
            }
            _ => {}
        }
    }

    /// Limits are true when they are recorded: the exact answer beside them is within them.
    #[cfg(debug_assertions)]
    fn assert_allowed(
        &self,
        node: NodeKey,
        question: CacheInput,
        answer: FrameAnswer,
        limits: bool,
    ) {
        let (CacheInput::Intrinsic(asked), FrameAnswer::Intrinsic(new)) = (question, answer) else {
            return;
        };
        let holds = match self {
            Self::Intrinsic(_, old) if limits && old.input() == asked => within(old.sizes, new),
            Self::Allows(_, old) if !limits && old.input() == asked => old.allows(new),
            _ => true,
        };
        assert!(holds, "{node:?} is over its limits: {self:?} and {new:?}");
    }

    /// The space of a question that a layout answered.
    #[inline(always)]
    pub(crate) fn space(&self, arena: &FragmentArena) -> Option<ConstraintSpace> {
        match *self {
            Self::Box(_, _, asked, answer) => Some(arena.space(asked.space(arena, answer))),
            _ => None,
        }
    }

    /// The environment that the question was asked in.
    pub(super) fn env(&self, arena: &FragmentArena) -> EnvRevision {
        match self {
            Self::Box(_, _, asked, answer) => arena.space(asked.space(arena, *answer)).env,
            Self::Intrinsic(_, of) | Self::Allows(_, of) => of.input().env,
        }
    }

    /// The layout whose run asked the children, if the answer was one.
    #[inline]
    pub(crate) fn layout(&self) -> Option<FragmentId> {
        match *self {
            Self::Box(CacheKind::Layout | CacheKind::MeasuredByLayout, _, _, id) => Some(id),
            _ => None,
        }
    }
}

/// Inline-2 question list: single- and two-question nodes pay zero heap allocations
/// before spilling to `Vec`.
#[derive(Clone, Default)]
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
pub(crate) enum ObservedQuestions {
    #[default]
    Empty,
    One(ObservedEntry),
    Two([ObservedEntry; 2]),
    Many(Vec<ObservedEntry>),
}

const _: () = assert!(core::mem::size_of::<ObservedQuestions>() <= 32);

impl ObservedQuestions {
    fn from_vec(mut list: Vec<ObservedEntry>) -> Self {
        match list.len() {
            0 => Self::Empty,
            1 => Self::One(list.pop().unwrap()),
            2 => {
                let b = list.pop().unwrap();
                let a = list.pop().unwrap();
                Self::Two([a, b])
            }
            _ => Self::Many(list),
        }
    }
    #[inline(always)]
    pub(crate) fn as_slice(&self) -> &[ObservedEntry] {
        match self {
            Self::Empty => &[],
            Self::One(entry) => core::slice::from_ref(entry),
            Self::Two(pair) => pair.as_slice(),
            Self::Many(list) => list.as_slice(),
        }
    }
    #[inline(always)]
    pub(crate) fn len(&self) -> usize {
        self.as_slice().len()
    }
    #[inline(always)]
    pub(crate) fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }
    #[inline(always)]
    pub(crate) fn iter(&self) -> core::slice::Iter<'_, ObservedEntry> {
        self.as_slice().iter()
    }
    /// Whether the content widths were asked, but at no height.
    pub(crate) fn widths_without_height(&self) -> bool {
        let mut widths = (self.iter())
            .filter_map(|q| match q {
                ObservedEntry::Box(..) => None,
                ObservedEntry::Intrinsic(_, held) | ObservedEntry::Allows(_, held) => Some(held),
            })
            .peekable();
        widths.peek().is_some() && widths.all(|held| held.input().definite_block.is_none())
    }
    pub(crate) fn replace_at(&mut self, index: usize, entry: ObservedEntry) -> ObservedEntry {
        match self {
            Self::One(slot) => core::mem::replace(slot, entry),
            Self::Two(pair) => core::mem::replace(&mut pair[index], entry),
            Self::Many(list) => core::mem::replace(&mut list[index], entry),
            Self::Empty => unreachable!("replace_at on empty questions"),
        }
    }
    pub(crate) fn push(&mut self, entry: ObservedEntry) {
        *self = match core::mem::take(self) {
            Self::Empty => Self::One(entry),
            Self::One(first) => Self::Two([first, entry]),
            Self::Two([a, b]) => {
                let mut list = Vec::with_capacity(4);
                list.push(a);
                list.push(b);
                list.push(entry);
                Self::Many(list)
            }
            Self::Many(mut list) => {
                if list.len() == list.capacity() {
                    list.reserve_exact(2);
                }
                list.push(entry);
                Self::Many(list)
            }
        };
    }
    pub(crate) fn move_to(&mut self, from: usize, to: usize) {
        match self {
            Self::Two(pair) if from != to => pair.swap(from, to),
            Self::Many(list) => {
                let item = list.remove(from);
                list.insert(to, item);
            }
            _ => {}
        }
    }
    pub(crate) fn drain_from(&mut self, start: usize, arena: &FragmentArena) {
        match core::mem::take(self) {
            Self::Empty => {}
            Self::One(entry) => {
                if start == 0 {
                    entry.release(arena);
                } else {
                    *self = Self::One(entry);
                }
            }
            Self::Two([a, b]) => match start {
                0 => {
                    a.release(arena);
                    b.release(arena);
                }
                1 => {
                    b.release(arena);
                    *self = Self::One(a);
                }
                _ => *self = Self::Two([a, b]),
            },
            Self::Many(mut list) => {
                for entry in list.drain(start..) {
                    entry.release(arena);
                }
                *self = Self::from_vec(list);
            }
        }
    }
}

#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
pub(crate) struct ObservedNode {
    parent_raw: NodeKey,
    pub(crate) parent_epoch: Epoch,
    pub(crate) parent_run: u64,
    pub(crate) run_serial: u64,
    /// What the parent asked at its epoch: first the `standing` questions of its
    /// measuring frames, whose answers it holds across layout runs, then those of
    /// every layout run of the serial `parent_run`.
    pub(crate) questions: ObservedQuestions,
    accepted_raw: FragmentId,
    pub(crate) standing: u8,
    pub(crate) missed: Missed,
    pub(crate) held: Held,
    flags: u8,
}

const _: () = assert!(core::mem::size_of::<ObservedNode>() <= 72);

impl Default for ObservedNode {
    #[inline]
    fn default() -> Self {
        Self {
            parent_raw: NO_NODE,
            parent_epoch: Epoch(0),
            parent_run: 0,
            run_serial: 0,
            questions: ObservedQuestions::Empty,
            accepted_raw: NO_FRAGMENT,
            standing: 0,
            missed: Missed::Nothing,
            held: Held::Nothing,
            flags: 0,
        }
    }
}

const MIXED: u8 = 1;
const GAPS: u8 = 2;
const NAMELESS: u8 = 4;
const WIDTHS: u8 = 8;
const OWN: u8 = 128;
/// An earlier turn began the record.
const EARLIER: u8 = 16;
/// A positioned box may have left since the last run, or its children have newer records.
const LEFT: u8 = 32;
/// An edit has left a newer record of the box waiting.
#[cfg(debug_assertions)]
const WAITS: u8 = 64;

#[cfg(debug_assertions)]
impl ObservedNode {
    pub(crate) fn waits(&self) -> bool {
        self.flags & WAITS != 0
    }
    pub(crate) fn mark_waiting(&mut self, waits: bool) {
        self.flags = self.flags & !WAITS | if waits { WAITS } else { 0 };
    }
}

impl ObservedNode {
    /// Whether the layouts among the answers are not all of the run `run_serial`, so that
    /// the records of the children do not cover them.
    #[inline(always)]
    pub(crate) fn mixed(&self) -> bool {
        self.flags & (MIXED | NAMELESS) != 0
    }
    /// Sets the serial of the run that made the accepted layout. Where that run is not known
    /// the serial is a new one, which no child's record has until another run answers.
    pub(super) fn set_run(&mut self, serial: u64, known: bool) {
        if serial != self.run_serial {
            self.run_serial = serial;
            self.flags = self.flags & !(NAMELESS | LEFT) | if known { 0 } else { NAMELESS };
        }
    }
    /// Whether an edit since the box's last run may have taken a positioned box from it. The
    /// next run then has a serial of its own even if it lays out as many boxes, so that the
    /// record of the one that left is not taken for a question of the accepted layout. A box that
    /// was measured after its last run has this mark too: its children's records are the measure's.
    #[inline(always)]
    pub(crate) fn left(&self) -> bool {
        self.flags & LEFT != 0
    }
    pub(crate) fn set_left(&mut self) {
        self.flags |= LEFT;
    }
    #[inline(always)]
    pub(crate) fn set_mixed(&mut self, mixed: bool) {
        self.flags = self.flags & !MIXED | u8::from(mixed);
    }
    /// Whether a fast run of the box recorded less of a child than it read. It stays set.
    #[inline(always)]
    pub(crate) fn gaps(&self) -> bool {
        self.flags & GAPS != 0
    }
    #[inline(always)]
    pub(crate) fn set_gaps(&mut self) {
        self.flags |= GAPS;
    }
    /// Whether a fast run answered one of the questions with widths and recorded nothing of
    /// the boxes inside. An edit of one of those asks this box again. It stays set when the
    /// general solver answers later, which costs such edits a question.
    #[inline(always)]
    pub(crate) fn unrecorded_widths(&self) -> bool {
        self.flags & (WIDTHS | OWN) != 0
    }
    /// Whether the last layout read the box's own widths and recorded nothing for them.
    pub(crate) fn own_widths(&self) -> bool {
        self.flags & OWN != 0
    }
    pub(crate) fn set_own_widths(&mut self, own: bool) {
        self.flags = self.flags & !OWN | if own { OWN } else { 0 };
    }
    #[inline(always)]
    pub(crate) fn set_unrecorded_widths(&mut self) {
        self.flags |= WIDTHS;
    }
    /// The recorded answer to `key`, if nothing in the box has changed since. One with both
    /// widths answers a question for the wider one, and `key` then names it.
    pub(crate) fn held_widths(
        &self,
        solver: Solver,
        key: &mut IntrinsicInput,
    ) -> Option<MinMaxSizes> {
        let held = |key| {
            self.questions.iter().find_map(|entry| match entry {
                ObservedEntry::Intrinsic(_, held) if held.input.matches(solver, key) => {
                    Some(held.sizes)
                }
                _ => None,
            })
        };
        held(*key).or_else(|| {
            let both = IntrinsicInput {
                max_content_only: false,
                ..*key
            };
            let sizes = held(both).filter(|_| key.max_content_only)?;
            *key = both;
            Some(sizes)
        })
    }
    #[inline(always)]
    pub(crate) fn parent(&self) -> Option<NodeKey> {
        (self.parent_raw != NO_NODE).then_some(self.parent_raw)
    }
    #[inline(always)]
    pub(crate) fn set_parent(&mut self, parent: Option<NodeKey>) {
        self.parent_raw = parent.unwrap_or(NO_NODE);
    }
    #[inline(always)]
    pub(crate) fn accepted(&self) -> Option<FragmentId> {
        (self.accepted_raw != NO_FRAGMENT).then_some(self.accepted_raw)
    }
    /// Whether the box answered with `layout` before the pass that counted its runs on from `start`. One
    /// that was renewed for that pass has a number among those of the pass's own layouts.
    pub(crate) fn held_before(&self, start: u64, layout: FragmentId) -> bool {
        let asked = |e: &ObservedEntry| matches!(*e, ObservedEntry::Box(.., id) if id == layout);
        self.parent_run <= start
            && (self.accepted() == Some(layout) || self.questions.iter().any(asked))
    }
    #[inline(always)]
    pub(crate) fn replace_accepted(&mut self, next: Option<FragmentId>) -> Option<FragmentId> {
        let old = self.accepted();
        self.accepted_raw = next.unwrap_or(NO_FRAGMENT);
        old
    }
    fn set_accepted(&mut self, arena: &FragmentArena, frag: FragmentId) {
        if self.accepted() != Some(frag) {
            arena.retain(frag);
            if let Some(old) = self.replace_accepted(Some(frag)) {
                arena.release(old);
            }
        }
    }
    pub(crate) fn clone_retaining(&self, arena: &FragmentArena) -> Self {
        for entry in self.questions.iter() {
            entry.retain(arena);
        }
        if let Some(id) = self.accepted() {
            arena.retain(id);
        }
        self.clone()
    }
    fn without_questions(&self, arena: &FragmentArena) -> Self {
        if let Some(id) = self.accepted() {
            arena.retain(id);
        }
        Self {
            questions: ObservedQuestions::Empty,
            ..*self
        }
    }
    pub(crate) fn clear_questions(&mut self, arena: &FragmentArena) {
        self.questions.drain_from(0, arena);
        self.standing = 0;
    }
    /// What a question of `caller` leaves in the record. `pending` is a run that has asked
    /// the first of its questions again, in order.
    #[inline(always)]
    fn kept_for(&self, caller: &Caller, pending: Option<(Epoch, u64, u8)>) -> Kept {
        if self.parent() != Some(caller.node) {
            return Kept {
                questions: 0,
                same_run: false,
                replaced: caller.joined && self.parent().is_some(),
            };
        }
        let (epoch, run) = pending
            .map_or((self.parent_epoch, self.parent_run), |(epoch, run, _)| {
                (epoch, run)
            });
        let same_epoch = epoch == caller.epoch;
        // Under a serial shared since before the box changed, an old question may no longer count.
        // The record starts again, and as an earlier run's questions are gone, it is incomplete.
        let same_run = run == caller.run && same_epoch;
        // A record with standing questions has no pending run.
        let questions = match pending {
            _ if !same_run && !same_epoch => 0,
            _ if !same_run && !caller.measuring => usize::from(self.standing),
            Some((.., asked)) => usize::from(asked),
            None => self.questions.len(),
        };
        Kept {
            questions,
            same_run,
            replaced: caller.joined
                && !same_run
                && (caller.earlier || run == 0 || run >= caller.run),
        }
    }
    fn is_of_epoch(&self, caller: &Caller) -> bool {
        self.parent() == Some(caller.node) && self.parent_epoch == caller.epoch
    }
    /// Whether no question of the record stays once `caller` asks, and it is then complete.
    #[inline(always)]
    pub(crate) fn starts_over(&self, caller: &Caller) -> bool {
        let kept = self.kept_for(caller, None);
        let stands = self.missed == Missed::Standing && self.is_of_epoch(caller);
        kept.questions == 0 && !kept.same_run && !kept.replaced && !stands
    }
    /// Makes this record, which starts over, that of a parent which asked only for this layout, in the
    /// space that the layout names. What the box's own runs noted stays. The record takes over two
    /// references to the layout: for its question, and as accepted.
    #[inline(always)]
    pub(crate) fn hold_only(
        &mut self,
        arena: &FragmentArena,
        caller: &Caller,
        (solver, run_serial): (Solver, u64),
        layout: FragmentId,
    ) {
        let ends = if self.is_of_epoch(caller) { 0 } else { EARLIER };
        self.set_run(run_serial, true);
        self.flags &= !(MIXED | WIDTHS | ends);
        if self.held.below() {
            self.held = Held::Renewed;
        }
        self.parent_raw = caller.node;
        self.parent_epoch = caller.epoch;
        self.parent_run = caller.run;
        (self.standing, self.missed) = (0, Missed::Nothing);
        let asked = ObservedEntry::Box(CacheKind::Layout, solver, Asked::OWN, layout);
        let old = core::mem::replace(&mut self.questions, ObservedQuestions::One(asked));
        old.iter().for_each(|entry| entry.release(arena));
        if let Some(old) = self.replace_accepted(Some(layout)) {
            arena.release(old);
        }
    }
    fn miss(&mut self, stands: bool) {
        self.missed = match self.missed {
            Missed::Standing => Missed::Standing,
            _ if stands => Missed::Standing,
            _ => Missed::Asked,
        };
    }
    /// Whether the parent has asked for layouts at different widths.
    pub(super) fn asked_at_several_widths(&self, arena: &FragmentArena) -> bool {
        let width = |q: &ObservedEntry| Some(q.space(arena)?.available[0]);
        let mut widths = self.questions.iter().filter_map(width);
        self.questions.len() > 1
            && (widths.next()).is_some_and(|first| widths.any(|other| other != first))
    }
    /// Whether the parent has asked for a layout before the box had a width.
    pub(super) fn asked_before_its_width(&self, arena: &FragmentArena) -> bool {
        (self.questions.iter().filter_map(|q| q.space(arena)))
            .any(|s| s.fixed[0].is_none() && s.available[0] == Available::MaxContent)
    }
    /// Whether `run_serial` made `layout`.
    fn made(&self, layout: FragmentId) -> bool {
        self.accepted() == Some(layout) || !self.mixed() && self.layouts().any(|id| id == layout)
    }
    /// Whether the records of the children cover `layout`, which answered the parent or measured
    /// a height for it.
    pub(crate) fn covers(&self, layout: FragmentId) -> bool {
        let holds = |q: &ObservedEntry| {
            let measured = match *q {
                ObservedEntry::Box(CacheKind::Measure, .., id) => Some(id),
                _ => q.layout(),
            };
            measured == Some(layout)
        };
        self.run_serial != 0
            && self.missed == Missed::Nothing
            && !self.mixed()
            && (self.accepted() == Some(layout) || self.questions.iter().any(holds))
    }
    pub(crate) fn layouts(&self) -> impl Iterator<Item = FragmentId> + '_ {
        self.questions.iter().filter_map(ObservedEntry::layout)
    }
    /// Lets go of the layouts, where a newer record waits and no question stands. The widths can still
    /// answer. A layout of the parent that is still cached can come back: its run then has no record
    /// here.
    pub(super) fn release_layouts(&mut self, arena: &FragmentArena) {
        debug_assert_eq!(self.standing, 0);
        self.parent_run = 0;
        for entry in core::mem::take(&mut self.questions).iter() {
            match entry {
                ObservedEntry::Box(..) => entry.release(arena),
                widths => self.questions.push(widths.clone()),
            }
        }
        if let Some(id) = self.replace_accepted(None) {
            arena.release(id);
        }
    }

    pub(crate) fn release_all(&mut self, arena: &FragmentArena) {
        self.clear_questions(arena);
        if let Some(id) = self.replace_accepted(None) {
            arena.release(id);
        }
    }
}

/// The layout asked for last, which the parent placed.
fn last_layout(asked: &[ObservedEntry]) -> Option<FragmentId> {
    asked.iter().rev().find_map(|e| match *e {
        ObservedEntry::Box(CacheKind::Layout, _, _, id) => Some(id),
        _ => None,
    })
}

/// Every fragment field a parent solver can observe from a child's layout or measure answer. Some
/// solvers ask first whether there is a baseline, so one may be old but not come or go.
pub(crate) fn parent_summary_eq(
    style: &BoxStyle,
    a: &Fragment,
    b: &Fragment,
    keeps_old_baseline: impl FnOnce() -> bool,
) -> bool {
    let has = |f: &Fragment| [f.baselines.first, f.baselines.last].map(|b| b.is_some());
    if a.size != b.size || a.index != b.index || has(a) != has(b) {
        return false;
    }
    // A table without a shared baseline has it at the content edge of a cell.
    let edges_observable = style.part == Some(BoxPart::TableCell)
        || style.leaf_sizing == LeafSizing::Button
        || (style.display == Display::Block
            && style.overflow[0] == Overflow::Visible
            && style.overflow[1] == Overflow::Visible)
        || a.break_token.is_some()
        || b.break_token.is_some();
    // A flex column adds the captions of a table to its flex basis, its height or the height by
    // its ratio. One that changes in content of the same height moves the rows, or itself.
    let captions_observable = style.display == Display::Table
        && !(style.flex_basis.is_auto() && style.size[1].is_auto() && style.aspect_ratio.is_none());
    fn offsets(f: &Fragment) -> impl Iterator<Item = LayoutPoint> + '_ {
        f.children.iter().map(|child| child.offset)
    }
    a.overflow_for_parent(style) == b.overflow_for_parent(style)
        && (!captions_observable || offsets(a).eq(offsets(b)))
        && (!edges_observable || (a.padding == b.padding && a.border == b.border))
        && a.bfc_block_offset == b.bfc_block_offset
        && a.self_collapsing == b.self_collapsing
        && a.end_margin_strut == b.end_margin_strut
        && a.exclusions_out == b.exclusions_out
        && a.break_token == b.break_token
        && a.out_of_flow == b.out_of_flow
        && (a.proof == HeightProof::Unproved) == (b.proof == HeightProof::Unproved)
        && a.provisional == b.provisional
        && (a.baselines == b.baselines || keeps_old_baseline())
}

impl crate::job::JobState {
    /// The serial of the run that made `layout`, if the box saved it or a revalidation
    /// of the box itself asked for it.
    pub(crate) fn saved_by(
        &self,
        tree: &dyn LayoutTree,
        node: NodeKey,
        layout: FragmentId,
    ) -> Option<u64> {
        if let Some(mark) = self.bookmarks.get(&node).filter(|m| m.fragment == layout) {
            return Some(mark.serial);
        }
        if let Some(run) = self.txn.recorded_at_once(layout) {
            return Some(run);
        }
        let &serial = self.txn.isolated.get(&node)?;
        let made = self.arena.with(layout, |f| f.key.1) == tree.epoch(node);
        #[cfg(debug_assertions)]
        if made {
            self.assert_below(node, layout, serial);
        }
        made.then_some(serial)
    }

    /// Each child recorded for `run` was asked what its layout in `layout` answers. It may have
    /// answered that twice.
    #[cfg(debug_assertions)]
    fn assert_below(&self, node: NodeKey, layout: FragmentId, run: u64) {
        let children: Vec<_> = self.arena.with(layout, |f| {
            f.children.iter().map(|child| child.fragment).collect()
        });
        let answer = |id| self.arena.with_space(id, |f, space| (f.size, *space));
        for id in children {
            let child = self.arena.with(id, |f| f.node);
            let Some(obs) = self.caches.observation(&child) else {
                continue;
            };
            assert!(
                obs.parent() != Some(node)
                    || obs.parent_run != run
                    || !obs.missed.nothing_but_height()
                    || obs.layouts().any(|asked| answer(asked) == answer(id)),
                "{node:?} takes a run that asked {child:?} for another layout"
            );
        }
    }
    /// The serial a layout run of `node` for `caller` shares with the runs whose layouts
    /// `caller` still holds: the records of the children then cover them all.
    pub(crate) fn joins(&self, node: NodeKey, caller: &Caller) -> Option<u64> {
        let obs = self.caches.observation(&node)?;
        let pending = self.txn.pending_obs.get(&node);
        let kept = obs.kept_for(caller, pending).questions;
        (!obs.mixed()
            && obs.run_serial != 0
            && obs.missed == Missed::Nothing
            && obs
                .questions
                .iter()
                .take(kept)
                .any(|e| e.layout().is_some()))
        .then_some(obs.run_serial)
    }

    /// The serial that a new run of `node` shares with the one whose layouts a measure of the box
    /// around it still holds. A fast run around `node` names its layout by that serial, so what
    /// `node` asks its children has to as well.
    pub(crate) fn joins_standing(&self, tree: &dyn LayoutTree, node: NodeKey) -> Option<u64> {
        if !self.any_standing {
            return None;
        }
        let obs = self.caches.observation(&node).filter(|o| o.standing != 0)?;
        // The box that asked can have been removed since, and this one moved to another.
        let parent = obs.parent().filter(|&parent| tree.contains(parent))?;
        self.joins(
            node,
            &Caller {
                node: parent,
                solver: tree.style(parent).display.child_solver(),
                epoch: tree.epoch(parent),
                // No run has it: the question comes from a new one.
                run: u64::MAX,
                joined: false,
                earlier: false,
                measuring: false,
            },
        )
    }
}

impl crate::job::JobState {
    /// Before a question to `node`: where a boundary held below it, puts what its children now
    /// answer in the layouts its parent asked for, and forgets its other answers. `false`
    /// where that takes too long: all are forgotten, and the box is laid out again.
    #[inline]
    pub(crate) fn renew(&mut self, tree: &dyn LayoutTree, node: NodeKey) -> bool {
        !(self.any_patched_descendant && self.holds_patched(node))
            || self.renew_or_forget(tree, node)
    }

    #[inline(never)]
    fn renew_or_forget(&mut self, tree: &dyn LayoutTree, node: NodeKey) -> bool {
        // A newer record of a forgotten box can wait, and the check in `observation` would stop at that.
        // The answer is the same below: since the cache was emptied, it has had only new ones.
        if cfg!(debug_assertions)
            && (self.caches.last_observation(&node)).is_some_and(|o| o.held == Held::Forgotten)
        {
            return false;
        }
        let renewed = self.renew_within(tree, node, &mut { RENEWED_CHILDREN });
        if !renewed && self.caches.observation(&node).unwrap().held == Held::Below {
            self.save_observed_for_txn(node);
            self.caches.observation_mut(&node).unwrap().held = Held::Forgotten;
            let cache = self.caches.cache_for(&self.arena, node);
            cache.evict_older_epochs(Epoch(u64::MAX));
        }
        renewed
    }

    /// Whether a boundary held below `node` since its accepted layout was made.
    pub(crate) fn holds_patched(&self, node: NodeKey) -> bool {
        // Of a box whose record waits, the older one can answer: at most, the box is asked again.
        (self.caches.last_observation(&node)).is_some_and(|o| o.held.below())
    }

    /// The record of `node`, or `None` while a newer one waits: the box is then asked again. A
    /// reader that can meet such a box comes here.
    #[inline]
    pub(crate) fn written(&self, node: NodeKey) -> Option<&ObservedNode> {
        if self.deferred.waits(node) {
            return None;
        }
        self.caches.observation(&node)
    }

    /// `left` counts the children still to visit; a box or a child that changes takes 16.
    fn renew_within(&mut self, tree: &dyn LayoutTree, node: NodeKey, left: &mut usize) -> bool {
        let accepted = (self.caches.observation(&node))
            .filter(|obs| obs.held != Held::Forgotten)
            .and_then(ObservedNode::accepted);
        let renewed = accepted.and_then(|old| Some((old, self.renewed(tree, old, left)?)));
        let Some((old, new)) = renewed else {
            return false;
        };
        self.renew_answers(tree, node, (old, new), left);
        true
    }

    /// Puts `new` in place of the accepted layout `old` of `node`, and renews its other answers.
    #[inline(never)]
    fn renew_answers(
        &mut self,
        tree: &dyn LayoutTree,
        node: NodeKey,
        (old, new): (FragmentId, FragmentId),
        left: &mut usize,
    ) {
        self.save_observed_for_txn(node);
        let arena = self.arena.clone();
        let cache = self.caches.cache_for(&arena, node);
        cache.evict_older_epochs(Epoch(u64::MAX));
        for i in 0..cache.observed.as_ref().unwrap().questions.len() {
            let cache = self.caches.cache_for(&arena, node);
            let obs = cache.observed.as_ref().unwrap();
            let (kind, solver, space, asked) = match obs.questions.as_slice()[i] {
                ObservedEntry::Box(kind, solver, asked, id) => {
                    (kind, solver, asked.space(&arena, id), id)
                }
                // From the cache, they would be taken for widths with records of the boxes inside.
                ObservedEntry::Intrinsic(..) if obs.unrecorded_widths() => continue,
                ObservedEntry::Intrinsic(solver, ref answer) => {
                    let (input, sizes) = (answer.input(), answer.sizes);
                    cache.store_intrinsic(solver, input, sizes);
                    continue;
                }
                ObservedEntry::Allows(..) => continue,
            };
            // Nobody reads the boxes inside a measure.
            let measure = kind == CacheKind::Measure;
            // Where only a layout run asked those for it, they lose that at the next run. From the
            // cache, it would be taken for a measure of its own, which they hold on to.
            if measure && !self.holds_measured(node, asked) {
                continue;
            }
            let answer = if asked == old || measure {
                let answer = if asked == old { new } else { asked };
                arena.retain(answer);
                answer
            } else if let Some(answer) = self.renewed(tree, asked, left) {
                answer
            } else {
                continue;
            };
            let cache = self.caches.cache_for(&arena, node);
            // The last layout is stored below.
            if measure {
                cache.store(solver, kind, answer);
            } else if answer != new {
                cache.store(solver, CacheKind::Layout, answer);
            }
            let asked = Asked::new(&arena, space, answer);
            let entry = ObservedEntry::Box(kind, solver, asked, answer);
            arena.retain(answer);
            let questions = &mut cache.observed.as_mut().unwrap().questions;
            questions.replace_at(i, entry).release(&arena);
            arena.release(answer);
        }
        // After the others, of which the cache keeps only the last few.
        let cache = self.caches.cache_for(&arena, node);
        let solver = tree.style(node).display.child_solver();
        cache.store(solver, CacheKind::Layout, new);
        debug_assert!(cache
            .lookup(solver, CacheKind::Layout, arena.with(new, |f| f.key))
            .is_some_and(|answer| answer.0 == new));
        let obs = cache.observed.as_mut().unwrap();
        obs.set_accepted(&arena, new);
        obs.held = Held::Renewed;
        arena.release(new);
        if let Some(mark) = self.bookmarks.get_mut(&node).filter(|m| m.fragment == old) {
            mark.fragment = new;
        }
    }

    /// Whether the children in `measure`, an answer of `node`, hold what the run that made it
    /// asked. What stands in them can be of another width.
    fn holds_measured(&self, node: NodeKey, measure: FragmentId) -> bool {
        let arena = &self.arena;
        arena.with(measure, |f| {
            f.children.iter().all(|placed| {
                let (child, space) = arena.with(placed.fragment, |f| (f.node, f.key.0));
                let asked = |entry: &ObservedEntry| {
                    matches!(*entry, ObservedEntry::Box(_, _, asked, id) if asked.space(arena, id) == space)
                };
                let obs = self.caches.observation(&child);
                child.is_anonymous_text()
                    || obs.filter(|obs| obs.parent() == Some(node)).is_some_and(|obs| {
                        let standing = &obs.questions.as_slice()[..obs.standing.into()];
                        standing.iter().any(asked)
                    })
            })
        })
    }

    /// `layout` with what each child now answers to the same question, for the caller to
    /// release. `None` where a child has no such answer.
    fn renewed(
        &mut self,
        tree: &dyn LayoutTree,
        layout: FragmentId,
        left: &mut usize,
    ) -> Option<FragmentId> {
        let arena = self.arena.clone();
        // Each box inside is renewed in here, on the stack of an app, so the rest is copied after.
        let mut children = arena.with(layout, |f| {
            *left = left.checked_sub(16 + f.children.len())?;
            let stands = f.key.1 == tree.epoch(f.node) && f.provisional.is_none();
            stands.then(|| f.children.clone())
        })?;
        let mut changed = false;
        for i in 0..children.len() {
            let placed = *children.get(i).unwrap();
            let (child, space) = arena.with(placed.fragment, |f| (f.node, f.key.0));
            let Some(obs) = self.caches.observation(&child) else {
                continue;
            };
            if obs.held.below() && !self.renew_within(tree, child, left) {
                return None;
            }
            let cache = self.caches.get(&child)?;
            let accepted = cache.observed.as_ref()?.accepted()?;
            if accepted == placed.fragment {
                continue;
            }
            let key = (space, tree.epoch(child));
            let fragment = if arena.with(accepted, |f| f.key == key && f.index == 0) {
                accepted
            } else {
                let solver = tree.style(child).display.child_solver();
                cache.lookup(solver, CacheKind::Layout, key)?.0
            };
            if fragment != placed.fragment {
                changed = true;
                *left = left.checked_sub(16)?;
                let placed = PlacedChild { fragment, ..placed };
                children.replace(&arena, i, placed);
            }
        }
        Some(if changed {
            arena.insert_with_children(layout, children)
        } else {
            arena.retain(layout);
            layout
        })
    }
}

impl<T: LayoutTree> crate::job::Asking<'_, T> {
    /// Record an answer observed by `caller` (or layout root when `None`) for `node`.
    #[inline(never)]
    pub(crate) fn record_observation(
        &mut self,
        caller: Option<&Caller>,
        node: NodeKey,
        solver: Solver,
        kind: CacheInput,
        answer: FrameAnswer,
        node_run: Option<u64>,
    ) {
        let reads = Reads::Answer;
        self.record_observation_inner(caller, node, solver, kind, answer, node_run, reads);
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_observation_inner(
        &mut self,
        caller: Option<&Caller>,
        node: NodeKey,
        solver: Solver,
        kind: CacheInput,
        answer: FrameAnswer,
        node_run: Option<u64>,
        reads: Reads,
    ) {
        if node.is_anonymous_text() {
            return;
        }
        if caller.is_some_and(|c| c.node == node) {
            // A box with columns asks for the layout of its own content. No record names it.
            if matches!(kind, CacheInput::Box(..)) {
                self.state.txn.note_cached(node);
            }
            return;
        }
        #[cfg(debug_assertions)]
        if let FrameAnswer::Layout(id) = answer {
            self.assert_not_forgotten(node, id);
        }
        // Fast path for unchanged siblings during a parent re-run: match questions in order
        // and advance `(parent_epoch, parent_run)` via `TxnUndo::ObservedHeader` once all
        // match, avoiding `ObservedNode` cloning and arena refcount churn.
        if node_run.is_none() && reads != Reads::More {
            if let Some(caller) = caller {
                let &Caller {
                    solver: parent_solver,
                    epoch: parent_epoch,
                    run: parent_run,
                    ..
                } = caller;
                if !caller.measuring
                    && parent_solver != Solver::Columns
                    && !has_no_record(parent_solver, self.tree.style(node))
                {
                    let serial_unchanged = match (kind, answer) {
                        (CacheInput::Box(CacheKind::Layout, _, _), FrameAnswer::Layout(frag)) => {
                            !self
                                .state
                                .bookmarks
                                .get(&node)
                                .is_some_and(|m| m.fragment == frag)
                                && (self.state.txn.isolated.is_empty()
                                    || !self.state.txn.isolated.contains_key(&node))
                        }
                        _ => true,
                    };
                    if serial_unchanged {
                        let matches_entry = |entry: &ObservedEntry| {
                            entry.solver() == solver
                                && match (kind, answer, entry) {
                                    (
                                        CacheInput::Box(ck, space, _),
                                        FrameAnswer::Layout(frag),
                                        ObservedEntry::Box(ok, _, os, of),
                                    ) => {
                                        *ok == ck
                                            && *of == frag
                                            && os.space(&self.state.arena, frag) == space
                                    }
                                    (
                                        CacheInput::Intrinsic(input),
                                        FrameAnswer::Intrinsic(sizes),
                                        ObservedEntry::Intrinsic(_, ia),
                                    ) if reads == Reads::Answer => {
                                        ia.input.matches(solver, input) && ia.sizes == sizes
                                    }
                                    (
                                        CacheInput::Intrinsic(input),
                                        FrameAnswer::Intrinsic(sizes),
                                        ObservedEntry::Allows(_, ia),
                                    ) if reads == Reads::Limits => {
                                        ia.input.matches(solver, input) && within(ia.sizes, sizes)
                                    }
                                    _ => false,
                                }
                        };
                        if let Some(obs) = self.state.caches.observation_mut(&node) {
                            let qs = obs.questions.as_slice();
                            let pending = self.state.txn.pending_obs.get(&node);
                            let kept = obs.kept_for(caller, pending);
                            let asked_again = |asked: &[ObservedEntry], accepted| {
                                let layout = matches!(kind, CacheInput::Box(CacheKind::Layout, ..));
                                asked.iter().any(|e| {
                                    matches_entry(e) && (!layout || e.layout() == accepted)
                                })
                            };
                            if obs.parent() == Some(caller.node)
                                && obs.missed == Missed::Nothing
                                && obs.standing == 0
                                && !qs.is_empty()
                                && !kept.replaced
                                && last_layout(qs).is_none_or(|id| obs.accepted() == Some(id))
                            {
                                if pending.is_none() && kept.same_run {
                                    if asked_again(qs, obs.accepted()) {
                                        return;
                                    }
                                } else {
                                    // Of a pending run, or none.
                                    let matched = pending.map_or(0, |_| kept.questions);
                                    if matched < qs.len() && matches_entry(&qs[matched]) {
                                        let next = matched + 1;
                                        if next == qs.len() {
                                            let old_epoch = obs.parent_epoch;
                                            let old_run = obs.parent_run;
                                            obs.parent_epoch = parent_epoch;
                                            obs.parent_run = parent_run;
                                            if matched > 0 {
                                                self.state.txn.pending_obs.remove(&node);
                                            }
                                            if self.state.txn.saves_observed_field(node) {
                                                self.state.txn.undo.push(TxnUndo::ObservedHeader {
                                                    key: node,
                                                    parent_epoch: old_epoch,
                                                    parent_run: old_run,
                                                });
                                            }
                                            return;
                                        }
                                        // The run that waits joins this one after the turn, when
                                        // nobody knows any more what was only asked again.
                                        if !self.state.deferred.beside_waiting {
                                            self.state.txn.pending_obs.insert(
                                                node,
                                                (parent_epoch, parent_run, next as u8),
                                            );
                                            return;
                                        }
                                    } else if asked_again(
                                        &qs[..matched],
                                        last_layout(&qs[..matched]),
                                    ) {
                                        return;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        let first = self.state.txn.saves_observed(node);
        let mut earlier = None;
        if first {
            if let Some(obs) = self.state.caches.observation(&node) {
                earlier = Some(Box::new(obs.without_questions(&self.state.arena)));
            }
        }
        let pending = self.state.txn.pending_obs.remove(&node);
        let layout = match (kind, answer) {
            (
                CacheInput::Box(ck @ (CacheKind::Layout | CacheKind::MeasuredByLayout), ..),
                FrameAnswer::Layout(id),
            ) => Some((id, ck == CacheKind::Layout)),
            _ => None,
        };
        // A run of the box has asked its children again.
        if layout.is_some() && node_run.is_some() && !self.state.txn.isolated.is_empty() {
            self.state.txn.isolated.remove(&node);
        }
        // The run that made the layout, where it is known.
        let made = layout
            .and_then(|(id, _)| node_run.or_else(|| self.state.saved_by(self.tree, node, id)));
        let arena = &self.state.arena;
        let tree = &self.tree;
        let obs = self
            .state
            .caches
            .cache_for(&self.state.arena, node)
            .observed
            .get_or_insert_with(Box::default);
        let kept = caller.map(|caller| obs.kept_for(caller, pending));
        let left = kept.as_ref().map_or(0, |kept| kept.questions);
        let had =
            left > 0 && (obs.questions.as_slice()[..left].iter()).any(|e| e.layout().is_some());
        if left == 0 {
            obs.flags &= !WIDTHS;
        }
        let mut mixed = had && obs.mixed();
        // A measuring frame that asks again after the layout does not place the box.
        let again = caller.is_some_and(|caller| caller.measuring)
            && last_layout(&obs.questions.as_slice()[left.min(obs.standing.into())..left])
                .is_some();
        if let Some((id, placed)) = layout.map(|(id, placed)| (id, placed && !again)) {
            let made = made.or_else(|| obs.made(id).then_some(obs.run_serial));
            if node_run.is_some() && obs.held.below() {
                obs.held = Held::Renewed;
            }
            mixed |= made.is_none_or(|run| run != obs.run_serial && (had || !placed));
            if placed {
                let serial = made.unwrap_or_else(|| {
                    self.state.pass_serial = self.state.pass_serial.wrapping_add(1).max(1);
                    self.state.pass_serial
                });
                obs.set_run(serial, made.is_some());
            }
        }
        obs.set_mixed(mixed);
        if first {
            if let Some(earlier) = &mut earlier {
                if left == 0 {
                    obs.standing = 0;
                    core::mem::swap(&mut earlier.questions, &mut obs.questions);
                } else {
                    for entry in obs.questions.iter() {
                        entry.retain(arena);
                    }
                    earlier.questions = obs.questions.clone();
                }
            }
            let undo = TxnUndo::Observed {
                key: node,
                old: earlier,
            };
            self.state.txn.undo.push(undo);
        }
        match caller {
            None => {
                obs.set_parent(None);
                obs.parent_epoch = Epoch(0);
                obs.parent_run = 0;
                obs.clear_questions(arena);
                obs.missed = Missed::Nothing;
                if let FrameAnswer::Layout(frag) = answer {
                    obs.set_accepted(arena, frag);
                }
            }
            Some(&Caller {
                node: parent,
                solver: parent_solver,
                epoch: parent_epoch,
                run: parent_run,
                measuring: stands,
                ..
            }) => {
                let Kept {
                    same_run, replaced, ..
                } = kept.expect("of the caller");
                let same_epoch = obs.parent() == Some(parent)
                    && pending.map_or(obs.parent_epoch, |p| p.0) == parent_epoch;
                if first || !same_epoch {
                    obs.flags = obs.flags & !EARLIER | if same_epoch { EARLIER } else { 0 };
                }
                if !obs.questions.is_empty() && left < obs.questions.len() {
                    obs.questions.drain_from(left, arena);
                    obs.standing = obs.standing.min(left as u8);
                    // What the parent asked for last is the last layout left.
                    if let Some(id) = last_layout(obs.questions.as_slice()).filter(|_| !mixed) {
                        obs.set_accepted(arena, id);
                    }
                }
                if let Some((_, run, _)) = pending {
                    obs.parent_run = run;
                }
                if !same_run && !(stands && same_epoch) {
                    obs.parent_run = parent_run;
                    if !(same_epoch && obs.missed == Missed::Standing) {
                        obs.missed = Missed::Nothing;
                    }
                }
                if replaced && obs.missed == Missed::Nothing {
                    obs.missed = Missed::Asked;
                }
                obs.set_parent(Some(parent));
                obs.parent_epoch = parent_epoch;
                let style = tree.style(node);
                if reads == Reads::More
                    || parent_solver == Solver::Columns
                    || has_no_record(parent_solver, style)
                {
                    obs.miss(false);
                }
                if let (CacheInput::Box(CacheKind::Layout, _, _), FrameAnswer::Layout(frag)) =
                    (kind, answer)
                {
                    if !again {
                        obs.set_accepted(arena, frag);
                    }
                }
                if obs.missed != Missed::Nothing {
                    obs.miss(stands);
                    return;
                }
                // Limits as strict as the ones needed now stand for them.
                let covers = |strict: &IntrinsicAnswer| match answer {
                    FrameAnswer::Intrinsic(limits) => within(strict.sizes, limits),
                    _ => false,
                };
                let asked = obs.questions.as_slice();
                let already = asked.iter().position(|a| match (kind, a) {
                    (CacheInput::Box(ck, sp, _), ObservedEntry::Box(ak, s, asp, of)) => {
                        *s == solver && *ak == ck && asp.space(arena, *of) == sp
                    }
                    (CacheInput::Intrinsic(inp), ObservedEntry::Intrinsic(s, ia))
                        if reads == Reads::Answer =>
                    {
                        *s == solver && ia.input.matches(solver, inp)
                    }
                    (CacheInput::Intrinsic(inp), ObservedEntry::Allows(s, ia))
                        if reads == Reads::Limits =>
                    {
                        *s == solver && ia.input.matches(solver, inp) && covers(ia)
                    }
                    _ => false,
                });
                let at = already.unwrap_or(asked.len());
                let earlier = already.is_none() && obs.flags & EARLIER != 0;
                if at >= if earlier { MAX_LATER } else { MAX_QUESTIONS } {
                    obs.miss(stands);
                    return;
                }
                #[cfg(debug_assertions)]
                for (i, old) in asked.iter().enumerate() {
                    if i == at {
                        old.assert_same(arena, node, kind, answer);
                    }
                    old.assert_allowed(node, kind, answer, reads == Reads::Limits);
                }
                let unchanged = match (asked.get(at), answer) {
                    (Some(ObservedEntry::Box(_, _, _, old)), FrameAnswer::Layout(f)) => *old == f,
                    (Some(ObservedEntry::Intrinsic(_, old)), FrameAnswer::Intrinsic(s)) => {
                        old.sizes == s
                    }
                    (Some(ObservedEntry::Allows(..)), _) => true,
                    _ => false,
                };
                if !unchanged {
                    let entry = match (kind, answer) {
                        (CacheInput::Box(ck, sp, _), FrameAnswer::Layout(f)) => {
                            arena.retain(f);
                            ObservedEntry::Box(ck, solver, Asked::new(arena, sp, f), f)
                        }
                        (CacheInput::Intrinsic(input), FrameAnswer::Intrinsic(sizes)) => {
                            let answer =
                                alloc::rc::Rc::new(IntrinsicAnswer::new(solver, input, sizes));
                            match reads {
                                Reads::Limits => ObservedEntry::Allows(solver, answer),
                                _ => ObservedEntry::Intrinsic(solver, answer),
                            }
                        }
                        _ => return,
                    };
                    if let Some(idx) = already {
                        obs.questions.replace_at(idx, entry).release(arena);
                    } else {
                        obs.questions.push(entry);
                        if earlier && !self.state.any_widths {
                            self.state.any_widths = obs.asked_at_several_widths(arena);
                        }
                    }
                }
                if stands && at >= usize::from(obs.standing) {
                    obs.questions.move_to(at, usize::from(obs.standing));
                    obs.standing += 1;
                    self.state.any_standing = true;
                    self.state.stands_anew = true;
                }
            }
        }
    }
}
