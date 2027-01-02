//! `LayoutTree` implementation for `SimpleTree`.
use super::*;
use crate::leaf::{reads_baseline, Role, Unread};

/// Finds the vertical texts in a root and the boxes around them, which can read the height of the
/// page. None in a hidden box is among them.
pub(crate) struct PageWalk {
    found: Vec<NodeKey>,
    /// The box it is at, and the first of its children that is left.
    at: usize,
    child: usize,
}

impl PageWalk {
    /// The next of them, or `None` at the end and when `room` is used up. A child it looks at
    /// takes one of `room`, and so does a box.
    pub(crate) fn next(&mut self, tree: &SimpleTree, room: &mut usize) -> Option<NodeKey> {
        let node = *self.found.get(self.at)?;
        let left = &tree.children(node)[self.child..];
        let some = left.len().min(*room);
        let holds_one = |n: &NodeKey| tree.deps(*n).viewport != 0;
        (self.found).extend(left[..some].iter().copied().filter(holds_one));
        self.child += some;
        *room -= some;
        *room = room.checked_sub(1)?;
        self.at += 1;
        self.child = 0;
        Some(node)
    }
}

impl SimpleTree {
    #[inline]
    fn noted(&self, node: &TreeNode) -> Option<Unread> {
        let unread = node.unread.get() ^ self.readers_gen << 4;
        (unread < 16).then_some(Unread(unread as u8))
    }

    #[inline]
    fn note(&self, node: &TreeNode, unread: Unread) {
        let unread = self.readers_gen << 4 | u64::from(unread.0);
        node.unread.set(unread);
    }

    /// Notes for a measured box, which holds no boxes, whether it is unread itself.
    #[inline(never)]
    fn note_unread(&self, k: NodeKey) -> Unread {
        let node = self.node(k);
        let role = Role::of(&node.style);
        let around = match node.parent {
            None => Unread::ALL,
            Some(above) if reads_baseline(&self.node(above).style, &node.style) => Unread::NOTHING,
            Some(above) => self.unread_in(above),
        };
        let Some(source) = self.leaf_source(k).flatten() else {
            return Unread::NOTHING;
        };
        let can_overflow = source.text_can_overflow();
        let unread = Unread::of_measured(around.covers(role, can_overflow), can_overflow);
        self.note(node, unread);
        unread
    }

    /// Makes `k`, whose source is new, as old as this turn, and ends an outdated note.
    #[inline]
    pub(crate) fn touch_new_source(&mut self, k: NodeKey) {
        let turn = self.turn;
        let node = self.node_mut(k);
        node.epoch = turn;
        if node.unread.get() != Unread::NEVER_NOTED {
            self.end_outdated_note(k);
        }
    }

    #[inline]
    pub(crate) fn is_noted(&self, k: NodeKey) -> bool {
        self.node(k).unread.get() != Unread::NEVER_NOTED
    }

    /// Ends the note of `k` if that is about a source that differs from the one it has now in
    /// whether its lines can reach past the box.
    #[cold]
    #[inline(never)]
    pub(crate) fn end_outdated_note(&self, k: NodeKey) {
        let source = self.leaf_source(k).flatten();
        let note = &self.node(k).unread;
        let noted = Unread(note.get() as u8).can_overflow();
        if source.is_none_or(|source| source.text_can_overflow() != noted) {
            note.set(Unread::NEVER_NOTED);
        }
    }

    /// Whether a layout of `parent` can keep the baseline that `k`, a box it asked, had before an
    /// edit, as nobody reads it. Notes so for [`Self::asked_otherwise`].
    pub(crate) fn keeps_old_baseline(&self, k: NodeKey, parent: NodeKey) -> bool {
        let (above, node) = (self.node(parent), self.node(k));
        // Around a box in an inline box, `parent` is the box that lays out the line it stands on.
        let around = node.parent.map_or(above, |around| self.node(around));
        let is_unread =
            !reads_baseline(&around.style, &node.style) && self.unread_in(parent).has_baseline();
        if is_unread {
            above.has_old_baselines.set(true);
            self.any_old_baselines.set(true);
        }
        is_unread
    }

    /// Whether the layout of any box can have old baselines.
    pub(crate) fn has_any_old_baselines(&self) -> bool {
        self.any_old_baselines.get()
    }

