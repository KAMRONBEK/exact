//! @ref LLP 1115.004 D16 — Windows list/details.
//! @ref LLP 1115.002 D4 — the root list stays in the page, narrowed to its column; details have pane blocks.
//! @ref LLP 1123 D2 — under the owner layout the list is a pane too, in a block of its column.
use super::*;
use exact_kernel::{BlockAxis, BlockShown, BlockSpace, HostBlock, HostCover, Kernel, NodeKey};
use exact_runner::{instance::InstanceStep, InputCommit, Runner};
use std::collections::{BTreeSet, VecDeque};
use std::sync::mpsc;

// Microsoft list/details: stacked at 320–640 epx, beside at 641; SplitView's
// OpenPaneLength defaults to 320. The neutral web shell splits at 840 px.
const THRESHOLD: f32 = if cfg!(target_os = "android") {
    840.
} else if cfg!(windows) {
    641.
} else {
    900.
};
const LIST_WIDTH: f32 = 320.;
const MIN_LIST: f32 = 200.;
const MIN_DETAIL: f32 = 320.;
pub(crate) const DIVIDER: f32 = 1.;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Split {
    pub root: ViewId,
    pub within: ViewId,
    pub list: Option<ViewId>,
    pub list_width: f32,
    pub authored_width: Option<f32>,
    /// The containing block's padding box, in page coordinates.
    pub rect: Rect4,
    pub routes: Vec<ViewId>,
    pub detail: Option<ViewId>,
    pub base: Option<ViewId>,
    pub row: Option<ViewId>,
    pub placeholder: Option<ViewId>,
    pub inert: bool,
    /// Whether the list is laid out in its column's block, as the owner layout lays each split route out in its own
    /// (LLP 1123 D2), rather than narrowed in the page by a cover.
    pub list_block: bool,
    pub hidden: bool,
    pub chevrons: BTreeSet<ViewId>,
}
impl Split {
    pub(crate) fn pane(&self) -> Rect4 {
        let (x, y, w, h) = self.rect;
        (
            x + self.list_width + DIVIDER,
            y,
            w - self.list_width - DIVIDER,
            h,
        )
    }
    pub(crate) fn block(&self, id: ViewId) -> bool {
        self.routes.contains(&id) || self.placeholder == Some(id)
    }
    /// The list's column, in page coordinates.
    pub(crate) fn list(&self) -> Rect4 {
        (self.rect.0, self.rect.1, self.list_width, self.rect.3)
    }
    /// The page-space rectangle of the split's block for `id`: a detail's pane, or the list's column where the list
    /// has a block (`list_block`).
    pub(crate) fn column(&self, id: ViewId) -> Option<Rect4> {
        match self.block(id) {
            true => Some(self.pane()),
            false => (self.list_block && id == self.root).then(|| self.list()),
        }
    }
    pub(crate) fn blocks(&self) -> impl Iterator<Item = ViewId> + '_ {
        self.routes.iter().copied().chain(self.placeholder)
    }
}

/// A route a list row's action pushed: the base of the pane while it is
/// shown, and the row it marks selected until that row is gone or recycled.
/// It lives with its route's visit and its list, whatever the stack asks, and
/// counts only while its list is the split's.
struct Association {
    list: NodeKey,
    /// The visit the press opened or moved, by id: a later visit at the same location is not it
    visit: u64,
    row: Option<NodeKey>,
    route: NodeKey,
    location: String,
}
struct RetainedList {
    key: NodeKey,
    site: Option<(exact_plan::NodesId, Vec<InstanceStep>)>,
}

/// The columns a root could not narrow to, as its trials used them (as asked, clamped to the allocation), while its
/// style, as a failed trial's layout left it, and its allocation and viewport, measured before that trial, stand: a
/// split refused for one column is tried again for another, or once the viewport its lengths resolve against moves,
/// and once for each, not every frame.
struct Refusal {
    style: exact_kernel::StyleProps,
    allocation: Rect4,
    basis: Basis,
    /// Each column, with what the list was weighed with there under the owner layout
    columns: Vec<(f32, Option<Weighing>)>,
}

/// What the list was weighed with in a column (LLP 1123 D9): the owner update, whose band, keyboard, segments and
/// configuration its readers can read, the covers, and the kernel's stamp (`Kernel::layout_stamp`), which moves with
/// every commit that changes something and every layout: a refusal is read again only while nothing of the document has
/// changed, a conservative stamp for what a weighing could read.
#[derive(PartialEq)]
struct Weighing {
    update: exact_kernel::OwnerUpdate,
    covers: Covers,
    stamp: (u64, u64, u64),
}

/// What a trial's fit depends on besides the root's style and its allocation, which the split's own layout cannot
/// move: the viewport the root's viewport lengths resolve against, and the window's unsafe sides, left and right, which
/// its column's band follows under the owner layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Basis {
    viewport: (f32, f32),
    sides: (f32, f32),
}

/// The covers a split gives, by node.
type Covers = BTreeMap<NodeKey, (ViewId, HostCover)>;

/// Whether `a` and `b` lay a box out alike: all of them but what only the geometry facts read, the window map, the
/// reserved regions and the chrome (LLP 1123 D6).
pub(super) fn lays_out_alike(a: &exact_kernel::OwnerUpdate, b: &exact_kernel::OwnerUpdate) -> bool {
    let laid = |u: &exact_kernel::OwnerUpdate| exact_kernel::OwnerUpdate {
        window_map: None,
        regions: None,
        chrome: None,
        ..u.clone()
    };
    laid(a) == laid(b)
}

