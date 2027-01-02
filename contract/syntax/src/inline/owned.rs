//! Component-owned requests (LLP 1172.013 E9, LLP 1191 S4b).
//!
//! Each expanded use gets distinct request rows, named as its states are
//! (`feed#3`). Hiding a use under `if` or view `match` arms retires its reads.
//! The session keeps accepted sends. The arm owns their results and handlers.
//!
//! A keyed call mounts one row for its state, requests and timer frame.
//! An unkeyed conditional task runs at the root while its arm is shown.
//! Its state lives in root slots and keeps its value while the arm is hidden.
//!
//! Boot settlement asks a resource before the states of instances outside
//! every region start (they may read what it settles): the states a
//! component-owned resource reads start with the root's instead
//! ([`early_states`]).

use super::use_node::with_lets;
use super::*;
use crate::ast::{BinOp, ResourceEach};

#[derive(Clone)]
pub(super) struct Row {
    /// For the root, whose reads stand outside the view's `let`s.
    each: ResourceEach,
    /// For a read in the row.
    pub(super) key: Expr,
    index: Option<String>,
}

#[inline(never)]
pub(super) fn inline_each(
    node: &Node,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let Node::Each {
        var,
        index,
        list,
        key,
        body,
        span,
        ..
    } = node
    else {
        unreachable!()
    };
    let keyed_use = node.is_keyed_use();
    let tag = ctx.tag();
    let mut list = subst_expr(list, subst);
    let tabs = ctx.tabs;
    let mut source = &list;
    while let Expr::Call(name, args, _) = source {
        if name != "slice" || args.is_empty() {
            break;
        }
        source = &args[0];
    }
    let stack = ctx
        .file
        .routes
        .as_ref()
        .is_some_and(|r| routes::is_stack_list(source, &r.slot));
    if stack && ctx.declared_router.is_some() {
        ctx.tabs = false;
    }
    let mut key = subst_expr(key, subst);
    let mut index = index.clone();
    let receiver = ctx.fill.as_ref().is_some_and(|fill| fill.local_ids);
    let (capture, source) = if receiver {
        let (segment, source) = local_ids::row_key(
            &key,
            keyed_use,
            &list,
            var,
            &mut index,
            ctx.slot_keys.len(),
            *span,
        );
        (
            local_ids::push_key(&mut ctx.slot_keys, segment, body, keyed_use, *span),
            source,
        )
    } else {
        (None, None)
    };
    // A keyed call has one row while its arm shows and none while hidden.
    // Removing the row retires the answer even if the next mount has the same key.
    let mount = if keyed_use && !ctx.fixed_panel() {
        placement(ctx, *span)
    } else {
        ctx.gates.is_empty().then_some(None)
    };
    let can_own = mount.is_some() && !ctx.row_blocked && vnext::mounts(body);
    if can_own {
        let (items, by) = if keyed_use {
            (
                Expr::List(vec![key.clone()].into(), *span),
                Expr::Ident(var.clone(), key.span()),
            )
        } else {
            (list.clone(), key.clone())
        };
        let mut items = with_lets(items, &ctx.lets);
        if let Some(Some(shown)) = mount {
            items = Expr::Ternary(
                Box::new(shown),
                Box::new(items),
                Box::new(Expr::List(Default::default(), *span)),
                *span,
            );
        }
        ctx.row = Some(Box::new(Row {
            each: ResourceEach {
                item: var.clone(),
                list: items,
                key: Some(with_lets(by, &ctx.lets)),
                span: *span,
            },
            key: key.clone(),
            index: index.clone(),
        }));
    }
    let gate = if keyed_use {
        Gate::Keyed
    } else if stack && routes::is_outlet_entry(var) {
        Gate::Visit
    } else if stack || ctx.virtual_panel {
        Gate::Local
    } else {
        let tabs = ctx.file.routes.as_ref().is_some_and(|router| {
            matches!(&list, Expr::Member(base, field, _) if field == "tabs"
                && matches!(&**base, Expr::Ident(name, _) if name == &router.slot))
        });
        Gate::Row { tabs }
    };
    let mut body = ctx.in_arm(tag, 0, gate, |ctx| inline_children(body, 0, subst, ctx));
    if receiver {
        ctx.slot_keys.pop();
    }
    if can_own {
        index = ctx.row.take().and_then(|row| row.index);
        // A request can read this mount's state before rendering the next
        // turn. Give the mounted row the same item as the request family.
        if keyed_use && index.is_some() {
            let at = key.span();
            list = Expr::List(vec![key].into(), *span);
            key = Expr::Ident(var.clone(), at);
        }
    }
    ctx.tabs = tabs;
    local_ids::bind_key(&mut body, capture);
    let mut each = Node::Each {
        tag,
        var: var.clone(),
        index,
        list,
        key,
        body: body.into(),
        span: *span,
    };
    local_ids::bind_source(&mut each, source);
    out.push(each);
}

impl Ctx<'_> {
    // A fixed panel has one place for the session. Selection only
    // controls when its view is built. Never skip an enclosing owner.
    pub(super) fn fixed_panel(&self) -> bool {
        matches!(self.gates.as_slice(), [Gate::Panel])
    }

    /// An authored stack has the same request owners as an outlet when
    /// the route alone decides which visits mount this call. Each earlier
    /// arm of an `elif` chain must leave all those visits available.
    pub(super) fn stack_read(&self, span: crate::Span) -> Option<(Expr, String)> {
        let [Gate::Local, earlier @ .., Gate::Shown(condition)] = self.gates.as_slice() else {
            return None;
        };
        let row = &self.row.as_ref()?.each;
        let routes = self.file.routes.as_ref()?;
        if self.row_blocked
            || !matches!(&row.list, Expr::Call(f, ..) if f == "stack")
            || !routes::is_stack_list(&row.list, &routes.slot)
            || !matches!(row.key.as_ref()?, Expr::Member(base, field, _)
                if field == "id" && matches!(&**base, Expr::Ident(id, _) if id == &row.item))
            || routes.rows.iter().any(|r| r.tab || r.guard.is_some())
        {
            return None;
        }
        let (names, entry) = routes::named_routes(condition)?;
        if entry != row.item
            || names
                .iter()
                .any(|name| !routes.rows.iter().any(|r| r.name == *name))
        {
            return None;
        }
        for gate in earlier {
            let Gate::Shown(Expr::Unary(crate::ast::UnOp::Not, skipped, _)) = gate else {
                return None;
            };
            let (excluded, var) = routes::named_routes(skipped)?;
            if var != entry || excluded.iter().any(|name| names.contains(name)) {
                return None;
            }
        }
        Some((
            routes::route_visits_expr(self.file, routes, &names, span),
            entry,
        ))
    }

    pub(super) fn request_row(&mut self, c: &Component) -> Option<&mut Row> {
        let whole = match self.gates.as_slice() {
            [outer @ .., Gate::Keyed] => outer.iter().all(|g| matches!(g, Gate::Shown(_))),
            [_] => c.tasks.is_empty(),
            _ => false,
        };
        self.row
            .as_deref_mut()
            .filter(|_| whole && !self.row_blocked)
    }
}

