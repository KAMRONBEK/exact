//! Component-owned requests (LLP 1172.013 E9, LLP 1191 S4b).
//!
//! An explicitly keyed call keeps its tasks in the component frame.
//! Each inlined use gets its own request and task rows at the root,
//! renamed apart as its states are (`feed#3`), so
//! two uses of one component never share a request, an answer or a pending
//! send. A resource whose use sits under `if` arms or view `match` arms is
//! gated on what shows them: hiding an arm unmounts the instance and lets
//! its request go, and a reply to a request let go lands nowhere; showing
//! the arm again asks afresh. The session owns accepted sends. The
//! arm owns their result slots and handlers. A task under `if` and view
//! `match` arms is gated on what shows them, as a resource is. Its timer
//! fires outside every arm's frame, so the use's state lives in root slots
//! the timer can write, and keeps its value while the arm is hidden.
//!
//! Boot settlement asks a resource before the states of instances outside
//! every region start (they may read what it settles): the states a
//! component-owned resource reads start with the root's instead
//! ([`early_states`]).

use super::*;
use crate::ast::{BinOp, ResourceEach};

#[derive(Clone)]
pub(super) struct Row {
    each: ResourceEach,
    index: Option<String>,
}

#[inline(never)]
pub(super) fn inline_each(
    node: &Node,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) -> Result<(), SyntaxError> {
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
    let list = subst_expr(list, subst);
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
    let key = subst_expr(key, subst);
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
    let can_own = !keyed_use && ctx.gates.is_empty() && !ctx.row_blocked && vnext::mounts(body);
    if can_own {
        ctx.row = Some(Box::new(Row {
            each: ResourceEach {
                item: var.clone(),
                list: list.clone(),
                key: Some(key.clone()),
                span: *span,
            },
            index: index.clone(),
        }));
    }
    let gate = if keyed_use {
        Gate::Keyed
    } else if stack || ctx.virtual_panel {
        Gate::Local
    } else {
        Gate::Row
    };
    let body = ctx.in_arm(tag, 0, gate, |ctx| inline_nodes(body, subst, ctx));
    if receiver {
        ctx.slot_keys.pop();
    }
    if can_own {
        index = ctx.row.take().and_then(|row| row.index);
    }
    ctx.tabs = tabs;
    let mut body = body?;
    local_ids::bind_key(&mut body, capture);
    let mut each = Node::Each {
        tag,
        var: var.clone(),
        index,
        list,
        key,
        body,
        span: *span,
    };
    local_ids::bind_source(&mut each, source);
    out.push(each);
    Ok(())
}

impl Ctx<'_> {
    pub(super) fn request_row(&mut self, c: &Component) -> Option<&mut Row> {
        self.row.as_deref_mut().filter(|_| {
            self.gates.len() == 1
                && !self.row_blocked
                && c.mutations.is_empty()
                && c.tasks.is_empty()
        })
    }
}

