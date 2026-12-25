//! Links, places and removes the rows of the layout tree.

use super::*;

impl LayoutSeam {
    fn link_neighbors(
        &mut self,
        parent: SlotId,
        prev: Option<SlotId>,
        next: Option<SlotId>,
        j: &mut TxnJournal,
    ) -> Result<(), CoreFault> {
        if let Some(p) = prev {
            self.edit(p, j)?.next = next;
        } else {
            self.edit(parent, j)?.first = CompactSlot::from_option(next);
        }
        if let Some(n) = next {
            self.edit(n, j)?.prev = prev;
        } else {
            self.edit(parent, j)?.last = CompactSlot::from_option(prev);
        }
        Ok(())
    }
    pub(crate) fn place_before(
        &mut self,
        id: SlotId,
        parent: SlotId,
        before: Option<SlotId>,
        _forward: Option<bool>,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        let row = self.row(id)?;
        if row.parent != Some(parent) || before == Some(id) {
            return Err(CoreFault::StaleBase);
        }
        let (prev, next) = (row.prev, row.next);
        if next == before {
            return Ok(());
        }
        if let Some(b) = before {
            if self.row(b)?.parent != Some(parent) {
                return Err(CoreFault::StaleBase);
            }
        }
        let was_last = self.row(parent)?.last.get();
        self.link_neighbors(parent, prev, next, j)?;
        let left = match before {
            Some(b) => self.row(b)?.prev,
            None => self.row(parent)?.last.get(),
        };
        self.link_neighbors(parent, left, Some(id), j)?;
        self.link_neighbors(parent, Some(id), before, j)?;
        let last = self.row(parent)?.last.get();
        if was_last != last {
            if let Some(l) = was_last {
                self.last(l, false, j, driver)?;
            }
            if let Some(l) = last {
                self.last(l, true, j, driver)?;
            }
        }
        if let Some(d) = driver.as_mut() {
            d.place_before(id, parent, self.in_flow(before))?;
        }
        self.sync_paragraph_runs(id, Some(parent), driver)?;
        self.needs_flush = true;
        Ok(())
    }
    /// `next`, or the first sibling after it that the solver has among the parent's children.
    pub(super) fn in_flow(&self, mut next: Option<SlotId>) -> Option<SlotId> {
        while let Some(r) = next
            .and_then(|b| self.rows.get(b))
            .filter(|r| r.kind.is_top_layer() || r.kind == LayoutKind::Metadata)
        {
            next = r.next;
        }
        next
    }
    fn detach_from_parent(
        &mut self,
        parent: Option<SlotId>,
        prev: Option<SlotId>,
        next: Option<SlotId>,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        let Some(p) = parent else {
            return Ok(());
        };
        self.link_neighbors(p, prev, next, j)?;
        if next.is_none() {
            if let Some(prev) = prev {
                self.last(prev, true, j, driver)?;
            }
        }
        Ok(())
    }
    fn promote_unmounted_child(
        &mut self,
        c: SlotId,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<Option<SlotId>, CoreFault> {
        let row = self.edit(c, j)?;
        row.inherit_next = CompactSlot::NONE;
        row.inherit_prev = CompactSlot::NONE;
        let next = row.next;
        row.parent = None;
        row.prev = None;
        row.next = None;
        let space = row.space;
        row.site.last(&mut row.state, false)?;
        if let Some(d) = driver.as_mut() {
            d.constrain_root(c, space)?;
        }
        self.restyle(c, j, driver)?;
        Ok(next)
    }
    fn start_unmount(
        &mut self,
        id: SlotId,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<Option<(Option<SlotId>, Option<SlotId>)>, CoreFault> {
        let Some(row) = self.rows.get(id) else {
            return Ok(None);
        };
        let (parent, prev, next, child) = (row.parent, row.prev, row.next, row.first.get());
        let (named, inherits) = {
            let style = row.style.get();
            if let Some(insets) = &mut self.insets {
                insets.mark(id, Some(&style), None, j)?;
            }
            (style.named || row.reads_body, style.inherits)
        };
        self.clear_mount_memo();
        self.subscribe(id, inherits, 0, j)?;
        self.depends(id, named, false, j)?;
        self.detach_from_parent(parent, prev, next, j, driver)?;
        Ok(Some((parent, child)))
    }
    fn finish_unmount(
        &mut self,
        id: SlotId,
        parent: Option<SlotId>,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        self.log(id, j)?;
        self.rows.remove(id);
        self.sync_paragraph_runs(id, parent, driver)?;
        self.needs_flush = true;
        Ok(())
    }
    pub(crate) fn unmount(
        &mut self,
        id: SlotId,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        let Some((parent, mut child)) = self.start_unmount(id, j, driver)? else {
            return Ok(());
        };
        if let Some(d) = driver.as_mut() {
            while !d.unmount(id)? {}
        }
        while let Some(c) = child {
            child = self.promote_unmounted_child(c, j, driver)?;
        }
        self.finish_unmount(id, parent, j, driver)
    }
    pub(crate) async fn unmount_async(
        &mut self,
        id: SlotId,
        j: &mut TxnJournal,
        driver: &mut Option<Box<dyn LayoutDriver>>,
    ) -> Result<(), CoreFault> {
        let Some((parent, mut child)) = self.start_unmount(id, j, driver)? else {
            return Ok(());
        };
        if let Some(d) = driver.as_mut() {
            while !d.unmount(id)? {
                crate::stepped::yield_checkpoint().await;
            }
        }
        let mut promoted = 0usize;
        while let Some(c) = child {
            if promoted != 0 && promoted % 4 == 0 {
                crate::stepped::yield_checkpoint().await;
            }
            promoted += 1;
            child = self.promote_unmounted_child(c, j, driver)?;
        }
        self.finish_unmount(id, parent, j, driver)
    }
}