impl Row {
    /// The key owns the request. The index only selects its answer from
    /// the family in current view order. Leave other loops unchanged.
    pub(super) fn answer(
        &mut self,
        name: &str,
        shape: &crate::TypeExpr,
        fallback: Expr,
        span: crate::Span,
    ) -> Expr {
        let index = self.index.get_or_insert_with(|| "@rowIndex".into());
        if matches!(shape, crate::TypeExpr::Option(..)) {
            let index = Expr::Ident(index.clone(), span);
            return super::routes::optional_row_answer(name, index, shape, span);
        }
        let at = Expr::Call(
            "at".into(),
            vec![
                Expr::Ident(name.into(), span),
                Expr::Ident(index.clone(), span),
            ]
            .into(),
            span,
        );
        Expr::Match {
            subject: Box::new(at),
            var: "@answer".into(),
            some: Box::new(Expr::Ident("@answer".into(), span)),
            none: Box::new(fallback),
            span,
        }
    }
}

/// The root's name for each of `c`'s owned requests at use `n`: its data
/// resources and its mutations.
pub(super) fn names(c: &Component, n: u32) -> BTreeMap<String, String> {
    c.resources
        .iter()
        .filter(|r| !reads_device(r))
        .map(|r| &r.name)
        .chain(c.mutations.iter().map(|m| &m.name))
        .map(|name| (name.clone(), lifted(name, n)))
        .collect()
}

/// The most sites an expansion that inlines retained calls may have: three times those of
/// the largest app in this repository with every call inlined. Each wrapper that mounts its
/// `children` in four arms makes the expansion four times as large.
const MAX_SITES: usize = 8_192;

/// Expand `file` with the calls to `compiled` components retained, except those
/// that share what their `children` own wrongly ([`Ctx::check_fill`]). Inlining those
/// uncovers no others: a shared body holds only shared calls and children that own
/// nothing, and a call it hands its `children` to is inlined with it.
pub(super) fn expand_prepared(
    file: &File,
    flags: (bool, Expansion),
    compiled: Option<&BTreeSet<String>>,
    sites: Option<&KeepSite<'_>>,
    root: Root<'_>,
) -> (Expanded, Vec<SyntaxError>) {
    let expand = |unshared: &_| expand_once(file, flags, compiled, sites, root, unshared);
    let (mut shared, shared_errors, misplaced) = expand(&BTreeSet::new());
    let misplaced = misplaced.unwrap_or_default();
    if misplaced.is_empty() || file.vnext().is_some_and(|v| v.share_all_calls) {
        return (shared, shared_errors);
    }
    let (expanded, errors, within_limit) = expand(&misplaced);
    if within_limit.is_none() {
        shared.too_large = true;
        return (shared, shared_errors);
    }
    (expanded, errors)
}

/// What a compile returns when it refuses a file.
pub trait Refusal {
    /// Whether one of its errors is `id`.
    fn names(&self, id: &str) -> bool;
}

impl<E: Refusal> Refusal for Vec<E> {
    fn names(&self, id: &str) -> bool {
        self.iter().any(|e| e.names(id))
    }
}

/// Run `compile` on `file`. If that is refused, share every retained call and return what
/// `compile` says then. So a file is never refused because [`expand_prepared`] inlined
/// some of its calls. A page with too many copies has them in both, so it is compiled once.
pub fn or_shared<T, E: Refusal>(
    file: &File,
    mut compile: impl FnMut(&File) -> Result<T, E>,
) -> Result<T, E> {
    let result = compile(file);
    let shared_alike = |e: &E| e.names(COPIES) || !inlines_shared_calls(file);
    if file.excess().is_some() || result.as_ref().err().is_none_or(shared_alike) {
        return result;
    }
    let mut shared = file.clone();
    shared.names.vnext_mut().share_all_calls = true;
    compile(&shared)
}

/// Whether a virtualized list takes its rows directly from the caller.
pub fn draws_window_rows(c: &Component) -> bool {
    Node::walk(&c.view).any(window_outlet)
}

/// The loop or slot between optional fixed views. Lowering checks the views and the host.
pub fn window_body(nodes: &[Node]) -> &[Node] {
    let mark = |n: &Node| matches!(n, Node::Element { tag, .. } if tag == "view");
    match nodes {
        [first, middle @ .., last] if mark(first) && mark(last) => middle,
        [first, rest @ ..] if mark(first) => rest,
        [rest @ .., last] if mark(last) => rest,
        _ => nodes,
    }
}

fn window_outlet(node: &Node) -> bool {
    matches!(node, Node::Element { tag, attrs, children, .. }
        if tag == "list" && matches!(window_body(children), [Node::Children { .. }])
            && attrs.iter().any(|a| a.name == "virtualized" && matches!(a.value, Expr::Bool(true, _))))
}

/// One `if` chooses between the only two outlets, outside any loop in the body.
/// Each outlet mounts a fresh instance of the caller's rows.
pub fn switches_window_rows(c: &Component) -> bool {
    fn choice(node: &Node) -> bool {
        match node {
            Node::When {
                then, otherwise, ..
            } => [then, otherwise]
                .iter()
                .all(|arm| matches!(arm.as_slice(), [list] if window_outlet(list))),
            Node::Element { children, .. } => children.iter().any(choice),
            _ => false,
        }
    }
    c.view.iter().any(choice)
        && Node::walk(&c.view)
            .filter(|node| matches!(node, Node::Children { .. }))
            .count()
            == 2
}

/// Whether [`or_shared`] can compile `file` twice.
pub fn inlines_shared_calls(file: &File) -> bool {
    !parted_slots(file).is_empty()
}

/// The slot components that pass [`parts_fill`].
fn parted_slots(file: &File) -> BTreeSet<&str> {
    use_node::slot_components(file, |view, parted| {
        parts_fill(view, false, parted, &mut false)
    })
}

/// Whether a component mounts its fill in a region or more than once, here or in a
/// component of `parted` that it hands the fill to.
fn parts_fill(
    nodes: &[Node],
    in_region: bool,
    parted: &BTreeSet<&str>,
    mounted: &mut bool,
) -> bool {
    nodes.iter().any(|node| {
        let region = match node {
            Node::Children { .. } | Node::Slot { .. } => {
                return std::mem::replace(mounted, true) || in_region
            }
            Node::When { .. } | Node::Each { .. } | Node::Match { .. } | Node::MatchArms { .. } => {
                true
            }
            Node::Use { name, .. } => parted.contains(name.as_str()),
            _ => false,
        };
        node.child_lists()
            .any(|list| parts_fill(list, in_region || region, parted, mounted))
    })
}

