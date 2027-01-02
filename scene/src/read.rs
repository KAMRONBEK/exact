//! What a consumer may ask of the last revision it applied. Each answer is derived here from
//! the records, once, so no host decides it again.
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::{walk::input_read, *};
use alloc::borrow::Cow;
use exact_sort::SmallSort;

/// Each scroller's live offset, which the platform owns while it scrolls.
pub type Offset<'a> = &'a dyn Fn(u32) -> (f32, f32);

// A modal ends authored inheritance after its own flag.
pub(crate) fn inert_at(blocked: bool, modal: impl FnOnce() -> bool) -> Option<bool> {
    if blocked {
        Some(true)
    } else if modal() {
        Some(false)
    } else {
        None
    }
}

/// What a walk from the roots carries into the children of a node.
#[derive(Clone, Copy, Default)]
struct Above {
    inert: bool,
    /// A native bar draws in place of this part of the scene.
    #[cfg(exact_native)]
    barred: bool,
}

impl Above {
    fn barred(self) -> bool {
        #[cfg(exact_native)]
        return self.barred;
        #[cfg(not(exact_native))]
        false
    }
}

struct StackEntry<'a>(
    &'a (Entry, String),
    #[cfg(all(test, exact_native))] Option<&'a std::cell::Cell<usize>>,
);

impl StackEntry<'_> {
    fn order(&self) -> (u32, u64) {
        let (entry, _) = self.0;
        (entry.stack_order(), entry.visit)
    }
}

impl Ord for StackEntry<'_> {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        #[cfg(all(test, exact_native))]
        if let Some(comparisons) = self.1 {
            comparisons.update(|n| n + 1);
        }
        self.order().cmp(&other.order())
    }
}

impl PartialOrd for StackEntry<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Eq for StackEntry<'_> {}

impl PartialEq for StackEntry<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.order() == other.order()
    }
}

impl Snapshot {
    /// Number of live nodes, including those without a platform view.
    #[doc(hidden)]
    pub fn node_count(&self) -> usize {
        self.items.len()
    }

    /// The node at a place in the store, whose order has no meaning.
    pub fn item_at(&self, place: usize) -> Option<&Item> {
        self.items.at(place)
    }

    pub fn item(&self, node: u32) -> Option<&Item> {
        self.items.get(&node)
    }

    /// Scene roots in structural order, including covered entries.
    pub fn roots(&self) -> &[u32] {
        &self.roots
    }

    /// The padding edge in the displayed border box.
    pub fn padding_edge(&self, node: u32) -> [f64; 2] {
        self.row::<Paint>(node).map_or([0.; 2], |(paint, _)| [paint.left.into(), paint.top.into()])
    }

    /// The node's parent; none for a root.
    pub fn parent(&self, node: u32) -> Option<u32> {
        self.parents.get(&node).copied()
    }

    /// A node's row in a side table.
    pub fn row<R: Side>(&self, node: u32) -> Option<&(R, String)> {
        self.rows::<R>().get(&u64::from(node))
    }

    /// Every row of a side table, borrowed: [`Self::tables`] clones the whole scene.
    pub fn rows<R: Side>(&self) -> &Rows<R> {
        R::of(&self.sides)
    }

    /// The navigation entries, each with its URL, in the router's order. Out of line: each
    /// host reads it after every apply.
    #[inline(never)]
    pub fn entries(&self) -> Vec<&(Entry, String)> {
        self.ordered_entries::<false>(
            #[cfg(all(test, exact_native))]
            (None, false),
        )
    }