impl Row {
    /// The key owns the request. The index only selects its answer from
    /// the family in current view order. Leave other loops unchanged.
    pub(super) fn answer(&mut self, name: &str, fallback: Expr, span: crate::Span) -> Expr {
        let index = self.index.get_or_insert_with(|| "@rowIndex".into());
        let at = Expr::Call(
            "at".into(),
            vec![
                Expr::Ident(name.into(), span),
                Expr::Ident(index.clone(), span),
            ],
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
    app_root: bool,
) -> (Expanded, Vec<SyntaxError>) {
    let expand = |unshared: &_| expand_once(file, flags, compiled, sites, app_root, unshared);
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

/// Run `compile` on `file`. If that is refused, share every retained call and return what
/// `compile` says then. So a file is never refused because [`expand_prepared`] inlined
/// some of its calls.
pub fn or_shared<T, E>(
    file: &File,
    mut compile: impl FnMut(&File) -> Result<T, E>,
) -> Result<T, E> {
    let result = compile(file);
    if result.is_ok() || !inlines_shared_calls(file) {
        return result;
    }
    let mut shared = file.clone();
    shared.names.vnext_mut().share_all_calls = true;
    compile(&shared)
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
    over: bool,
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
        if self.copies.drawn.insert((instance, span)) {
            return false;
        }
        let copies = self.copies.copies.entry(span).or_default();
        *copies += 1;
        if *copies < MAX_COPIES {
            return false;
        }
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
            "syntax-inline-copies",
            format!("The page holds more than {MAX_COPIES} copies of this, because the calls around it draw `children` at several places: {}. Draw `children` at one place in each and put the conditions on what surrounds it", names.join(", ")),
            span,
        );
        true
    }

    /// How many requests, mutations and tasks are lifted so far.
    pub(super) fn lifted_work(&self) -> usize {
        self.owned.len() + self.visits.len() + self.extra_mutations.len() + self.extra_tasks.len()
    }

    pub(super) fn too_many_sites(&self) -> bool {
        self.copies.over || !self.unshared.is_empty() && self.sites > MAX_SITES
    }

    pub(super) fn parts_fill(&self, name: &str) -> bool {
        self.parted_slots
            .get_or_init(|| parted_slots(self.file))
            .contains(name)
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

    // Lift an inlined child's state and mutations under the arms around
    // `children`, where each instance mounts (LLP 1191 S4b).
    pub(super) fn lifts_state(&self, children: &[Node]) -> bool {
        if children.is_empty() {
            return false;
        }
        let mut pending = vec![(children, self.popover_child)];
        let mut seen = BTreeSet::new();
        while let Some((nodes, popover)) = pending.pop() {
            for node in nodes {
                let child_popover = match node {
                    Node::Element { attrs, .. } => is_popover(attrs),
                    _ => popover,
                };
                for list in node.child_lists().filter(|list| !list.is_empty()) {
                    pending.push((list, child_popover));
                }
                match node {
                    Node::Use { name, span, .. } if !self.retained(name, *span, popover) => {
                        let Some(&index) = self.component_index.get(name.as_str()) else {
                            continue;
                        };
                        if seen.insert((index, popover)) {
                            let c = &self.file.components[index];
                            if !c.states.is_empty()
                                || !c.mutations.is_empty()
                                || (!c.tasks.is_empty() && keyed_mount(self))
                            {
                                return true;
                            }
                            pending.push((&c.view, popover));
                        }
                    }
                    Node::Children { .. } | Node::Slot { .. } if self.fill.is_some() => {
                        return true
                    }
                    _ => {}
                }
            }
        }
        false
    }
}

/// A root expression can show an `if` or view `match` arm. A component key
/// adds one mount. Rows, option arms and tab panels have separate owners.
pub(super) enum Gate {
    Shown(Expr),
    Keyed,
    Row,
    Local,
}

/// Requests retain their separate placement rules for repeated calls.
pub(super) fn keyed_mount(ctx: &Ctx<'_>) -> bool {
    ctx.gates.iter().any(|g| matches!(g, Gate::Keyed))
        && !ctx
            .gates
            .iter()
            .any(|g| matches!(g, Gate::Row | Gate::Local))
}

/// A root row can only follow arms with a root expression.
fn placement(ctx: &Ctx<'_>, span: crate::Span) -> Option<Option<Expr>> {
    ctx.gates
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
        })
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
    subst: &BTreeMap<String, Expr>,
    value_names: &BTreeSet<String>,
    span: crate::Span,
    routed: bool,
    state_owner: Owner,
    ctx: &mut Ctx<'_>,
) -> Option<Vec<Action>> {
    let name = &c.name;
    if let (Some(m), true) = (c.mutations.first(), routed) {
        ctx.refuse(
            "syntax-child-request-place",
            format!(
                "`{name}` is mounted per route visit and owns mutation `{}`; a screen is unmounted when its route leaves the stack, while a send may be out: declare the mutation and an action that sends it in the root, `provide` the action and `inject` it in `{name}`",
                m.name
            ),
            span,
        );
        return None;
    }
    let row = ctx.request_row(c).cloned();
    let shown = if row.is_some() {
        None
    } else if let Some(shown) = placement(ctx, span) {
        shown
    } else {
        if keyed_mount(ctx) {
            ctx.refuse(
                "syntax-child-request-place",
                format!(
                    "`{name}` owns a resource or mutation that cannot follow a component `key=`. Move the request to the parent and pass its value or action as a prop."
                ),
                span,
            );
            return None;
        }
        let message = if let Some(m) = c.mutations.first() {
            format!("`{name}` owns mutation `{}`, which can finish after this use unmounts. Declare it in the root and pass the action that sends it as a prop.", m.name)
        } else {
            format!("`{name}` cannot own a read here. Keep it mounted for the whole row of one nonvirtualized `for`, or declare the resource in the root and pass its value as a prop.")
        };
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
            format!(
                "Declare the list resource `{}` and its input list in the root component `{}`. Pass the results to `{}` as a prop.",
                r.name,
                ctx.file.components[0].declared_name(),
                c.declared_name()
            ),
            r.span,
        );
    }
    if has_list {
        return None;
    }
    // A state an arm instance owns, and a name a `match` arm binds, has no
    // value at the root, where a resource's arguments and gate are read.
    let mut framed: BTreeSet<String> = ctx
        .extra_states
        .iter()
        .filter(|(_, owner, _)| matches!(owner, Owner::Arm { .. }))
        .map(|(b, _, _)| b.name.clone())
        .chain(ctx.binders.iter().cloned())
        .collect();
    if matches!(state_owner, Owner::Arm { .. }) {
        framed.extend(c.states.iter().map(|s| lifted(&s.name, n)));
    }
    framed.extend(arm_mutations(&ctx.extra_mutations, &ctx.requests).cloned());
    if shown.is_some() {
        framed.extend(c.mutations.iter().map(|m| owned[&m.name].clone()));
    }
    let mut renamed = Subst::new(subst, ctx.records).with_value_only(value_names);
    let mut resources = Vec::new();
    for r in c.resources.iter().filter(|r| owned.contains_key(&r.name)) {
        let (args, pages) = super::subst::subst_request(r, &mut renamed);
        let own = r.gate.as_ref().map(|g| subst_expr(g, &mut renamed));
        let gate = gated(&shown, own, span);
        let mut lifted = ResourceDecl {
            name: owned[&r.name].clone(),
            args,
            pages,
            gate,
            ..r.clone()
        };
        if let Some(row) = &row {
            if let Some(message) = row_refusal(r) {
                ctx.refuse("syntax-child-request-place", message, r.span);
                return None;
            }
            lifted.each = Some(row.each.clone());
            lifted.placeholder = None;
        }
        let reads = lifted.request_reads();
        if let Some(index) = row.as_ref().and_then(|row| row.index.as_ref()) {
            if reads.contains(index) {
                ctx.refuse(
                    "syntax-child-request-state",
                    format!("Row resource `{}` needs a key and inputs from the row item or the root. Use the item instead of the row index or another row answer.", r.name),
                    r.span,
                );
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
        resources.push(lifted);
    }
    // A refusal drops the whole use, including its earlier reads.
    for lifted in resources {
        ctx.owned.push(OwnedRow {
            name: lifted.name.clone(),
            component: name.clone(),
            span,
            shown: shown.clone(),
        });
        ctx.extra_resources.push(lifted);
    }
    let mut wrappers = Vec::new();
    for m in &c.mutations {
        let refreshes = (m.refreshes.iter())
            .map(|(r, at)| {
                let device = || hoisted(name, r);
                let root = owned.get(r).cloned().unwrap_or_else(device);
                (root, *at)
            })
            .collect();
        let mut continuation = |(a, at): &(String, crate::Span), failed: bool| {
            let kind = if failed { "failedWrapper" } else { "then" };
            let wrapper = || lifted(&format!("@{kind}:{}", m.name), n);
            let params = c
                .actions
                .iter()
                .find(|action| failed && action.name == *a)
                .map_or(&[][..], |action| action.params.as_slice());
            (callback(a, *at, subst, wrapper, params, &mut wrappers), *at)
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

fn row_refusal(r: &ResourceDecl) -> Option<String> {
    let name = &r.name;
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
    if r.tests_idle {
        let remedy = if r.gate.is_some() {
            "Test the `when` condition directly."
        } else {
            "Remove the test. A read without `when` is never idle."
        };
        return Some(format!(
            "Row resource `{name}` exposes only its value, so `{name} is Idle` is unavailable. {remedy}"
        ));
    }
    if r.keep
        || r.pages.is_some()
        || r.placeholder
            .as_ref()
            .is_some_and(|p| p.source != "empty" || !p.args.is_empty())
    {
        return Some(format!(
            "Declare row resource `{name}` without `keep`, `pages` or a custom placeholder. Each key starts with the shape's empty value."
        ));
    }
    None
}

/// A lifted action takes its captured props before any argument from the
/// scheduler. Only actions with captures need a wrapper to supply them.
fn callback(
    action: &str,
    at: crate::Span,
    subst: &BTreeMap<String, Expr>,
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
    let mut args = held.clone();
    let mut params = params.to_vec();
    for (p, name) in params.iter_mut().zip(["@error", "@key"]) {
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
    /// Whether each task can run in a mounted component frame. The root runs changes made in one
    /// commit in the order of the calls. Lift `change` there unless a call must keep its task.
    pub fn supports_frame_tasks(&self, kept: bool) -> bool {
        !self.states.is_empty()
            && self
                .tasks
                .iter()
                .all(|t| t.options.is_empty() && (kept || t.kind != crate::TaskKind::Change))
    }
}

pub(super) fn lift_tasks(
    c: &Component,
    n: u32,
    child: &mut Subst<'_, Expr>,
    span: crate::Span,
    routed: bool,
    ctx: &mut Ctx<'_>,
) -> Option<Vec<Action>> {
    let shown = placement(ctx, span).filter(|_| !routed);
    let Some(shown) = shown else {
        let name = c.declared_name();
        let task = &c.tasks[0].name;
        ctx.refuse(
            "syntax-child-request-place",
            format!(
                "`{name}` owns task `{task}`. A root timer cannot reach state in a `for` row, an optional `match` arm, a tab panel or a route screen. Move `{name}` outside these regions or declare the task in the root and pass state as props."
            ),
            span,
        );
        return None;
    };
    let mut wrappers = Vec::new();
    for t in &c.tasks {
        let (delay, action, at) = &t.timer;
        let own = t.gate.as_ref().map(|g| subst_expr(g, child));
        let gate = gated(&shown, own, t.span);
        let key = t.key.as_ref().map(|k| subst_expr(k, child));
        let delay = subst_expr(delay, child);
        // The action's substitution is a call with its captured props.
        let exprs = gate
            .iter()
            .chain(&key)
            .chain([&delay])
            .chain(child.map().get(action));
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
        let action = callback(action, *at, child.map(), wrapper, &[], &mut wrappers);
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
                "State `{}` in `{name}` starts from `{read}`, which belongs to an enclosing arm. A child with a task initializes its state at launch. Pass the initial value from outside the arm.",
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
    errors: &mut Vec<SyntaxError>,
) {
    if root.tasks.is_empty() {
        return;
    }
    let framed: BTreeSet<_> = root
        .states
        .iter()
        .zip(owners)
        .filter(|(_, owner)| matches!(owner, Owner::Arm { .. }))
        .map(|(s, _)| s.name.as_str())
        .chain(arm_mutations(&root.mutations, requests).map(String::as_str))
        .collect();
    if framed.is_empty() {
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
        if let Some(state) = names.intersection(&framed).next() {
            let state = state.split('#').next().unwrap();
            let task_name = task.name.split('#').next().unwrap();
            errors.push(SyntaxError {
                id: "syntax-child-request-state",
                message: format!(
                    "The action for task `{task_name}` uses `{state}` from an enclosing arm. Move `{state}` and the action outside the arm so the timer can reach them."
                ),
                span: task.span,
            });
        }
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
    errors: &mut Vec<SyntaxError>,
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
                if !errors.iter().any(|e| e.span == state.span) {
                    errors.push(SyntaxError {
                        id: "syntax-child-request-state",
                        message: format!(
                            "resource `{resource}` reads state `{st}` when its component mounts, before anything settles, and `{st}` starts from `{read}`, which has no value until then: start `{st}` from a prop or a value that reads no resource, derive or mutation, or pass `{resource}`'s argument as a prop"
                        ),
                        span: state.span,
                    });
                }
            } else if let Some(&j) = index.get(id.as_str()) {
                work.push((j, resource));
            }
        }
    }
    early
}