/// The refusal of a page that passes [`MAX_COPIES`]. No later pass can lift it, so a compile
/// ends with it and the errors found before.
pub const COPIES: &str = "syntax-inline-copies";

/// The most copies an expansion makes of the content written at one place: six nested
/// wrappers that each draw their `children` at four places.
const MAX_COPIES: usize = 4_096;

/// The copies of each fill, by its first node. Copied components write the same fill again,
/// so all instances add to one count. The first draw in each instance is no copy: a component
/// may have any number of uses.
#[derive(Default)]
pub(super) struct Copies {
    drawn: std::collections::HashSet<(u32, crate::Span)>,
    copies: HashMap<crate::Span, usize>,
    pub(super) over: bool,
}

impl Copies {
    /// Each copied fill with its copies so far, in no order.
    pub(super) fn copied(&self) -> impl Iterator<Item = (crate::Span, usize)> + '_ {
        self.copies.iter().map(|(&span, &copies)| (span, copies))
    }

    /// Count a draw, in the scope of `instance`, of the fill that begins at `span`. Whether
    /// that is one copy too many.
    pub(super) fn draw(
        &mut self,
        instance: u32,
        span: crate::Span,
        drawing: &mut [repeats::Drawing],
    ) -> bool {
        let first = self.drawn.insert((instance, span));
        repeats::count(drawing, instance, span, first);
        if first {
            return false;
        }
        let copies = self.copies.entry(span).or_default();
        *copies += 1;
        *copies >= MAX_COPIES
    }

    /// Note that the scope of `instance` draws the fill at `span`, which a held draw counts as a
    /// copy. Whether it is the first there, and so none.
    pub(super) fn begin(&mut self, instance: u32, span: crate::Span) -> bool {
        let first = self.drawn.insert((instance, span));
        if let Some(copies) = self.copies.get_mut(&span).filter(|_| first) {
            *copies -= 1;
        }
        first
    }

    /// Whether these copies reach the limit.
    pub(super) fn passes(&self, more: &BTreeMap<crate::Span, usize>) -> bool {
        let so_far = |span| self.copies.get(span).copied().unwrap_or(0);
        (more.iter()).any(|(span, copies)| so_far(span) + copies >= MAX_COPIES)
    }

    pub(super) fn add(&mut self, more: &BTreeMap<crate::Span, usize>) {
        for (&span, copies) in more {
            *self.copies.entry(span).or_default() += copies;
        }
    }
}

/// The components whose calls hold the node at `span`, from the outside in.
fn calls_around<'a>(nodes: &'a [Node], span: crate::Span, calls: &mut Vec<&'a str>) -> bool {
    nodes.iter().any(|node| {
        if node.span() == span {
            return true;
        }
        let depth = calls.len();
        if let Node::Use { name, .. } = node {
            calls.push(name);
        }
        let found = node
            .child_lists()
            .any(|list| calls_around(list, span, calls));
        if !found {
            calls.truncate(depth);
        }
        found
    })
}

