//! The rows that a pending delta updates, projected against the last projection.
use super::*;

impl<const SELECT: u32> Sites<SELECT> {
    /// The last projection with only the rows the pending delta updates in place rebuilt.
    #[cfg(exact_native)]
    pub(crate) fn update(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &mut NodeNumbers,
        last: &Projection,
        mut updates: Vec<TextNode>,
        entries: &routing::Entries,
    ) -> Result<Projection, String> {
        let mut next = last.clone();
        let tables = &mut next.tables;
        core.table_work()
            .count(|c| c.bytes_copied += last.tables.extent().1);
        let reader = core.reader();
        self.add_parents(core, numbers, last, &mut updates);
        for (at, row) in next.rows.changes(updates).map_err(fault)? {
            let node = numbers.number(&reader, row.id).map_err(fault)?;
            let children = core::mem::take(&mut tables.items[at].children);
            tables.sides.remove(exact_scene::Removal::new(
                node.into(),
                exact_scene::Table::Node as u32,
            ));
            let host = HostRow::update(node, row, children).map_err(fault)?;
            if let Some(nav) = &mut next.nav {
                let site = self.site(core, host.row.id).ok_or("missing mounted site")?;
                let update =
                    crate::native::Navigation::extract(node, &host.row, site.1, &self.plan, None)?;
                nav.apply(node, update);
            }
            if SELECT & exact_core_plan::PROPERTY_WORDS != 0 && self.dialogs {
                next.dialogs.apply(node, self.dialog_entry(core, &host)?);
            }
            tables.items[at] = self.row(core, host, &mut tables.sides)?;
            self.keep_paint_order(node, &last.tables.sides, &mut tables.sides);
            core.table_work().count(|c| c.sites_projected += 1);
        }
        self.publish_controls(&mut next, core, numbers, entries)?;
        let tables = &mut next.tables;
        self.publish_scene_wide(core, numbers, Some(&tables.items), &mut tables.sides);
        Ok(next)
    }

    /// The rows the pending delta updates, rebuilt beside the last projection without
    /// changing it: each node's record and side rows that differ, ordered as the comparison
    /// of whole projections orders them. `None` for a row that decides or decided a visit's
    /// node or outlet: an entry's node or outlet, and where the product can edit nodes or
    /// change its route (`navigation`), a row with or held as having a key or back action.
    /// A product that can do neither has no visit a row can decide.
    pub(crate) fn update_in_place(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &NodeNumbers,
        last: &Projection,
        updates: &mut Vec<TextNode>,
        navigation: bool,
        #[cfg(exact_native)] (scene, pushed): (&exact_scene::Snapshot, &BTreeSet<u64>),
    ) -> Result<Option<Staged>, String> {
        #[cfg(exact_native)]
        self.add_parents(core, numbers, last, updates);
        #[cfg(exact_native)]
        if !self.keeps_bars(core, numbers, last, updates, pushed, scene) {
            return Ok(None);
        }
        let Some(stacking_updates) =
            self.check_stacking_updates(core, Some(numbers), last, updates)
        else {
            return Ok(None);
        };
        let reader = core.reader();
        let mut staged = Staged {
            stacking_updates,
            ..Staged::default()
        };
        let mut fresh = exact_scene::Sides::default();
        #[cfg(exact_native)]
        if self.scene_wide() && !self.stage_dependent_rows(core, numbers, last, updates, &mut fresh)
        {
            return Ok(None);
        }
        // `keeps_bars` has refused every visit and every node around one.
        #[cfg(exact_native)]
        let visits_refused = last.nav.is_some();
        #[cfg(not(exact_native))]
        let visits_refused = false;
        let mut stand_in = Vec::new();
        // Keep the scratch tables within one block even for a whole page of edits.
        let mut keys = [0; 64];
        for batch in updates.chunks(keys.len()) {
            for (key, row) in keys.iter_mut().zip(batch) {
                let at = last
                    .rows
                    .index(row.id)
                    .ok_or(exact_core::CoreFault::StaleSlot)
                    .map_err(fault)?;
                let held = &last.tables.items[at];
                let node = held.node.node;
                // Only an existing mount can keep its number without staging a new one.
                if reader.number(row.id) != Some(node) || numbers.held(row.id) != Some(node) {
                    return Ok(None);
                }
                // A keyed row, a back action or an entry's node is the structural builder's.
                let entries = &last.tables.sides.entries;
                if navigation && (navigates(row) || last.keyed.holds(node))
                    || !visits_refused
                        && entries
                            .values()
                            .any(|(e, _)| e.node == node || e.outlet == node)
                {
                    return Ok(None);
                }
                // The record reads only whether the node has children; its children stay.
                stand_in.clear();
                stand_in.extend(held.children.first().copied());
                let host = HostRow::update(node, row.clone(), core::mem::take(&mut stand_in))
                    .map_err(fault)?;
                #[cfg(exact_native)]
                if self.dialogs {
                    let entry = self.dialog_entry(core, &host)?;
                    if !last.dialogs.independent(scene, node, Some(&entry)) {
                        return Ok(None);
                    }
                    if let Some(menu) = last.dialogs.menu_for(scene, node, &entry) {
                        side(&mut fresh, menu);
                    }
                    staged.dialog_updates.push((node, entry));
                }
                let built = self.row(core, host, &mut fresh)?;
                stand_in = built.children;
                let record = built.node;
                core.table_work().count(|c| {
                    c.sites_projected += 1;
                    c.entries_compared += 1;
                });
                if record != held.node {
                    // A changed record is published with its children, as the wire carries it.
                    let children = held.children.clone();
                    core.table_work()
                        .count(|c| c.bytes_copied += 4 * children.len() as u64);
                    let node = record;
                    staged.items.push((at, Item { node, children }));
                }
                *key = u64::from(node);
                #[cfg(test)]
                if self.refuse_after_row {
                    return Err("seeded: refused after the first rebuilt row".into());
                }
            }
            let compared = last.tables.sides.diff_nodes(
                &keys[..batch.len()],
                self.stacking,
                &mut fresh,
                true,
                &mut staged.rows,
                &mut staged.removals,
            );
            core.table_work().count(|c| c.entries_compared += compared);
        }
        // The comparison's order: items in preorder, removals by table, then key.
        staged.items.sort_by_key(|(at, _)| *at);
        helpers::sort_removals(&mut staged.removals);
        Ok(Some(staged))
    }
}