#[derive(Default)]
pub(crate) struct State {
    pub active: Option<Split>,
    retained: BTreeMap<NodeKey, Option<RetainedList>>,
    refused: BTreeMap<NodeKey, Refusal>,
    logged: BTreeSet<NodeKey>,
    actions: BTreeMap<ViewId, Association>,
    blocks: BTreeMap<NodeKey, ViewId>,
    pub(crate) covers: BTreeMap<NodeKey, (ViewId, HostCover)>,
    /// Under the owner layout, the split last kept, with the update and covers its list was weighed with, while they
    /// stand: the list's own layout is then the weighing
    weighed: Option<(Split, exact_kernel::OwnerUpdate, Covers)>,
    /// The box the split last offered lies in, kept or refused, while the navigation offers one: its scroll can change
    /// what the split is weighed with, so it is watched though no owner lies in it (`SafeArea::owner_anchors`).
    pub(super) offered: Option<ViewId>,
    /// How many times a list has been weighed in a copy of the layout.
    #[cfg(test)]
    pub(super) weighings: u32,
    /// Presses from a row of the split's list, in order, each until its own commit's receipt is taken. A reload
    /// replaces the host and these with it; a runner dropped with a press still held drops its sender.
    presses: VecDeque<Pending>,
}

/// A press from a row of the split's list, waiting for its own commit's receipt
/// (`Runner::dispatch_at_with_receipt`): at the press's dispatch, or later for one the runner holds.
struct Pending {
    /// The root route of the stack the press's list stood in
    root: NodeKey,
    made: Made,
    list: NodeKey,
    row: NodeKey,
    /// Whether commits since the press recycled its row
    recycled: bool,
    receipt: mpsc::Receiver<InputCommit>,
}

/// The tab a press was made in, as its list's stack tells it; no route's key is read, since the list route's is the
/// app's to write (`"home-list"`, `"0"`)
enum Made {
    /// A stack in a tab panel holds the routes of the tab that names the panel: that tab and the panel, and the tab must
    /// still name the panel at the receipt, whichever tab the router selects by then
    Own { tab: Tab, panel: NodeKey },
    /// One stack with no panels shows whichever tab the router selects: the tab it selected at the press, which the
    /// visit must be in
    Selected(String),
}

impl Made {
    /// Whether the stack's owner at the receipt is the one at the press: the same tab naming the same panel, or the
    /// same selected tab for one stack
    fn matches(&self, now: &Made) -> bool {
        match (self, now) {
            (
                Made::Own { tab, panel },
                Made::Own {
                    tab: now_tab,
                    panel: now_panel,
                },
            ) => panel == now_panel && tab.is(now_tab),
            (Made::Selected(tab), Made::Selected(now)) => tab == now,
            _ => false,
        }
    }
}

/// A tab control as a press knows it: its mount, its authored `id`, and whether no other element has that `id`
struct Tab {
    key: NodeKey,
    id: Option<String>,
    unique: bool,
}
impl Tab {
    /// Whether `now` is the same tab: the same element with the same `id`, or any element with an `id` no other element
    /// has at both reads, which stays with the tab as the app renders its control anew or hands a control to another tab
    fn is(&self, now: &Tab) -> bool {
        self.id == now.id && (self.key == now.key || (self.unique && now.unique))
    }
}
impl State {
    fn retained_list<D: DataSource>(&self, runner: &Runner<D>, root: ViewId) -> Option<ViewId> {
        let kernel = runner.kernel();
        let retained = self.retained.get(&kernel.node(root)?.key)?.as_ref()?;
        if let Some(list) = kernel.node_by_key(retained.key) {
            return Some(list.id);
        }
        // A remount replaces the view, but the same authored list in the same
        // keyed instance keeps its split while it has no actionable rows.
        let site = retained.site.as_ref()?;
        kernel
            .preorder_where(&[root], |t, _| t == NodeType::List)
            .into_iter()
            .find(|id| runner.site_of(*id).as_ref() == Some(site))
    }

    pub(crate) fn renewed(&mut self, kernel: &Kernel, keys: &[NodeKey]) {
        let renewed = |row: NodeKey| {
            keys.iter().any(|key| {
                *key == row
                    || kernel.node_by_key(*key).is_some_and(|renewed| {
                        kernel.node_by_key(row).is_some_and(|row| {
                            within(kernel, row.id, renewed.id) || within(kernel, renewed.id, row.id)
                        })
                    })
            })
        };
        for press in &mut self.presses {
            press.recycled |= renewed(press.row);
        }
        for a in self.actions.values_mut() {
            if a.row.is_some_and(renewed) {
                a.row = None;
            }
        }
    }

    pub(crate) fn visibility(&self, id: ViewId) -> Option<(bool, bool)> {
        let split = self.active.as_ref()?;
        (id == split.root).then_some((split.hidden, split.inert))
    }
}