impl Ctx<'_> {
    /// Count a copy of a fill. Past [`MAX_COPIES`], refuse it and stop the expansion.
    pub(super) fn overdrawn(&mut self, instance: u32, fill: &[Node]) -> bool {
        let Some(span) = fill.first().map(Node::span) else {
            return false;
        };
        let over = self.copies.draw(instance, span, &mut self.drawing);
        if over {
            self.refuse_copies(span);
        }
        over
    }

    /// Refuse the copies of the fill that begins at `span`, and stop the expansion.
    pub(super) fn refuse_copies(&mut self, span: crate::Span) {
        self.copies.over = true;
        let mut calls = Vec::new();
        let file = self.file;
        (file.components.iter()).any(|c| calls_around(&c.view, span, &mut calls));
        let repeats = |name: &str| {
            let c = file.components.iter().find(|c| c.name == name);
            let view = c.map_or(&[][..], |c| &c.view);
            let drawn = |n: &&Node| matches!(n, Node::Children { .. } | Node::Slot { .. });
            Node::walk(view).filter(drawn).nth(1).is_some()
        };
        let mut names: Vec<String> = Vec::new();
        // Name each call that repeats the content itself, or all when they only pass it on.
        let any = calls.iter().any(|name| repeats(name));
        for name in calls.into_iter().filter(|name| !any || repeats(name)) {
            let name = format!("`{name}`");
            if !names.contains(&name) {
                names.push(name);
            }
        }
        self.refuse(
            COPIES,
            format!("The page holds more than {MAX_COPIES} copies of this, because the calls around it draw `children` at several places: {}. Draw `children` at one place in each and put the conditions on what surrounds it", names.join(", ")),
            span,
        );
    }

    /// How many requests, mutations and tasks are lifted so far, also for places that hold those
    /// of another.
    pub(super) fn lifted_work(&self) -> usize {
        let lifted = self.owned.len() + self.visits.len() + self.extra_mutations.len();
        lifted + self.extra_tasks.len() + self.held_work.len()
    }

    pub(super) fn too_many_sites(&self) -> bool {
        self.count_at == 0
            || self.copies.over
            || !self.unshared.is_empty() && self.sites > MAX_SITES
    }

    pub(super) fn parts_fill(&self, name: &str) -> bool {
        self.parted().contains(name)
    }

    /// Whether any component does. Without one, no expansion copies a fill.
    pub(super) fn parts_a_fill(&self) -> bool {
        !self.parted().is_empty()
    }

    fn parted(&self) -> &BTreeSet<&str> {
        self.parted_slots.get_or_init(|| parted_slots(self.file))
    }

    /// Check the fill of the retained call of `name` at `span`, inlined since `before`.
    /// Work it lifted has one row, which lasts as long as the call. The body needs more
    /// if it mounts the fill in a region, which starts and stops the work, or twice.
    pub(super) fn check_fill(&mut self, name: &str, span: crate::Span, before: usize) {
        if self.lifted_work() == before {
            return;
        }
        if self.parts_fill(name) {
            self.misplaced.insert(span);
        }
    }

    // One mounted window owns the rows. Each arm has its own slot identity.
    pub(super) fn window_rows(&self, name: &str, children: &[Node]) -> bool {
        self.app_root
            && matches!(children, [Node::Each { .. }])
            && self.component_index.get(name).is_some_and(|&i| {
                let c = &self.file.components[i];
                if self.parts_fill(name) {
                    switches_window_rows(c)
                } else {
                    draws_window_rows(c)
                }
            })
    }

    /// What the `children` of a retained call declare, and whether the call can mount them.
    /// An inlined child's state and mutations lift under the arms around `children`, where
    /// each instance mounts (LLP 1191 S4b).
    pub(super) fn fill_declares(&self, name: &str, children: &[Node], rows: bool) -> Declares {
        if children.is_empty() {
            return Declares::Nothing;
        }
        // Only a component that draws its fill at several places multiplies it. The checks read
        // each place. The arm of a fill owns state alone, because a request or a timer has one
        // row at the root.
        let mounts = self.checked.is_some() && !rows && self.draws_again(name);
        let (mut state, mut work) = (false, false);
        let here = self.fill.as_deref().filter(|fill| !fill.unknown);
        let mut pending = vec![(children, self.popover_child, Some(here))];
        let mut seen = BTreeSet::new();
        while let Some((nodes, popover, around)) = pending.pop() {
            for node in nodes {
                let child_popover = match node {
                    Node::Element { attrs, .. } => is_popover(attrs),
                    _ => popover,
                };
                for list in node.child_lists().filter(|list| !list.is_empty()) {
                    pending.push((list, child_popover, around));
                }
                match node {
                    Node::Use { name, span, .. } if !self.retained(name, *span, popover) => {
                        let Some(&index) = self.component_index.get(name.as_str()) else {
                            continue;
                        };
                        if seen.insert((index, popover)) {
                            let c = &self.file.components[index];
                            if !c.mutations.is_empty() || (!c.tasks.is_empty() && keyed_mount(self))
                            {
                                return Declares::Copies;
                            }
                            state |= !c.states.is_empty() && !rows;
                            work |= !c.tasks.is_empty()
                                || c.resources.iter().any(|r| !reads_device(r))
                                || c.states.iter().any(|s| s.name.starts_with('@'));
                            // `children` in this view are those of a call already in the list.
                            pending.push((&c.view, popover, None));
                        }
                    }
                    Node::Children { .. } | Node::Slot { .. } => match around {
                        // Each place of a fill with a `localId` needs an id of its own.
                        Some(Some(fill)) if mounts && !fill.local_ids => {
                            let outer = fill.outer.as_deref().filter(|fill| !fill.unknown);
                            let lists = fill.named.values().chain([&fill.nodes]);
                            pending
                                .extend(lists.map(|list| (list.as_slice(), popover, Some(outer))));
                        }
                        Some(Some(_)) => return Declares::Copies,
                        None if !mounts && here.is_some() => return Declares::Copies,
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
        match state {
            false => Declares::Nothing,
            true if mounts && !work => Declares::State,
            true => Declares::Copies,
        }
    }

    /// Whether a component draws its `children` at more than one place.
    fn draws_again(&self, name: &str) -> bool {
        self.component_index.get(name).is_some_and(|&i| {
            let view = &self.file.components[i].view;
            let mut drawn = Node::walk(view).filter(|n| matches!(n, Node::Children { .. }));
            drawn.nth(1).is_some()
        })
    }
}

/// What the `children` of a retained call declare ([`Ctx::fill_declares`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Declares {
    /// Nothing that needs an owner.
    Nothing,
    /// State that each mount of the fill owns.
    State,
    /// Something that needs a copy of the body around each place.
    Copies,
}

/// A root expression can show an `if` or view `match` arm. A component key
/// adds one mount. Rows, option arms and tab panels have separate owners.
pub(super) enum Gate {
    Shown(Expr),
    Option,
    Keyed,
    Row {
        tabs: bool,
    },
    Panel,
    /// One visit in an `outlet`.
    Visit,
    Local,
}

pub(super) fn check_reports(c: &Component, ctx: &mut Ctx<'_>) {
    // A tab panel keeps its own stack even while another tab is selected.
    // A virtualized panel has one child, the loop over its data rows.
    let row = ctx.virtual_panel
        || ctx.gates.iter().enumerate().any(|(i, gate)| match gate {
            Gate::Row { tabs } => !tabs || !matches!(ctx.gates.get(i + 1), Some(Gate::Panel)),
            _ => false,
        });
    if row {
        for slot in &c.states {
            if let Some(key) = slot.name.strip_prefix("@report:") {
                ctx.refuse(
                    "syntax-expected-section",
                    format!("Cannot report `{key}` from a for row. Report `items.some(…)` from the enclosing component."),
                    slot.span,
                );
            }
        }
    }
}

/// Requests retain their separate placement rules for repeated calls.
pub(super) fn keyed_mount(ctx: &Ctx<'_>) -> bool {
    ctx.gates.iter().any(|g| matches!(g, Gate::Keyed))
        && !ctx.gates.iter().any(|g| {
            matches!(
                g,
                Gate::Row { .. } | Gate::Visit | Gate::Local | Gate::Panel | Gate::Option
            )
        })
}

/// The innermost guard mounts both the screen's timers and those of the
/// component that supplies its page element.
pub(super) fn guard_visit_tasks(ctx: &mut Ctx<'_>, first: usize, conditions: &[(u32, Expr)]) {
    if let Some(&(tag, _)) = conditions.last() {
        for (owner, _, _) in &mut ctx.visit_tasks[first..] {
            *owner = Owner::Arm { tag, arm: 0 };
        }
    }
}

/// The screen expands this call to put the visit key on its element. Its timer
/// therefore needs the same private mount as a timer written on the screen.
pub(super) fn page_element(
    ctx: &Ctx<'_>,
    visit: &RouteVisit,
    c: &Component,
    span: crate::Span,
) -> bool {
    fn outer(mut view: &[Node]) -> Option<&Node> {
        while let [Node::Let { body, .. } | Node::WithStyle { body, .. }] = view {
            view = body;
        }
        let [node] = view else { return None };
        Some(node)
    }

    let component = |name: &str| {
        ctx.component_index
            .get(name)
            .map(|&i| &ctx.file.components[i])
    };
    // Match each call site up to the screen. A second call in a slot can name
    // the same component without supplying the page element.
    let mut parent = ctx.instance;
    let mut site = span;
    while parent != visit.parent_instance {
        let caller = &ctx.instances[parent as usize];
        let Some(component) = component(&caller.component) else {
            return false;
        };
        if !matches!(outer(&component.view), Some(Node::Use { span, .. }) if *span == site) {
            return false;
        }
        let Some(next) = caller.parent else {
            return false;
        };
        parent = next;
        site = caller.call;
    }
    // A timed component may itself forward the call. Expansion diagnoses cycles.
    let mut node = outer(&c.view);
    for _ in 0..ctx.file.components.len() {
        let Some(Node::Use { name, .. }) = node else {
            break;
        };
        node = component(name).and_then(|next| outer(&next.view));
    }
    matches!(node, Some(Node::Element { .. }))
}

/// Whether a component here mounts once for each row or visit, in a frame of its own. A visit
/// has its own entry on the stack, so what surrounds the `outlet` does not matter.
pub(super) fn framed_row(ctx: &Ctx<'_>) -> bool {
    let visit = ctx.gates.iter().rposition(|g| matches!(g, Gate::Visit));
    let inside = &ctx.gates[visit.unwrap_or(0)..];
    inside
        .iter()
        .any(|g| matches!(g, Gate::Row { .. } | Gate::Visit))
        && !inside
            .iter()
            .any(|g| matches!(g, Gate::Local | Gate::Panel))
}

/// What shows the current site, read at the root.
/// A fixed panel needs no gate. Other arms need a root expression.
fn placement(ctx: &Ctx<'_>, span: crate::Span) -> Option<Option<Expr>> {
    if ctx.fixed_panel() {
        return Some(None);
    }
    let shown = ctx
        .gates
        .iter()
        .try_fold(None, |shown: Option<Expr>, gate| {
            let Gate::Shown(gate) = gate else {
                return None;
            };
            let gate = gate.clone();
            Some(Some(match shown {
                None => gate,
                Some(outer) => Expr::Binary(BinOp::And, Box::new(outer), Box::new(gate), span),
            }))
        })?;
    Some(shown.map(|gate| with_lets(gate, &ctx.lets)))
}

fn hold_lets(expr: &mut Expr, lets: &[(String, Expr)]) {
    let span = expr.span();
    *expr = with_lets(std::mem::replace(expr, absent(span)), lets);
}

fn gated(shown: &Option<Expr>, own: Option<Expr>, span: crate::Span) -> Option<Expr> {
    match (shown.clone(), own) {
        (Some(s), Some(g)) => Some(Expr::Binary(BinOp::And, Box::new(s), Box::new(g), span)),
        (s, g) => s.or(g),
    }
}

/// Lift `c`'s owned requests for use `n`. Return `None` when placement
/// rules refuse the use, so its body cannot read an unbound request.
/// `subst` maps the child's names to expressions at this use. `owned`
/// comes from [`names`]. A `routed` use mounts once per route visit.
#[allow(clippy::too_many_arguments)]
pub(super) fn lift(
    c: &Component,
    n: u32,
    owned: &BTreeMap<String, String>,
    asked: &super::subst::Resources,
    subst: &BTreeMap<String, Expr>,
    value_names: &BTreeSet<String>,
    span: crate::Span,
    routed: bool,
    // A task keeps the state at the root, but not the mutations.
    (state_owner, request_owner): (Owner, Owner),
    ctx: &mut Ctx<'_>,
) -> Option<Vec<Action>> {
    let name = &c.name;
    let row = ctx.request_row(c).cloned();
    let reads = c.resources.iter().any(|r| owned.contains_key(&r.name));
    let shown = if routed || row.is_some() || !reads {
        None
    } else if let Some(shown) = placement(ctx, span) {
        shown
    } else {
        let mut message = if keyed_mount(ctx) {
            format!("`{name}` cannot own a read here. Put `key=` on one call outside any loop or other keyed call and keep the reader mounted for that whole call.")
        } else if let Some(row) = ctx
            .row
            .as_ref()
            .filter(|r| matches!(&r.each.list, Expr::Call(f, ..) if f == "stack"))
        {
            let item = row.each.item.split('#').next().unwrap();
            format!("`{name}` cannot own a read here. In a stack without tabs or guards, use `key={item}.id` and mount `{name}` for the whole arm of `if {item}.name == \"route\"`. Otherwise use `outlet` or pass the result from the root.")
        } else {
            format!("`{name}` cannot own a read here. Keep it mounted for the whole row of one nonvirtualized `for`, or declare the resource in the root and pass its value as a prop.")
        };
        // The refusal is at the call, which shows neither the read nor its `store` line.
        let read = c.resources.iter().find(|r| owned.contains_key(&r.name));
        if let Some(r) = read {
            message = ctx.file.misplaced(c, &r.name, message, "");
        }
        ctx.refuse("syntax-child-request-place", message, span);
        return None;
    };
    // Check every list before lifting any request. An earlier request
    // can read state that a refused use will never lift.
    let mut has_list = false;
    for r in c.resources.iter().filter(|r| r.each.is_some()) {
        has_list = true;
        ctx.refuse(
            "syntax-child-request-place",
            match r.name.contains('.') {
                true => format!(
                    "`{}` asks for each item of a list, which only a resource of the root component `{}` can.",
                    r.name,
                    ctx.file.components[0].declared_name()
                ),
                false => format!(
                    "Declare the list resource `{}` and its input list in the root component `{}`. Pass the results to `{}` as a prop.",
                    r.name,
                    ctx.file.components[0].declared_name(),
                    c.declared_name()
                ),
            },
            r.span,
        );
    }
    if has_list {
        return None;
    }
    // The root can borrow inputs from the keyed row that asks, but cannot
    // see other arms' state or a name bound by a `match` arm.
    let keyed = row.is_some() && matches!(ctx.gates.last(), Some(Gate::Keyed));
    let mut framed: BTreeSet<String> = ctx
        .extra_states
        .iter()
        .filter(|(_, owner, _)| {
            matches!(owner, Owner::Arm { .. }) && !(keyed && *owner == state_owner)
        })
        .map(|(b, _, _)| b.name.clone())
        .chain(ctx.binders.iter().cloned())
        .collect();
    if !keyed && matches!(state_owner, Owner::Arm { .. }) {
        framed.extend(c.states.iter().map(|s| lifted(&s.name, n)));
    }
    framed.extend(arm_mutations(&ctx.extra_mutations, &ctx.requests).cloned());
    if matches!(request_owner, Owner::Arm { .. }) {
        framed.extend(c.mutations.iter().map(|m| owned[&m.name].clone()));
    }
    let mut renamed = Subst::new(subst, ctx.records).with_value_only(value_names);
    if keyed {
        // A status belongs to the key. Only an answer needs the row's place in the view.
        renamed = renamed.with_resources(asked);
    }
    let mut resources = Vec::new();
    for r in c.resources.iter().filter(|r| owned.contains_key(&r.name)) {
        let (mut args, mut pages) = super::subst::subst_request(r, &mut renamed);
        for arg in &mut args {
            hold_lets(arg, &ctx.lets);
        }
        if let Some(pages) = &mut pages {
            hold_lets(&mut pages.next, &ctx.lets);
        }
        let own = r
            .gate
            .as_ref()
            .map(|g| with_lets(subst_expr(g, &mut renamed), &ctx.lets));
        let gate = gated(&shown, own, span);
        let mut lifted = ResourceDecl {
            name: owned[&r.name].clone(),
            args,
            pages,
            gate,
            ..r.clone()
        };
        let mut mounts = shown.clone();
        if let Some(row) = &row {
            if let Some(message) = row_refusal(r, ctx.file) {
                ctx.refuse("syntax-child-request-place", message, r.span);
                return None;
            }
            // Refresh clears the failure, but only closing the authored gate drops
            // the second answer. A closed first request has no failure.
            mounts = lifted.gate.clone();
            if let Some(name) = r.name.strip_suffix("@else") {
                let first = &owned[&format!("{name}@first")];
                lifted.gate = Some(status::status_call(
                    "failed",
                    first,
                    row.each.key.as_ref(),
                    r.span,
                ));
            }
            lifted.each = Some(row.each.clone());
            lifted.placeholder = None;
        }
        let reads = lifted.request_reads();
        if let Some(index) = row.as_ref().and_then(|row| row.index.as_ref()) {
            if reads.contains(index) {
                let message = if keyed {
                    format!("Keyed resource `{}` cannot read an answer from the same call. Use the call's props, its own state, the status of a resource declared above it or a value from the root.", r.name)
                } else {
                    format!("Row resource `{}` needs a key and inputs from the row item or the root. Use the item instead of the row index or another row answer.", r.name)
                };
                ctx.refuse("syntax-child-request-state", message, r.span);
                return None;
            }
        }
        let read = reads.into_iter().find(|id| framed.contains(id));
        if let Some(state) = read {
            let state = state.split('#').next().unwrap_or(&state).to_string();
            ctx.refuse(
                "syntax-child-request-state",
                format!(
                    "`{name}`'s resource `{}` reads `{state}`, which this use's arm owns or binds and the root cannot read: pass the value as a prop from a component outside the arm, or use `{name}` outside every region",
                    r.name
                ),
                r.span,
            );
            if row.is_some() {
                return None;
            }
            continue;
        }
        resources.push((lifted, mounts));
    }
    // A refusal drops the whole use, including its earlier reads.
    for (lifted, mounts) in resources {
        ctx.owned.push(OwnedRow {
            name: lifted.name.clone(),
            component: name.clone(),
            span,
            shown: mounts,
        });
        ctx.extra_resources.push(lifted);
    }
    let mut wrappers = Vec::new();
    for m in &c.mutations {
        if routed
            || (matches!(request_owner, Owner::Arm { .. })
                && ctx.gates.iter().any(|g| !matches!(g, Gate::Shown(_))))
        {
            ctx.instance_mutations.insert(owned[&m.name].clone());
        }
        let mut refreshes = Vec::new();
        for (r, at) in &m.refreshes {
            let root = if let Some(local) = owned.get(r) {
                local.clone()
            } else if routed && ctx.visits.contains_key(&lifted(r, n)) {
                lifted(r, n)
            } else if c.props.iter().chain(&c.injects).any(|p| &p.name == r) {
                match asked.inputs.as_deref().and_then(|args| args.get(r)) {
                    // A mutation refreshes every visit of a screen (LLP 1212 D2).
                    // A row input names just one answer of its list.
                    Some(status::Request::Read(target, Some(_)))
                        if !ctx.visits.contains_key(target) =>
                    {
                        ctx.refuse("syntax-child-request-place", format!(
                            "`{}` receives one row through `{r}`. To refresh the whole list, declare a list resource in the root and pass the save action to the child.",
                            c.declared_name()
                        ), *at);
                        continue;
                    }
                    Some(status::Request::Read(target, _)) => target.clone(),
                    value => {
                        let at = match value {
                            Some(status::Request::Value(_, at)) => *at,
                            _ => span,
                        };
                        ctx.refuse("type-refreshes-not-resource", format!(
                            "`{}` refreshes `{r}`. Pass a resource name directly to `{r}`, or pass the save action from the component that owns the resource.",
                            c.declared_name()
                        ), at);
                        continue;
                    }
                }
            } else {
                hoisted(name, r)
            };
            refreshes.push((root, *at));
        }
        let mut continuation = |(a, at): &(String, crate::Span), failed: bool| {
            let kind = if failed { "failedWrapper" } else { "then" };
            let wrapper = || lifted(&format!("@{kind}:{}", m.name), n);
            let params = c
                .actions
                .iter()
                .find(|action| action.name == *a)
                .map_or(&[][..], |action| action.params.as_slice());
            (
                callback(a, *at, subst, &ctx.lets, wrapper, params, &mut wrappers),
                *at,
            )
        };
        ctx.extra_mutations.push(MutationDecl {
            name: owned[&m.name].clone(),
            refreshes,
            then: m.then.as_ref().map(|a| continuation(a, false)),
            failed: m.failed.as_ref().map(|a| continuation(a, true)),
            ..m.clone()
        });
    }
    Some(wrappers)
}

fn row_refusal(r: &ResourceDecl, file: &File) -> Option<String> {
    let name = r.name.split('@').next().unwrap_or(&r.name);
    if device_fact(r) {
        return Some(format!(
            "`{}` is shared by every row. Remove `when` from `{name}` and test the condition in the view.",
            r.source
        ));
    }
    if r.identity.is_some() {
        return Some(format!(
            "Row resource `{name}` cannot use `with`. Pass the context in the source call so it identifies the answer."
        ));
    }
    if r.keep {
        return Some(format!(
            "Remove `keep` from row resource `{name}`. Each key starts a fresh read."
        ));
    }
    if r.pages.is_some() {
        return Some(format!(
            "Move paginated resource `{name}` to the root and pass its pages to the row."
        ));
    }
    let p = r.placeholder.as_ref()?;
    if p.source == "empty" {
        return (!p.args.is_empty()).then(|| format!(
            "Row resource `{name}` starts with the shape's empty value. Use `else empty()` without field overrides."
        ));
    }
    (!crate::normalize_vnext::fallback::left_whole(r, file)).then(|| format!(
        "Row resource `{name}` needs a declared `source` for `{}`. Use two sources that each return one reply of the same type, or replace `else {}(…)` with `else empty()`.",
        r.source, p.source
    ))
}

/// A lifted action takes its captured props before any argument from the
/// scheduler. Only actions with captures need a wrapper to supply them. The
/// wrapper stands outside the view, so it takes the `lets` that the props read.
pub(super) fn callback(
    action: &str,
    at: crate::Span,
    subst: &BTreeMap<String, Expr>,
    lets: &[(String, Expr)],
    wrapper: impl FnOnce() -> String,
    params: &[Param],
    wrappers: &mut Vec<Action>,
) -> String {
    let Some(Expr::Call(f, held, _)) = subst.get(action) else {
        return action.to_owned();
    };
    if held.is_empty() {
        return f.clone();
    }
    let name = wrapper();
    let mut args: Vec<_> = held.iter().map(|e| with_lets(e.clone(), lets)).collect();
    let mut params = params.to_vec();
    for (p, name) in params.iter_mut().zip(["@outcome", "@key"]) {
        p.name = name.into();
        args.push(Expr::Ident(p.name.clone(), at));
    }
    let authored = params.len();
    wrappers.push(Action {
        name: name.clone(),
        params,
        requires: Vec::new(),
        body: vec![Stmt::Call {
            action: format!("{}{f}", calls::MARK),
            args,
            body: Vec::new(),
            authored,
            curried: 0,
            binding: None,
            span: at,
        }],
        span: at,
    });
    name
}

impl Component {
    /// The first declaration whose owner cannot be moved into a shared body.
    pub fn frame_blocker(&self) -> Option<(&'static str, &str, crate::Span)> {
        if let Some(r) = self.resources.iter().find(|r| !reads_device(r)) {
            return Some(("resource", &r.name, r.span));
        }
        if let Some(s) = self.states.iter().find(|s| s.name.starts_with("@report:")) {
            return Some(("state", &s.name, s.span));
        }
        macro_rules! first {
            ($list:expr, $kind:literal) => {
                if let Some(d) = $list.first() {
                    return Some(($kind, &d.name, d.span));
                }
            };
        }
        first!(self.mutations, "mutation");
        first!(self.sequences, "sequence");
        first!(self.tools, "tool");
        first!(self.provides, "provide");
        first!(self.exposes, "expose");
        first!(self.params.list, "param");
        first!(self.anatomy.parts, "part");
        self.anatomy
            .marks
            .first()
            .map(|m| ("part", m.part.as_str(), m.span))
    }

    /// Whether each task can run in a mounted component frame. The root runs changes made in one
    /// commit in the order of the calls. Lift `change` there unless a call must keep its task.
    pub fn supports_frame_tasks(&self, kept: bool) -> bool {
        !self.states.is_empty()
            && self
                .tasks
                .iter()
                .all(|t| t.options.is_empty() && (kept || t.kind != crate::TaskKind::Change))
    }

    /// What the author changes so that a frame that keeps its tasks can run them. Empty when
    /// `supports_frame_tasks(true)`.
    pub fn frame_task_steps(&self) -> String {
        let name = self.declared_name();
        let mut steps = Vec::new();
        if self.states.is_empty() {
            steps.push(format!("declare a `state` in `{name}`"));
        }
        let mut names = Vec::new();
        for (option, ..) in self.tasks.iter().flat_map(|t| &t.options) {
            let option = format!("`{option}=`");
            if !names.contains(&option) {
                names.push(option);
            }
        }
        if !names.is_empty() {
            steps.push(format!(
                "remove {} from all tasks in `{name}`",
                names.join(", ")
            ));
        }
        steps.join(" and ")
    }
}

/// Both the root timer and the checks on a framed task read its inputs outside the view.
pub(super) fn task_inputs(
    task: &crate::ast::Task,
    child: &mut Subst<'_, Expr>,
    lets: &[(String, Expr)],
) -> (Option<Expr>, Option<Expr>, Expr) {
    let mut bind = |e: &Expr| with_lets(subst_expr(e, child), lets);
    (
        task.gate.as_ref().map(&mut bind),
        task.key.as_ref().map(&mut bind),
        bind(&task.timer.0),
    )
}

pub(super) fn lift_tasks(
    c: &Component,
    n: u32,
    child: &mut Subst<'_, Expr>,
    span: crate::Span,
    routed: bool,
    visit_mount: bool,
    ctx: &mut Ctx<'_>,
) -> Option<Vec<Action>> {
    let shown = placement(ctx, span).filter(|_| !routed);
    let Some(shown) = shown else {
        let name = c.declared_name();
        let timer = c
            .tasks
            .iter()
            .find(|t| !t.options.is_empty())
            .unwrap_or(&c.tasks[0]);
        let task = &timer.name;
        let page = ctx.route_entry.is_some();
        let mut frame = String::new();
        if visit_mount || (framed_row(ctx) && c.frame_blocker().is_none()) {
            let condition = if visit_mount {
                "To run tasks on this visit"
            } else {
                "If this call can keep a component frame"
            };
            frame = format!(" {condition}, {}.", c.frame_task_steps());
        }
        let rule = match page {
            true => format!("`{name}` owns task `{task}`, which cannot run on this route screen. Move the task and the state that it uses to the root component, `provide` them there and take them in `{name}` with `inject` (`contract vocab task`)."),
            false => format!("`{name}` owns task `{task}`. A root timer cannot reach state in a `for` row, an optional `match` arm, a repeated or conditional tab panel or a route screen. Declare the task and the state that it uses in the root, and pass them to `{name}` as props. A route screen takes them with `inject` (`contract vocab task`)."),
        };
        let message = ctx.file.misplaced(c, task, rule + &frame, "");
        ctx.refuse("syntax-child-request-place", message, span);
        return None;
    };
    let mut wrappers = Vec::new();
    for t in &c.tasks {
        let (_, action, at) = &t.timer;
        let (own, key, delay) = task_inputs(t, child, &ctx.lets);
        let gate = gated(&shown, own, t.span);
        // The action's substitution is a call with its captured props.
        let call = child.map().get(action);
        let call = call.map(|call| with_lets(call.clone(), &ctx.lets));
        let exprs = gate.iter().chain(&key).chain([&delay]).chain(&call);
        if let Some(read) = framed_read(ctx, exprs) {
            let name = c.declared_name();
            ctx.refuse(
                "syntax-child-request-state",
                format!(
                    "Task `{}` in `{name}` reads `{read}`, which belongs to an enclosing arm. Pass a value from outside the arm so the root timer can read it.",
                    t.name
                ),
                t.span,
            );
            continue;
        }
        let wrapper = || lifted(&format!("@task:{}", t.name), n);
        let action = callback(
            action,
            *at,
            child.map(),
            &ctx.lets,
            wrapper,
            &[],
            &mut wrappers,
        );
        ctx.extra_tasks.push(crate::ast::Task {
            name: lifted(&t.name, n),
            kind: t.kind,
            gate,
            key,
            timer: (delay, action, *at),
            // Scheduling options are literals. A prop named `idle` cannot bind `wait=idle`.
            options: t.options.clone(),
            span: t.span,
        });
    }
    Some(wrappers)
}

fn arm_mutations<'a>(
    mutations: &'a [MutationDecl],
    requests: &'a BTreeMap<String, (Owner, u32)>,
) -> impl Iterator<Item = &'a String> {
    mutations
        .iter()
        .map(|m| &m.name)
        .filter(|name| matches!(requests.get(*name), Some((Owner::Arm { .. }, _))))
}

