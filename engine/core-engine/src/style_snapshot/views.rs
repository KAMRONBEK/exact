//! Reads of the views in a snapshot: its tree, their sites, their tokens and their modes.
use super::*;

impl DevStyleSnapshot {
    #[inline]
    pub(super) fn site_entry(&self, view: ViewId) -> Option<&(NodesId, SharedFrames)> {
        self.sites.get(view.checked_sub(1)? as usize)
    }
    /// Authored plan backing this snapshot.
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Whether the viewport preference is dark mode.
    pub fn viewport_dark(&self) -> bool {
        self.viewport_dark
    }

    /// Underlying layout-free [`StyleTree`] for SSR/development/test inspection.
    pub fn tree(&self) -> &StyleTree {
        &self.tree
    }

    /// Mutable access to the snapshot's [`StyleTree`].
    pub fn tree_mut(&mut self) -> &mut StyleTree {
        &mut self.tree
    }

    /// Root view ids of this snapshot in document order.
    pub fn roots(&self) -> Vec<SsrViewId> {
        self.tree.roots()
    }

    /// Borrow a snapshot node by its [`SsrViewId`].
    pub fn view_node(&self, view: SsrViewId) -> Option<SsrNode<'_>> {
        self.tree.node(view)
    }

    /// Chosen option of a `<select>` node, if any.
    pub fn select_chosen(&self, view: SsrViewId) -> Option<exact_kernel_style::Choice> {
        self.tree.select_chosen(view)
    }

    /// Snapshot `SsrViewId`s whose `testId` equals `test_id`.
    pub fn find_views_by_test_id(&self, test_id: &str) -> Vec<SsrViewId> {
        self.tree.find_by_test_id(test_id)
    }

    fn head_node(&self, id: ViewId) -> Option<exact_plan_kernel_helpers::head::HeadNode<'_>> {
        let node = self.tree.node(id)?;
        let kids = node.children();
        Some((
            node.node_type,
            node.props,
            exact_plan_kernel_helpers::head::Children::owned(kids),
        ))
    }

    /// Active document `<head>` fields (skipping inactive navigation routes).
    pub fn head(&self) -> exact_plan_kernel_helpers::head::Head {
        exact_plan_kernel_helpers::head::head_of(self.tree.roots(), |id| self.head_node(id))
    }

    /// Visible views in reverse sibling order. A retained subtree bypasses route selection.
    pub fn visible_views(
        &self,
        retain: impl Fn(ViewId, &exact_kernel_style::PropList) -> bool,
    ) -> Vec<ViewId> {
        let mut pending: Vec<_> = self.roots().into_iter().map(|id| (id, false)).collect();
        let mut hidden = std::collections::HashSet::new();
        let mut views = Vec::new();
        while let Some((id, retained)) = pending.pop() {
            let node = self.head_node(id).expect("mounted view");
            let retained = retained || retain(id, node.1);
            if !retained {
                if hidden.contains(&id) {
                    continue;
                }
                hidden.extend(exact_plan_kernel_helpers::head::unselected(
                    &|id| self.head_node(id),
                    &node,
                ));
            }
            pending.extend(node.2.iter().map(|id| (id, retained)));
            views.push(id);
        }
        views
    }

    /// Whether `view` lies under a route unselected by its navigation root.
    pub fn inactive(&self, view: ViewId) -> bool {
        exact_plan_kernel_helpers::head::inactive_of(
            view,
            |id| self.head_node(id),
            |id| self.tree.node(id).and_then(|n| n.parent),
            |_| None,
        )
    }

    /// Authored plan `NodesId` for a snapshot `ViewId`.
    pub fn view_site(&self, view: ViewId) -> Option<NodesId> {
        self.site_entry(view).map(|(site, _)| *site)
    }

    /// Outer to inner, with each row's evaluated key.
    /// Request row ordinals through [`project_document`] before comparing duplicate keys.
    pub fn view_occurrences(
        &self,
        view: ViewId,
    ) -> impl DoubleEndedIterator<Item = SsrOccurrence<'_>> {
        self.site_entry(view)
            .into_iter()
            .flat_map(|(_, frames)| frames_to_occurrences(frames))
    }

    /// Authored plan `NodesId` and lexical [`SsrInstanceStep`] path for a snapshot `ViewId`.
    pub fn view_site_path(&self, view: ViewId) -> Option<(NodesId, Vec<SsrInstanceStep>)> {
        self.site_entry(view)
            .map(|(site, frames)| (*site, frames_to_steps(frames)))
    }

    /// Every mounted `(ViewId, NodesId, Vec<SsrInstanceStep>)` in kernel-view order.
    pub fn view_sites_all(&self) -> Vec<(ViewId, NodesId, Vec<SsrInstanceStep>)> {
        self.sites
            .iter()
            .enumerate()
            .map(|(idx, (site, frames))| ((idx + 1) as ViewId, *site, frames_to_steps(frames)))
            .collect()
    }

    /// Virtualized `List` snapshot for a mounted `List` `ViewId`, if any.
    pub fn collection(&self, view: ViewId) -> Option<&SsrCollection> {
        self.collections.get(&view)
    }

    /// Map a `CoreEngine` `Node` to its snapshot [`SsrNode`].
    pub fn node(&self, node: Node) -> Option<SsrNode<'_>> {
        self.tree.node(self.mapping.to_view(node)?)
    }

    /// Map a snapshot `ViewId` (e.g. returned by `NodeRef::source_of`) back to `CoreEngine` `Node`.
    pub fn map_back(&self, view: ViewId) -> Node {
        self.mapping.to_core(view).unwrap_or(view)
    }

    /// Authored plan `NodesId` for a mounted `CoreEngine` node.
    pub fn site_of(&self, node: Node) -> Option<NodesId> {
        self.view_site(self.mapping.to_view(node)?)
    }

    /// Every mounted `(CoreEngine Node, authored NodesId)` pair in the snapshot.
    pub fn sites_all(&self) -> Vec<(Node, NodesId)> {
        match &self.mapping {
            NodeMapping::Identity(_) => self
                .sites
                .iter()
                .enumerate()
                .map(|(i, &(s, _))| ((i + 1) as Node, s))
                .collect(),
            NodeMapping::Mapped(c2k, _) => c2k
                .iter()
                .filter_map(|(&c, &v)| Some((c, self.site_entry(v)?.0)))
                .collect(),
        }
    }

    /// Resolved token names and authored text for `(node, row)`, if a token was read.
    pub fn row_token(&self, node: Node, row: StyleId) -> Option<(Vec<String>, String)> {
        self.view_row_token(self.mapping.to_view(node)?, row)
    }

    /// Resolved token names and authored text for a snapshot `ViewId`.
    pub fn view_row_token(&self, view: ViewId, row: StyleId) -> Option<(Vec<String>, String)> {
        self.tokens.get(&(view, row)).map(|t| (**t).clone())
    }

    /// Every `(property_name, token_text)` pair written on `node` via a design token.
    pub fn node_tokens(&self, node: Node) -> Vec<(String, String)> {
        let Some(view) = self.mapping.to_view(node) else {
            return Vec::new();
        };
        let mut out: Vec<(String, String)> = self
            .tokens
            .iter()
            .filter(|((v, _), _)| *v == view)
            .map(|((_, row), tok)| (row.name().to_owned(), tok.1.clone()))
            .collect();
        out.sort();
        out
    }

    /// Effective mode tuple index at `node`.
    pub fn tuple_at(&self, node: Node) -> u32 {
        self.mapping
            .to_view(node)
            .and_then(|view| self.tuples.get(&view).copied())
            .unwrap_or(0)
    }

    /// Effective mode tuple index at snapshot `ViewId`.
    pub fn view_tuple_at(&self, view: ViewId) -> u32 {
        self.tuples.get(&view).copied().unwrap_or(0)
    }

    /// Window-level `(axis_name, value_name)` mode assignments.
    pub fn modes(&self) -> Vec<(String, String)> {
        decode_tuple_modes(&self.plan, 0)
    }

    /// Effective `(axis_name, value_name)` mode assignments at `node`.
    pub fn modes_of_view(&self, node: Node) -> Option<Vec<(String, String)>> {
        Some(decode_tuple_modes(&self.plan, self.tuple_at(node)))
    }

    /// Active `(RegionsId, arm_index, Option<ComponentUsesId>)` regions in this snapshot.
    pub fn active_regions(&self) -> &BTreeSet<(RegionsId, usize, Option<ComponentUsesId>)> {
        &self.active_regions
    }
}
