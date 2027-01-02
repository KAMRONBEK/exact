//! Which rows a drop moves, and what the list keeps until its rows arrive.
use super::*;

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Whether the action of this list's `reorderdrop` takes the keys of all the rows that move.
    pub fn drops_several(&self, id: SlotId) -> bool {
        let handler = self.invocation(id, exact_plan::EventKind::Reorderdrop, None);
        handler.is_ok_and(|(action, args, _)| {
            let mut params = self.plan.action(action).params.iter();
            let key = params.nth(args.len());
            key.is_some_and(|p| {
                self.plan.type_(self.plan.param(p).ty).kind == exact_plan::TypeKind::List
            })
        })
    }

    /// The identities (`"s:card-1"`) of the rows that a drop of `item` moves, in the order of
    /// the source, and the row in front of which they land, or `None` for the end. The full
    /// index holds them also when they are out of the window. There is no answer for a row that
    /// a list does not have, or when a move would leave every row where it is.
    pub fn reorder_drop(
        &self,
        source: SlotId,
        target: SlotId,
        item: &str,
        before: Option<&str>,
        several: bool,
        copy: bool,
    ) -> Option<(Vec<String>, Option<String>)> {
        let list = self.list(source)?;
        let index = list.index.borrow();
        let at = index.position(item)?;
        // A list whose own action takes one key lifts one row.
        let several = several && self.drops_several(source);
        let with = several.then(|| self.selected_with(list, at)).flatten();
        let rows = with.unwrap_or_else(|| vec![at]);
        let moved = || rows.iter().filter_map(|&i| Some(index.key(i)?.to_owned()));
        if source != target {
            let target = self.list(target)?.index.borrow();
            let has = |key: &str| target.position(key).is_some();
            return (before.is_none_or(has) && !moved().any(|key| has(&key)))
                .then(|| (moved().collect(), before.map(str::to_owned)));
        }
        let mut to = before.map_or(Some(index.len()), |key| index.position(key))?;
        // Only a row that stays can be the one in front of which the others land.
        while rows.binary_search(&to).is_ok() {
            to += 1;
        }
        let (first, end) = (rows[0], rows[rows.len() - 1] + 1);
        (copy || end - first != rows.len() || to != end)
            .then(|| (moved().collect(), index.key(to).map(str::to_owned)))
    }

    #[cfg(not(exact_list_selection))]
    fn selected_with(&self, _: &List, _: usize) -> Option<Vec<usize>> {
        None
    }

    /// The identity of the row after this one in a windowed list, mounted or not.
    #[cfg(not(exact_core_product))]
    pub fn list_row_after(&self, id: SlotId, item: &str) -> Option<String> {
        let index = self.list(id)?.index.borrow();
        Some(index.key(index.position(item)? + 1)?.to_owned())
    }

    /// Hold the scroll position when the next edit moves these rows, as the drop showed it.
    pub fn list_remember_reorder_drop(&mut self, id: SlotId, rows: BTreeSet<String>) {
        if const { SELECT & crate::WINDOWS == 0 } {
            return;
        }
        if let Some((list, _)) = self.window_mut(id) {
            list.pending_reorder_drop = Some(rows);
        }
    }
}