/// The first name in `exprs` that an arm instance owns or a `match` arm
/// binds, which a root timer cannot read, as its author wrote it.
fn framed_read<'e>(ctx: &Ctx<'_>, exprs: impl IntoIterator<Item = &'e Expr>) -> Option<String> {
    if ctx.gates.is_empty() {
        return None;
    }
    let mut reads = BTreeSet::new();
    for e in exprs {
        super::routes::collect_expr_idents(e, &mut BTreeSet::new(), &mut reads);
    }
    let framed = |id: &&String| {
        ctx.binders.contains(*id)
            || arm_mutations(&ctx.extra_mutations, &ctx.requests).any(|name| name == *id)
            || (ctx.extra_states.iter())
                .any(|(b, owner, _)| matches!(owner, Owner::Arm { .. }) && &b.name == *id)
    };
    let id = reads.iter().find(framed)?;
    Some(id.split('#').next().unwrap_or(id).to_string())
}

/// Refuse a task-owning use's state that starts from what its arm owns or
/// binds: the state lives in a root slot, which the root initializes.
pub(super) fn refuse_framed_state(c: &Component, expr: &Expr, st: &Binding, ctx: &mut Ctx<'_>) {
    if let Some(read) = framed_read(ctx, [expr]) {
        let name = c.declared_name();
        ctx.refuse(
            "syntax-child-request-state",
            format!(
                "State `{}` in `{name}` starts from `{read}`, which belongs to an enclosing arm. This child initializes its state at launch. Pass the initial value from outside the arm.",
                st.name
            ),
            st.span,
        );
    }
}

