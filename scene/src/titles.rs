use super::*;

#[derive(Default)]
struct TitleChoice {
    depth: usize,
    first: Option<u32>,
    rest: Ids,
}

impl TitleChoice {
    fn consider(&mut self, node: u32, depth: usize) {
        if self.first.is_none() || depth > self.depth {
            self.depth = depth;
            self.first = Some(node);
            self.rest.clear();
        } else if depth == self.depth && self.first != Some(node) {
            self.rest.insert(node);
        }
    }

    fn resolve<'a, 's>(
        &self,
        scene: &'s Snapshot,
        order: impl FnOnce() -> &'a [u32],
    ) -> Option<&'s str> {
        let first = self.first?;
        let id = if self.rest.is_empty() {
            first
        } else {
            *order().iter().rev().find(|&&id| id == first || self.rest.contains(&id))?
        };
        scene.row::<DocumentTitle>(id).map(|(_, title)| title.as_str())
    }
}

impl Snapshot {
    fn title_scope(&self, node: u32, at_root: impl Fn(u32) -> bool) -> Option<(u32, usize)> {
        if self.authored_inert(node) {
            return None;
        }
        let mut depth = 0;
        let mut id = node;
        loop {
            if at_root(id) {
                return Some((id, depth));
            }
            if self.covered.contains(&id) {
                return None;
            }
            let parent = self.parent(id);
            // A bar replaces the header's views, leaving its metadata on the route.
            #[cfg(exact_native)]
            if self.has_covered() && self.row::<Covered>(id).is_some_and(|(r, _)| r.whole != 0) {
                let (chrome, _) = self.row::<Chrome>(parent?)?;
                if chrome.header != id || chrome.bar != exact_schema::bars::Bar::Header as u32 {
                    return None;
                }
            }
            let Some(next) = parent else { return Some((id, depth)) };
            id = next;
            depth += 1;
        }
    }

    /// The deepest active title, with later structural document order winning a tie.
    pub fn document_title<'a>(&self, order: impl FnOnce() -> &'a [u32]) -> Option<&str> {
        let mut choice = TitleChoice::default();
        for (row, _) in self.sides.titles.values() {
            if let Some((_, depth)) = self.title_scope(row.node, |_| false) {
                choice.consider(row.node, depth);
            }
        }
        choice.resolve(self, order)
    }

    /// A sheet covers its presenter for input, but the presenting window still has a title.
    /// A title outside the visits names the window when the presenter has none.
    pub fn presenter_title<'a>(&self, page: u32, order: impl Fn() -> &'a [u32]) -> Option<&str> {
        let mut local = TitleChoice::default();
        let mut fallback = TitleChoice::default();
        for (row, _) in self.sides.titles.values() {
            let Some((root, depth)) =
                self.title_scope(row.node, |id| id == page || self.modal_root(id))
            else {
                continue;
            };
            if root == page {
                local.consider(row.node, depth);
            } else if !self.modal_root(root) {
                fallback.consider(row.node, depth);
            }
        }
        local.resolve(self, &order).or_else(|| fallback.resolve(self, order))
    }

    /// Resolve metadata within each mounted visit, including pages below the top.
    /// Emit an absent title too so a retained item can return to its native default.
    pub fn visit_titles<'a, 's>(
        &'s self,
        order: impl Fn() -> &'a [u32],
        mut emit: impl FnMut(u64, Option<&'s str>),
    ) {
        let mut visits: BTreeMap<_, _> = self
            .sides
            .entries
            .values()
            .filter(|(entry, _)| entry.node != 0)
            .map(|(entry, _)| (entry.node, (entry.visit, TitleChoice::default())))
            .collect();
        for (row, _) in self.sides.titles.values() {
            let Some((root, depth)) = self.title_scope(row.node, |id| visits.contains_key(&id))
            else {
                continue;
            };
            if let Some((_, choice)) = visits.get_mut(&root) {
                choice.consider(row.node, depth);
            }
        }
        for (visit, choice) in visits.values() {
            emit(*visit, choice.resolve(self, &order));
        }
    }
}