    // The comparison counter a native test passes shares the rows' lifetime.
    #[cfg_attr(not(all(test, exact_native)), allow(clippy::needless_lifetimes))]
    pub(crate) fn ordered_entries<'a, const COUNT: bool>(
        &'a self,
        #[cfg(all(test, exact_native))] (comparisons, seed_heap): (
            Option<&'a std::cell::Cell<usize>>,
            bool,
        ),
    ) -> Vec<&'a (Entry, String)> {
        let mut entries: Vec<_> = self
            .sides
            .entries
            .values()
            .map(|row| {
                #[cfg(test)]
                if COUNT {
                    self.work.count(|work| work.entry_reads += 1);
                }
                StackEntry(
                    row,
                    #[cfg(all(test, exact_native))]
                    comparisons,
                )
            })
            .collect();
        #[cfg(not(exact_native))]
        if !entries.is_sorted() {
            entries = alloc::collections::BinaryHeap::from(entries).into_sorted_vec();
        }
        #[cfg(exact_native)]
        if let Some(split) = entries.windows(2).position(|pair| pair[0] > pair[1]) {
            let middle = split + 1;
            let (left, right) = entries.split_at(middle);
            // Unselected tab visits commonly follow a selected stack in visit order.
            // Move their ordered run before the selected suffix in one rotation.
            let prefix = left.iter().take_while(|entry| *entry <= &right[0]).count();
            let rotate = right.last() < left.get(prefix) && right.is_sorted();
            #[cfg(all(test, exact_native))]
            let rotate = rotate && !seed_heap;
            if rotate {
                entries[prefix..].rotate_left(middle - prefix);
            } else {
                entries = alloc::collections::BinaryHeap::from(entries).into_sorted_vec();
            }
        }
        entries.into_iter().map(|ordered| ordered.0).collect()
    }

    /// The applied tables, in preorder, as a fresh walk would make them.
    pub fn tables(&self) -> Tables {
        let mut items = Vec::with_capacity(self.items.len());
        let mut stack = Vec::new();
        for &r in &self.roots {
            self.walk_preorder_with(r, false, &mut stack, &mut |_| {}, &mut |item| {
                items.push(item.clone());
                true
            });
        }
        Tables { roots: self.roots.clone(), items, sides: self.sides.clone() }
    }

    /// The authored role, else the kind's.
    pub fn role(&self, node: u32) -> Option<Role> {
        let authored = self.row::<Authored>(node).and_then(|(r, _)| Role::of(r.role));
        Some(authored.unwrap_or(Kind::of(self.items.get(&node)?.node.kind)?.role()))
    }

    /// The object `host` makes for the node: its kind's tier, raised by its rows in the tables
    /// that raise one.
    pub fn tier(&self, node: u32, host: Host) -> Option<Tier> {
        let n = self.items.get(&node)?.node;
        Some(self.sides.tier(node, host, Kind::of(n.kind)?.tier(host, n.flags)))
    }

    /// Whether the node is `display: none`: it and its subtree draw nothing.
    pub fn display_none(&self, node: u32) -> bool {
        self.row::<Authored>(node).is_some_and(|(r, _)| r.state & state::DISPLAYNONE != 0)
    }

    /// The accessible name: the authored label, else, for a role named by its content, its
    /// text in reading order. Paragraphs are separated by spaces, inline runs carry their own.
    pub fn name(&self, node: u32) -> Option<String> {
        self.name_in(node, true, &mut String::new()).map(Cow::into_owned)
    }

    /// As `name`, without the content below `node` that the presenter hides itself.
    pub fn name_without(&self, node: u32, hides: impl Fn(u32) -> bool) -> Option<String> {
        self.name_hiding(node, true, hides, &mut String::new()).map(Cow::into_owned)
    }

    /// Borrow a label or single caption from this revision. Only a name
    /// assembled from several parts needs the caller's buffer.
    pub fn name_with<'a>(&'a self, node: u32, buffer: &'a mut String) -> Option<&'a str> {
        match self.name_in(node, true, buffer)? {
            Cow::Borrowed(s) => Some(s),
            Cow::Owned(s) => {
                *buffer = s;
                Some(buffer)
            }
        }
    }

    /// The content name for inspection, including covered entry roots and descendants.
    pub fn content_name(&self, node: u32) -> Option<String> {
        self.name_in(node, false, &mut String::new()).map(Cow::into_owned)
    }

    /// An empty or blank `aria-label` leaves the name to the content (Accessible Name and Description
    /// Computation, step 2D).
    pub fn label(&self, node: u32) -> Option<&str> {
        let (_, label) = self.row::<Label>(node)?;
        Some(label.as_str()).filter(|label| !label.trim_ascii().is_empty())
    }

    /// Whether `id` is a `group` inside the tree item `item`. As in a browser, the name of the item
    /// leaves out what such a group holds.
    pub fn named_apart(&self, item: u32, id: u32) -> bool {
        self.role(item) == Some(Role::Treeitem) && self.role(id) == Some(Role::Group)
    }

    fn name_in(&self, node: u32, live: bool, name: &mut String) -> Option<Cow<'_, str>> {
        self.name_hiding(node, live, |_| false, name)
    }

    fn name_hiding(
        &self,
        node: u32,
        live: bool,
        hides: impl Fn(u32) -> bool,
        name: &mut String,
    ) -> Option<Cow<'_, str>> {
        if let Some(label) = self.label(node) {
            return Some(Cow::Borrowed(label));
        }
        let mut first_part: Option<&str> = None;
        name.clear();
        let role = self.role(node)?;
        if !role.from_content() {
            return Some(Cow::Borrowed(""));
        }
        let mut in_paragraph = false;
        self.walk_preorder(node, live, &mut |_| {}, &mut |item| {
            let id = item.node.node;
            let hidden =
                |(r, _): &(Authored, _)| r.state & (state::HIDDEN | state::DISPLAYNONE) != 0;
            let apart = || role == Role::Treeitem && self.role(id) == Some(Role::Group);
            if id != node && (self.row::<Authored>(id).is_some_and(hidden) || hides(id) || apart())
            {
                return false;
            }
            let text = item.node.kind == Kind::Text as u32;
            // The outer Text starts a paragraph even when only its leaves have strings.
            in_paragraph = in_paragraph
                && text
                && self
                    .parent(id)
                    .and_then(|p| self.item(p))
                    .is_some_and(|parent| parent.node.kind == Kind::Text as u32);
            let label = if id == node { None } else { self.label(id) };
            if let Some(part) = label
                .or_else(|| self.row::<Text>(id).map(|(_, s)| s.as_str()))
                .filter(|s| !s.is_empty())
            {
                if name.is_empty() && first_part.is_none() {
                    first_part = Some(part);
                } else {
                    if let Some(first) = first_part.take() {
                        name.reserve((first.len() + 1 + part.len()).max(64));
                        name.push_str(first);
                    }
                    if !in_paragraph {
                        name.push(' ');
                    }
                    name.push_str(part);
                }
                in_paragraph = text;
            }
            label.is_none()
        });
        Some(match first_part {
            Some(first) => Cow::Borrowed(first),
            None => Cow::Owned(core::mem::take(name)),
        })
    }

    /// Whether authored inertness or a covered entry prevents input and accessibility.
    pub fn inert(&self, node: u32) -> bool {
        self.inert_reading(node, None, self.authored_inert != 0)
    }

    /// As `inert`, with the parent's answer from this same snapshot and modal state.
    #[inline]
    pub fn inert_with_parent(&self, node: u32, parent: impl FnOnce(u32) -> bool) -> bool {
        if self.has_coverage() {
            // A layer can escape a bar, and a modal stops authored inheritance but
            // not entry coverage. The parent's one bit cannot distinguish the two.
            #[cfg(exact_native)]
            if self.is_layer(node) {
                return self.inert(node);
            }
            if self.modal_root(node) {
                return self.inert(node);
            }
            if self.covered_at(node, node, None, None) {
                return true;
            }
        } else if !self.has_authored_inert() {
            return false;
        }
        self.item(node)
            .is_some_and(|item| self.authored_in_walk(item, self.parent(node).is_some_and(parent)))
    }

    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn counted_inert(&self, node: u32, work: &core::cell::Cell<[usize; 3]>) -> bool {
        let facts = Facts { work: Some(work), ..Facts::default() };
        self.inert_reading(node, Some(&facts), self.has_authored_inert())
    }

    pub(crate) fn inert_reading(&self, node: u32, facts: Option<&Facts>, inherits: bool) -> bool {
        self.inert_reading_skipping(
            node,
            facts,
            inherits,
            self.has_coverage(),
            None,
            Self::inert_boundary,
        )
    }

    fn inert_reading_skipping(
        &self,
        node: u32,
        facts: Option<&Facts>,
        mut inherits: bool,
        coverage: bool,
        skip_table_cover: Option<u32>,
        boundary: impl Fn(&Self, u32) -> bool,
    ) -> bool {
        let mut at = Some(node);
        while let Some(id) = at.filter(|_| coverage || inherits) {
            if coverage && self.covered_at(node, id, facts, skip_table_cover) {
                return true;
            }
            if inherits {
                let own = input_read(facts, || {
                    self.item(id).is_some_and(|i| i.node.flags & flag::AUTHOREDINERT != 0)
                });
                match inert_at(own, || boundary(self, id)) {
                    Some(true) => return true,
                    Some(false) => inherits = false,
                    None => {}
                }
            }
            at = input_read(facts, || self.parent(id));
        }
        false
    }

    /// Whether a later entry or a platform cover hides this part of the scene.
    pub fn navigation_covered(&self, node: u32) -> bool {
        self.inert_reading(node, None, false)
    }

    /// Whether a cover starts at `node`. It hides all in the node except a dialog or popover, so a
    /// walk from the root that leaves those out needs no `navigation_covered` of each node.
    pub fn starts_cover(&self, node: u32) -> bool {
        #[cfg(exact_native)]
        if self.has_covered() && self.bar_replaces(node) {
            return true;
        }
        self.covered.contains(&node)
    }

    /// Nodes where a cover starts. A retained tree can hide the subtree there. Where native bars
    /// cover a header, the subtree can hold a dialog or popover that stays uncovered.
    pub fn cover_roots(&self) -> impl Iterator<Item = u32> + '_ {
        let roots = self.covered.iter().copied();
        #[cfg(exact_native)]
        let roots = roots.chain(
            self.rows::<Covered>().values().filter_map(|(r, _)| (r.whole != 0).then_some(r.node)),
        );
        roots
    }

    /// Whether an uncovered sheet, full screen or page inside one starts at `node`.
    pub fn modal_root(&self, node: u32) -> bool {
        self.modals.contains(&node)
    }

    /// The presenter gates closed dialogs separately. Inline alerts and
    /// popovers still inherit from their position in the document.
    #[cfg(exact_native)]
    pub fn modal_dialog(&self, node: u32) -> bool {
        let Some((dialog, _)) = self.row::<Dialog>(node) else { return false };
        if dialog.commanded == 0 {
            return false;
        }
        #[cfg(any(exact_popovers, all(exact_android_canvas, not(exact_core_product))))]
        if dialog.kind == 3 && !self.modal_panels.is_empty() {
            return self
                .item(node)
                .is_some_and(|i| self.modal_panels.contains(&(node, i.node.generation)));
        }
        dialog.kind != 3
    }

    /// A batch can close a dialog and reopen it in a different mode.
    /// Test the candidate presentation against the current ancestors.
    #[cfg(exact_native)]
    pub fn dialog_can_open(&self, node: u32, modal: bool) -> bool {
        self.row::<Dialog>(node).is_some_and(|(d, _)| d.commanded != 0)
            && !self.inert_reading_skipping(
                node,
                None,
                self.has_authored_inert(),
                self.has_coverage(),
                None,
                |s, id| if id == node { modal } else { s.inert_boundary(id) },
            )
    }

    /// A dialog with a popover attribute can be shown either way. Only its
    /// presenter knows which command opened this generation.
    #[cfg(any(exact_popovers, all(exact_android_canvas, not(exact_core_product))))]
    pub fn set_modal_panels(&mut self, panels: Vec<(u32, u32)>) -> bool {
        if self.modal_panels == panels {
            return false;
        }
        self.modal_panels = panels;
        true
    }

    /// Modal openings of nodes also eligible for popover presentation.
    #[cfg(exact_native)]
    pub fn modal_panels(&self) -> &[(u32, u32)] {
        #[cfg(exact_popovers)]
        return &self.modal_panels;
        #[cfg(not(exact_popovers))]
        &[]
    }

    #[cfg(exact_native)]
    pub fn set_modal_panel(&mut self, _node: u32, _modal: bool) -> bool {
        #[cfg(exact_popovers)]
        {
            let panel = self.item(_node).filter(|_| _modal).map(|i| (_node, i.node.generation));
            if panel.is_some_and(|key| self.modal_panels.contains(&key)) {
                return false;
            }
            let n = self.modal_panels.len();
            self.modal_panels.retain(|&(node, _)| node != _node);
            self.modal_panels.extend(panel);
            panel.is_some() || n != self.modal_panels.len()
        }
        #[cfg(not(exact_popovers))]
        false
    }

    fn inert_boundary(&self, node: u32) -> bool {
        #[cfg(exact_native)]
        if self.modal_dialog(node) {
            return true;
        }
        self.modal_root(node)
    }

    fn has_inert_boundaries(&self) -> bool {
        #[cfg(exact_native)]
        if !self.rows::<Dialog>().is_empty() {
            return true;
        }
        !self.modals.is_empty()
    }

    /// Authored inertness, including inheritance up to a modal boundary.
    pub fn authored_inert(&self, node: u32) -> bool {
        self.authored_inert_with(node, |_| false)
    }

    /// A companion presenter supplies the modal roots absent from the scene tables.
    pub fn authored_inert_with(&self, node: u32, dialog: impl Fn(u32) -> bool) -> bool {
        self.inert_reading_skipping(node, None, self.has_authored_inert(), false, None, |s, id| {
            s.inert_boundary(id) || dialog(id)
        })
    }

    fn has_coverage(&self) -> bool {
        self.has_covered() || !self.covered.is_empty()
    }

    /// Whether a cover that starts at `id` reaches `node`, which is `id` or inside it.
    fn covered_at(&self, node: u32, id: u32, facts: Option<&Facts>, _skip: Option<u32>) -> bool {
        #[cfg(exact_native)]
        if _skip != Some(id)
            && (facts.is_some() || self.has_covered())
            && input_read(facts, || self.bar_replaces(id))
            && !self.layer_between(node, id, facts)
        {
            return true;
        }
        let _ = node;
        input_read(facts, || self.covered.contains(&id))
    }

    /// Whether a native bar draws in place of `id`.
    #[cfg(exact_native)]
    pub(crate) fn bar_replaces(&self, id: u32) -> bool {
        self.row::<Covered>(id).is_some_and(|(r, _)| r.whole != 0)
    }

    /// Whether a dialog or popover inside `bar` holds `node`. It is presented over the page,
    /// so the bar that replaces the place where it is written does not cover it. Only its
    /// presenter knows whether it is open, as for one written elsewhere in the page.
    #[cfg(exact_native)]
    fn layer_between(&self, node: u32, bar: u32, facts: Option<&Facts>) -> bool {
        !self.rows::<Dialog>().is_empty()
            && core::iter::successors(Some(node), |&id| input_read(facts, || self.parent(id)))
                .take_while(|&id| id != bar)
                .any(|id| input_read(facts, || self.is_layer(id)))
    }

    /// An inline dialog, which no command opens, is drawn where it is written.
    #[cfg(exact_native)]
    fn is_layer(&self, id: u32) -> bool {
        self.row::<Dialog>(id).is_some_and(|(dialog, _)| dialog.commanded != 0)
    }

    /// Whether a walk that found `above` around `id` is under a native bar at `id`. None
    /// leaves out the whole subtree, which holds no layer.
    #[cfg(exact_native)]
    fn barred_in_walk(&self, id: u32, above: bool) -> Option<bool> {
        let barred = (above || self.has_covered() && self.bar_replaces(id)) && !self.is_layer(id);
        (!barred || !self.rows::<Dialog>().is_empty()).then_some(barred)
    }

    #[cfg(exact_native)]
    fn presenter_blocked(&self) -> bool {
        if self.modals.is_empty() {
            return false;
        }
        #[cfg(not(exact_core_no_std))]
        if let Some(index) = &self.entry_index {
            return index.mode().2.is_some();
        }
        self.rows::<crate::Entry>()
            .values()
            .any(|(row, _)| self.modals.contains(&row.node) && !row.presenter_live())
    }

    /// A disabled bar control remains discoverable until its presenter is covered.
    pub fn native_chrome_control_exposed(&self, id: u32) -> bool {
        self.is_native_chrome_item(id, None, true)
    }

    /// Whether `node` is an active tab control projected onto a native `UITabBarController`
    /// item (`Table::TabBarItem` under a visible `Table::TabBar`), or an active header bar
    /// button projected onto a native `UINavigationBar` `UIBarButtonItem` (`Table::ChromeItem`
    /// under a visible `Table::Chrome`). Skips ONLY the bar's own native-chrome cover while
    /// preserving authored `inert`, open modals, and any other cover.
    fn is_native_chrome_item(&self, id: u32, facts: Option<&Facts>, allow_disabled: bool) -> bool {
        #[cfg(exact_native)]
        {
            if let Some((item, _)) = input_read(facts, || self.row::<crate::TabBarItem>(id)) {
                if let Some((bar, _)) = input_read(facts, || self.row::<crate::TabBar>(item.bar)) {
                    let bar_visible = bar.hidden == 0;
                    let enabled = item.flags & (1 << 1) == 0;
                    let modal_open = self.presenter_blocked();
                    if !bar_visible || (!enabled && !allow_disabled) || modal_open {
                        return false;
                    }
                    return !self.inert_reading_skipping(
                        id,
                        facts,
                        self.authored_inert != 0,
                        self.has_coverage(),
                        if item.flags & 256 != 0 {
                            // A sidebar link or action sits under its section's cover.
                            input_read(facts, || self.parent(id))
                        } else {
                            Some(item.bar)
                        },
                        Self::inert_boundary,
                    );
                }
            }
            if let Some((item, _)) = input_read(facts, || self.row::<crate::ChromeItem>(id)) {
                if let Some((chrome, _)) =
                    input_read(facts, || self.row::<crate::Chrome>(item.route))
                {
                    let bar_visible = if item.flags & (1 << 6) != 0 {
                        let parent = |node| input_read(facts, || self.parent(node));
                        let page = parent(item.header);
                        // A split owns the bar on its column. Only the page with the
                        // projected header may also supply its bottom toolbar.
                        let owns = page == Some(item.route)
                            || cfg!(any(exact_split_detail_bar, not(exact_core_product)))
                                && chrome.header != 0
                                && chrome.header != item.header
                                && page.is_some_and(|id| {
                                    parent(id) == Some(item.route)
                                        && parent(chrome.header) == Some(id)
                                });
                        item.flags & (1 << 7) == 0
                            && owns
                            && input_read(facts, || self.role(item.header)) == Some(Role::Toolbar)
                    } else {
                        chrome.bar != 2 && chrome.header == item.header
                    };
                    let enabled = item.flags & (1 << 1) == 0;
                    let readout = item.flags & (1 << 5) != 0;
                    if !bar_visible || (!enabled && !allow_disabled) || readout {
                        return false;
                    }
                    if self.presenter_blocked() && !self.modals.contains(&item.route) {
                        return false;
                    }
                    return !self.inert_reading_skipping(
                        id,
                        facts,
                        self.authored_inert != 0,
                        self.has_coverage(),
                        Some(item.header),
                        Self::inert_boundary,
                    );
                }
            }
        }
        let _ = (id, facts, allow_disabled);
        false
    }

    pub fn authored_in_walk(&self, item: &Item, inherited: bool) -> bool {
        inert_at(item.node.flags & flag::AUTHOREDINERT != 0, || {
            inherited && self.inert_boundary(item.node.node)
        })
        .unwrap_or(inherited)
    }

    #[cfg(test)]
    fn preorder_visiting(&self, node: u32, live: bool, visit: &mut impl FnMut()) -> Vec<u32> {
        let mut out = Vec::new();
        self.walk_preorder(node, live, &mut |_| visit(), &mut |item| {
            out.push(item.node.node);
            true
        });
        out
    }

    // A consumer that has read a whole subtree (for example an authored label)
    // can decline its children without changing the live traversal rules.
    fn walk_preorder(
        &self,
        node: u32,
        live: bool,
        visit: &mut impl FnMut(usize),
        enter: &mut impl FnMut(&Item) -> bool,
    ) {
        let mut stack = Vec::new();
        self.walk_preorder_with(node, live, &mut stack, visit, enter);
    }

    fn walk_preorder_with(
        &self,
        node: u32,
        live: bool,
        stack: &mut Vec<(u32, Above)>,
        visit: &mut impl FnMut(usize),
        enter: &mut impl FnMut(&Item) -> bool,
    ) {
        let check_inert = live && self.authored_inert != 0;
        if check_inert && self.navigation_covered(node) {
            return;
        }
        // A chain of only children needs no pending siblings. Inertness around `node` does
        // not change its name.
        let mut next = Some((node, Above::default()));
        let mut inline = [(0, Above::default()); 16];
        let mut len = 0usize;
        stack.clear();
        while let Some((id, above)) = next.take().or_else(|| stack.pop()).or_else(|| {
            len = len.checked_sub(1)?;
            Some(inline[len])
        }) {
            visit(stack.capacity());
            let Some(item) = self.item(id).filter(|_| !live || !self.covered.contains(&id)) else {
                continue;
            };
            #[cfg(exact_native)]
            let Some(barred) =
                (if live { self.barred_in_walk(id, above.barred) } else { Some(false) })
            else {
                continue;
            };
            let at = Above {
                inert: check_inert && self.authored_in_walk(item, above.inert),
                #[cfg(exact_native)]
                barred,
            };
            let descend =
                if at.inert { self.has_inert_boundaries() } else { at.barred() || enter(item) };
            if descend {
                next = item.children.first().map(|&child| (child, at));
                let siblings = item.children.iter().skip(1).rev();
                stack.reserve(siblings.len().saturating_sub(inline.len() - len));
                for &child in siblings {
                    if let Some(slot) = inline.get_mut(len) {
                        *slot = (child, at);
                        len += 1;
                    } else {
                        stack.push((child, at));
                    }
                }
            }
        }
    }

    /// Reading order, which is also sequential focus order: the child lists in preorder,
    /// without inert entries.
    pub fn reading_order(&self) -> Vec<u32> {
        self.reading_order_visiting(|| {})
    }

    /// Reading order with one observation per traversal step, including covered roots.
    #[doc(hidden)]
    pub fn reading_order_visiting(&self, mut visit: impl FnMut()) -> Vec<u32> {
        let mut out = if !self.has_coverage() && self.authored_inert == 0 {
            Vec::with_capacity(self.items.len())
        } else {
            Vec::new()
        };
        let mut stack = Vec::new();
        for &r in &self.roots {
            self.walk_preorder_with(r, true, &mut stack, &mut |_| visit(), &mut |item| {
                out.push(item.node.node);
                true
            });
        }
        out
    }

    /// All nodes in structural reading order, including covered entries for inspection.
    pub fn all_reading_order(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.items.len());
        let mut stack = Vec::new();
        for &r in &self.roots {
            self.walk_preorder_with(r, false, &mut stack, &mut |_| {}, &mut |item| {
                out.push(item.node.node);
                true
            });
        }
        out
    }

    /// A frame in window coordinates before live scrolling or transforms.
    pub fn window_frame(&self, node: u32) -> Option<(f32, f32, f32, f32)> {
        let n = &self.item(node)?.node;
        // Origins add up from the root, as a walk and `scroll_clip` add them.
        let (x, y) = match self.parent(node) {
            Some(parent) => {
                let (x, y, ..) = self.window_frame(parent)?;
                (x + n.x, y + n.y)
            }
            None => (n.x, n.y),
        };
        Some((x, y, n.width, n.height))
    }

    /// The intersected scroll clips of ancestors, in window space at offset zero.
    /// A node clips descendants, never its own paint or a sibling's.
    pub fn scroll_clip(&self, node: u32) -> Option<(f32, f32, f32, f32)> {
        if self.rows::<ClipRect>().is_empty() {
            return None;
        }
        // Accumulate origins from the root, as hit testing does. Nothing
        // below the nearest clip contributes to its window position.
        let mut inline = [(0., 0., None); 32];
        let mut len = 0;
        let mut spill = Vec::new();
        let mut at = self.parent(node);
        while let Some(id) = at {
            at = self.parent(id);
            let rect = self.row::<ClipRect>(id).map(|(r, _)| r);
            if len == 0 && rect.is_none() {
                continue;
            }
            let n = &self.item(id)?.node;
            let entry = (n.x, n.y, rect);
            if let Some(slot) = inline.get_mut(len) {
                *slot = entry;
                len += 1;
            } else {
                spill.push(entry);
            }
        }
        let (mut wx, mut wy) = (0.0f32, 0.0f32);
        let mut clip = None::<(f32, f32, f32, f32)>;
        for &(nx, ny, rect) in inline[..len].iter().chain(&spill).rev() {
            wx += nx;
            wy += ny;
            if let Some(r) = rect {
                let next = (wx + r.x, wy + r.y, r.width, r.height);
                clip = Some(match clip {
                    None => next,
                    Some((a, b, w, h)) => {
                        let (left, top) = (a.max(next.0), b.max(next.1));
                        let right = (a + w).min(next.0 + next.2).max(left);
                        let bottom = (b + h).min(next.1 + next.3).max(top);
                        (left, top, right - left, bottom - top)
                    }
                });
            }
        }
        clip
    }

    /// Input eligibility, including the covered-entry gate.
    #[cfg(exact_native)]
    fn native_pointer(&self, node: u32) -> bool {
        self.row::<Effect>(node).is_none_or(|(r, _)| r.interactive != 0)
    }
    pub fn takes_input(&self, node: u32) -> bool {
        #[cfg(exact_native)]
        if !self.native_pointer(node) {
            return false;
        }
        self.item(node).is_some_and(|i| takes(i.node.flags) && !self.inert(node))
    }

    #[inline]
    pub(crate) fn paint_rank(&self, node: u32) -> i64 {
        self.row::<PaintOrder>(node).map_or(0, |(r, _)| r.rank)
    }

    /// Stable sibling ranks and IDs, or `None` when the caller can use the child list directly.
    pub fn rank_children<'a>(
        &self,
        children: &[u32],
        inline: &'a mut [(i64, u32); 16],
        spill: &'a mut Vec<(i64, u32)>,
    ) -> Option<&'a [(i64, u32)]> {
        if children.len() <= 1 || self.rows::<PaintOrder>().is_empty() {
            return None;
        }
        let ranked = if let Some(out) = inline.get_mut(..children.len()) {
            for (slot, &child) in out.iter_mut().zip(children) {
                *slot = (self.paint_rank(child), child);
            }
            if out.is_sorted_by_key(|&(rank, _)| rank) {
                return None;
            }
            out
        } else {
            if children.iter().map(|&c| self.paint_rank(c)).is_sorted() {
                return None;
            }
            spill.clear();
            spill.extend(children.iter().map(|&c| (self.paint_rank(c), c)));
            spill.as_mut_slice()
        };
        ranked.small_sort_by_key(|&(rank, _)| rank);
        Some(ranked)
    }

    /// Preorder with each sibling list stably sorted by the producer's stacking rank.
    pub fn paint_order(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.items.len());
        let mut stack: Vec<_> = self.roots.iter().rev().copied().collect();
        let mut inline = [(0i64, 0u32); 16];
        let mut spill = Vec::new();
        while let Some(n) = stack.pop() {
            out.push(n);
            let children = &self.items[&n].children;
            match self.rank_children(children, &mut inline, &mut spill) {
                None => stack.extend(children.iter().rev().copied()),
                Some(ranked) => stack.extend(ranked.iter().rev().map(|&(_, c)| c)),
            }
        }
        out
    }

    /// The topmost node that takes input whose hit region (its frame and slop) holds the
    /// point inside every ancestor's clip, given each scroller's live offset, which the
    /// platform owns while it scrolls.
    pub fn hit(&self, x: f32, y: f32, offset: Offset) -> Option<u32> {
        self.roots.iter().rev().find_map(|&r| {
            self.hit_in(
                r,
                (0., 0.),
                (x, y),
                offset,
                Above::default(),
                #[cfg(test)]
                &|| {},
            )
        })
    }

    fn hit_in(
        &self,
        id: u32,
        origin: (f32, f32),
        at: (f32, f32),
        offset: Offset,
        above: Above,
        #[cfg(test)] visit: &dyn Fn(),
    ) -> Option<u32> {
        #[cfg(test)]
        visit();
        let item = self.item(id).filter(|_| !self.covered.contains(&id))?;
        let state = Above {
            inert: self.authored_inert != 0 && self.authored_in_walk(item, above.inert),
            #[cfg(exact_native)]
            barred: self.barred_in_walk(id, above.barred)?,
        };
        if state.inert && !self.has_inert_boundaries() {
            return None;
        }
        let n = &item.node;
        let (ox, oy) = (origin.0 + n.x, origin.1 + n.y);
        let within =
            |x: f32, y: f32, w: f32, h: f32| at.0 >= x && at.0 < x + w && at.1 >= y && at.1 < y + h;
        // A ClipRect bounds descendants only, in the owner's box before its own offset (R16).
        let open = |(c, _): &(ClipRect, String)| within(ox + c.x, oy + c.y, c.width, c.height);
        // A covered bar is not on screen, so it does not clip a layer written in it.
        let clip = self.row::<ClipRect>(id).filter(|_| !state.barred());
        if !item.children.is_empty() && clip.is_none_or(open) {
            let (sx, sy) = if n.flags & flag::SCROLLS != 0 { offset(id) } else { (0., 0.) };
            let child_origin = (ox - sx, oy - sy);
            let check = |child| {
                self.hit_in(
                    child,
                    child_origin,
                    at,
                    offset,
                    state,
                    #[cfg(test)]
                    visit,
                )
            };
            let mut inline = [(0i64, 0u32); 16];
            let mut spill = Vec::new();
            let hit = match self.rank_children(&item.children, &mut inline, &mut spill) {
                None => item.children.iter().rev().copied().find_map(check),
                Some(ranked) => ranked.iter().rev().find_map(|&(_, c)| check(c)),
            };
            if hit.is_some() {
                return hit;
            }
        }
        #[cfg(exact_native)]
        if !self.native_pointer(id) {
            return None;
        }
        if !takes(n.flags) || state.inert || state.barred() {
            return None;
        }
        let s = self.row::<Slop>(id).map_or(Slop::default(), |(s, _)| *s);
        let (w, h) = (n.width + s.left + s.right, n.height + s.top + s.bottom);
        within(ox - s.left, oy - s.top, w, h).then_some(id)
    }

    /// The node an input names, if it is still what was shown: held at the generation the
    /// input saw, and not inert. A row rebound to another item since has another generation.
    pub fn resolve(&self, target: &Target) -> Refused<u32> {
        let node = target.node;
        let message = match self.target_refusal(target, None, None) {
            None => return Ok(node),
            Some(TargetRefusal::Ahead(held)) => format!("input against revision {} is ahead of the held {held}; resolve it after that revision applies", target.revision),
            Some(TargetRefusal::Gone) => format!("node {node} is gone; the input is dropped"),
            Some(TargetRefusal::Rebound(held)) => format!("node {node} generation {} is stale against the held {held}: it was rebound; the input is dropped", target.generation),
            #[cfg(exact_native)]
            Some(TargetRefusal::Pointer) => format!("node {node} has pointer-events none; target an eligible descendant"),
            Some(TargetRefusal::Inert) => format!("node {node} is inert; target a control outside the inert or covered subtree"),
            Some(TargetRefusal::Kind) => format!("node {node} takes no input; the input is dropped"),
        };
        Err(message)
    }

    #[doc(hidden)]
    pub fn accepts_target(&self, target: &Target) -> bool {
        self.target_refusal(target, None, None).is_none()
    }

    /// `accepts_target` where `inert` also knows which dialog is open.
    pub fn accepts_target_with(&self, target: &Target, inert: impl FnOnce(u32) -> bool) -> bool {
        match self.target_refusal(target, None, None) {
            None => true,
            Some(TargetRefusal::Inert) => {
                self.item(target.node).is_some_and(|i| takes(i.node.flags)) && !inert(target.node)
            }
            _ => false,
        }
    }

    /// A platform Back button represents the named control without a ChromeItem.
    /// Only the cover of its own visible header can be crossed.
    #[cfg(exact_native)]
    pub fn accepts_back_target(&self, target: &Target) -> bool {
        let id = target.node;
        match self.target_refusal(target, None, None) {
            None => true,
            Some(TargetRefusal::Inert) if self.item(id).is_some_and(|i| takes(i.node.flags)) => {
                self.rows::<Chrome>().values().any(|(bar, _)| {
                    bar.back == id
                        && bar.bar != 2
                        && bar.header != 0
                        && (!self.presenter_blocked() || self.modals.contains(&bar.node))
                        && !self.inert_reading_skipping(
                            id,
                            None,
                            self.has_authored_inert(),
                            true,
                            Some(bar.header),
                            Self::inert_boundary,
                        )
                })
            }
            _ => false,
        }
    }

    pub(crate) fn target_refusal(
        &self,
        target: &Target,
        facts: Option<&Facts>,
        observation: Option<Observed>,
    ) -> Option<TargetRefusal> {
        let observed_scroll = matches!(observation, Some(Observed::Scroll));
        let node = target.node;
        if !observed_scroll {
            let held = input_read(facts, || self.header.revision);
            if target.revision > held {
                return Some(TargetRefusal::Ahead(held));
            }
        }
        match input_read(facts, || self.items.get(&node)).map(|i| (i.node.generation, i.node.flags))
        {
            None => Some(TargetRefusal::Gone),
            Some((g, _)) if g != target.generation => Some(TargetRefusal::Rebound(g)),
            Some((_, flags)) if observed_scroll && flags & flag::SCROLLS == 0 => {
                Some(TargetRefusal::Kind)
            }
            #[cfg(exact_native)]
            Some(_) if !observed_scroll && !input_read(facts, || self.native_pointer(node)) => {
                Some(TargetRefusal::Pointer)
            }
            Some(_)
                if self.inert_reading(node, facts, self.authored_inert != 0)
                    && !self.is_native_chrome_item(node, facts, false) =>
            {
                Some(TargetRefusal::Inert)
            }
            Some((_, flags)) if !observed_scroll && !takes(flags) => Some(TargetRefusal::Kind),
            Some(_) => None,
        }
    }
}