/// A callback passed as an action prop can reach its parent's state
/// without capturing a value. Its body is available only after call expansion.
pub(super) fn check_task_actions(
    root: &Component,
    owners: &[Owner],
    requests: &BTreeMap<String, (Owner, u32)>,
    refused: &mut super::Refused,
) {
    if root.tasks.is_empty() {
        return;
    }
    let states: BTreeSet<_> = root
        .states
        .iter()
        .zip(owners)
        .filter(|(_, owner)| matches!(owner, Owner::Arm { .. }))
        .map(|(s, _)| s.name.as_str())
        .collect();
    let mutations: BTreeSet<_> = arm_mutations(&root.mutations, requests)
        .map(String::as_str)
        .collect();
    if states.is_empty() && mutations.is_empty() {
        return;
    }
    let actions: HashMap<_, _> = root.actions.iter().map(|a| (&a.name, a)).collect();
    for task in &root.tasks {
        let Some(action) = actions.get(&task.timer.1) else {
            continue;
        };
        let mut names = BTreeSet::new();
        derives::stmt_reads(&action.body, &mut names);
        names.extend(action.effects().iter().map(|effect| effect.target));
        // Declaring the task beside a mutation does not make it reachable, so name a mutation first.
        let mutation = names.intersection(&mutations).next();
        let Some(used) = mutation.or_else(|| names.intersection(&states).next()) else {
            continue;
        };
        let used = used.split('#').next().unwrap();
        let task_name = task.name.split('#').next().unwrap();
        let remedy = if mutation.is_some() {
            format!("Move `{used}` and the action outside the arm so the timer can reach them.")
        } else {
            format!(
                "Declare the task in the component that owns `{used}`, which then keeps its value while the arm is hidden. To start over each time the arm shows, also add `key=` to the call of that component."
            )
        };
        let error = SyntaxError {
            id: "syntax-child-request-state",
            message: format!(
                "The action for task `{task_name}` uses `{used}` from an enclosing arm. {remedy}"
            ),
            span: task.span,
        };
        refused.push((task.name.clone(), error));
    }
}