    /// Whether `k` can have old baselines, and nobody reads those of the boxes in it.
    pub(crate) fn has_unread_old_baselines(&self, k: NodeKey) -> bool {
        self.node(k).has_old_baselines.get() && self.unread_in(k).has_baseline()
    }

    /// What no box reads of those in `k`.
    #[inline]
    fn unread_in(&self, k: NodeKey) -> Unread {
        const NEAR: usize = 16;
        let mut node = self.node(k);
        if let Some(unread) = self.noted(node) {
            return unread;
        }
        // The boxes from `k` up to the first that has a note, and how many they are.
        let (mut near, mut far, mut len) = ([node; NEAR], Vec::new(), 0);
        let mut unread = loop {
            match near.get_mut(len) {
                Some(place) => *place = node,
                None => far.push(node),
            }
            len += 1;
            let Some(above) = node.parent else {
                break Unread::ALL;
            };
            let parent = self.node(above);
            if reads_baseline(&parent.style, &node.style) {
                break Unread::NOTHING;
            }
            if let Some(unread) = self.noted(parent) {
                break unread;
            }
            node = parent;
        };
        let near = &near[..len.min(NEAR)];
        for part in [&far, near] {
            for node in part.iter().rev() {
                unread = unread.inside(&node.style);
                self.note(node, unread);
            }
        }
        unread
    }

    /// Whether a layout of `root` needs the height of its page, or a later one can.
    pub(crate) fn has_pages(&self, root: NodeKey) -> bool {
        self.deps(root).viewport != 0 || !self.pages.is_empty()
    }

    /// Gives the page of `root` this height, or takes it away. Returns what was there.
    pub(crate) fn set_page(
        &mut self,
        root: NodeKey,
        height: Option<Option<LayoutUnit>>,
    ) -> Option<Option<LayoutUnit>> {
        let Some(height) = height else {
            return self.pages.remove(&root);
        };
        self.pages.insert(root, height)
    }

    /// The height that the page of `root` has, once it is given one.
    pub(crate) fn page(&self, root: NodeKey) -> Option<Option<LayoutUnit>> {
        self.pages.get(&root).copied()
    }

    pub(crate) fn page_walk(&self, root: NodeKey) -> PageWalk {
        let holds_one = self.deps(root).viewport != 0;
        PageWalk {
            found: Some(root).into_iter().filter(|_| holds_one).collect(),
            at: 0,
            child: 0,
        }
    }

    /// All that [`PageWalk`] finds in `root`.
    #[cold]
    pub(crate) fn page_readers(&self, root: NodeKey) -> Vec<NodeKey> {
        let (mut walk, mut room) = (self.page_walk(root), usize::MAX);
        while walk.next(self, &mut room).is_some() {}
        walk.found
    }

    #[cold]
    #[inline(never)]
    fn check_subtree_slow(&self, node: NodeKey) -> Result<(), LayoutRefusal> {
        if let Some(reason) = self.subtree_refusal(node) {
            return Err(reason);
        }
        check_lengths(self.deps(node))
    }

    #[cold]
    #[inline(never)]
    fn anonymous_node_style(n: &TreeNode) -> &BoxStyle {
        n.anonymous.get_or_init(|| anonymous_style(&n.style))
    }
}

impl LayoutTree for SimpleTree {
    fn retire_slot(&mut self) -> bool {
        SimpleTree::retire_slot(self)
    }
    fn has_unread_keywords(&self, root: NodeKey) -> bool {
        !root.is_anonymous_text() && self.node(root).keyword_uses() != KeywordUses::default()
    }
    #[inline]
    fn contains(&self, node: NodeKey) -> bool {
        self.contains(node)
    }
    #[inline]
    fn check_subtree(&self, node: NodeKey) -> Result<(), LayoutRefusal> {
        if !node.is_anonymous_text() {
            let n = self.node(node);
            if n.unsupported_boxes == 0 && n.deps.nan_lengths == 0 {
                return Ok(());
            }
        }
        self.check_subtree_slow(node)
    }
    #[inline]
    fn has_leaf_storage(&self) -> bool {
        self.leaves.is_some()
    }
    #[inline]
    fn leaf_source(&self, node: NodeKey) -> Option<Option<&alloc::rc::Rc<dyn crate::MeasureLeaf>>> {
        if node.is_anonymous_text() || !self.node(node).has_leaf {
            return None;
        }
        self.leaves.as_ref()?.get(node)
    }
    fn holds_row_pictures(&self) -> bool {
        self.holds_row_pictures
    }
    fn mutations(&mut self) -> Option<&mut dyn crate::TreeMutations> {
        Some(self)
    }