pub(crate) enum TargetRefusal {
    Ahead(u64),
    Gone,
    Rebound(u32),
    #[cfg(exact_native)]
    Pointer,
    Inert,
    Kind,
}

pub(crate) fn takes(flags: u32) -> bool {
    flags & (flag::PRESSABLE | flag::EDITABLE) != 0 && flags & flag::DISABLED == 0
}

impl Node {
    /// `opacity` as a host draws it. A pressable box has no platform look, so it fades while
    /// it is disabled, unless its author drew that state (`styled`, the `DisabledStyled` mark).
    pub fn drawn_opacity(&self, opacity: f32, styled: bool) -> f32 {
        let disabled = self.kind == Kind::Pressable as u32 && self.flags & flag::DISABLED != 0;
        if disabled && !styled && opacity == 1. {
            0.45
        } else {
            opacity
        }
    }
}

#[cfg(exact_scene_admission)]
#[path = "titles.rs"]
mod titles;

impl Snapshot {
    /// The published entry for a visit.
    pub fn entry(&self, visit: u64) -> Option<&Entry> {
        self.sides.entries.get(&visit).map(|(entry, _)| entry)
    }

    /// Whether the published field has an enabled single-line submit handler.
    pub fn field_accepts_submit(&self, node: u32) -> bool {
        self.item(node).is_some_and(|item| item.node.flags & flag::FIELDSUBMIT != 0)
    }
}

