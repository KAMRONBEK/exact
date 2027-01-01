//! A realized window placed in the tree: the rows that leave, move, change and arrive.
use super::*;
use exact_core::SmallSort;

impl List {
    pub(super) fn place(
        mut self,
        old: &List,
        program: &rows::Program<'_>,
        turn: &mut Turn<'_>,
        parent: SlotId,
        previous: &Instances<Value>,
        realized: Realized,
    ) -> Result<Patch, rows::Failure> {
        #[cfg(test)]
        let mut rendered = 0;
        let Realized {
            children,
            bytes,
            mut live,
            #[cfg(debug_assertions)]
            item_comparisons,
        } = realized;
        #[cfg(debug_assertions)]
        turn.table_work()
            .count(|count| count.window_item_comparisons += item_comparisons);
        self.bytes = bytes;
        if !Rc::ptr_eq(&self.items, &old.items) {
            self.drop_sections();
        }
        #[cfg(test)]
        let before = crate::state::work_tests::allocation_count();
        let (mut survivors, mut rendered_rows, mut in_order, mut last_prior) = (0, 0, true, None);
        for (_, prior, fresh) in &children {
            if let Some(at) = *prior {
                in_order &= last_prior.is_none_or(|prev| prev < at);
                last_prior = Some(at);
                survivors += 1;
            }
            rendered_rows += usize::from(fresh.is_some());
        }
        let mut retained = (!in_order).then(|| {
            let mut flags = vec![false; old.mounted.len()];
            children
                .iter()
                .filter_map(|(_, p, _)| *p)
                .for_each(|at| flags[at] = true);
            flags
        });
        let (track_removed, departed) = (previous.len() > 0, old.mounted.len() - survivors);
        let mut removed = Vec::with_capacity(if track_removed { departed } else { 0 });
        let mut dropped = Vec::with_capacity(departed * 8);
        let mut edits = Vec::with_capacity(departed + rendered_rows);
        let (mut walk, mut updated, mut updated_nodes) =
            (generations::Walk::default(), Vec::new(), Vec::new());
        let mut kept = children.iter().filter_map(|(_, p, _)| *p).peekable();
        for (at, m) in old.mounted.iter().enumerate() {
            let id = m.slot.unwrap();
            if in_order && kept.next_if_eq(&at).is_some()
                || retained.as_ref().is_some_and(|flags| flags[at])
            {
                continue;
            }
            edits.push(Placed::Delete(id));
            dropped.extend(walk.subtree(turn, id));
            if track_removed {
                if let Child::Row(i) = m.child {
                    removed.push(address(&self.site.path, &old.row(i).identity));
                }
            }
        }
        #[cfg(test)]
        if !in_order && departed == 0 && rendered_rows == 0 {
            // A pure reorder needs just the retention flags.
            if let Some(start) = before {
                let allocations = crate::state::work_tests::allocation_count().unwrap() - start;
                assert!(allocations <= 1, "{allocations} allocations for a reorder");
            }
        }
        let mut mounted = Vec::with_capacity(children.len());
        let (mut saw_same_as_old, mut next_reads, mut first) = (false, None::<BTreeSet<usize>>, 0);
        for (i, (child, prior, fresh)) in children.into_iter().enumerate() {
            let held = prior.map(|at| &old.mounted[at]);
            let slot = held.and_then(|m| m.slot);
            // Unplaced survivors are still in their old order. Only the first
            // can stay where it is when we extend the placed prefix.
            if let (Some(flags), Some(at), Some(id)) = (&mut retained, prior, slot) {
                while first < at && !flags[first] {
                    first += 1;
                }
                if at != first {
                    edits.push(Placed::Move {
                        id,
                        to: self.row_start() + i as u32,
                    });
                }
                flags[at] = false;
            }
            let facts = if let Some(RenderedChild {
                node,
                facts,
                section,
            }) = fresh
            {
                if let Child::Row(row) = child {
                    self.place_section(row, section, old);
                }
                if let (Some(id), Child::Row(i)) = (slot, child) {
                    if track_removed {
                        removed.push(address(&self.site.path, &self.row(i).identity));
                    }
                    let start = updated_nodes.len();
                    updated_nodes.extend(walk.subtree(turn, id));
                    updated.push((id, start..updated_nodes.len()));
                    self.remeasure = true;
                }
                #[cfg(test)]
                {
                    rendered += rows::subtree_size(core::slice::from_ref(&node));
                }
                edits.push(match slot {
                    Some(id) => Placed::Update { id, node },
                    None => Placed::Insert {
                        at: self.row_start() + i as u32,
                        node,
                    },
                });
                turn.table_work()
                    .count(|c| c.rows_rendered += u64::from(matches!(child, Child::Row(_))));
                Rc::new(facts)
            } else {
                if let (Some(Child::Row(a)), Child::Row(b)) = (held.map(|m| m.child), child) {
                    if a != b
                        || self.len() != old.len()
                        || self.options.estimate != old.options.estimate
                            && self.options.fit_count().is_some()
                    {
                        tree::publish_fields(
                            turn,
                            slot.unwrap(),
                            nodes::fields(&self, child),
                            previous,
                            &mut live,
                            crate::held,
                            program.publish,
                        )?;
                    }
                }
                Rc::clone(&held.unwrap().facts)
            };
            let reads = facts.reads();
            if !reads.is_empty() {
                if next_reads.is_none() && *reads == *self.body_reads {
                    saw_same_as_old = true;
                } else {
                    next_reads
                        .get_or_insert_with(|| {
                            saw_same_as_old
                                .then(|| (*self.body_reads).clone())
                                .unwrap_or_default()
                        })
                        .extend(reads);
                }
            }
            mounted.push(Mounted { child, slot, facts });
        }
        match next_reads {
            None if saw_same_as_old || self.body_reads.is_empty() => {}
            None => self.body_reads = Default::default(),
            Some(reads) if reads == *self.body_reads => {}
            Some(reads) => self.body_reads = Rc::new(reads),
        }
        let inserted = tree::place_prepared(
            turn,
            parent,
            edits,
            previous,
            &mut live,
            Value::text,
            crate::held,
            program.publish,
            None::<fn(&str, SlotId) -> bool>,
            program.literals,
        )?;
        if !inserted.is_empty() || !dropped.is_empty() || !updated.is_empty() {
            let mounts = Rc::make_mut(&mut self.mounts);
            let mut after = Vec::new();
            for (root, range) in updated {
                after.clear();
                for id in walk.subtree(turn, root) {
                    after.push(id);
                    mounts.keep_or_take(id);
                }
                let before = &updated_nodes[range];
                if before != after.as_slice() {
                    after.small_sort();
                    dropped.extend(
                        before
                            .iter()
                            .copied()
                            .filter(|id| after.binary_search(id).is_err()),
                    );
                }
            }
            mounts.exchange(&mut mounted, inserted, &dropped, &mut walk, turn);
        }
        self.mounted = Rc::new(mounted);
        Ok(Patch {
            index_turn: None,
            #[cfg(test)]
            rendered,
            list: self,
            live: previous.staged(&removed, &dropped, live),
        })
    }
}