/// The stack whose root route is `root` while that route holds `list`, as the navigation projection finds stacks (one
/// for each tab, or one alone; `navigation::stacks`), under the nearest navigation root above the route whose stacks
/// include it: a Back marker inside the route is no stack of its own. With it, in a tab panel, the tab and panel that
/// own it (`stack_of`)
fn list_stack(
    kernel: &Kernel,
    root: NodeKey,
    list: NodeKey,
) -> Option<(Option<Made>, Vec<ViewId>)> {
    let (root, list) = (kernel.node_by_key(root)?.id, kernel.node_by_key(list)?.id);
    if !within(kernel, list, root) {
        return None;
    }
    stack_of(kernel, root)
}

/// The stack whose root route is `root`, every route of it, and, in a tab panel, the tab and panel that own it
fn stack_of(kernel: &Kernel, root: ViewId) -> Option<(Option<Made>, Vec<ViewId>)> {
    std::iter::successors(kernel.node(root)?.parent, |id| kernel.node(*id)?.parent)
        .filter(|id| {
            (kernel.node(*id)).is_some_and(|n| n.props.str(PropId::NavigationBack).is_some())
        })
        .find_map(|navigation| {
            let (tabs, mut stacks) = crate::navigation::stacks(kernel, navigation);
            let index = stacks
                .iter()
                .position(|stack| stack.first() == Some(&root))?;
            let own = tabs.and_then(|tabs| {
                let tab = kernel.node(tabs.tabs[index])?;
                let id = tab.props.str(PropId::Id).filter(|id| !id.is_empty());
                let tab = Tab {
                    key: tab.key,
                    unique: id.is_some_and(|id| kernel.find_by_id(id).len() == 1),
                    id: id.map(str::to_string),
                };
                let panel = kernel.node(tabs.panels[index])?.key;
                Some(Made::Own { tab, panel })
            });
            Some((own, stacks.swap_remove(index)))
        })
}

/// The visit `route` shows, by its `navigationKey`, in whichever tab holds it: its id and location
fn visit<D: DataSource>(runner: &Runner<D>, route: ViewId) -> Option<(u64, String)> {
    let id = runner
        .kernel()
        .node(route)?
        .props
        .str(PropId::NavigationKey)?
        .parse()
        .ok()?;
    Some((id, runner.visit_location(id)?))
}

/// Which edges of a list's margin box, spanning `start` to `end` in its column `width` wide, lie outside the column,
/// said as a refusal says it, or none when it fits within half a point
fn outside_column(start: f32, end: f32, width: f32) -> Option<String> {
    let edges = match (start < -0.5, end > width + 0.5) {
        (false, false) => return None,
        (true, false) => "its start lies before the column",
        (false, true) => "its end lies past the column",
        (true, true) => "both of its edges lie outside the column",
    };
    Some(format!(
        "its margin box spans {start} to {end} px of the column's 0 to {width} px: {edges}"
    ))
}

fn within(kernel: &Kernel, mut id: ViewId, ancestor: ViewId) -> bool {
    loop {
        if id == ancestor {
            return true;
        }
        let Some(parent) = kernel.node(id).and_then(|n| n.parent) else {
            return false;
        };
        id = parent;
    }
}

impl<D: DataSource> Presenter<D> {
    /// The callback the press of `target` carries where `target` is a row of the split's list whose press writes the
    /// router: it hands the press's own commit to the split, which credits the row at its next sync.
    pub(crate) fn capture_split_row(
        &mut self,
        target: ViewId,
    ) -> Option<Box<dyn FnOnce(InputCommit) + Send>> {
        let (root, made, list, row) = self.split_press(target)?;
        let (send, receipt) = mpsc::channel();
        self.host.navigation.split.presses.push_back(Pending {
            root,
            made,
            list,
            row,
            recycled: false,
            receipt,
        });
        Some(Box::new(move |commit| drop(send.send(commit))))
    }

    fn split_press(&self, target: ViewId) -> Option<(NodeKey, Made, NodeKey, NodeKey)> {
        let root = *self.host.shown_stack()?.first()?;
        let retained = self
            .host
            .navigation
            .split
            .retained_list(self.host.runner(), root);
        let rule = self.host.runner().stack_split(root, retained)?;
        let list = rule.list?;
        let row = self.host.runner().split_row_owner(list, target)?;
        if self.host.runner().press_writes_router(row) != Some(true) {
            return None;
        }
        let kernel = self.host.kernel();
        let runner = self.host.runner();
        let made = match stack_of(kernel, root) {
            Some((Some(own), _)) => own,
            _ => Made::Selected(runner.selected_tab()?),
        };
        Some((
            kernel.node(root)?.key,
            made,
            kernel.node(list)?.key,
            kernel.node(row)?.key,
        ))
    }