#[cfg(all(test, exact_native))]
mod authored_inert_tests {
    use super::*;

    #[cfg(exact_scene_admission)]
    fn nested_titles() -> Snapshot {
        let mut scene = Snapshot::default();
        scene.roots.push(1);
        for (id, children) in
            [(1, vec![2, 3]), (2, vec![]), (3, vec![4, 5]), (4, vec![]), (5, vec![])]
        {
            let node = Node { node: id, ..Node::default() };
            scene.put_item(Item { node, children });
        }
        scene.parents.extend([(2, 1), (3, 1), (4, 3), (5, 3)]);
        scene
    }

    #[cfg(exact_scene_admission)]
    #[test]
    fn history_titles_belong_to_the_nearest_visit_even_when_covered() {
        let mut scene = nested_titles();
        for (visit, node) in [(11, 1), (12, 3)] {
            let entry = Entry { visit, node, ..Entry::default() };
            scene.sides.entries.insert(visit, (entry, String::new()));
        }
        for (id, title) in [(2, "Root"), (4, "Detail"), (5, "Earlier")] {
            scene.sides.titles.insert(id.into(), (DocumentTitle::new(id), title.into()));
        }
        let unique = || panic!("distinct visits do not need reading order");
        scene.covered.insert(1);
        assert_eq!(scene.document_title(unique), None);
        let mut titles = BTreeMap::new();
        scene.visit_titles(
            || &[1, 2, 3, 5, 4],
            |visit, title| {
                titles.insert(visit, title);
            },
        );
        assert_eq!(titles, BTreeMap::from([(11, Some("Root")), (12, Some("Detail"))]));
        scene.sides.titles.remove(&2);
        scene.sides.titles.remove(&5);
        scene.sides.titles.get_mut(&4).unwrap().1 = "Renamed".into();
        let mut titles = BTreeMap::new();
        scene.visit_titles(unique, |visit, title| {
            titles.insert(visit, title);
        });
        assert_eq!(titles, BTreeMap::from([(11, None), (12, Some("Renamed"))]));
    }

