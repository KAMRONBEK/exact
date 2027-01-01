//! A scene transition between two immutable roots in the same arena.
use crate::no_std_collections::HashMap;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::*;
use alloc::collections::BinaryHeap;
pub type SceneKey = (NodeKey, u32);
fn key(f: &Fragment) -> SceneKey {
    (f.node, f.index)
}
#[inline(always)]
fn frag(store: &crate::fragment::Storage, id: FragmentId) -> &Fragment {
    &store.fragments.get(&id).expect("unknown fragment").0
}

#[inline(always)]
fn resolve_old<'a>(
    store: &'a crate::fragment::Storage,
    patches: &mut Option<DiffOverrides<'_>>,
    mut fid: FragmentId,
) -> (FragmentId, &'a Fragment) {
    let mut f = frag(store, fid);
    if let Some(ov) = patches.as_mut() {
        if let Some(live_id) = boundary_patch(ov.live, f) {
            ov.consumed.push(f.node);
            fid = live_id;
            f = frag(store, fid);
        }
    }
    (fid, f)
}

fn insert(f: (FragmentId, &Fragment), placement: Placement) -> ReceiptOp {
    ReceiptOp::Insert {
        key: key(f.1),
        shown: ShownBox::from(f),
        placement,
    }
}

fn place(parent: SceneKey, child: &PlacedChild) -> Placement {
    Placement {
        parent: Some(parent),
        offset: child.offset,
    }
}

#[inline(never)]
fn emit_fresh_tree(
    store: &crate::fragment::Storage,
    root: FragmentId,
    budget: &mut Budget,
) -> Option<LayoutReceipt> {
    if !is_direct(store, budget) {
        return None;
    }
    let mut ops = Vec::with_capacity(store.fragments.len());
    let mut stack = Vec::with_capacity(16);
    let mut at = (frag(store, root), 0);
    ops.push(insert((root, at.0), Placement::default()));
    loop {
        let (parent, next) = at;
        if let Some(child) = parent.children.get(next) {
            at.1 += 1;
            let f = frag(store, child.fragment);
            let place = place(key(parent), child);
            ops.push(insert((child.fragment, f), place));
            if !f.children.is_empty() {
                stack.push(core::mem::replace(&mut at, (f, 0)));
            }
        } else if let Some(next) = stack.pop() {
            at = next;
        } else {
            break;
        }
    }
    budget.charge(ops.len().div_ceil(256) as u32);
    Some(LayoutReceipt {
        base_root: None,
        new_root: root,
        ops,
    })
}

