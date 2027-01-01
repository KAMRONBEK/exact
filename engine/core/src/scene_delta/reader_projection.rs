use super::*;

impl TextNode {
    fn members(&self) -> [bool; 4] {
        [
            self.layout.is_some_and(|l| l.parent.is_some()),
            self.properties.navigates(),
            self.properties.has_string(StringProperty::Id),
            self.properties.has_string(StringProperty::TestId),
        ]
    }
}

impl ReaderProjection {
    pub(crate) async fn drop_async(self) {
        self.nodes.drop_async().await;
        drop(self.sets);
        self.orders
            .drop_with_async(async |order| order.drop_async().await)
            .await;
        self.extended.drop_async().await;
        self.numbers.drop_async().await;
    }
    #[cfg(debug_assertions)]
    pub(crate) fn reclaims(&self) -> u64 {
        self.nodes.pool.reclaims()
            + self.nodes.values.reclaims()
            + self.sets.as_ref().map_or(0, NodeSets::reclaims)
    }
    pub fn child_order(&self, parent: SlotId) -> ChildOrder {
        self.orders.get(parent.bits()).cloned().unwrap_or_default()
    }
    /// Borrow navigation rows in slot order. Keep snapshots alive and do not
    /// write to the session during the visit.
    pub fn for_each_pane(&self, f: impl FnMut(&TextNode)) {
        self.for_each_in(Members::Pane, f);
    }
    /// Visit the nodes with an `id`.
    pub fn for_each_named(&self, f: impl FnMut(&TextNode)) {
        self.for_each_in(Members::Named, f);
    }
    /// Visit the nodes with a `testId` in slot order, each with its number and that name.
    pub fn for_each_tested(&self, mut f: impl FnMut(SlotId, u32, &str)) {
        self.for_each_in(Members::Tested, |node| {
            if let Some(name) = node.properties.string(StringProperty::TestId) {
                name.with_str(|name| f(node.id, node.number, name));
            }
        });
    }
    fn for_each_in(&self, set: Members, mut f: impl FnMut(&TextNode)) {
        self.visit_in(set, |node| {
            f(node);
            true
        });
    }
    /// Visit nodes with an `id` in slot order until the callback returns false.
    pub fn visit_named(&self, f: impl FnMut(&TextNode) -> bool) {
        self.visit_in(Members::Named, f);
    }
    fn visit_in(&self, set: Members, mut f: impl FnMut(&TextNode) -> bool) {
        if let Some(sets) = &self.sets {
            sets.visit(set, |slot| {
                self.nodes
                    .at(slot, |h| f(&self.nodes.read_row(h)))
                    .unwrap_or(true)
            });
        }
    }
    /// Borrow a mounted row without cloning it. As in [`Self::with_resolved`],
    /// keep snapshots alive and do not write to the session while reading.
    pub fn with_row<R>(&self, id: SlotId, read: impl FnOnce(&TextNode) -> R) -> Option<R> {
        self.nodes.at(id.slot, |h| {
            let cur = self.nodes.read_row(h);
            (cur.id == id).then(|| read(&cur))
        })?
    }
    /// The incoming generation may replace another one. Read the indexes of
    /// the occupant, but compare contents only for the same mount.
    pub(crate) fn replacing(
        &self,
        id: SlotId,
        compare: impl FnOnce(&TextNode) -> bool,
    ) -> (Option<bool>, Option<(u32, [bool; 4])>) {
        self.nodes
            .at(id.slot, |h| {
                let row = self.nodes.read_row(h);
                (
                    (row.id == id).then(|| compare(&row)),
                    Some((row.number, row.members())),
                )
            })
            .unwrap_or_default()
    }
    /// Compare snapshots from one session across a layout turn with fixed child order.
    /// A new row handle also records changes of the separate extended layout.
    pub fn layout_updates_since(&self, previous: &Self) -> Option<Vec<TextNode>> {
        fn visit(
            tree: &Tree<TextNode>,
            before: &Link<TextNode>,
            after: &Link<TextNode>,
            updates: &mut Vec<TextNode>,
        ) -> Option<()> {
            if before.page.identical(&after.page) {
                return Some(());
            }
            match (&*before.page.get(), &*after.page.get()) {
                (Page::Branch(a), Page::Branch(b)) => {
                    for pair in a.iter().zip(b) {
                        match pair {
                            (Some(old), Some(new)) => visit(tree, old, new, updates)?,
                            (None, None) => {}
                            _ => return None,
                        }
                    }
                }
                (
                    Page::Leaf {
                        rows: a,
                        occupied: x,
                    },
                    Page::Leaf {
                        rows: b,
                        occupied: y,
                    },
                ) if x == y => {
                    for (old, new) in a.iter().flatten().zip(b.iter().flatten()) {
                        if !old.identical(new) {
                            let old = tree.read_row(old);
                            let row = tree.read_row(new);
                            if row.id != old.id
                                || row.number != old.number
                                || row.mount_generation != old.mount_generation
                                || row.layout.and_then(|l| l.parent)
                                    != old.layout.and_then(|l| l.parent)
                                || row.properties != old.properties
                                || row.text != old.text
                            {
                                return None;
                            }
                            updates.push(row.clone());
                        }
                    }
                }
                _ => return None,
            }
            Some(())
        }
        let mut rows = Vec::new();
        visit(
            &self.nodes,
            previous.nodes.root.as_ref()?,
            self.nodes.root.as_ref()?,
            &mut rows,
        )?;
        Some(rows)
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    /// Moves with each node that comes, goes or changes with a test identifier, and with no other.
    pub fn names(&self) -> u64 {
        self.sets.as_ref().map_or(0, |sets| sets.names)
    }
    pub fn len(&self) -> u32 {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn get(&self, id: SlotId) -> Option<TextNode> {
        self.nodes.get(id.slot).filter(|n| n.id == id)
    }
    /// The border paint and scroll bounds a node's record carries, where it has either.
    pub fn extended(&self, id: SlotId) -> Option<Extended> {
        self.extended.get(id.bits()).copied()
    }
    pub(crate) fn set_extended(&mut self, id: SlotId, value: Option<Extended>) {
        match value {
            Some(v) => self.extended.put(id.bits(), v),
            None if self.extended.get(id.bits()).is_some() => self.extended.remove(id.bits()),
            None => {}
        }
    }
    pub fn texts(
        &self,
        root: Option<SlotId>,
        mut include: impl FnMut(SlotId) -> bool,
    ) -> Result<Vec<String>, CoreFault> {
        self.shown_texts(root, |id| include(id).then_some(TextQuery::Text))
    }

    /// Read visible text and field values in display order. Secure fields supply
    /// their replacement string so their contents never leave the reader. Field
    /// controls are leaves of the walk so internal children (such as a `select`'s
    /// `option` rows) do not leak into text queries.
    pub fn shown_texts<'a>(
        &self,
        root: Option<SlotId>,
        mut role: impl FnMut(SlotId) -> Option<TextQuery<'a>>,
    ) -> Result<Vec<String>, CoreFault> {
        let mut texts = Vec::new();
        let mut pending: Vec<_> = root.into_iter().collect();
        while let Some(id) = pending.pop() {
            // The role callback can advance the session while this snapshot stays live.
            let row = self.get(id).ok_or(CoreFault::StaleSlot)?;
            match role(row.id) {
                Some(TextQuery::Text) => texts.push(row.text.try_string()?),
                Some(TextQuery::Field { mask }) => {
                    if let Some(value) = row.properties.string(StringProperty::Value) {
                        let text = match mask.filter(|_| value != "") {
                            Some(mask) => owned_text(mask)?,
                            None => value.try_string()?,
                        };
                        texts.push(text);
                    }
                    continue;
                }
                None => {}
            }
            self.append_children(id, &mut pending).reverse();
        }
        Ok(texts)
    }
    /// Append one parent's children in display order and return the appended slice.
    pub fn append_children<'a>(
        &self,
        parent: SlotId,
        out: &'a mut Vec<SlotId>,
    ) -> &'a mut [SlotId] {
        let start = out.len();
        if let Some(order) = self.orders.get(parent.bits()) {
            out.reserve(order.len() as usize);
            order.children(0, order.len(), out);
        }
        &mut out[start..]
    }
    pub fn ancestor(
        &self,
        mut id: SlotId,
        mut accepts: impl FnMut(SlotId) -> bool,
    ) -> Option<SlotId> {
        loop {
            if accepts(id) {
                return Some(id);
            }
            id = self.with_row(id, |row| row.layout?.parent)??;
        }
    }
    /// Read each mounted node once, in displayed preorder.
    pub fn preorder(
        &self,
        roots: &[SlotId],
    ) -> impl Iterator<Item = Result<(TextNode, Vec<SlotId>), CoreFault>> + '_ {
        self.map_preorder(roots, |row, children| Ok((row, core::mem::take(children))))
    }
    pub(crate) fn map_preorder<'a, T>(
        &'a self,
        roots: &[SlotId],
        mut visit: impl FnMut(TextNode, &mut Vec<SlotId>) -> Result<T, CoreFault> + 'a,
    ) -> impl Iterator<Item = Result<T, CoreFault>> + 'a {
        let mut pending: Vec<_> = roots.iter().rev().copied().collect();
        let mut children = Vec::new();
        core::iter::from_fn(move || {
            let id = pending.pop()?;
            Some((|| {
                let row = self.get(id).ok_or(CoreFault::StaleSlot)?;
                children.clear();
                if let Some(order) = self.orders.get(id.bits()) {
                    children.try_reserve(order.len() as usize)?;
                    order.children(0, order.len(), &mut children);
                    pending.try_reserve(children.len())?;
                    pending.extend(children.iter().rev().copied());
                }
                visit(row, &mut children)
            })())
        })
    }
    pub fn current(&self, slot: u32) -> Option<SlotId> {
        self.nodes.at(slot, |h| self.nodes.read_row(h).id)
    }
    /// The host node number assigned to `id` at mount time.
    pub fn number(&self, id: SlotId) -> Option<u32> {
        if id.generation == 0 {
            return Some(id.slot + 1);
        }
        self.nodes
            .at(id.slot, |h| h.read(|n| (n.id == id).then_some(n.number)))
            .flatten()
    }
    /// Resolve a host node number to its live mounted slot, before or after publication.
    pub fn resolve(&self, number: u32) -> Option<SlotId> {
        self.with_resolved(number, |row| row.id)
    }
    /// Borrow the live row for a host number. While reading, keep snapshots alive
    /// and do not write to the session that owns the borrowed pages.
    pub fn with_resolved<R>(&self, number: u32, read: impl FnOnce(&TextNode) -> R) -> Option<R> {
        let id = if number <= SLOT_LIMIT {
            SlotId {
                slot: number.checked_sub(1)?,
                generation: 0,
            }
        } else {
            *self.numbers.get(number.into())?
        };
        self.with_row(id, read)
    }
    pub fn node_at(&self, index: u32) -> Option<TextNode> {
        self.nodes.select(index)
    }
    pub(crate) fn set(
        &mut self,
        slot: u32,
        prior: Option<(u32, [bool; 4])>,
        node: Option<TextNode>,
        #[cfg(debug_assertions)] counts: &mut CoreCounters,
    ) -> Result<Option<Handle<TextNode>>, CoreFault> {
        if slot >= SLOT_LIMIT {
            return Err(CoreFault::OutOfBounds);
        }
        let name = |node: &TextNode| {
            let name = node.properties.string(StringProperty::TestId)?;
            Some((node.id, node.number, name))
        };
        let tested = prior.is_some_and(|(_, sets)| sets[Members::Tested as usize]);
        let named = tested.then(|| self.nodes.at(slot, |h| name(&self.nodes.read_row(h))));
        let renamed = named.flatten().flatten() != node.as_ref().and_then(name);
        let old_number = prior.map(|(number, _)| number);
        let new_entry = node.as_ref().map(|n| (n.number, n.id));
        let before = prior.map_or([false; 4], |(_, sets)| sets);
        let after = node.as_ref().map_or([false; 4], TextNode::members);
        let sets = [
            Members::Directed,
            Members::Pane,
            Members::Named,
            Members::Tested,
        ];
        for (set, (old, present)) in sets.into_iter().zip(before.into_iter().zip(after)) {
            if old != present {
                let sets = match &mut self.sets {
                    Some(sets) => sets,
                    none => none.insert(NodeSets::new()?),
                };
                sets.set(set, slot, present)?;
                #[cfg(debug_assertions)]
                {
                    counts.directory_visits += 1;
                    counts.pages_prepared += 1;
                }
            }
        }
        if let Some(sets) = self.sets.as_mut().filter(|_| renamed) {
            sets.names += 1;
        }
        let row = node.map(|n| self.nodes.values.put(n)).transpose()?;
        #[cfg(not(debug_assertions))]
        let counts = ();
        self.nodes.set_handle(slot, row.clone(), counts)?;
        if let Some(old) = old_number.filter(|&n| n > SLOT_LIMIT) {
            if new_entry.map(|(n, _)| n) != Some(old) {
                self.numbers.remove(old.into());
            }
        }
        if let Some((num, id)) = new_entry.filter(|&(n, _)| n > SLOT_LIMIT) {
            if old_number != Some(num) {
                self.numbers.put(num.into(), id);
            }
        }
        Ok(row)
    }
}