    #[cfg(exact_scene_admission)]
    #[test]
    fn a_presenter_uses_its_own_title_then_the_app_title_under_a_sheet() {
        let mut scene = nested_titles();
        for (node, title) in [(1, "App"), (2, "Notes"), (4, "Book")] {
            scene.sides.titles.insert(node.into(), (DocumentTitle::new(node), title.into()));
        }
        scene.covered.insert(3);
        scene.modals.insert(2);
        let unique = || panic!("different title scopes need no document order");
        assert_eq!(scene.document_title(unique), Some("Notes"));
        assert_eq!(scene.presenter_title(3, unique), Some("Book"));
        scene.sides.titles.remove(&4);
        assert_eq!(scene.presenter_title(3, unique), Some("App"));
        scene.sides.titles.remove(&1);
        assert_eq!(scene.presenter_title(3, unique), None);
    }

    #[cfg(exact_scene_admission)]
    #[test]
    fn a_projected_header_keeps_its_title_only_on_an_active_route() {
        let mut scene = nested_titles();
        for (id, title) in [(2, "Fallback"), (4, "Earlier"), (5, "Document")] {
            scene.sides.titles.insert(id.into(), (DocumentTitle::new(id), title.into()));
        }
        let unique = || panic!("only a tie should need document order");
        scene.sides.covered.insert(3, (Covered::new(3, 1), String::new()));
        assert_eq!(scene.document_title(unique), Some("Fallback"));
        use exact_schema::bars::Bar;
        for bar in [Bar::Back, Bar::Hidden, Bar::Header] {
            scene.sides.chrome.insert(
                1,
                (Chrome::new(1, bar as u32, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0), String::new()),
            );
            if bar != Bar::Header {
                assert_eq!(scene.document_title(unique), Some("Fallback"));
            }
        }
        assert!(scene.inert(5));
        assert_eq!(scene.reading_order(), [1, 2]);
        assert_eq!(scene.document_title(|| &[1, 2, 3, 4, 5]), Some("Document"));
        scene.sides.titles.remove(&4);
        assert_eq!(scene.document_title(unique), Some("Document"));
        scene.covered.insert(1);
        assert_eq!(scene.document_title(unique), None);
        scene.covered.clear();
        let node = Node { node: 3, flags: flag::AUTHOREDINERT, ..Node::default() };
        scene.put_item(Item { node, children: vec![4, 5] });
        assert_eq!(scene.document_title(unique), Some("Fallback"));
    }

