//! Reads and touches the nodes of a [`SimpleTree`], and carries a change to its ancestors.
use super::*;

#[derive(Default)]
pub(super) struct DependencyWalk {
    pub(super) next: Option<NodeKey>,
    pub(super) old: SubtreeDeps,
    pub(super) new: SubtreeDeps,
    pub(super) old_h: SubtreeHints,
    pub(super) new_h: SubtreeHints,
}

impl DependencyWalk {
    pub(super) fn new(
        next: Option<NodeKey>,
        old: SubtreeDeps,
        new: SubtreeDeps,
        old_h: SubtreeHints,
        new_h: SubtreeHints,
    ) -> Self {
        Self {
            next: next.filter(|_| old != new || !old_h.counts_equal(new_h)),
            old,
            new,
            old_h,
            new_h,
        }
    }
}

#[derive(Default)]
pub(super) struct KeywordWalk {
    pub(super) next: Option<NodeKey>,
    pub(super) old: KeywordUses,
    pub(super) new: KeywordUses,
}

impl KeywordWalk {
    pub(super) fn new(next: Option<NodeKey>, old: KeywordUses, new: KeywordUses) -> Self {
        Self {
            next: next.filter(|_| old != new),
            old,
            new,
        }
    }
}

impl SimpleTree {
    /// How many boxes the tree holds at most.
    pub(crate) fn most_boxes(&self) -> usize {
        self.slots.len()
    }
    pub(crate) fn retire_slot(&mut self) -> bool {
        if let Some((generation, node)) = self.slots.pop() {
            if node.is_some() {
                if let Some(leaves) = &mut self.leaves {
                    let key = NodeKey {
                        index: self.slots.len() as u32,
                        generation,
                    };
                    leaves.set(key, None);
                }
            }
            return true;
        }
        self.leaves
            .as_mut()
            .is_some_and(|leaves| leaves.retire_saved())
    }