#[inline(always)]
fn geometry_eq(a: &Fragment, b: &Fragment) -> bool {
    a.size == b.size
        && a.overflow == b.overflow
        && a.padding == b.padding
        && a.border == b.border
        && a.lines == b.lines
        && a.baselines == b.baselines
        && a.scroll == b.scroll
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Geometry {
    pub size: LayoutSize,
    pub overflow: LayoutRect,
    pub scroll: Option<alloc::rc::Rc<ScrollGeometry>>,
    pub padding: LayoutSides,
    pub border: LayoutSides,
    pub lines: Option<LinesId>,
    pub baselines: Baselines,
}
impl From<&Fragment> for Geometry {
    fn from(f: &Fragment) -> Self {
        Self {
            size: f.size,
            overflow: f.overflow,
            scroll: f.scroll.clone(),
            padding: f.padding,
            border: f.border,
            lines: f.lines,
            baselines: f.baselines,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    pub parent: Option<SceneKey>,
    pub offset: LayoutPoint,
}
/// What a receipt says of a box. A page's first layout has one of these for each box, so it holds
/// only what a host reads of all of them. `layout` has the rest. The next flush of the turn can
/// free it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShownBox {
    pub layout: FragmentId,
    pub size: LayoutSize,
    /// Its bottom edge, where the box has none.
    pub first_baseline: LayoutUnit,
    /// Whether it has padding or a border.
    pub has_edges: bool,
    pub scrolls_or_has_lines: bool,
}
impl From<(FragmentId, &Fragment)> for ShownBox {
    #[inline]
    fn from((layout, f): (FragmentId, &Fragment)) -> Self {
        let sides = |s: LayoutSides| s.top.raw() | s.right.raw() | s.bottom.raw() | s.left.raw();
        Self {
            layout,
            size: f.size,
            first_baseline: f.baselines.first.unwrap_or(f.size.height),
            has_edges: sides(f.padding) | sides(f.border) != 0,
            scrolls_or_has_lines: f.scroll.is_some() || f.lines.is_some(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneRecord {
    pub geometry: Geometry,
    pub placement: Placement,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceiptOp {
    Insert {
        key: SceneKey,
        shown: ShownBox,
        placement: Placement,
    },
    Update {
        key: SceneKey,
        shown: ShownBox,
    },
    /// Re-place a box relative to its parent's border box.
    Replace {
        key: SceneKey,
        parent: Option<SceneKey>,
        offset: LayoutPoint,
    },
    Remove {
        key: SceneKey,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutReceipt {
    pub base_root: Option<FragmentId>,
    pub new_root: FragmentId,
    pub ops: Vec<ReceiptOp>,
}
/// The receipts of one revalidation. A layout can make a receipt for each box, so a long list
/// goes to the arena, which frees one receipt a step: when its holder has applied it, and when a
/// revalidation is abandoned.
#[derive(Default)]
pub struct Receipts {
    list: Vec<(NodeKey, bool, LayoutReceipt)>,
    /// The arena of the fragments the receipts name, given with the first of them.
    arena: Option<FragmentArena>,
}
impl Receipts {
    /// Adds a receipt with `queued` boxes still to revalidate. Each of those yields at
    /// most one receipt, so the list takes its room with its first receipt and no later
    /// one moves those before it.
    pub(crate) fn receive(
        &mut self,
        arena: &FragmentArena,
        queued: usize,
        receipt: (NodeKey, bool, LayoutReceipt),
    ) {
        if self.list.len() == self.list.capacity() {
            self.list.reserve_exact(queued + 1);
        }
        self.arena.get_or_insert_with(|| arena.clone());
        self.list.push(receipt);
    }
}
impl core::ops::Deref for Receipts {
    type Target = [(NodeKey, bool, LayoutReceipt)];
    fn deref(&self) -> &Self::Target {
        &self.list
    }
}
impl core::fmt::Debug for Receipts {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.list.fmt(f)
    }
}
impl Drop for Receipts {
    fn drop(&mut self) {
        if let Some(arena) = &self.arena {
            arena.retire_list(core::mem::take(&mut self.list));
        }
    }
}
#[derive(Clone, Copy)]
struct Visit {
    id: FragmentId,
    place: Placement,
}
/// What the old tree and the new one have, in this order.
type Sides<T> = [Option<T>; 2];
#[derive(Clone, Copy)]
struct Edge {
    visit: Visit,
    side: usize,
}

// A moving window can leave a few edges on widely separated pages. Keep
// those together, then switch once to indexed lookup for a wider change.
struct Unmatched {
    table: EdgeTable,
    // Parents are allocated after their children. Expand unmatched parents first so a
    // reparented subtree can meet its other incoming edge before either side walks it.
    by_id: BinaryHeap<(FragmentId, SceneKey)>,
    counts: [usize; 2],
}

enum EdgeTable {
    Small(Vec<(SceneKey, Edge)>),
    Paged { pages: Pages<Edge>, changes: usize },
}
impl Default for Unmatched {
    fn default() -> Self {
        Self {
            table: EdgeTable::Small(Vec::new()),
            by_id: BinaryHeap::new(),
            counts: [0; 2],
        }
    }
}
impl Unmatched {
    const LIMIT: usize = 32;

    // At the first growth of the vector, one shared page already gives
    // direct lookup. Keep the buffer for keys spread across pages.
    fn compact(entries: &[(SceneKey, Edge)], key: SceneKey) -> bool {
        use crate::pages::PageKey;
        entries.len() < Self::LIMIT
            && (entries.len() != 4
                || entries
                    .iter()
                    .any(|(k, _)| k.slot() >> 8 != key.slot() >> 8))
    }

    // A small shift can match every edge during the walk. Order only
    // the survivors, before expanding the first one or moving to pages.
    fn index(by_id: &mut BinaryHeap<(FragmentId, SceneKey)>, entries: &[(SceneKey, Edge)]) {
        if by_id.is_empty() {
            by_id.extend(entries.iter().map(|(key, edge)| (edge.visit.id, *key)));
        }
    }

    #[inline(always)]
    fn insert(&mut self, key: SceneKey, edge: Edge) {
        self.counts[edge.side] += 1;
        match &mut self.table {
            EdgeTable::Small(entries) if Self::compact(entries, key) => {
                entries.push((key, edge));
                if self.by_id.is_empty() {
                    return;
                }
            }
            EdgeTable::Small(entries) => {
                Self::index(&mut self.by_id, entries);
                let mut pages = Pages::default();
                for (k, v) in entries.drain(..) {
                    pages.insert_fresh(k, v);
                }
                pages.insert_fresh(key, edge);
                self.table = EdgeTable::Paged {
                    changes: pages.page_count(),
                    pages,
                };
            }
            EdgeTable::Paged { pages, changes } => {
                let before = pages.page_count();
                pages.insert_fresh(key, edge);
                *changes += pages.page_count() - before;
            }
        }
        self.by_id.push((edge.visit.id, key));
    }

    fn next_edge(&mut self) -> Option<Sides<Visit>> {
        if let EdgeTable::Small(entries) = &self.table {
            Self::index(&mut self.by_id, entries);
        }
        // Its opposite may already have matched it. A stale heap entry
        // consumes one visit, just as expanding a live edge does.
        let (id, key) = self.by_id.pop()?;
        self.take(key, Some(id))
    }

    #[inline(always)]
    fn take(&mut self, key: SceneKey, expected: Option<FragmentId>) -> Option<Sides<Visit>> {
        let matches = |edge: &Edge| expected.is_none_or(|id| edge.visit.id == id);
        let edge = match &mut self.table {
            EdgeTable::Small(entries) => {
                let i = entries.iter().position(|(k, e)| *k == key && matches(e))?;
                entries.swap_remove(i).1
            }
            EdgeTable::Paged { pages, changes } => {
                let before = pages.page_count();
                let edge = pages.remove_if(&key, matches)?;
                *changes += before - pages.page_count();
                edge
            }
        };
        self.counts[edge.side] -= 1;
        let mut pair = [None; 2];
        pair[edge.side] = Some(edge.visit);
        Some(pair)
    }

    fn take_page_changes(&mut self) -> usize {
        match &mut self.table {
            EdgeTable::Small(_) => 0,
            EdgeTable::Paged { changes, .. } => core::mem::take(changes),
        }
    }

    fn len(&self) -> usize {
        match &self.table {
            EdgeTable::Small(entries) => entries.len(),
            EdgeTable::Paged { pages, .. } => pages.len(),
        }
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn retire(self, arena: &FragmentArena) {
        if let EdgeTable::Paged { pages, .. } = self.table {
            pages.retire(arena);
        }
    }

    #[cfg(test)]
    fn directory_chunks(&self) -> usize {
        match &self.table {
            EdgeTable::Small(_) => 0,
            EdgeTable::Paged { pages, .. } => pages.directory_chunks(),
        }
    }
}

pub(crate) struct Children {
    ids: Sides<FragmentId>,
    at: Aligned,
}
/// Where the walk of two lists is.
#[derive(Clone, Copy)]
struct Aligned {
    /// The next child of each.
    next: [usize; 2],
    /// How many of those each has before one that the other has too. At most one has any.
    alone: [usize; 2],
    /// How far ahead such a child is looked for.
    reach: usize,
}
impl Aligned {
    const REACH: usize = 2 * CHUNK_SIZE;
    const START: Self = Self {
        next: [0; 2],
        alone: [0; 2],
        reach: Self::REACH,
    };

    /// At two different boxes: looks ahead in each list for the one that the other list has here.
    /// Lists in quite another order soon stop that, as each search without a find halves the next.
    #[cold]
    #[inline(never)]
    fn look_ahead(&mut self, lists: [&ChildList; 2]) {
        let [old, new] = self.next;
        let id = |side: usize, at| lists[side].get(at).map(|c: &PlacedChild| c.fragment);
        let (first, other) = (id(0, old), id(1, new));
        for n in 1..=self.reach {
            if id(0, old + n) == other {
                self.alone[0] = n;
            } else if id(1, new + n) == first {
                self.alone[1] = n;
            } else {
                continue;
            }
            self.reach = Self::REACH;
            return;
        }
        self.reach /= 2;
    }
}
/// The boundaries patched since the fragments being compared were made: the live
/// fragment of each, and for each node above one how many lie below it. Lent by the
/// job for one comparison, so a comparison costs what it visits, not what is patched.
struct DiffOverrides<'a> {
    live: &'a PatchedLive,
    above: &'a Pages<u32>,
    consumed: &'a mut Vec<NodeKey>,
}
pub(crate) type PatchedLive = Pages<(FragmentId, Vec<NodeKey>)>;

fn boundary_patch(live: &PatchedLive, fragment: &Fragment) -> Option<FragmentId> {
    if fragment.index != 0 {
        return None;
    }
    live.get(&fragment.node).map(|entry| entry.0)
}

impl<T: LayoutTree> LayoutJob<T> {
    /// Follow a child edge during a walk of the committed layout. A boundary
    /// can publish a new subtree while its parent keeps the same placement.
    /// The job retains ownership of the returned fragment.
    pub fn published_child(&self, child: FragmentId) -> FragmentId {
        let live = &self.state.patched_live;
        if live.is_empty() {
            return child;
        }
        self.arena()
            .with(child, |f| boundary_patch(live, f))
            .unwrap_or(child)
    }
}

/// Growing the receipt moves at most a chunk. Once its length is known, each
/// remaining charge copies one chunk into the flat public receipt.
#[derive(Default)]
struct Operations {
    chunks: Vec<Vec<ReceiptOp>>,
    tail: Vec<ReceiptOp>,
    collected: Vec<ReceiptOp>,
    next: usize,
    /// The charge pays for the whole comparison, and `tail` takes every operation.
    direct: bool,
}
impl Operations {
    const CHUNK: usize = 128;

    #[inline]
    fn push(&mut self, op: ReceiptOp) {
        if !self.direct && self.tail.len() == Self::CHUNK {
            self.chunks.push(core::mem::replace(
                &mut self.tail,
                Vec::with_capacity(Self::CHUNK),
            ));
        }
        self.tail.push(op);
    }

    #[inline]
    fn move_child(&mut self, key: SceneKey, from: Placement, to: Placement) {
        if from.parent != to.parent || from.offset != to.offset {
            self.push(ReceiptOp::Replace {
                key,
                parent: to.parent,
                offset: to.offset,
            });
        }
    }

    fn collect_one(&mut self) -> Option<Vec<ReceiptOp>> {
        if self.chunks.is_empty() {
            return Some(core::mem::take(&mut self.tail));
        }
        if self.next == 0 {
            self.collected
                .reserve_exact(self.chunks.len() * Self::CHUNK + self.tail.len());
        }
        if let Some(chunk) = self.chunks.get_mut(self.next) {
            self.collected.append(&mut core::mem::take(chunk));
            self.next += 1;
            return None;
        }
        self.collected.append(&mut self.tail);
        Some(core::mem::take(&mut self.collected))
    }
}

/// Two boxes without a partner at one place of their parents' lists.
type Unpaired = Sides<(SceneKey, Visit)>;

fn unpaired((id, f): (FragmentId, &Fragment), place: Placement) -> (SceneKey, Visit) {
    (key(f), Visit { id, place })
}

#[inline(always)]
fn patched_below(patches: &Option<DiffOverrides<'_>>, f: &Fragment) -> bool {
    let patches = patches.as_ref();
    patches.is_some_and(|ov| ov.above.contains_key(&f.node))
}

/// Whether `budget` pays for a charge for each of the arena's fragments.
fn is_direct(store: &crate::fragment::Storage, budget: &Budget) -> bool {
    budget.remaining >= 64 && budget.remaining as usize >= store.fragments.len()
}

/// Compares one box of both trees. Answers whether the boxes below it can differ.
#[inline(always)]
fn compare_box(
    old: (FragmentId, &Fragment),
    new: (FragmentId, &Fragment),
    patches: &Option<DiffOverrides<'_>>,
    ops: &mut Operations,
) -> bool {
    if old.0 == new.0 {
        return !new.1.children.is_empty() && patched_below(patches, new.1);
    }
    if !geometry_eq(old.1, new.1) {
        ops.push(ReceiptOp::Update {
            key: key(new.1),
            shown: ShownBox::from(new),
        });
    }
    !old.1.children.is_empty() || !new.1.children.is_empty()
}

/// One charge of a comparison: `room` is how many children it still visits.
struct Walk<'a, 'b> {
    store: &'a crate::fragment::Storage,
    patches: &'a mut Option<DiffOverrides<'b>>,
    ops: &'a mut Operations,
    lists: &'a mut Vec<Children>,
    room: usize,
}
impl<'a> Walk<'a, '_> {
    /// Compares aligned children, each with all below it, up to the first two that are different
    /// boxes. `plain`: equal entries hold equal boxes.
    #[inline(always)]
    fn pairs(
        &mut self,
        [olds, news]: [&[PlacedChild]; 2],
        (parent, plain): (SceneKey, bool),
        lists: [&ChildList; 2],
        at: &mut Aligned,
    ) -> Unpaired {
        let (start, mut seen) = (at.next, 0);
        for (o, n) in olds.iter().zip(news) {
            if self.room == 0 {
                break;
            }
            self.room -= 1;
            let ordinals = start.map(|first| first + seen);
            seen += 1;
            if !(plain && o == n) {
                let old = resolve_old(self.store, self.patches, o.fragment);
                let new = if n.fragment == old.0 {
                    old
                } else {
                    (n.fragment, frag(self.store, n.fragment))
                };
                let from = place(parent, o);
                let to = place(parent, n);
                if key(old.1) != key(new.1) {
                    at.next = ordinals;
                    at.look_ahead(lists);
                    if at.alone != [0; 2] {
                        return [None, None];
                    }
                    at.next = ordinals.map(|n| n + 1);
                    return [Some(unpaired(old, from)), Some(unpaired(new, to))];
                }
                self.ops.move_child(key(new.1), from, to);
                if compare_box(old, new, self.patches, self.ops) {
                    let below = self.below(old, new, Aligned::START);
                    if !matches!(below, [None, None]) {
                        at.next = ordinals.map(|n| n + 1);
                        return below;
                    }
                }
            }
        }
        at.next = start.map(|first| first + seen);
        [None, None]
    }

    /// Compares the children of a box from `at` on, each with all below it, up to the
    /// first place where the two lists hold different boxes. `lists` takes what is left.
    fn below(
        &mut self,
        old: (FragmentId, &'a Fragment),
        new: (FragmentId, &'a Fragment),
        mut at: Aligned,
    ) -> Unpaired {
        let lists = [&old.1.children, &new.1.children];
        let [before, after] = lists;
        let plain = !patched_below(self.patches, old.1);
        let (depth, parent) = (self.lists.len(), key(new.1));
        let mut found = [None, None];
        let few = before.inline_slice().zip(after.inline_slice());
        if let Some((olds, news)) = few.filter(|(a, b)| a.len() == b.len() && at.next == [0; 2]) {
            found = self.pairs([olds, news], (parent, plain), lists, &mut at);
        }
        let lens = lists.map(ChildList::len);
        let shares = plain && lens[0].max(lens[1]) > crate::child_list::INLINE_LIST_CAP;
        while at.next != lens && self.room > 0 && matches!(found, [None, None]) {
            let same_place = at.next[0] == at.next[1];
            let [olds, news] = [0, 1].map(|side| {
                let chunk = lists[side].chunk_slice(at.next[side] / CHUNK_SIZE);
                chunk.get(at.next[side] % CHUNK_SIZE..).unwrap_or(&[])
            });
            let side = if at.alone[0] > 0 || news.is_empty() {
                0
            } else if at.alone[1] > 0 || olds.is_empty() {
                1
            } else {
                let chunk = at.next[0] / CHUNK_SIZE;
                if shares
                    && same_place
                    && at.next[0] % CHUNK_SIZE == 0
                    && before.chunk_ptr_eq(after, chunk)
                {
                    at.next = at.next.map(|n| n + olds.len());
                    self.room -= 1;
                } else {
                    found = self.pairs([olds, news], (parent, plain), lists, &mut at);
                }
                continue;
            };
            let child = [olds, news][side].first().unwrap();
            let box_of = if side == 0 {
                resolve_old(self.store, self.patches, child.fragment)
            } else {
                (child.fragment, frag(self.store, child.fragment))
            };
            found[side] = Some(unpaired(box_of, place(parent, child)));
            at.next[side] += 1;
            at.alone[side] = at.alone[side].saturating_sub(1);
            self.room -= 1;
        }
        if at.next != lens {
            // Under what the boxes below left, which is compared before it.
            let rest = Children {
                ids: [Some(old.0), Some(new.0)],
                at,
            };
            self.lists.insert(depth, rest);
        }
        found
    }
}

pub struct ReceiptDiffJob {
    arena: FragmentArena,
    base: Option<FragmentId>,
    root: FragmentId,
    ops: Operations,
    started: bool,
    lists: Vec<Children>,
    unmatched: Unmatched,
    finished: bool,
}
impl ReceiptDiffJob {
    pub fn new(arena: &FragmentArena, base: Option<FragmentId>, root: FragmentId) -> Self {
        if let Some(id) = base {
            arena.retain(id)
        }
        arena.retain(root);
        Self {
            arena: arena.clone(),
            base,
            root,
            ops: Operations::default(),
            started: false,
            lists: core::mem::take(&mut arena.store.borrow_mut().receipt_walk),
            unmatched: Unmatched::default(),
            finished: false,
        }
    }
    /// Compare against the current boundary replacements, borrowing them in place. `resized`
    /// is for a new width of a root, which changes about as many boxes as the last one did:
    /// the receipt starts with the room that one needed.
    pub(crate) async fn diff_with_patches(
        arena: &FragmentArena,
        base: Option<FragmentId>,
        root: FragmentId,
        live: &PatchedLive,
        above: &Pages<u32>,
        resized: bool,
        slices: &LayoutCheckpoints,
    ) -> (LayoutReceipt, Vec<NodeKey>) {
        let mut consumed = Vec::new();
        let mut patches = (!live.is_empty()).then_some(DiffOverrides {
            live,
            above,
            consumed: &mut consumed,
        });
        let first = slices
            .advance(|budget| {
                Some(Self::begin(
                    arena,
                    base,
                    root,
                    resized,
                    &mut patches,
                    budget,
                ))
            })
            .await;
        let receipt = match first {
            Ok(receipt) => receipt,
            Err(mut diff) => {
                slices
                    .advance(|budget| diff.step_patched(budget, &mut patches))
                    .await
            }
        };
        if resized {
            arena.store.borrow_mut().receipt_len = receipt.ops.len();
        }
        (receipt, consumed)
    }

    /// The first charge of a comparison, without a job; `Err` is the job for what it leaves.
    /// The job is boxed, as the future that waits on it is allocated in every turn.
    fn begin(
        arena: &FragmentArena,
        base: Option<FragmentId>,
        root: FragmentId,
        resized: bool,
        patches: &mut Option<DiffOverrides<'_>>,
        budget: &mut Budget,
    ) -> Result<LayoutReceipt, Box<Self>> {
        let store = arena.store.borrow();
        let Some(old) = base else {
            let fresh = patches
                .is_none()
                .then(|| emit_fresh_tree(&store, root, budget));
            drop(store);
            return fresh
                .flatten()
                .ok_or_else(|| Box::new(Self::new(arena, None, root)));
        };
        let (mut ops, mut lists) = (Operations::default(), Vec::new());
        ops.direct = is_direct(&store, budget);
        budget.charge(1);
        if resized {
            let most = if ops.direct {
                usize::MAX
            } else {
                Operations::CHUNK
            };
            ops.tail.reserve_exact(store.receipt_len.min(most));
        }
        let (old, new) = ((old, frag(&store, old)), (root, frag(&store, root)));
        let mut unpaired = [None, None];
        if compare_box(old, new, patches, &mut ops) {
            let mut walk = Walk {
                store: &store,
                patches,
                ops: &mut ops,
                lists: &mut lists,
                room: 256,
            };
            unpaired = walk.below(old, new, Aligned::START);
        }
        drop(store);
        let done = lists.is_empty() && ops.chunks.is_empty();
        if done && matches!(unpaired, [None, None]) {
            return Ok(LayoutReceipt {
                base_root: base,
                new_root: root,
                ops: ops.tail,
            });
        }
        let mut diff = Box::new(Self::new(arena, base, root));
        diff.started = true;
        diff.lists.append(&mut lists);
        diff.ops = ops;
        diff.meet(unpaired, &arena.store.borrow(), patches);
        Err(diff)
    }

    /// Compares each box with the one of the same key that waits, or lets it wait.
    fn meet(
        &mut self,
        boxes: Unpaired,
        store: &crate::fragment::Storage,
        patches: &mut Option<DiffOverrides<'_>>,
    ) {
        for (side, found) in boxes.into_iter().enumerate() {
            let Some((k, visit)) = found else { continue };
            if let Some(mut pair) = self.unmatched.take(k, None) {
                pair[side] = Some(visit);
                self.compare(pair, store, patches);
            } else {
                self.unmatched.insert(k, Edge { visit, side });
            }
        }
    }

    fn compare(
        &mut self,
        pair: Sides<Visit>,
        store: &crate::fragment::Storage,
        patches: &mut Option<DiffOverrides<'_>>,
    ) {
        let has_children = match pair {
            [Some(a), Some(b)] => {
                if a.id == b.id && a.place == b.place && patches.is_none() {
                    return;
                }
                let new = frag(store, b.id);
                let k = key(new);
                let old = if a.id == b.id {
                    new
                } else {
                    let prev = frag(store, a.id);
                    let old_key = key(prev);
                    if old_key != k {
                        return self.meet([Some((old_key, a)), Some((k, b))], store, patches);
                    }
                    prev
                };
                self.ops.move_child(k, a.place, b.place);
                compare_box((a.id, old), (b.id, new), patches, &mut self.ops)
            }
            [None, Some(b)] => {
                let f = frag(store, b.id);
                self.ops.push(insert((b.id, f), b.place));
                !f.children.is_empty()
            }
            [Some(a), None] => {
                let f = frag(store, a.id);
                self.ops.push(ReceiptOp::Remove { key: key(f) });
                !f.children.is_empty()
            }
            [None, None] => unreachable!(),
        };
        if has_children {
            self.lists.push(Children {
                ids: pair.map(|visit| visit.map(|v| v.id)),
                at: Aligned::START,
            });
        }
    }

    /// Visits the next child of a box that only the tree of `side` has.
    fn visit_one_sided(
        &mut self,
        (side, list): (usize, Children),
        store: &crate::fragment::Storage,
        patches: &mut Option<DiffOverrides<'_>>,
    ) {
        let (parent, idx) = (frag(store, list.ids[side].unwrap()), list.at.next[side]);
        let child = parent.children.get(idx).unwrap();
        if idx + 1 < parent.children.len() {
            let mut rest = list;
            rest.at.next[side] = idx + 1;
            self.lists.push(rest);
        }
        let found = if side == 0 {
            resolve_old(store, patches, child.fragment)
        } else {
            (child.fragment, frag(store, child.fragment))
        };
        let mut boxes = [None; 2];
        boxes[side] = Some(unpaired(found, place(key(parent), child)));
        // The lists below this one are of its side too: only a waiting box can be a partner.
        if self.unmatched.counts[1 - side] == 0 {
            self.compare(boxes.map(|b| b.map(|(_, visit)| visit)), store, patches);
        } else {
            self.meet(boxes, store, patches);
        }
    }

    fn step_diff_batch(
        &mut self,
        store: &crate::fragment::Storage,
        patches: &mut Option<DiffOverrides<'_>>,
        limit: usize,
    ) {
        if !core::mem::replace(&mut self.started, true) {
            let place = Placement::default();
            let roots = [self.base, Some(self.root)];
            self.compare(
                roots.map(|id| id.map(|id| Visit { id, place })),
                store,
                patches,
            );
        }
        let mut work = 0usize;
        while work < limit {
            // A list being walked is off the stack, and goes back with children left.
            let Some(list) = self.lists.pop() else {
                if self.unmatched.is_empty() {
                    break;
                }
                if let Some(pair) = self.unmatched.next_edge() {
                    self.compare(pair, store, patches);
                }
                work += 1 + 3 * self.unmatched.take_page_changes();
                continue;
            };
            if let [Some(old), Some(new)] = list.ids {
                let mut walk = Walk {
                    store,
                    patches,
                    ops: &mut self.ops,
                    lists: &mut self.lists,
                    room: limit - work,
                };
                let [old, new] = [old, new].map(|id| (id, frag(store, id)));
                let boxes = walk.below(old, new, list.at);
                work = limit - walk.room;
                self.meet(boxes, store, patches);
            } else {
                let side = usize::from(list.ids[0].is_none());
                self.visit_one_sided((side, list), store, patches);
                work += 1;
            }
            work += 3 * self.unmatched.take_page_changes();
        }
    }
    fn finish(&mut self, ops: Vec<ReceiptOp>) -> LayoutReceipt {
        self.finished = true;
        LayoutReceipt {
            base_root: self.base,
            new_root: self.root,
            ops,
        }
    }
    /// Each charge admits at most 256 entries or fragment visits.
    pub fn step(&mut self, budget: &mut Budget) -> Option<LayoutReceipt> {
        self.step_patched(budget, &mut None)
    }
    /// Takes back the receipt this diff has just returned, for a job that applies the
    /// writes queued behind its layout before it accepts it: the diff holds the receipt
    /// as a list it has not finished, and `kept` returns it.
    pub(crate) fn keep(&mut self, receipt: LayoutReceipt) {
        self.arena
            .retire_values(core::mem::take(&mut self.ops.chunks));
        self.ops.tail = receipt.ops;
        self.finished = false;
    }
    /// The receipt `keep` took back.
    pub(crate) fn kept(&mut self) -> LayoutReceipt {
        let ops = core::mem::take(&mut self.ops.tail);
        self.finish(ops)
    }
    fn step_patched(
        &mut self,
        budget: &mut Budget,
        patches: &mut Option<DiffOverrides<'_>>,
    ) -> Option<LayoutReceipt> {
        if self.finished {
            return None;
        }
        let arena = self.arena.clone();
        let store = arena.store.borrow();
        // One charge per arena slot covers both walks, including page changes.
        // A later one-unit slice must never have to grow an oversized tail.
        self.ops.direct = self.ops.chunks.is_empty() && is_direct(&store, budget);
        if self.base.is_none() && patches.is_none() && !self.started {
            if let Some(receipt) = emit_fresh_tree(&store, self.root, budget) {
                drop(store);
                self.started = true;
                self.finished = true;
                return Some(receipt);
            }
        }
        while budget.charge(1) {
            self.step_diff_batch(&store, patches, 256);
            if self.lists.is_empty() && self.unmatched.is_empty() {
                if let Some(ops) = self.ops.collect_one() {
                    drop(store);
                    core::mem::take(&mut self.unmatched).retire(&self.arena);
                    return Some(self.finish(ops));
                }
            }
        }
        None
    }
}
impl Drop for ReceiptDiffJob {
    fn drop(&mut self) {
        if !self.finished {
            self.arena.retire_values(core::mem::take(&mut self.lists));
            core::mem::take(&mut self.unmatched).retire(&self.arena);
            self.arena
                .retire_values(core::mem::take(&mut self.ops.chunks));
        } else if self.lists.capacity() <= 64 {
            self.arena.store.borrow_mut().receipt_walk = core::mem::take(&mut self.lists);
        }
        if let Some(id) = self.base {
            self.arena.release(id)
        }
        self.arena.release(self.root)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneModel {
    pub root: Option<FragmentId>,
    pub records: HashMap<SceneKey, SceneRecord>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotRequired;
pub fn apply_receipt(
    scene: &mut SceneModel,
    arena: &FragmentArena,
    receipt: &LayoutReceipt,
) -> Result<(), SnapshotRequired> {
    if scene.root != receipt.base_root {
        return Err(SnapshotRequired);
    }
    // A move across unmatched ancestors may retire and insert the same key in one transition.
    for op in &receipt.ops {
        if let ReceiptOp::Remove { key } = op {
            scene.records.remove(key);
        }
    }
    let geometry = |shown: &ShownBox| arena.with(shown.layout, |f| Geometry::from(f));
    for op in &receipt.ops {
        match op {
            ReceiptOp::Insert {
                key,
                shown,
                placement,
            } => {
                let record = SceneRecord {
                    geometry: geometry(shown),
                    placement: *placement,
                };
                scene.records.insert(*key, record);
            }
            ReceiptOp::Update { key, shown } => {
                scene.records.get_mut(key).unwrap().geometry = geometry(shown)
            }
            ReceiptOp::Replace {
                key,
                parent,
                offset,
            } => {
                let p = &mut scene.records.get_mut(key).unwrap().placement;
                p.parent = *parent;
                p.offset = *offset;
            }
            ReceiptOp::Remove { .. } => {}
        }
    }
    scene.root = Some(receipt.new_root);
    Ok(())
}
pub fn fresh_walk(arena: &FragmentArena, root: FragmentId) -> SceneModel {
    let mut records = HashMap::new();
    let mut stack = vec![(root, Placement::default())];
    while let Some((id, placement)) = stack.pop() {
        arena.with(id, |f| {
            records.insert(
                key(f),
                SceneRecord {
                    geometry: Geometry::from(f),
                    placement,
                },
            );
            for c in f.children.iter() {
                stack.push((
                    c.fragment,
                    Placement {
                        parent: Some(key(f)),
                        offset: c.offset,
                    },
                ))
            }
        });
    }
    SceneModel {
        root: Some(root),
        records,
    }
}

#[cfg(test)]
#[path = "receipt_tests.rs"]
mod tests;