impl ResourceDecl {
    /// Free value names in the request, gate, list and continuation, excluding their local binders.
    pub fn request_reads(&self) -> BTreeSet<String> {
        use super::routes::collect_expr_idents;
        let mut free = BTreeSet::new();
        let mut bound = BTreeSet::new();
        if let Some(each) = &self.each {
            collect_expr_idents(&each.list, &mut bound, &mut free);
            bound.insert(each.item.clone());
            if let Some(key) = &each.key {
                collect_expr_idents(key, &mut bound, &mut free);
            }
        }
        // A gate sees the row item, while a page cursor binds only in the call.
        if let Some(gate) = &self.gate {
            collect_expr_idents(gate, &mut bound, &mut free);
        }
        if let Some(pages) = &self.pages {
            bound.insert(pages.page.clone());
            bound.extend(pages.prev.iter().cloned());
            collect_expr_idents(&pages.next, &mut bound, &mut free);
            bound.clear();
            bound.insert(pages.cursor.clone());
        }
        for arg in &self.args {
            collect_expr_idents(arg, &mut bound, &mut free);
        }
        free
    }
}

/// The states of instances outside every region that a component-owned
/// resource's arguments or gate read, and the states those start from:
/// they start with the root's own, before boot settlement asks the
/// resource. One that starts from what only settlement gives (a resource,
/// a derive, a mutation's answer) is refused: the resource would be asked
/// before it has a value.
pub(super) fn early_states(
    root: &Component,
    owners: &[Owner],
    owned: &[OwnedRow],
    errors: &[SyntaxError],
    refused: &mut super::Refused,
) -> BTreeSet<usize> {
    let mut early = BTreeSet::new();
    if owned.is_empty() {
        return early;
    }
    let index: BTreeMap<&str, usize> = (root.states.iter().enumerate())
        .map(|(i, s)| (s.name.as_str(), i))
        .collect();
    let settled: BTreeSet<&str> = (root.resources.iter().map(|r| r.name.as_str()))
        .chain(root.derives.iter().map(|d| d.name.as_str()))
        .chain(root.mutations.iter().map(|m| m.name.as_str()))
        .collect();
    // The names an expression reads free: a callback's parameter, a `let`
    // or a `match` binding that shadows a root name reads its own value.
    let reads = |e: &Expr| -> Vec<String> {
        let mut free = BTreeSet::new();
        super::routes::collect_expr_idents(e, &mut BTreeSet::new(), &mut free);
        free.into_iter().collect()
    };
    let mut work: Vec<(usize, &str)> = Vec::new();
    for row in owned {
        let Some(r) = root.resources.iter().find(|r| r.name == row.name) else {
            continue;
        };
        for id in r.request_reads() {
            if let Some(&i) = index.get(id.as_str()) {
                work.push((i, &row.name));
            }
        }
    }
    let shown = |n: &str| n.split('#').next().unwrap_or(n).to_string();
    while let Some((i, resource)) = work.pop() {
        if owners.get(i) != Some(&Owner::Instance) || !early.insert(i) {
            continue;
        }
        let state = &root.states[i];
        for id in reads(&state.expr) {
            if settled.contains(id.as_str()) {
                let (resource, st, read) = (shown(resource), shown(&state.name), shown(&id));
                let mut known = errors.iter().chain(refused.iter().map(|(_, e)| e));
                if !known.any(|e| e.span == state.span) {
                    let error = SyntaxError {
                        id: "syntax-child-request-state",
                        message: format!(
                            "resource `{resource}` reads state `{st}` when its component mounts, before anything settles, and `{st}` starts from `{read}`, which has no value until then: start `{st}` from a prop or a value that reads no resource, derive or mutation, or pass `{resource}`'s argument as a prop"
                        ),
                        span: state.span,
                    };
                    refused.push((state.name.clone(), error));
                }
            } else if let Some(&j) = index.get(id.as_str()) {
                work.push((j, resource));
            }
        }
    }
    early
}