    /// Page 1 holds a header and a paragraph. The header holds a button, and a layer whose
    /// box holds another button.
    fn page_with_a_layer_in_its_header(layer: Option<Dialog>) -> Snapshot {
        let mut scene = Snapshot::default();
        scene.header.revision = 1;
        scene.roots.push(1);
        for (id, y, flags, children) in [
            (1, 0., 0, vec![2, 7]),
            (2, 0., 0, vec![3, 4]),
            (3, 0., flag::PRESSABLE, vec![]),
            (4, 50., 0, vec![5]),
            (5, 0., 0, vec![6]),
            (6, 0., flag::PRESSABLE, vec![]),
            (7, 100., 0, vec![]),
        ] {
            scene.parents.extend(children.iter().map(|&child| (child, id)));
            let (width, height) = (100., 40.);
            let node = Node { node: id, generation: 1, y, flags, width, height, ..Node::default() };
            scene.put_item(Item { node, children });
        }
        scene.sides.covered.insert(2, (Covered::new(2, 1), String::new()));
        scene.sides.dialogs.extend(layer.map(|row| (4, (row, String::new()))));
        scene
    }

    /// The buttons that take a press, checked against every other reader of the cover.
    fn pressed_through_the_cover(scene: &Snapshot) -> Vec<u32> {
        let order = scene.reading_order();
        for id in 1..=7 {
            assert_eq!(order.contains(&id), !scene.inert(id), "node {id} in {order:?}");
            let inherited = scene.inert_with_parent(id, |parent| scene.inert(parent));
            assert_eq!(order.contains(&id), !inherited, "node {id} in {order:?}");
        }
        let takes = |&(id, y): &(u32, f32)| {
            let takes = scene.accepts_target(&Target::new(1, id, 1));
            assert_eq!(scene.hit(10., y, &|_| (0., 0.)), takes.then_some(id), "node {id}");
            takes
        };
        [(3, 10.), (6, 60.)].iter().filter(|at| takes(at)).map(|at| at.0).collect()
    }