    /// Table membership, not source availability: a leaf awaiting a post
    /// for its current font is still a leaf, and its frame refuses.
    #[inline]
    fn has_measured_leaf(&self, node: NodeKey) -> bool {
        !node.is_anonymous_text() && self.node(node).has_leaf
    }
    #[inline]
    fn children(&self, k: NodeKey) -> &[NodeKey] {
        if k.is_anonymous_text() {
            return &[];
        }
        self.node(k).children()
    }
    #[inline]
    fn parent(&self, k: NodeKey) -> Option<NodeKey> {
        if k.is_anonymous_text() {
            return Some(k.owner());
        }
        self.node(k).parent
    }
    fn page_height(&self, node: NodeKey) -> Option<LayoutUnit> {
        let mut above = Some(node);
        while let Some(n) = above {
            if let Some(height) = self.pages.get(&n) {
                return *height;
            }
            above = self.parent(n);
        }
        None
    }
    #[inline]
    fn style(&self, k: NodeKey) -> &BoxStyle {
        let n = self.node(k);
        if k.is_anonymous_text() {
            Self::anonymous_node_style(n)
        } else {
            &n.style
        }
    }
    #[inline]
    fn text_style(&self, k: NodeKey) -> &TextStyle {
        &self.node(k).text_style
    }
    #[inline]
    fn paragraph_limit(&self, k: NodeKey) -> Option<core::num::NonZeroU32> {
        self.node(k).paragraph_limit
    }
    #[inline]
    fn text(&self, k: NodeKey) -> &str {
        self.node(k).text()
    }
    fn text_source(&self, k: NodeKey) -> (&str, Option<TextVersion>, &TextSourceId) {
        let node = self.node(k);
        (
            node.text(),
            node.text.as_ref().map(|text| text.version),
            self.text_identity.get_or_init(TextSourceId::default),
        )
    }
    #[inline]
    fn epoch(&self, k: NodeKey) -> Epoch {
        self.node(k).epoch
    }
    #[inline]
    fn style_epoch(&self, k: NodeKey) -> Epoch {
        self.node(k).style_epoch
    }
    #[inline]
    fn turn_epoch(&self) -> Option<Epoch> {
        Some(self.turn)
    }
    #[inline]
    fn natural_gen(&self) -> Option<u64> {
        Some(self.natural_gen)
    }
    fn is_unread(&self, k: NodeKey) -> bool {
        let unread = self.noted(self.node(k));
        unread
            .unwrap_or_else(|| self.note_unread(k))
            .is_measured_unread()
    }
    #[inline]
    fn deps(&self, k: NodeKey) -> &SubtreeDeps {
        if k.is_anonymous_text() {
            return &self.anonymous_deps;
        }
        &self.node(k).deps
    }
    #[inline]
    fn hints(&self, k: NodeKey) -> SubtreeHints {
        if k.is_anonymous_text() {
            return SubtreeHints::UNPROVEN;
        }
        self.node(k).hints
    }
    #[inline]
    fn calc_table(&self) -> &CalcTable {
        &self.calc
    }
    #[inline]
    fn node_info(&self, k: NodeKey) -> NodeInfo<'_> {
        let n = self.node(k);
        if k.is_anonymous_text() {
            NodeInfo {
                style: Self::anonymous_node_style(n),
                children: &[],
                deps: &self.anonymous_deps,
                hints: SubtreeHints::UNPROVEN,
                epoch: n.epoch,
                style_epoch: n.style_epoch,
                has_text: n.text.is_some(),
                has_leaf: false,
            }
        } else {
            NodeInfo {
                style: &n.style,
                children: n.children(),
                deps: &n.deps,
                hints: n.hints,
                epoch: n.epoch,
                style_epoch: n.style_epoch,
                has_text: n.text.is_some(),
                has_leaf: n.has_leaf,
            }
        }
    }
}