    /// Credit each press whose own commit has come, in order. A press still waiting keeps its place; a refused one,
    /// and one whose callback the host or the runner dropped, goes.
    fn take_split_receipts(&mut self) {
        for press in std::mem::take(&mut self.host.navigation.split.presses) {
            match press.receipt.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    self.host.navigation.split.presses.push_back(press)
                }
                Ok(InputCommit::Committed {
                    opened: Some((visit, location)),
                }) => self.credit_press(press, visit, location),
                _ => {}
            }
        }
    }

    /// The press earns credit for the visit its own commit left as the selected top, opened or moved, at that
    /// location, where it is in the tab the press was made in and its list's own stack shows it (beneath a later push
    /// too), whichever tab shows now: a later selection of another tab leaves the credit, and a row whose press selects
    /// another tab credits nothing there.
    fn credit_press(&mut self, press: Pending, visit_id: u64, location: String) {
        let runner = self.host.runner();
        let kernel = runner.kernel();
        let Some((own, stack)) = list_stack(kernel, press.root, press.list) else {
            return;
        };
        let now = own.or_else(|| runner.visit_tab(visit_id).map(Made::Selected));
        if !now.is_some_and(|now| press.made.matches(&now)) {
            return;
        }
        let shown = Some((visit_id, location.clone()));
        let Some(&route) = stack[1..].iter().find(|id| visit(runner, **id) == shown) else {
            return;
        };
        let Some(key) = kernel.node(route).map(|n| n.key) else {
            return;
        };
        self.host.navigation.split.actions.insert(
            route,
            Association {
                list: press.list,
                visit: visit_id,
                row: (!press.recycled).then_some(press.row),
                route: key,
                location,
            },
        );
    }

    /// The split the stack asks for, and the viewport its trial is judged against beside it, outside the `Split` a
    /// shown split compares to know whether to lay out again.
    fn read_split(&mut self) -> Option<(Split, Basis)> {
        self.take_split_receipts();
        self.validate_split_rows();
        let stack = self.host.shown_stack()?.to_vec();
        let root = *stack.first()?;
        let kernel = self.host.kernel();
        let node = kernel.node(root)?;
        let key = node.key;
        let within_id = node.parent?;
        let retained = self
            .host
            .navigation
            .split
            .retained_list(self.host.runner(), root);
        let rule = self.host.runner().stack_split(root, retained);
        if let Some(rule) = &rule {
            let list = rule.list.and_then(|id| {
                Some(RetainedList {
                    key: self.host.kernel().node(id)?.key,
                    site: self.host.runner().site_of(id),
                })
            });
            // An explicit width keeps a split alive while its list is absent.
            let retained = self.host.navigation.split.retained.entry(key).or_default();
            if list.is_some() {
                *retained = list;
            }
        }
        let rule = rule?;
        if (self.host.navigation.bars.room.is_some()
            && (!self.host.navigation.bars.routes.is_empty()
                || self.host.navigation.bars.tabs.is_some()))
            || (self.separate_surface_windows() && self.host.navigation.bars.room.is_none())
        {
            return None;
        }
        let kernel = self.host.kernel();
        let parent = kernel.node(within_id)?;
        let [t, r, b, l] = parent.style.border_widths();
        let f = parent.frame;
        let rect = (
            f.x + l,
            f.y + t,
            (f.width - l - r).max(0.),
            (f.height - t - b).max(0.),
        );
        // The column the trial would use, clamped to the allocation, which the refusal is kept against
        let list_width = rule
            .width
            .unwrap_or(LIST_WIDTH)
            .max(MIN_LIST)
            .min(rect.2 - DIVIDER - MIN_DETAIL);
        // Read the page's environment, not the root's local one, since viewport lengths resolve against the page's
        let env = kernel.arena().env();
        // The basis `vw` and `vh` resolve against (`ViewportUnit::basis`): the window's, where the host sets it
        let viewport = env
            .screen
            .unwrap_or((env.viewport_width, env.viewport_height));
        let basis = Basis {
            viewport,
            sides: (env.left, env.right),
        };
        // Under the owner layout a refusal is read where the list is weighed, against the update it would have
        if !kernel.owner_layout()
            && (self.host.navigation.split.refused.get(&key)).is_some_and(|r| {
                kernel.node(root).is_some_and(|n| r.style == *n.style)
                    && r.allocation == rect
                    && r.basis == basis
                    && r.columns.iter().any(|(width, _)| *width == list_width)
            })
        {
            return None;
        }
        if rect.2 < THRESHOLD || rect.2 < MIN_LIST + DIVIDER + MIN_DETAIL {
            return None;
        }
        let routes: Vec<_> = stack
            .iter()
            .skip(1)
            .copied()
            .take_while(|id| {
                !kernel
                    .node(*id)
                    .is_some_and(|n| n.props.presentation().is_some())
            })
            .collect();
        let detail = routes.last().copied();
        let linked = |id: ViewId| rule.rows.iter().find(|(r, _)| *r == id).map(|r| r.1);
        // A row's press credits its route while that row's list is the split's (`Association`)
        let list = rule.list.and_then(|id| kernel.node(id)).map(|n| n.key);
        let actions = &self.host.navigation.split.actions;
        let credit = |id: ViewId| actions.get(&id).filter(|a| Some(a.list) == list);
        let base = routes
            .iter()
            .rev()
            .find(|id| linked(**id).is_some() || credit(**id).is_some())
            .copied()
            .or_else(|| routes.first().copied());
        let row = base
            .and_then(|id| {
                linked(id).or_else(|| kernel.node_by_key(credit(id)?.row?).map(|n| n.id))
            })
            .or_else(|| {
                // A detail the app opened itself (at launch, after Back): no
                // row pushed or links a route in the column.
                let pushed = base.is_some_and(|id| linked(id).is_some() || credit(id).is_some());
                rule.current.filter(|_| detail.is_some() && !pushed)
            });
        // The runner's choice, the root route's own box, which asked for the split (LLP 1127 D1)
        let placeholder = rule.placeholder.filter(|_| detail.is_none());
        let mut chevrons = BTreeSet::new();
        if let Some(list) = rule.list {
            for id in kernel.preorder_where(&[list], |_, p| {
                matches!(
                    p.str(PropId::ImageSource),
                    Some(
                        "symbol:forward-chevron"
                            | "symbol:sf/chevron.forward"
                            | "symbol:sf/chevron.right"
                    )
                )
            }) {
                if self.host.runner().split_row_owner(list, id).is_some() {
                    chevrons.insert(id);
                }
            }
        }
        Some((
            Split {
                root,
                within: within_id,
                list: rule.list,
                list_width,
                authored_width: rule.width,
                rect,
                detail,
                base,
                row,
                placeholder,
                inert: stack.len() > routes.len() + 1,
                list_block: kernel.owner_layout(),
                // Hidden as the stacks' projection hides its last route, which the presentations over the split decide,
                // whatever the split last said for its list
                hidden: (self.host.navigation)
                    .projected(*routes.last().unwrap_or(&root))
                    .0,
                routes,
                chevrons,
            },
            basis,
        ))
    }

    fn validate_split_rows(&mut self) {
        let live: BTreeSet<_> = self
            .host
            .navigation
            .split
            .retained
            .keys()
            .copied()
            .filter(|key| self.host.kernel().node_by_key(*key).is_some())
            .collect();
        self.host
            .navigation
            .split
            .retained
            .retain(|key, _| live.contains(key));
        self.host
            .navigation
            .split
            .refused
            .retain(|key, _| live.contains(key));
        self.host
            .navigation
            .split
            .logged
            .retain(|key| live.contains(key));
        let runner = self.host.runner();
        let kernel = runner.kernel();
        // A route keeps its credit while it shows the visit its row's press gave it and that row's list is live,
        // whatever its stack asks meanwhile; the row stays selected while it is that row.
        let valid: BTreeMap<_, _> = self
            .host
            .navigation
            .split
            .actions
            .iter()
            .filter_map(|(&id, a)| {
                let list = kernel.node_by_key(a.list)?;
                // The same view showing the same visit at the location the press gave it
                let route = kernel.node(id).is_some_and(|n| n.key == a.route)
                    && visit(runner, id).is_some_and(|(visit, location)| {
                        visit == a.visit && location == a.location
                    });
                let row = a
                    .row
                    .and_then(|key| kernel.node_by_key(key))
                    .is_some_and(|row| {
                        runner.split_row_owner(list.id, row.id) == Some(row.id)
                            && runner.press_writes_router(row.id) == Some(true)
                    });
                route.then_some((id, row))
            })
            .collect();
        let actions = &mut self.host.navigation.split.actions;
        actions.retain(|id, _| valid.contains_key(id));
        for (id, a) in actions.iter_mut() {
            if valid.get(id) == Some(&false) {
                a.row = None;
            }
        }
    }

    pub(super) fn sync_split(&mut self) {
        if let Err(error) = self.apply_split() {
            self.host.log(error);
        }
    }

    fn split_placeholder(
        &mut self,
        id: ViewId,
        show: bool,
    ) -> Result<Option<exact_runner::Timed>, String> {
        let at_ms = self.host.now();
        self.host
            .runner_mut()
            .show_split_placeholder(id, show)
            .map(|r| r.map(|receipt| exact_runner::Timed { at_ms, receipt }))
            .map_err(|e| format!("split placeholder: {e:?}"))
    }

    fn apply_split(&mut self) -> Result<(), String> {
        let (next, basis) = self.read_split().unzip();
        self.host.navigation.split.offered = next.as_ref().map(|s| s.within);
        self.apply_split_to(next, basis)
    }

    fn apply_split_to(&mut self, next: Option<Split>, basis: Option<Basis>) -> Result<(), String> {
        let covers = match &next {
            Some(s) => self.split_covers(s)?,
            None => BTreeMap::new(),
        };
        // Under the owner layout the list is weighed in its column, with the update and covers it would have there,
        // before any of the split is shown (LLP 1123 D9, "Moving edges")
        if next.as_ref().is_none_or(|s| !s.list_block) {
            self.host.navigation.split.weighed = None;
        }
        if let Some(s) = next.as_ref().filter(|s| s.list_block) {
            let update = (self.route_update(s.root, Some(s), None)).ok_or("split list removed")?;
            if self.refused(s, basis, &update, &covers) {
                return self.apply_split_to(None, None);
            }
            let (start, end) = self.weigh_list(s, &update, &covers)?;
            if let Some(why) = outside_column(start, end, s.list_width) {
                let stamp = self.host.kernel().layout_stamp();
                let weighing = Weighing {
                    update,
                    covers,
                    stamp,
                };
                self.refuse_split(s, basis, Some(weighing), why);
                return self.apply_split_to(None, None);
            }
            self.host.navigation.split.weighed = Some((s.clone(), update, covers.clone()));
        }
        let old = self.host.navigation.split.active.clone();
        if old != next || next.as_ref().is_some_and(|s| s.list_block) {
            super::owners::preplace_page_routes(self, next.as_ref());
        }
        let mut changed = old != next;
        if let Some(old) = old
            .as_ref()
            .filter(|old| next.as_ref().is_none_or(|s| s.root != old.root))
        {
            self.host.runner_mut().place_blocks(&[(old.root, None)]);
            // Its column's block goes with the split; the routes' own come back with the owners (`sync_owners`)
            if old.list_block && self.host.kernel().node(old.root).is_some() {
                let kernel = self.host.runner_mut().kernel_mut();
                kernel.set_host_block_shown(old.root, BlockShown::InStack);
                (kernel.set_host_block(old.root, None))
                    .map_err(|e| format!("split block: {e:?}"))?;
                changed = true;
            }
        }
        let mut receipts = Vec::new();
        let placeholder = next.as_ref().and_then(|s| s.placeholder);
        if let Some(id) = old
            .as_ref()
            .and_then(|s| s.placeholder)
            .filter(|id| Some(*id) != placeholder)
        {
            receipts.extend(self.split_placeholder(id, false)?);
        }
        if let Some(id) = placeholder {
            receipts.extend(self.split_placeholder(id, true)?);
        }
        let kernel = self.host.kernel();
        let blocks: BTreeMap<_, _> = next
            .iter()
            .flat_map(|s| s.blocks())
            .filter_map(|id| Some((kernel.node(id)?.key, id)))
            .collect();
        let previous_blocks =
            std::mem::replace(&mut self.host.navigation.split.blocks, blocks.clone());
        let covers_changed = self.host.navigation.split.covers != covers;
        self.host.navigation.split.covers = covers;
        for (key, id) in previous_blocks {
            if !blocks.contains_key(&key) {
                if self.host.kernel().node_by_key(key).is_some() {
                    self.host
                        .runner_mut()
                        .kernel_mut()
                        .set_host_block(id, None)
                        .map_err(|e| format!("split block: {e:?}"))?;
                }
                self.host.runner_mut().place_blocks(&[(id, None)]);
                changed = true;
            }
        }
        if let Some(s) = &next {
            let pane = s.pane();
            let block = HostBlock {
                tactic: Default::default(),
                width: BlockAxis::Is(pane.2),
                height: BlockAxis::Is(pane.3),
            };
            for id in blocks.values() {
                if self.host.kernel().host_block(*id) != Some(block) {
                    self.host
                        .runner_mut()
                        .kernel_mut()
                        .set_host_block(*id, Some(block))
                        .map_err(|e| format!("split block: {e:?}"))?;
                    changed = true;
                }
            }
            // The list in its column, beside the detail as UIKit's primary column shows it: live, or not live under a
            // presentation, or not shown under one that hides the page
            if s.list_block {
                let shown = match (s.hidden, s.inert) {
                    (true, _) => BlockShown::Hidden,
                    (false, true) => BlockShown::Under,
                    (false, false) => BlockShown::Alongside,
                };
                let list = s.list();
                let block = HostBlock {
                    tactic: Default::default(),
                    width: BlockAxis::Is(list.2),
                    height: BlockAxis::Is(list.3),
                };
                let kernel = self.host.runner_mut().kernel_mut();
                if kernel.host_block(s.root) != Some(block) {
                    (kernel.set_host_block(s.root, Some(block)))
                        .map_err(|e| format!("split block: {e:?}"))?;
                    changed = true;
                }
                changed |= kernel
                    .set_block_space(s.root, BlockSpace::Own)
                    .unwrap_or(false);
                changed |= kernel.set_host_block_shown(s.root, shown);
            }
        }
        self.host.navigation.split.active = next.clone();
        self.brush.split_changed(next.clone());
        if changed || covers_changed {
            changed |= self.host.project_bars();
        }
        // Where the split changes or a split stands, the owners take their blocks and updates as it leaves them, before
        // a layout or the stage reads them (LLP 1123 D2): the list its column's, the update it was just weighed with,
        // or its page's again, each pane its own
        if old != next || next.as_ref().is_some_and(|s| s.list_block) {
            changed |= self.stage_owners();
        }
        if !receipts.is_empty() {
            self.dirty = true;
            if let Some(error) = self.host.commit(&receipts, None) {
                return Err(error);
            }
        } else if changed {
            self.dirty = true;
            self.host.layout()?;
        }
        // The legacy layout's trial: the list as its cover narrows it, laid out in the page
        if let Some(s) = next.filter(|s| !s.list_block) {
            let root = self
                .host
                .kernel()
                .node(s.root)
                .ok_or("split list removed")?;
            // Validate the column boundary even when a wider cutout also covers its end.
            let cover = match self.host.navigation.split.covers.get(&root.key) {
                Some((_, HostCover::Edges([_, right, _, _]))) => *right,
                _ => 0.,
            };
            let content = root.frame.x + root.frame.width - cover - s.rect.0;
            if (content - s.list_width).abs() > 0.5 {
                self.refuse_split(&s, basis, None, format!("its content ends at {content} px"));
                return self.apply_split_to(None, None);
            }
        }
        self.place_split();
        Ok(())
    }

    /// The covers `s` gives (by node): under the legacy layout the cover that narrows its list to its column; the
    /// detail's Back control that the list's stack shows instead; and each list row's chevron, which takes no room.
    fn split_covers(&self, s: &Split) -> Result<Covers, String> {
        let kernel = self.host.kernel();
        let mut covers = BTreeMap::new();
        let root = kernel.node(s.root).ok_or("split list removed")?;
        // A list in its column's block takes no cover to narrow it
        if !s.list_block {
            // The cover takes the route's content in from its right edge to the
            // column's, so authored padding and border stay inside the column.
            // The edge is where an auto width puts it in the containing block,
            // not the route's frame: a cover wider than the box widens it. A
            // width that does not end there is refused below.
            let env = kernel.env_of(root.id);
            let (env, style) = (&env, root.style);
            let edge = if root.layout_position().is_out_of_flow() {
                s.rect.2
                    - style.right.at_basis(env, s.rect.2)
                    - style.margin_right.at_basis(env, s.rect.2)
            } else {
                let parent = kernel.node(s.within).map(|n| n.key);
                let (pl, _, pr, _) =
                    (parent.and_then(|key| kernel.layout_padding(key))).unwrap_or_default();
                let basis = (s.rect.2 - pl - pr).max(0.);
                pl + basis - style.margin_right.at_basis(env, basis)
            };
            let right = (edge - s.list_width).max(0.);
            covers.insert(root.key, (s.root, HostCover::Edges([0., right, 0., 0.])));
        }
        if let Some(base) = s.base {
            let mut at = Some(s.root);
            let name = loop {
                let Some(node) = at.and_then(|id| kernel.node(id)) else {
                    break "";
                };
                if let Some(name) = node.props.str(PropId::NavigationBack) {
                    break name;
                }
                at = node.parent;
            };
            if !name.is_empty() {
                for key in kernel.find_by_id(name) {
                    if let Some(n) = kernel
                        .node_by_key(key)
                        .filter(|n| within(kernel, n.id, base))
                    {
                        covers.insert(n.key, (n.id, HostCover::Whole));
                    }
                }
            }
        }
        // A list row's chevron takes no room, as the web's `display: none`
        // has it, so what is beside it reaches the row's end.
        for id in &s.chevrons {
            if let Some(n) = kernel.node(*id) {
                covers.insert(n.key, (n.id, HostCover::Whole));
            }
        }
        Ok(covers)
    }

    /// Whether the list of `s` was refused for its column while what it was weighed with stands: its style, its
    /// allocation, the viewport and sides `basis` gives, the owner update `update` and the covers `covers` it would have,
    /// and the kernel's stamp, which any change a weighing could read moves.
    fn refused(
        &self,
        s: &Split,
        basis: Option<Basis>,
        update: &exact_kernel::OwnerUpdate,
        covers: &Covers,
    ) -> bool {
        let kernel = self.host.kernel();
        let Some(root) = kernel.node(s.root) else {
            return false;
        };
        let stamp = kernel.layout_stamp();
        let same = |w: &Weighing| {
            lays_out_alike(&w.update, update) && w.covers == *covers && w.stamp == stamp
        };
        (self.host.navigation.split.refused.get(&root.key)).is_some_and(|r| {
            r.style == *root.style
                && r.allocation == s.rect
                && Some(r.basis) == basis
                && (r.columns.iter())
                    .any(|(width, w)| *width == s.list_width && w.as_ref().is_some_and(same))
        })
    }

    /// Under the owner layout, where the list's margin box starts and ends in its column: the list weighed there with the block, the owner update `update` and the covers `covers` it would have, in a
    /// copy of the layout (`Kernel::measure_owner`, LLP 1123 D9, "Moving edges"), which gives a list that holds no
    /// block its first, so nothing it holds changes before the split is kept. Where the split, the update and the
    /// covers are those it was last kept with, its own layout is read.
    fn weigh_list(
        &mut self,
        s: &Split,
        update: &exact_kernel::OwnerUpdate,
        covers: &Covers,
    ) -> Result<(f32, f32), String> {
        let kept = self.host.navigation.split.weighed.as_ref();
        if kept.is_some_and(|(k, u, c)| k == s && lays_out_alike(u, update) && c == covers) {
            let kernel = self.host.kernel();
            let root = kernel.node(s.root).ok_or("split list removed")?;
            let [_, right, _, left] = kernel.resolved_margins(root.key).unwrap_or_default();
            return Ok((root.frame.x - left, root.frame.x + root.frame.width + right));
        }
        #[cfg(test)]
        {
            self.host.navigation.split.weighings += 1;
        }
        let list = s.list();
        let block = HostBlock {
            tactic: Default::default(),
            width: BlockAxis::Is(list.2),
            height: BlockAxis::Is(list.3),
        };
        // The covers the split would set, and clear where it gives them no more on a box a commit has not removed
        let (live, kernel) = (&self.host.navigation.split.covers, self.host.kernel());
        let cleared = (live.iter())
            .filter(|(k, _)| !covers.contains_key(k) && kernel.node_by_key(**k).is_some());
        let delta: Vec<_> = (covers.values().map(|(id, c)| (*id, Some(*c))))
            .chain(cleared.map(|(_, (id, _))| (*id, None)))
            .collect();
        let kernel = self.host.runner_mut().kernel_mut();
        let measured = match kernel.measure_owner(s.root, block, update.clone(), &delta) {
            Ok(measured) => measured,
            // Where a layout is owed first, once it stands
            Err(_) => {
                self.host.layout()?;
                let kernel = self.host.runner_mut().kernel_mut();
                (kernel.measure_owner(s.root, block, update.clone(), &delta))
                    .map_err(|e| format!("split list: {e:?}"))?
            }
        };
        let [_, right, _, left] = measured.margin;
        Ok((
            measured.origin.0 - left,
            measured.origin.0 + measured.border.0 + right,
        ))
    }

    /// Refuse `s`, whose list does not fit its column for the reason `why`: kept against the list root's style, the
    /// viewport read before the trial and, under the owner layout, what it was weighed with, and said once.
    fn refuse_split(
        &mut self,
        s: &Split,
        basis: Option<Basis>,
        weighing: Option<Weighing>,
        why: String,
    ) {
        let Some(root) = self.host.kernel().node(s.root) else {
            return;
        };
        let (key, style) = (root.key, root.style.clone());
        let refused = &mut self.host.navigation.split.refused;
        if let Some(basis) = basis {
            match refused.get_mut(&key) {
                Some(r) if r.style == style && r.allocation == s.rect && r.basis == basis => {
                    r.columns.retain(|(width, _)| *width != s.list_width);
                    r.columns.push((s.list_width, weighing));
                }
                _ => {
                    let columns = vec![(s.list_width, weighing)];
                    let allocation = s.rect;
                    refused.insert(
                        key,
                        Refusal {
                            style,
                            allocation,
                            basis,
                            columns,
                        },
                    );
                }
            }
        }
        if self.host.navigation.split.logged.insert(key) {
            self.host.log(format!(
                "split: route {} cannot narrow to its {} px column ({why})",
                s.root, s.list_width
            ));
        }
    }

    pub(super) fn place_split(&mut self) {
        let Some(s) = &self.host.navigation.split.active else {
            return;
        };
        let Some(parent) = self.host.kernel().node(s.within) else {
            return;
        };
        let pane = s.pane();
        let f = parent.frame;
        // The holder's own offset as the painter shows it; the runner composes the scrolls above it
        let (sx, sy) = self.shown_offset(s.within);
        let rect = [pane.0 - f.x - sx, pane.1 - f.y - sy, pane.2, pane.3].map(f64::from);
        let list = [
            s.rect.0 - f.x - sx,
            s.rect.1 - f.y - sy,
            s.list_width,
            s.rect.3,
        ]
        .map(f64::from);
        let placements: Vec<_> = s
            .blocks()
            .map(|id| (id, Some((rect, s.within, None))))
            .chain(std::iter::once((s.root, Some((list, s.within, None)))))
            .collect();
        self.host.runner_mut().place_blocks(&placements);
    }

    pub(crate) fn split_json(&self) -> serde_json::Value {
        let Some(s) = &self.host.navigation.split.active else {
            return serde_json::Value::Null;
        };
        let empty = if s.detail.is_some() {
            None
        } else if s.placeholder.is_some() {
            Some("placeholder")
        } else if cfg!(windows) {
            None
        } else {
            Some("No Selection")
        };
        serde_json::json!({"list": s.root, "listWidth": s.list_width, "detailWidth": s.pane().2,
            "authoredWidth": s.authored_width, "routes": s.routes, "detail": s.detail,
            "base": s.base, "row": s.row, "empty": empty})
    }

    pub(super) fn pane_root(&self, mut id: ViewId) -> Option<ViewId> {
        let split = self.host.navigation.split.active.as_ref()?;
        loop {
            if split.column(id).is_some() {
                return Some(id);
            }
            if self.host.kernel().host_block(id).is_some() {
                return None;
            }
            id = self.host.kernel().node(id)?.parent?;
        }
    }

    pub(super) fn pane_frame(&self, id: ViewId) -> Option<exact_kernel::Frame> {
        let mut frame = self.host.kernel().node(id)?.frame;
        if let Some(root) = self.pane_root(id) {
            let column = self.host.navigation.split.active.as_ref()?.column(root)?;
            frame.x += column.0;
            frame.y += column.1;
        }
        Some(frame)
    }

    pub(super) fn pane_block(&self, id: ViewId) -> Option<exact_kernel::Frame> {
        let kernel = self.host.kernel();
        let pane = self.pane_root(id);
        let mut frame = kernel.owner_block(id).or_else(|| {
            let node = kernel.node(id)?;
            if kernel.owner_layout()
                && pane.is_none()
                && kernel.host_block(id).is_none()
                && node.style.display != exact_kernel::Display::None
            {
                if let Some(parent) = node.parent.and_then(|p| kernel.node(p)) {
                    return Some(parent.frame);
                }
            }
            Some(node.frame)
        })?;
        if let Some(root) = pane {
            let column = self.host.navigation.split.active.as_ref()?.column(root)?;
            frame.x += column.0;
            frame.y += column.1;
        }
        Some(frame)
    }

    pub(super) fn geometry_parent(&self, id: ViewId) -> Option<ViewId> {
        if let Some(s) = self
            .host
            .navigation
            .split
            .active
            .as_ref()
            .filter(|s| s.column(id).is_some())
        {
            return Some(s.within);
        }
        self.host.kernel().node(id)?.parent
    }

    pub(super) fn scroll_parent(&self, id: ViewId) -> Option<ViewId> {
        if self.display.attached() {
            self.display.scroll_parent(self.host.kernel(), id)
        } else {
            self.geometry_parent(id)
        }
    }
}

#[cfg(test)]
#[path = "split_tests.rs"]
mod tests;