    #[cfg(exact_popovers)]
    #[test]
    fn only_the_open_modal_generation_escapes_an_inert_header() {
        let layer = Dialog { node: 4, kind: 3, commanded: 1, ..Dialog::default() };
        let mut scene = page_with_a_layer_in_its_header(Some(layer));
        let node = Node { flags: flag::AUTHOREDINERT, ..scene.item(2).unwrap().node };
        scene.put_item(Item { node, children: vec![3, 4] });
        assert!(!scene.dialog_can_open(4, false));
        assert!(scene.dialog_can_open(4, true));
        assert!(scene.set_modal_panel(4, true));
        assert!(!scene.set_modal_panel(4, true));
        assert_eq!(pressed_through_the_cover(&scene), [6]);
        scene.covered.insert(1);
        assert!(!scene.dialog_can_open(4, true));
        assert!(pressed_through_the_cover(&scene).is_empty());
        scene.covered.clear();
        let node = Node { generation: 2, ..scene.item(4).unwrap().node };
        scene.put_item(Item { node, children: vec![5] });
        assert!(pressed_through_the_cover(&scene).is_empty());
        assert!(scene.set_modal_panel(4, true));
        assert_eq!(scene.modal_panels(), [(4, 2)]);
        assert!(scene.set_modal_panel(4, false));
        assert!(pressed_through_the_cover(&scene).is_empty());
    }