    pub(super) fn retire_node_slot(&mut self, k: NodeKey) -> Box<TreeNode> {
        if let Some(table) = &mut self.leaves {
            table.set(k, None);
        }
        let slot = &mut self.slots[k.index as usize];
        let node = slot.1.take().unwrap();
        slot.0 += 1;
        assert!(
            slot.0 < NodeKey::ANONYMOUS_TEXT,
            "node generation exhausted"
        );
        self.free.push(k.index);
        if let Some(removed) = &mut self.removed {
            removed.push(k);
        }
        node
    }
    pub(crate) fn slot_count(&self) -> usize {
        self.slots.len()
    }
    pub(crate) fn will_grow_slots(&self) -> bool {
        self.free.is_empty()
    }
    /// Rebuild the free list from high to low so the next insert takes the
    /// lowest hole. Only a committed turn can change the order of reuse.
    pub(crate) fn trim_post_burst(&mut self, start: bool, commit: bool) -> bool {
        if start && commit && !self.free.is_empty() {
            self.free.clear();
            self.trim_cursor = self.slots.len() as u32;
        }
        if !start && self.trim_cursor == 0 {
            return true;
        }
        let stop = self.trim_cursor.saturating_sub(256);
        while self.trim_cursor > stop {
            self.trim_cursor -= 1;
            let i = self.trim_cursor as usize;
            let (generation, node) = &self.slots[i];
            if node.is_none() {
                if i + 1 == self.slots.len() {
                    self.min_generation = self.min_generation.max(*generation);
                    self.slots.pop();
                } else {
                    self.free.push(self.trim_cursor);
                }
            }
        }
        if stop != 0 {
            return false;
        }
        fn shrink<T>(buffer: &mut Vec<T>) {
            let keep = (buffer.len() + 32).max(64);
            if buffer.capacity() > keep * 2 {
                buffer.shrink_to(keep);
            }
        }
        shrink(&mut self.slots);
        shrink(&mut self.free);
        true
    }
    pub fn turn(&self) -> Epoch {
        self.turn
    }
    pub fn begin_turn(&mut self) -> Epoch {
        self.turn = Epoch(self.turn.0.checked_add(1).expect("turn counter exhausted"));
        self.turn
    }
    pub fn touch_local(&mut self, key: NodeKey) {
        self.node_mut(key).epoch = self.turn;
    }
    pub(crate) fn touch_style(&mut self, key: NodeKey) {
        self.node_mut(key).style_epoch = self.turn;
    }
    #[inline]
    pub(crate) fn bump_natural_gen(&mut self) {
        self.natural_gen = self.natural_gen.wrapping_add(1);
    }
    pub(super) fn set_parent(&mut self, key: NodeKey, parent: Option<NodeKey>) {
        self.node_mut(key).parent = parent;
        self.readers_gen += 1;
    }
    #[inline]
    pub(crate) fn set_node_has_leaf(&mut self, key: NodeKey, has_leaf: bool) {
        let node = self.node_mut(key);
        node.has_leaf = has_leaf;
        // The other flags do not hold of a measured box.
        node.hints.node_flags &= SubtreeHints::OF_MEASURED;
    }
    pub(super) fn replace_text(&mut self, key: NodeKey, bytes: String) {
        let text = (!bytes.is_empty()).then(|| {
            let source = self.text_identity.get_or_init(TextSourceId::default);
            alloc::rc::Rc::new(StoredText::new(bytes, source.next_version()))
        });
        self.node_mut(key).text = text;
    }
    pub fn set_epoch(&mut self, key: NodeKey, epoch: Epoch) {
        self.node_mut(key).epoch = epoch;
    }
    #[cold]
    #[inline(never)]
    pub(super) fn invalid_node() -> ! {
        panic!("removed node")
    }
    #[inline]
    pub(super) fn node(&self, key: NodeKey) -> &TreeNode {
        let (generation, n) = &self.slots[key.index as usize];
        if *generation != key.owner().generation {
            Self::invalid_node();
        }
        match n.as_deref() {
            Some(node) => node,
            None => Self::invalid_node(),
        }
    }
    #[inline]
    pub(super) fn node_mut(&mut self, key: NodeKey) -> &mut TreeNode {
        let (generation, n) = &mut self.slots[key.index as usize];
        if *generation != key.generation {
            Self::invalid_node();
        }
        match n.as_deref_mut() {
            Some(node) => node,
            None => Self::invalid_node(),
        }
    }
    /// Whether the node is in the tree; an anonymous text key is while its
    /// owner is.
    pub fn contains(&self, key: NodeKey) -> bool {
        self.slots
            .get(key.index as usize)
            .is_some_and(|(g, n)| *g == key.owner().generation && n.is_some())
    }
    pub fn touch(&mut self, key: NodeKey) {
        let mut next = Some(key);
        let turn = self.turn;
        while let Some(k) = next {
            let n = self.node_mut(k);
            if n.epoch == turn {
                break;
            }
            n.epoch = turn;
            next = n.parent;
        }
    }
    pub(crate) fn adjust(
        &mut self,
        next: Option<NodeKey>,
        old: SubtreeDeps,
        new: SubtreeDeps,
        old_h: SubtreeHints,
        new_h: SubtreeHints,
    ) {
        let mut left = usize::MAX;
        self.advance_deps(
            &mut DependencyWalk::new(next, old, new, old_h, new_h),
            &mut left,
        );
    }

    pub(super) fn advance_deps(&mut self, walk: &mut DependencyWalk, left: &mut usize) -> bool {
        while let Some(key) = walk.next {
            if *left == 0 {
                return false;
            }
            *left -= 1;
            #[cfg(test)]
            {
                self.dependency_visits += 1;
            }
            let n = self.node_mut(key);
            n.deps.replace(walk.old, walk.new);
            n.hints.replace(walk.old_h, walk.new_h);
            walk.next = n.parent;
        }
        true
    }

    #[inline(never)]
    pub(super) fn adjust_keywords(
        &mut self,
        parent: Option<NodeKey>,
        old: KeywordUses,
        new: KeywordUses,
    ) {
        let mut left = usize::MAX;
        self.advance_keywords(&mut KeywordWalk::new(parent, old, new), &mut left);
    }

    pub(super) fn advance_keywords(&mut self, walk: &mut KeywordWalk, left: &mut usize) -> bool {
        while let Some(key) = walk.next {
            if *left == 0 {
                return false;
            }
            *left -= 1;
            #[cfg(test)]
            {
                self.keyword_visits += 1;
            }
            let node = self.node_mut(key);
            let old = node.keyword_uses();
            node.keyword_children.items =
                node.keyword_children.items - walk.old.items + walk.new.items;
            node.keyword_children.unread =
                node.keyword_children.unread - walk.old.unread + walk.new.unread;
            *walk = KeywordWalk::new(node.parent, old, node.keyword_uses());
        }
        true
    }
}