    #[test]
    fn the_cover_of_a_header_ends_at_a_dialog_or_popover_written_in_it() {
        for kind in 0..=3 {
            let layer = Dialog { node: 4, kind, commanded: 1, ..Dialog::default() };
            let mut scene = page_with_a_layer_in_its_header(Some(layer));
            assert_eq!(pressed_through_the_cover(&scene), [6], "dialog kind {kind}");
            assert_eq!(scene.reading_order(), [1, 4, 5, 6, 7]);

            // A page over this one covers its layers too.
            scene.covered.insert(1);
            assert!(pressed_through_the_cover(&scene).is_empty());
            scene.covered.clear();

            // An inert header leaves a popover inert, and a modal dialog not.
            let node = Node { flags: flag::AUTHOREDINERT, ..scene.item(2).unwrap().node };
            scene.put_item(Item { node, children: vec![3, 4] });
            let modal: &[u32] = if kind == 3 { &[] } else { &[6] };
            assert_eq!(pressed_through_the_cover(&scene), modal, "dialog kind {kind}");
        }
        // Content that no command opens is drawn in the header, and goes with it.
        for inline in [None, Some(Dialog { node: 4, ..Dialog::default() })] {
            let scene = page_with_a_layer_in_its_header(inline);
            assert!(pressed_through_the_cover(&scene).is_empty());
        }
    }

    #[test]
    fn unrelated_inert_leaves_the_name_of_a_layer_in_a_covered_header() {
        let layer = Dialog { node: 4, kind: 3, commanded: 1, ..Dialog::default() };
        let mut scene = page_with_a_layer_in_its_header(Some(layer));
        let role = Authored { node: 4, role: Role::Button as u32, ..Authored::default() };
        scene.sides.roles.insert(4, (role, String::new()));
        scene.sides.texts.insert(5, (Text { node: 5, ..Text::default() }, "Help".into()));
        assert_eq!(scene.name(4).as_deref(), Some("Help"));
        let node = Node { flags: flag::AUTHOREDINERT, ..scene.item(7).unwrap().node };
        scene.put_item(Item { node, children: vec![] });
        assert!(scene.has_authored_inert());
        assert_eq!(scene.name(4).as_deref(), Some("Help"));
    }

    #[test]
    fn a_covered_header_does_not_clip_a_layer_written_in_it() {
        let layer = Dialog { node: 4, kind: 3, commanded: 1, ..Dialog::default() };
        let mut scene = page_with_a_layer_in_its_header(Some(layer));
        let clip =
            |node, height| (ClipRect { node, x: 0., y: 0., width: 100., height }, String::new());
        scene.sides.clips.insert(2, clip(2, 40.));
        assert_eq!(pressed_through_the_cover(&scene), [6]);
        // The layer still clips what it holds, and an uncovered header its layer.
        scene.sides.clips.insert(4, clip(4, 5.));
        assert_eq!(scene.hit(10., 60., &|_| (0., 0.)), None);
        scene.sides.clips.remove(&4);
        scene.sides.covered.clear();
        assert_eq!(scene.hit(10., 60., &|_| (0., 0.)), None);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn the_search_for_a_layer_counts_its_reads() {
        let layer = Dialog { node: 4, kind: 3, commanded: 1, ..Dialog::default() };
        let mut scene = page_with_a_layer_in_its_header(Some(layer));
        let reads = |scene: &Snapshot| {
            let work = core::cell::Cell::new([0; 3]);
            assert!(!scene.counted_inert(6, &work));
            work.get()[2]
        };
        let covered = reads(&scene);
        scene.sides.covered.clear();
        scene.covered.insert(99);
        // The dialog row and the parent of the button, its box and the layer.
        assert_eq!(covered - reads(&scene), 6);
    }

    #[test]
    fn removing_unrelated_inert_keeps_covered_header_out_of_both_preorders() {
        let mut scene = Snapshot::default();
        scene.roots.push(1);
        for (id, children) in [(1, vec![2, 4]), (2, vec![3]), (3, vec![]), (4, vec![])] {
            let node = Node { node: id, ..Node::default() };
            scene.put_item(Item { node, children });
        }
        scene.parents.extend([(2, 1), (3, 2), (4, 1)]);
        scene.sides.covered.insert(2, (Covered::new(2, 1), String::new()));
        let mut results = Vec::new();
        for flags in [flag::AUTHOREDINERT, 0] {
            let node = Node { node: 4, flags, ..Node::default() };
            scene.put_item(Item { node, children: vec![] });
            let expected = if flags == 0 { vec![1, 4] } else { vec![1] };
            assert!(scene.inert(2) && scene.inert(3));
            let ordinary = scene.reading_order();
            let counted = scene.preorder_visiting(1, true, &mut || {});
            results.push((expected, ordinary, counted));
        }
        assert!(
            results
                .iter()
                .all(|(expected, ordinary, counted)| expected == ordinary && expected == counted),
            "{results:?}"
        );
    }
}

#[cfg(test)]
#[path = "authored_inert_work.rs"]
mod authored_inert_work;

#[cfg(all(test, exact_native))]
#[test]
fn nearly_ordered_tab_entries_take_linear_comparisons() {
    for visits in [8u64, 64] {
        let mut snapshot = Snapshot::default();
        for visit in 1..=visits {
            let order = if visit == 2 { (1 << 31) | 1 } else { 0 };
            let presented_stack = u32::from(visit <= 2);
            let entry = Entry { visit, order, presented_stack, ..Entry::default() };
            snapshot.sides.entries.insert(visit, (entry, String::new()));
        }
        for seed_heap in [false, true] {
            let comparisons = std::cell::Cell::new(0);
            let start = std::time::Instant::now();
            let entries = snapshot.ordered_entries::<false>((Some(&comparisons), seed_heap));
            println!(
                "{visits} visits, heap seed {seed_heap}: {} comparisons in {:?}",
                comparisons.get(),
                start.elapsed()
            );
            assert!(entries
                .iter()
                .map(|(e, _)| e.visit)
                .eq([1].into_iter().chain(3..=visits).chain([2])));
            assert_eq!(comparisons.get() < 2 * visits as usize, !seed_heap);
        }
    }
}
