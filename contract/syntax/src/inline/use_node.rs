//! Component use expansion has its own frame, separate from each view site.

use super::derives::expr_mentions_free;
use super::*;
use crate::normalize_vnext::fallback;
use crate::Nodes;
use std::borrow::Cow;

mod refusals;
mod shared_reads;
use refusals::{refuse_missing_injects, refuse_missing_props, refuse_recursion};
pub(super) use shared_reads::Reader;
use shared_reads::{computed, share_instance_props, shared_props};

#[derive(Clone)]
pub(super) struct Provided {
    name: String,
    value: Expr,
    origin: Origin,
}

#[derive(Clone, Copy, PartialEq)]
enum Origin {
    View,
    Slot(usize),
    Fallback,
}

impl Provided {
    /// Lets the components on a visit ask whether it is on screen.
    pub(super) fn visit_visible(visit: &super::RouteVisit, span: crate::Span) -> Self {
        Self {
            name: visit_visible::VISIT_VISIBLE_INPUT.into(),
            value: visit_visible::provided(visit, span),
            origin: Origin::View,
        }
    }

    fn new(b: &Binding, subst: &mut Subst<'_, Expr>, origin: Origin) -> Self {
        Self {
            name: b.name.clone(),
            value: subst_expr(&b.expr, subst),
            origin,
        }
    }
}

pub(super) fn root_providers(ctx: &mut Ctx<'_>, subst: &mut Subst<'_, Expr>, app_root: bool) {
    for b in &ctx.file.components[0].provides {
        let origin = if app_root && ctx.file.is_preview_fallback(b) {
            Origin::Fallback
        } else {
            Origin::View
        };
        ctx.provides.push(Provided::new(b, subst, origin));
    }
}

/// Inline uses substitute these values. Shared uses pass them as arguments.
pub(super) fn bind_injects<'a>(
    c: &'a Component,
    span: crate::Span,
    ctx: &mut Ctx<'a>,
    typed: bool,
    mut bind: impl FnMut(String, Expr),
) {
    let mut missing = Vec::new();
    for (index, p) in c.injects.iter().enumerate() {
        let action = p.ty.as_ref().is_some_and(is_action);
        let provided = ctx
            .provides
            .iter()
            .rev()
            .find(|b| b.name == p.name && (action || b.origin != Origin::Fallback));
        let supplied = provided.map(|b| b.value.clone());
        let value = input_value(ctx, c, p, supplied, typed).unwrap_or_else(|| {
            missing.push(index);
            absent(span)
        });
        bind(p.name.clone(), value);
    }
    if !missing.is_empty() {
        refuse_missing_injects(c, span, ctx, missing);
    }
}

/// A default and its override both stand for a read of the declared input.
/// Resolve a default in file scope and a supplied value in the caller's scope.
fn input_value<'a>(
    ctx: &mut Ctx<'a>,
    c: &'a Component,
    p: &'a Param,
    supplied: Option<Expr>,
    typed: bool,
) -> Option<Expr> {
    let file = ctx.file;
    let defaulted = supplied.is_none() || file.prop_default(&c.name, &p.name).is_some();
    let value = supplied.or_else(|| file.filled_default(&c.name, &p.name))?;
    let Some(ty) = &p.ty else {
        return Some(value);
    };
    if !(typed || defaulted) || is_action(ty) {
        return Some(value);
    }
    let value = ascribe_input(value, ty, defaulted);
    // Keep each literal's source. A forwarded value needs an annotation
    // only when the input changes its type, as from an enum to a string.
    if defaulted
        && !value.all_results(&mut |e| {
            let Expr::Str(_, span) = e else {
                return true;
            };
            let original = *ctx.string_inputs.entry(*span).or_insert(ty);
            match (original, ty) {
                (TypeExpr::Named(a, _), TypeExpr::Named(b, _)) => a == b,
                (TypeExpr::Enum(a, _), TypeExpr::Enum(b, _)) => a == b,
                _ => false,
            }
        })
    {
        return Some(ascribe_input(value, ty, false));
    }
    Some(value)
}

/// The component's names that a read takes as a value: its states, derives,
/// resources, mutations, and props and injects that are not actions.
fn value_names(c: &Component) -> BTreeSet<String> {
    c.states
        .iter()
        .chain(&c.derives)
        .map(|b| b.name.clone())
        .chain(c.resources.iter().map(|r| r.name.clone()))
        .chain(c.mutations.iter().map(|m| m.name.clone()))
        .chain(
            c.props
                .iter()
                .chain(&c.injects)
                .filter(|p| !p.ty.as_ref().is_some_and(is_action))
                .map(|p| p.name.clone()),
        )
        .collect()
}

/// `expr`, which the root evaluates, inside the view `let`s that it reads.
pub(super) fn with_lets(mut expr: Expr, lets: &[(String, Expr)]) -> Expr {
    // The type of a state is read from the outermost expression.
    if let Expr::Typed(value, ty, span) = expr {
        return Expr::Typed(Box::new(with_lets(*value, lets)), ty, span);
    }
    for (name, value) in lets.iter().rev() {
        if expr_mentions_free(&expr, &BTreeSet::from([name.as_str()])) {
            expr = Expr::Let {
                name: name.clone(),
                value: Box::new(value.clone()),
                span: expr.span(),
                body: Box::new(expr),
            };
        }
    }
    expr
}

/// Protect file data and the page's router only where the destination would capture the name.
fn outer_reads(c: &Component, span: crate::Span, ctx: &Ctx<'_>) -> BTreeMap<String, Expr> {
    let file = ctx.file;
    let hidden = ctx.hidden_data.get_or_init(|| {
        file.data_decls()
            .iter()
            .map(|d| d.name.as_str())
            .filter(|name| file.shadows_data(&file.components[0], name))
            .collect()
    });
    let data = hidden
        .iter()
        .filter(|name| !file.shadows_data(c, name))
        .map(|name| (name, format!("{name}@")));
    let router = ctx.hidden_router.as_ref().filter(|name| !c.declares(name));
    // File data with the router's name keeps that name for its own reads.
    let router = router.map(|name| (name, page_router(name)));
    (router.into_iter().chain(data))
        .map(|(name, outer)| (name.to_string(), Expr::Ident(outer, span)))
        .collect()
}

// Placement precedes substitution. Uses with the same computed props and
// list charges can borrow the last placement unless they rename local binders.
pub(super) struct PlacedView<'a> {
    shared: BTreeSet<String>,
    charged: BTreeSet<String>,
    view: View<'a>,
}

#[derive(Clone)]
enum View<'a> {
    Written(&'a [Node]),
    Rewritten(Rc<Vec<Node>>),
}

/// A component use, ready to inline: what [`prepare_use`] made of it.
struct Prepared<'a> {
    /// The callee's view, renamed apart for this use.
    view: View<'a>,
    /// What the callee's names read at this use.
    subst: BTreeMap<String, Expr>,
    resources: subst::Resources,
    value_only: BTreeSet<String>,
    fill: Option<Rc<Fill>>,
    instance: u32,
    /// The callee's `provide` bindings, in this use's scope.
    provides: Vec<Provided>,
}

/// Inline a component use. The stack holds this frame once for each use
/// being expanded, under every view site below it, so the work done before
/// the callee's view is inlined is in [`prepare_use`], whose frame is gone by
/// then, and the work after it in [`finish_use`].
#[inline(never)]
pub(super) fn inline_use(
    node: &Node,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let (node, group) = match node {
        Node::Use { name, children, .. } if name == routes::ROUTE_GROUP => {
            let mut parent = &children[0];
            let mut conditions = Vec::new();
            while let Node::When { cond, then, .. } = parent {
                conditions.push((ctx.tag(), subst_expr(cond, subst)));
                parent = &then[0];
            }
            (parent, Some((conditions, &children[1..])))
        }
        _ => (node, None),
    };
    let Node::Use { name, .. } = node else {
        unreachable!("inline_use only receives uses")
    };
    // A detached route borrows the provider's bindings. Only the provider's
    // own view mounts its tasks, inside all the guards around that view.
    let task_owner = group
        .as_ref()
        .and_then(|(conditions, _)| conditions.last())
        .map(|&(tag, _)| Owner::Arm { tag, arm: 0 });
    let Some(prepared) = prepare_use(node, subst, task_owner, ctx) else {
        return;
    };
    let outer_fill = std::mem::replace(&mut ctx.fill, prepared.fill);
    let outer_instance = std::mem::replace(&mut ctx.instance, prepared.instance);
    // The child's `provide` section covers its whole view, after
    // the fill took the use site's (LLP 1035.005.000 D9).
    let outer_provides = ctx.provides.len();
    ctx.provides.extend(prepared.provides);
    ctx.depth += 1;
    ctx.path.push(name.clone());
    let records = ctx.records;
    let mut child = Subst::new(&prepared.subst, records)
        .with_value_only(&prepared.value_only)
        .with_resources(&prepared.resources);
    let in_element = std::mem::replace(&mut ctx.in_element, false);
    let view = match &prepared.view {
        View::Written(nodes) => *nodes,
        View::Rewritten(nodes) => nodes.as_slice(),
    };
    let body = inline_nodes(view, &mut child, ctx);
    ctx.in_element = in_element;
    ctx.path.pop();
    ctx.depth -= 1;
    ctx.fill = outer_fill;
    ctx.instance = outer_instance;
    let mut body = finish_use(name, node.span(), &prepared.resources, body, ctx);
    // A detached child owns fresh bindings in this arm. Only an actual
    // parent visit draws the provider's view and starts its visit requests.
    if let Some((conditions, destinations)) = group {
        for (tag, cond) in conditions.into_iter().rev() {
            body = vec![Node::When {
                tag,
                cond,
                then: body.into(),
                otherwise: Nodes::new(),
                span: node.span(),
            }];
        }
        body.extend(inline_nodes(destinations, subst, ctx));
    }
    ctx.provides.truncate(outer_provides);
    out.append(&mut body);
}

#[inline(never)]
fn finish_use(
    name: &str,
    span: crate::Span,
    resources: &subst::Resources,
    mut body: Vec<Node>,
    ctx: &mut Ctx<'_>,
) -> Vec<Node> {
    if let Some(resource) = resources.row_operation.as_ref().and_then(|op| op.get()) {
        ctx.refuse(
            "syntax-child-request-place",
            format!("Status and refresh for `{resource}` would cover every row. Read its value in `{name}`, or declare a list resource in the root for shared status and refresh."),
            span,
        );
    }
    if let Some(visit) = ctx
        .route_entry
        .as_ref()
        .filter(|visit| visit.parent_instance == ctx.instance && visit.depth == ctx.gates.len())
    {
        let root_has_nav_key = matches!(
            ctx.file.components.first().and_then(|c| c.view.first()),
            Some(Node::Element { attrs, .. }) if attrs.iter().any(|a| a.name == "navigationKey")
        );
        if root_has_nav_key && body.len() == 1 {
            if let Some(Node::Element { attrs, span, .. }) = body.first_mut() {
                if !attrs.iter().any(|a| a.name == "navigationKey") {
                    let sp = *span;
                    attrs.insert(
                        0,
                        Attr {
                            name: "navigationKey".into(),
                            value: Expr::Template(
                                vec![crate::ast::TemplatePart::Expr(Expr::Member(
                                    Box::new(Expr::Ident(visit.entry.clone(), sp)),
                                    "id".into(),
                                    sp,
                                ))],
                                sp,
                            ),
                            span: sp,
                            written: false,
                        },
                    );
                }
            }
        }
        if super::routes::keys_by_visit(ctx.file) {
            super::routes::drop_keys(&mut body);
        }
        // Every visit stays mounted, so a key that names the open one is on all of them at once.
        let open = Node::walk(&body)
            .filter_map(|node| match node {
                Node::Element { attrs, .. } => attrs.iter().find(|a| a.name == "navigationKey"),
                _ => None,
            })
            .filter(|a| (a.value.walk()).any(|e| matches!(e, Expr::Call(f, ..) if f == "top")))
            .map(|a| a.span);
        for span in open.collect::<Vec<_>>() {
            ctx.refuse(
                "syntax-outlet-key",
                "Remove `navigationKey` from this screen. `outlet` gives each screen the ID of its own visit. `top(nav).id` is the ID of the open screen, so every screen would claim to be open, and a tab could show another tab's screen. Write it on the root element alone.",
                span,
            );
        }
    }
    body
}

/// The empty action of a use that omits `p`, whose default is `noop`. The caller declares it, so
/// it is renamed with the caller's other actions.
pub(super) fn omitted_noop(
    c: &Component,
    p: &Param,
    file: &File,
    subst: &mut Subst<'_, Expr>,
) -> Option<Expr> {
    let default = file.prop_default(&c.name, &p.name)?;
    default.is_noop().then(|| subst_expr(default, subst))
}

pub(super) fn fill_prop_defaults(file: &File, c: &Component, args: &mut Vec<Attr>) {
    if file.vnext().is_none_or(|v| v.prop_defaults.is_empty()) {
        return;
    }
    for p in &c.props {
        if args.iter().any(|a| a.name == p.name) {
            continue;
        }
        if let Some(value) = file.filled_default(&c.name, &p.name) {
            args.push(Attr {
                name: p.name.clone(),
                value,
                span: p.span,
                written: false,
            });
        }
    }
}

#[inline(never)]
fn split_slot_children(children: &[Node]) -> (Vec<Node>, BTreeMap<String, Vec<Node>>) {
    let mut default_nodes = Vec::new();
    let mut named: BTreeMap<String, Vec<Node>> = BTreeMap::new();
    for ch in children {
        if let Node::Section {
            name,
            when,
            body,
            span,
            ..
        } = ch
        {
            let fill = named.entry(name.clone()).or_default();
            match when {
                Some(cond) => fill.push(Node::When {
                    tag: 0,
                    cond: cond.clone(),
                    then: body.clone(),
                    otherwise: Nodes::new(),
                    span: *span,
                }),
                None => fill.extend_from_slice(body),
            }
        } else {
            default_nodes.push(ch.clone());
        }
    }
    (default_nodes, named)
}

/// Check a use, lift the callee's declarations into the root, and rename
/// its view apart: `None` when the use is refused.
#[inline(never)]
fn prepare_use<'a>(
    node: &Node,
    subst: &mut Subst<'_, Expr>,
    task_owner: Option<Owner>,
    ctx: &mut Ctx<'a>,
) -> Option<Prepared<'a>> {
    let Node::Use {
        name,
        args,
        children,
        span,
    } = node
    else {
        unreachable!("prepare_use only receives uses")
    };
    let unknown = std::mem::take(&mut ctx.copied);
    if ctx.depth > 32 {
        ctx.refuse(
            "syntax-inline-depth",
            format!("component `{name}` nests too deeply (a cycle?)"),
            *span,
        );
        return None;
    }
    let Some(&index) = ctx.component_index.get(name.as_str()) else {
        let message = ctx.file.unknown_component_message(name);
        ctx.refuse("syntax-unknown-component", message, *span);
        return None;
    };
    let c = &ctx.file.components[index];
    owned::check_reports(c, ctx);
    if !c.exposes.is_empty() {
        let taken: Vec<_> = c
            .exposes
            .iter()
            .filter(|b| {
                ctx.provides
                    .iter()
                    .rev()
                    .find(|p| p.name == b.name)
                    .is_some_and(|p| {
                        p.origin != Origin::Slot(index) && p.origin != Origin::Fallback
                    })
            })
            .map(|b| format!("`{}`", b.name))
            .collect();
        if !taken.is_empty() {
            ctx.refuse(
                "syntax-slot-name-taken",
                format!("`{}` exposes {} already supplied here. Rename the slot bindings and their matching injects.", c.declared_name(), taken.join(", ")),
                *span,
            );
        }
    }
    // A use of a component already being inlined above it never ends; with
    // two such uses, expansion doubled for 32 levels before the depth bound.
    if let Some(at) = ctx.path.iter().position(|c| c == name) {
        refuse_recursion(ctx, name, at, *span);
        return None;
    }
    // Renaming walks the child's authored tree while the caller's inline
    // frames remain live. Refuse an over-deep expansion before that walk.
    let Some(rename) = needs_rename(
        &c.view,
        ctx.file,
        &ctx.component_index,
        ctx.discarded_slots,
        ctx.site_depth,
    ) else {
        ctx.refuse(
            "syntax-inline-depth",
            "inlined views nest more than 256 sites deep",
            *span,
        );
        return None;
    };
    let mut child_subst = outer_reads(c, *span, ctx);
    let mut value_names = value_names(c);
    value_names.extend(child_subst.keys().cloned());
    let action_data = (!c.actions.is_empty()).then(|| child_subst.clone());
    if c.props.iter().any(|p| {
        !args.iter().any(|a| a.name == p.name) && ctx.file.prop_default(&c.name, &p.name).is_none()
    }) {
        refuse_missing_props(c, args, *span, ctx);
    }
    let typed_props = matches!(ctx.mode, Expansion::Typed);
    for p in &c.props {
        let supplied = args
            .iter()
            .find(|a| a.name == p.name)
            .map(|a| subst_expr(&a.value, subst))
            .or_else(|| omitted_noop(c, p, ctx.file, subst));
        let typed = typed_props
            || supplied.as_ref().is_some_and(untyped_leaf)
            || p.ty.as_ref().is_some_and(TypeExpr::contains_enum);
        let value = input_value(ctx, c, p, supplied, typed).unwrap_or_else(|| absent(*span));
        child_subst.insert(p.name.clone(), value);
    }
    bind_injects(c, *span, ctx, typed_props, |name, value| {
        child_subst.insert(name, value);
    });
    // The child's own `state`, `derive`, and `action` (LLP 1017 P4c):
    // renamed apart with this use's number and lifted into the
    // root — a derive as an expression substituted at each read.
    *ctx.counter += 1;
    let n = *ctx.counter;
    let owner = ctx.arms.last().copied().unwrap_or(Owner::Instance);
    let instance = ctx.instances.len() as u32;
    if unknown {
        ctx.bodies.insert(instance);
    }
    ctx.instances.push(Instance {
        component: name.clone(),
        parent: Some(ctx.instance),
        call: *span,
        span: ctx.capture_callers.then_some(*span),
    });
    for prop in c
        .props
        .iter()
        .chain(&c.injects)
        .filter(|p| !p.ty.as_ref().is_some_and(is_action))
    {
        let expr = &child_subst[&prop.name];
        // An annotated name or `none` still needs no shared computation.
        let share = match expr {
            Expr::Typed(..) if ctx.file.prop_default(&c.name, &prop.name).is_none() => true,
            _ => computed(expr),
        };
        if share && ctx.records_thunks() {
            ctx.thunks.push(Thunk {
                name: format!("@argument:{}#{n}", prop.name),
                expr: expr.clone(),
                owner,
                instance,
                span: prop.span,
            });
        }
    }
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for st in &c.states {
        names.insert(st.name.clone(), lifted(&st.name, n));
    }
    for a in &c.actions {
        names.insert(a.name.clone(), lifted(&a.name, n));
    }
    for st in &c.states {
        child_subst.insert(st.name.clone(), Expr::Ident(names[&st.name].clone(), *span));
    }
    // Its device facts read the root's one resource for them.
    for r in c.resources.iter().filter(|r| super::reads_device(r)) {
        child_subst.insert(
            r.name.clone(),
            Expr::Ident(super::hoisted(&c.name, &r.name), *span),
        );
    }
    // Closure-convert child props/injects into hidden action
    // parameters. A handler evaluates these curried arguments
    // at its exact node site, so intervening `if`/`match`
    // frames and arbitrarily nested rows cannot change what the
    // lifted action reads.
    let action_inputs = action_data
        .iter()
        .flat_map(|_| c.props.iter().chain(&c.injects));
    let mut captures: Vec<_> = action_inputs
        .clone()
        .filter(|prop| !prop.ty.as_ref().is_some_and(is_action))
        .enumerate()
        .map(|(i, prop)| {
            let hidden = format!("@capture:{n}:{i}");
            (
                Param {
                    name: hidden.clone(),
                    ty: prop.ty.clone(),
                    span: prop.span,
                },
                child_subst[&prop.name].clone(),
                prop.name.clone(),
            )
        })
        .collect();
    // An action prop or injected action an action calls (LLP
    // 1089 D7): the action it names and the arguments it was
    // curried with, captured as the props above are (they are
    // the parent's), and where it was bound.
    let mut called: BTreeMap<String, (String, Vec<Expr>, crate::Span)> = BTreeMap::new();
    for (pi, prop) in action_inputs.enumerate() {
        let is_action = prop
            .ty
            .as_ref()
            .is_some_and(|ty| super::is_callback(ty, &ctx.file.shapes));
        let used = is_action
            && !crate::HOST_COMMANDS.contains(&prop.name.as_str())
            && c.actions
                .iter()
                .any(|a| super::names_action(&a.body, &prop.name));
        let Some(value) = child_subst.get(&prop.name).filter(|_| used) else {
            continue;
        };
        let (target, curried) = match value {
            Expr::Ident(target, _) => (target.clone(), Vec::new()),
            Expr::Call(target, curried, _) => (target.clone(), curried.to_vec()),
            other => {
                ctx.refuse(
                                "syntax-call-target",
                                format!("`{}` is called by an action, so it must name an action, as `{}=act` or `{}=act(args)` does", prop.name, prop.name, prop.name),
                                other.span(),
                            );
                // Keep the call marked; an unknown command here would only
                // repeat this binding's refusal in the child's body.
                ("?".into(), Vec::new())
            }
        };
        let binding = args.iter().find(|a| a.name == prop.name);
        let written = match binding.map(|a| &a.value) {
            Some(Expr::Call(_, args, _)) => args.as_slice(),
            _ => &[],
        };
        // Substitution prepends the arguments the action prop's value carries.
        // Record only arguments written at this use whose span survived substitution.
        let inherited = curried.len().saturating_sub(written.len());
        let mut held = Vec::new();
        for (j, arg) in curried.into_iter().enumerate() {
            let hidden = format!("@capture:{n}:a{pi}:{j}");
            let written = j.checked_sub(inherited).and_then(|i| written.get(i));
            if written.is_some_and(|e| e.span() == arg.span()) {
                let typed = with_lets(arg.clone(), &ctx.lets);
                ctx.curried_args.insert(hidden.clone(), (typed, owner));
            }
            held.push(Expr::Ident(hidden.clone(), prop.span));
            captures.push((
                Param {
                    name: hidden,
                    ty: None,
                    span: prop.span,
                },
                arg,
                String::new(),
            ));
        }
        called.insert(
            prop.name.clone(),
            (target, held, binding.map_or(value.span(), |a| a.span)),
        );
    }
    // Resolve derives in the child's own scope before substituting
    // parent expressions for props. That distinction is what
    // keeps a parent `a` passed through a prop from being mistaken
    // for the child's derive `a`.
    // A resolved derive reads no other derive by name, so every
    // one is substituted against the same props, states and actions.
    let records = ctx.records;
    let derives = if let Some(cached) = ctx.resolved_derives_cache.get(c.name.as_str()) {
        Rc::clone(cached)
    } else {
        let resolved = match resolved_derives(c) {
            Ok(list) => {
                let rc = Rc::new(list);
                ctx.resolved_derives_cache
                    .insert(c.name.as_str(), Rc::clone(&rc));
                rc
            }
            Err(e) => {
                ctx.errors.push(e);
                Rc::new(c.derives.iter().map(|d| (d, absent(d.span))).collect())
            }
        };
        resolved
    };
    // Visit-owned resources declared on a declarative route component: lift
    // each non-device resource into a root `each` resource keyed by `@rv.id`
    // over the route's active visits, so concurrent visits own independent
    // request lifecycles and cross-entity `replace`/Back retire them cleanly.
    let mut lifted_resources = subst::Resources::default();
    let mut action_bindings: Vec<(String, Expr)> = Vec::new();
    let mut action_visits = BTreeMap::new();
    let data_resources: Vec<&ResourceDecl> = c
        .resources
        .iter()
        .filter(|r| !super::reads_device(r))
        .collect();
    let route = ctx
        .route_entry
        .as_ref()
        .filter(|visit| visit.depth == ctx.gates.len())
        .and_then(|visit| {
            let routes = ctx.file.routes.as_ref()?;
            routes
                .rows
                .iter()
                .position(|r| r.name == visit.routes[0])
                .map(|index| (routes, visit, index))
        });
    let read = if data_resources.is_empty() {
        None
    } else if let Some((routes, visit, _)) = route {
        Some((
            routes::route_visits_expr(ctx.file, routes, &visit.routes, *span),
            visit.entry.clone(),
        ))
    } else {
        ctx.stack_read(*span)
    };
    let routed = route.is_some() || read.is_some();
    let screen = (route.as_ref()).is_some_and(|(_, v, _)| v.parent_instance == ctx.instance);
    if let Some((routes, visit, index)) =
        route.filter(|(_, v, _)| v.parent_instance == ctx.instance)
    {
        if !ctx.file.fns.iter().any(|f| f.name == "path") {
            super::routes::bind_child_paths(
                routes,
                index,
                &visit.entry,
                n,
                &mut child_subst,
                &mut action_bindings,
                &mut captures,
            );
        }
    }
    // Every other request the child declares is its instance's own
    // (`owned`): read by its root name at this use.
    let mut owned = super::owned::names(c, n);
    if routed {
        owned.retain(|name, _| c.mutations.iter().any(|m| &m.name == name));
    }
    // A mutation's name is a send's target; a resource's is a `refresh`'s,
    // which an action parameter of the same name does not shadow.
    for (child, root) in &owned {
        child_subst.insert(child.clone(), Expr::Ident(root.clone(), *span));
        if c.mutations.iter().any(|m| &m.name == child) {
            names.insert(child.clone(), root.clone());
        } else {
            lifted_resources.names.insert(child.clone(), root.clone());
        }
    }
    let file = ctx.file;
    if let Some((visits_expr, entry_var)) = read {
        // Actual arguments have already passed through every enclosing
        // component. Evaluate them with the resource family's visit as the binder.
        let visit_row = BTreeMap::from([(entry_var.clone(), "@rv".to_owned())]);
        let mut rename = Subst::values(&visit_row, records);
        let mut visit_subst: BTreeMap<_, _> = child_subst
            .iter()
            .filter(|(name, _)| value_names.contains(*name) || name.starts_with("./"))
            .map(|(name, value)| {
                let value = with_lets(value.clone(), &ctx.lets);
                (name.clone(), subst_expr(&value, &mut rename))
            })
            .collect();
        let restore = route
            .filter(|(_, v, _)| v.parent_instance == ctx.instance)
            .and_then(|(routes, _, i)| routes.rows[i].fields.iter().find(|f| f.name == "restore"));
        let visit_name = |name: &str| {
            let mut id = lifted(name, n);
            if matches!(restore.map(|f| &f.value), Some(Expr::Ident(selected, _)) if selected == name)
            {
                id.push_str("#restore");
            }
            id
        };
        // A request reads the status of another one as the view does, for the visit that asks.
        let mut asked = subst::Resources::default();
        for r in &data_resources {
            let asking = Expr::Member(
                Box::new(Expr::Ident("@rv".into(), r.span)),
                "id".into(),
                r.span,
            );
            let answer = super::routes::route_resource_lookup_expr(
                &visits_expr,
                &visit_name(&r.name),
                asking.clone(),
                &r.shape,
                super::routes::zero_expr_for_type(&r.shape, r.placeholder.as_ref(), file, r.span),
                r.span,
            );
            visit_subst.insert(r.name.clone(), answer);
            asked.names.insert(r.name.clone(), visit_name(&r.name));
            asked.visits.insert(r.name.clone(), asking);
        }
        for (d, dexpr) in derives.iter() {
            let mut vs = Subst::new(&visit_subst, records)
                .with_value_only(&value_names)
                .with_resources(&asked);
            let resolved = subst_expr(dexpr, &mut vs);
            visit_subst.insert(d.name.clone(), resolved);
        }
        let visit_capture = format!("@capture:{n}:visit");
        captures.push((
            Param {
                name: visit_capture.clone(),
                ty: Some(TypeExpr::Named("number".into(), *span)),
                span: *span,
            },
            Expr::Member(
                Box::new(Expr::Ident(entry_var.clone(), *span)),
                "id".into(),
                *span,
            ),
            String::new(),
        ));
        for r in &data_resources {
            if r.pages.is_some() {
                ctx.refuse(
                    "syntax-resource-pages-for",
                    "route screens and their subsections own one request per visit. Declare the paginated resource in the root and pass its pages and actions as props",
                    r.span,
                );
                continue;
            }
            let lifted_name = visit_name(&r.name);
            let mut vs = Subst::new(&visit_subst, records)
                .with_value_only(&value_names)
                .with_resources(&asked);
            let r_args: Vec<_> = r.args.iter().map(|a| subst_expr(a, &mut vs)).collect();
            let r_gate = r.gate.as_ref().map(|g| subst_expr(g, &mut vs));
            if r.keep || r.each.is_some() {
                ctx.refuse("syntax-child-request-place", format!(
                    "route resource `{}` owns one request per visit: declare it without `keep` or a second `for`", r.name
                ), r.span);
                continue;
            }
            let second = r.placeholder.as_ref().filter(|p| p.source != "empty");
            if let Some(p) = second.filter(|_| !fallback::left_whole(r, file)) {
                ctx.refuse("syntax-child-request-place", format!(
                    "`{}` on a route screen can show the answer of `{}` first only if `{}` is a declared `source` with one plain reply. Declare it, or write `else empty()`.", r.name, p.source, r.source
                ), p.span);
                continue;
            }
            ctx.visits
                .insert(lifted_name.clone(), (owner, entry_var.clone()));
            ctx.extra_resources.push(ResourceDecl {
                name: lifted_name.clone(),
                source: r.source.clone(),
                args: r_args,
                identity: r.identity,
                pages: None,
                each: Some(crate::ast::ResourceEach {
                    item: "@rv".into(),
                    list: visits_expr.clone(),
                    key: Some(Expr::Member(
                        Box::new(Expr::Ident("@rv".into(), r.span)),
                        "id".into(),
                        r.span,
                    )),
                    span: r.span,
                }),
                gate: r_gate,
                tests_idle: r.tests_idle,
                shape: r.shape.clone(),
                placeholder: r
                    .placeholder
                    .as_ref()
                    .filter(|p| p.source == "empty" && !p.args.is_empty())
                    .cloned(),
                transient: r.transient,
                keep: false,
                span: r.span,
            });
            let fallback = super::routes::zero_expr_for_type(
                &r.shape,
                r.placeholder.as_ref(),
                ctx.file,
                r.span,
            );
            let entry_id = Expr::Member(
                Box::new(Expr::Ident(entry_var.clone(), r.span)),
                "id".into(),
                r.span,
            );
            let view_lookup = super::routes::route_resource_lookup_expr(
                &visits_expr,
                &lifted_name,
                entry_id.clone(),
                &r.shape,
                fallback.clone(),
                r.span,
            );
            let captured_id = Expr::Ident(visit_capture.clone(), r.span);
            let action_lookup = super::routes::route_resource_lookup_expr(
                &visits_expr,
                &lifted_name,
                captured_id.clone(),
                &r.shape,
                fallback,
                r.span,
            );
            if ctx.records_thunks() {
                ctx.thunks.push(Thunk {
                    name: format!("@route_res:{}#{n}", r.name),
                    expr: view_lookup.clone(),
                    owner,
                    instance,
                    span: r.span,
                });
            }
            lifted_resources.names.insert(r.name.clone(), lifted_name);
            lifted_resources.visits.insert(r.name.clone(), entry_id);
            action_visits.insert(r.name.clone(), captured_id);
            child_subst.insert(r.name.clone(), view_lookup);
            action_bindings.push((r.name.clone(), action_lookup));
        }
    } else if let Some(row) = ctx.request_row(c).filter(|_| !data_resources.is_empty()) {
        lifted_resources.row_operation = Some(Default::default());
        for r in &data_resources {
            let fallback = super::routes::zero_expr_for_type(&r.shape, None, file, r.span);
            let answer = row.answer(&owned[&r.name], &r.shape, fallback, r.span);
            child_subst.insert(r.name.clone(), answer.clone());
            captures.push((
                Param {
                    name: format!("@answer:{n}:{}", r.name),
                    ty: Some(r.shape.clone()),
                    span: r.span,
                },
                answer,
                r.name.clone(),
            ));
        }
    }
    let shared = shared_props(c, &child_subst, ctx);
    let shared_refs = shared.iter().map(String::as_str).collect();
    let mut charged: BTreeSet<_> = shared
        .iter()
        .filter(|name| derives::may_spend_list_steps(&child_subst[*name]))
        .map(String::as_str)
        .collect();
    let mut placed = true;
    // An action runs outside the view and takes the visit as an argument.
    let action_resources = subst::Resources {
        visits: action_visits,
        ..lifted_resources.clone()
    };
    let mut resolve = |map: &BTreeMap<String, Expr>, view: bool| {
        let resources = if view {
            &lifted_resources
        } else {
            &action_resources
        };
        let mut base = Subst::new(map, records)
            .with_value_only(&value_names)
            .with_resources(resources);
        derives
            .iter()
            .map(|(d, expr)| {
                // Place repeated props inside the derive so its readers match the same
                // body. The view checks placement limits on the full binding below.
                // An action can still use a derive the view never reads.
                let bound = if view && expr_mentions_free(expr, &shared_refs) {
                    let result = derives::share_props(expr, &shared, &c.name);
                    placed &= result.is_ok();
                    result.ok()
                } else {
                    None
                };
                if let Some(body) = bound
                    .as_ref()
                    .filter(|e| e.walk().any(|node| matches!(node, Expr::Arrow { .. })))
                {
                    charged.extend(
                        shared_refs
                            .iter()
                            .copied()
                            .filter(|n| derives::callback_loads(body, n)),
                    );
                }
                (*d, subst_expr(bound.as_ref().unwrap_or(expr), &mut base))
            })
            .collect::<Vec<_>>()
    };
    let mut actions = Vec::with_capacity(c.actions.len());
    if let Some(mut scope) = action_data {
        for (p, _, source) in &captures {
            if !source.is_empty() {
                scope.insert(source.clone(), Expr::Ident(p.name.clone(), p.span));
            }
        }
        for st in &c.states {
            scope.insert(
                st.name.clone(),
                Expr::Ident(names[&st.name].clone(), st.span),
            );
        }
        for r in c.resources.iter().filter(|r| super::reads_device(r)) {
            scope.insert(
                r.name.clone(),
                Expr::Ident(super::hoisted(&c.name, &r.name), r.span),
            );
        }
        scope.extend(action_bindings);
        for (name, root) in &owned {
            scope
                .entry(name.clone())
                .or_insert_with(|| Expr::Ident(root.clone(), *span));
        }
        for (d, expr) in resolve(&scope, false) {
            scope.insert(d.name.clone(), expr);
        }
        let mut shared = Subst::new(&scope, records)
            .with_value_only(&value_names)
            .with_resources(&action_resources)
            .into_calls(&scope);
        let mut held = BTreeMap::new();
        // An action that names a sibling for later supplies its captures too.
        let continues = c.actions.iter().any(|a| super::continues(&a.body));
        for a in &c.actions {
            // A parameter hides a component name only in the caller.
            let body = if a.params.iter().any(|p| scope.contains_key(&p.name)) {
                let mut local = scope.clone();
                for p in &a.params {
                    local.remove(&p.name);
                }
                let mut caller = Subst::new(&local, records)
                    .with_value_only(&value_names)
                    .with_resources(&action_resources)
                    .into_calls(&scope);
                subst_stmts(&a.body, &mut caller, &names)
            } else {
                subst_stmts(&a.body, &mut shared, &names)
            };
            // Derives and sibling calls are expanded. Marking prop calls
            // exposes their curried arguments to the same scan.
            let body = call_marked(body, &called);
            let mut reads = BTreeSet::new();
            if !captures.is_empty() {
                derives::stmt_reads(&body, &mut reads);
                if continues {
                    reads.extend(captures.iter().map(|(p, ..)| p.name.as_str()));
                }
            }
            let mut params = Vec::new();
            let mut args = Vec::new();
            let mut bindings = Vec::new();
            for (p, value, _) in &captures {
                if reads.contains(p.name.as_str()) {
                    params.push(p.clone());
                    args.push(value.clone());
                    bindings.push(p);
                } else if p.ty.is_none() {
                    // A handler can still type a sibling's curried argument
                    // in its scope without passing it at dispatch.
                    ctx.sibling_captures
                        .entry(p.name.clone())
                        .or_insert_with(|| value.clone());
                }
            }
            let name = &names[&a.name];
            let mut body = body;
            if a.name.starts_with("@read:") {
                // A report has no event site to supply captured props.
                let inputs = params
                    .drain(..)
                    .zip(args.drain(..))
                    .map(|(p, e)| (p.name, with_lets(e, &ctx.lets)))
                    .collect();
                body = subst_stmts(&body, &mut Subst::new(&inputs, records), &BTreeMap::new());
                bindings.clear();
            }
            if !bindings.is_empty() {
                held.insert(name.as_str(), bindings);
            }
            child_subst.insert(a.name.clone(), Expr::Call(name.clone(), args.into(), *span));
            params.extend(a.params.iter().cloned());
            actions.push(Action {
                name: name.clone(),
                params,
                requires: Vec::new(),
                body,
                span: a.span,
            });
        }
        if !held.is_empty() {
            for action in &mut actions {
                bind_captures(&mut action.body, &held);
            }
        }
    }
    for (derive, expr) in resolve(&child_subst, true) {
        if ctx.records_thunks() {
            ctx.thunks.push(Thunk {
                name: lifted(&derive.name, n),
                expr: expr.clone(),
                owner,
                instance,
                span: derive.span,
            });
        }
        child_subst.insert(derive.name.clone(), expr);
    }
    // A keyed mount runs its tasks in the frame that owns this state.
    let row_task =
        !c.tasks.is_empty() && !screen && owned::framed_row(ctx) && c.supports_frame_tasks(true);
    let visit_task = screen && !c.tasks.is_empty() && c.supports_frame_tasks(true);
    if (visit_task || row_task) && ctx.route_entry.is_some() {
        ctx.page_task.get_or_insert(*span);
    }
    if row_task || (!c.tasks.is_empty() && !c.mutations.is_empty() && owned::keyed_mount(ctx)) {
        ctx.task_frames.entry(c.name.clone()).or_insert(*span);
    }
    let lift_tasks = !c.tasks.is_empty() && !visit_task && !row_task && !owned::keyed_mount(ctx);
    let panel_work = ctx.fixed_panel() && (lift_tasks || !data_resources.is_empty());
    let state_owner = if lift_tasks || panel_work {
        Owner::Instance
    } else {
        owner
    };
    let mutations = ctx.extra_mutations.len();
    let mut callbacks = Vec::new();
    if !owned.is_empty() {
        let request_owner = if panel_work { Owner::Instance } else { owner };
        callbacks = super::owned::lift(
            c,
            n,
            &owned,
            &child_subst,
            &value_names,
            *span,
            routed,
            (state_owner, request_owner),
            ctx,
        )?;
        ctx.requests.extend(
            owned
                .values()
                .map(|r| (r.clone(), (request_owner, instance))),
        );
    }
    let mut child = Subst::new(&child_subst, records)
        .with_value_only(&value_names)
        .with_resources(&lifted_resources);
    if lift_tasks {
        let Some(wrappers) = super::owned::lift_tasks(c, n, &mut child, *span, routed, screen, ctx)
        else {
            // The actions that these mutations call are not lifted either.
            ctx.extra_mutations.truncate(mutations);
            return None;
        };
        callbacks.extend(wrappers);
    } else {
        let start = ctx.framed_tasks.len();
        for t in &c.tasks {
            let mut task = t.clone();
            (task.gate, task.key, task.timer.0) = owned::task_inputs(t, &mut child, &ctx.lets);
            if visit_task {
                task.timer.1 = owned::callback(
                    &t.timer.1,
                    t.timer.2,
                    child.map(),
                    &ctx.lets,
                    || lifted(&format!("@task:{}", t.name), n),
                    &[],
                    &mut callbacks,
                );
            } else if let Some(Expr::Call(action, held, _)) = child.map().get(&t.timer.1) {
                task.timer.1.clone_from(action);
                ctx.framed_task_calls.push((
                    action.clone(),
                    held.iter()
                        .map(|e| with_lets(e.clone(), &ctx.lets))
                        .collect(),
                    owner,
                ));
            }
            ctx.framed_tasks.push(task);
        }
        if visit_task {
            ctx.visit_tasks.push((
                task_owner.unwrap_or(owner),
                instance,
                start..ctx.framed_tasks.len(),
            ));
        }
    }
    ctx.extra_actions
        .extend(callbacks.into_iter().map(|a| (a, instance)));
    for st in &c.states {
        let expr = with_lets(subst_expr(&st.expr, &mut child), &ctx.lets);
        if state_owner != owner {
            super::owned::refuse_framed_state(c, &expr, st, ctx);
        }
        ctx.extra_states.push((
            Binding {
                name: names[&st.name].clone(),
                expr,
                span: st.span,
            },
            if st.name.starts_with("@report:") {
                owner
            } else {
                state_owner
            },
            instance,
        ));
    }
    ctx.extra_actions
        .extend(actions.into_iter().map(|a| (a, instance)));
    if !children.is_empty() && !c.slot {
        ctx.refuse("syntax-no-slot", c.no_slot_message(), children[0].span());
    }
    // The fill is the use site's: inlined in this scope, at each
    // `children` node (or named `@slot` placeholder) of the child's view.
    let fill = (c.slot && !ctx.discarded_slots.contains(name)).then(|| {
        let (default_nodes, named) = split_slot_children(children);
        let local_ids =
            Node::has_local_id_calls(children) || ctx.fill.as_ref().is_some_and(|f| f.local_ids);
        Rc::new(Fill {
            unknown,
            local_ids,
            draws: (!local_ids && ctx.repeats_fill(name)).then(Default::default),
            nodes: default_nodes,
            named,
            subst: subst.map().clone(),
            // A screen reads a value by visit, but status calls still name the lifted resource.
            resources: subst.resources.cloned().unwrap_or_default(),
            value_only: subst.value_only.clone(),
            provider_depth: ctx.provides.len(),
            exposes: c
                .exposes
                .iter()
                .map(|b| Provided::new(b, &mut child, Origin::Slot(index)))
                .collect(),
            outer: ctx.fill.clone(),
            instance: ctx.instance,
            path: ctx.path.clone(),
        })
    });
    let reusable = !rename && !shared.is_empty();
    let cached = ctx.placed_views.get(&index).filter(|v| {
        reusable
            && v.shared == shared
            && v.charged
                .iter()
                .map(String::as_str)
                .eq(charged.iter().copied())
    });
    let view = if let Some(v) = cached {
        v.view.clone()
    } else {
        // Inlining can read the original view until the instance needs its own
        // binders, a pruned slot fill or a rewritten prop expression.
        let mut view = if rename {
            Cow::Owned(rename_nodes(
                &c.view,
                &BTreeMap::new(),
                n,
                ctx.discarded_slots,
            ))
        } else {
            Cow::Borrowed(c.view.as_slice())
        };
        if let Err(e) = share_instance_props(c, &mut view, &charged, &derives, &shared, placed, ctx)
        {
            ctx.refuse(e.id, e.message, e.span);
            return None;
        }
        let view = match view {
            Cow::Borrowed(nodes) => View::Written(nodes),
            Cow::Owned(nodes) => View::Rewritten(Rc::new(nodes)),
        };
        if reusable {
            let charged = charged.into_iter().map(str::to_owned).collect();
            ctx.placed_views.insert(
                index,
                PlacedView {
                    shared,
                    charged,
                    view: view.clone(),
                },
            );
        }
        view
    };
    let provides = c
        .provides
        .iter()
        .map(|b| Provided::new(b, &mut child, Origin::View))
        .collect();
    Some(Prepared {
        view,
        subst: child_subst,
        resources: lifted_resources,
        value_only: value_names,
        fill,
        instance,
        provides,
    })
}

impl Component {
    /// Whether the component gives `name` a meaning of its own.
    pub fn declares(&self, name: &str) -> bool {
        let inputs = self.props.iter().chain(&self.injects).map(|p| &p.name);
        let bindings = self.states.iter().chain(&self.derives).map(|b| &b.name);
        (inputs.chain(bindings))
            .chain(self.resources.iter().map(|r| &r.name))
            .chain(self.mutations.iter().map(|m| &m.name))
            .chain(self.actions.iter().map(|a| &a.name))
            .any(|declared| declared == name)
    }

    pub(crate) fn binding_pair(
        &self,
        value: &str,
        edit: &str,
        span: crate::Span,
    ) -> Result<crate::BindingPair, SyntaxError> {
        if self.props.iter().any(|p| p.name == "bind") {
            return err(
                "syntax-expected",
                "A prop named `bind` already receives `bind=`. Rename that prop or remove the binding declaration",
                span,
            );
        }
        let index = |name: &str| {
            self.props
                .iter()
                .position(|p| p.name == name)
                .ok_or_else(|| SyntaxError {
                    id: "syntax-expected",
                    message: format!(
                        "`bind {value} = {edit}` needs a prop named `{name}`. Declare it on `{}`",
                        self.name
                    ),
                    span,
                })
        };
        let value = index(value)?;
        let edit = index(edit)?;
        if matches!(self.props[value].ty, None | Some(TypeExpr::Action(..))) {
            return err(
                "syntax-expected",
                "Write `bind value = edit` with a value prop on the left and an action prop on the right",
                span,
            );
        }
        Ok(crate::BindingPair { value, edit, span })
    }

    /// Shared by expansion and the checks on uses that expansion skips.
    pub fn no_slot_message(&self) -> String {
        format!(
            "`{}` declares no `slot`, so nothing can be indented under it",
            self.declared_name()
        )
    }
}

pub(super) fn discarded_slots(file: &File) -> BTreeSet<String> {
    let rendered = renderers(file, false);
    file.components
        .iter()
        .filter(|component| !rendered.contains(component.name.as_str()))
        .map(|component| component.name.clone())
        .collect()
}

impl File {
    /// Components that draw their unnamed children, including through other uses.
    pub fn child_renderers(&self) -> BTreeSet<&str> {
        renderers(self, true)
    }
}

fn renderers(file: &File, children_only: bool) -> BTreeSet<&str> {
    slot_components(file, |view, rendered| {
        renders_fill(view, rendered, children_only)
    })
}

/// The slot components whose views pass `includes`, which reads the set found so far.
///
/// A cycle of components passing children to each other passes only if another path does.
/// Start from the components that pass directly, then follow forwarding through uses.
pub(super) fn slot_components(
    file: &File,
    includes: impl Fn(&[Node], &BTreeSet<&str>) -> bool,
) -> BTreeSet<&str> {
    let mut found = BTreeSet::new();
    loop {
        let before = found.len();
        for c in file.components.iter().filter(|c| c.slot) {
            if !found.contains(c.name.as_str()) && includes(&c.view, &found) {
                found.insert(c.name.as_str());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

fn renders_fill(nodes: &[Node], rendered: &BTreeSet<&str>, children_only: bool) -> bool {
    let mut pending: Vec<_> = nodes.iter().collect();
    while let Some(node) = pending.pop() {
        match node {
            Node::Children { .. } => return true,
            Node::Slot { .. } if !children_only => return true,
            Node::Use { name, children, .. } if !rendered.contains(name.as_str()) => {
                // A named fill can draw the caller's `children` even when the
                // callee has no unnamed slot. Its own placeholder is checked separately.
                if children_only {
                    pending.extend(
                        children
                            .iter()
                            .filter(|n| matches!(n, Node::Section { .. })),
                    );
                }
            }
            _ => pending.extend(node.child_lists().flatten()),
        }
    }
    false
}

/// Return None if the view exceeds the remaining depth budget.
fn needs_rename(
    nodes: &[Node],
    file: &crate::File,
    component_index: &std::collections::HashMap<&str, usize>,
    discarded_slots: &BTreeSet<String>,
    parent_depth: usize,
) -> Option<bool> {
    let mut rename = false;
    let mut pending: Vec<_> = nodes.iter().map(|node| (node, parent_depth)).collect();
    while let Some((node, parent_depth)) = pending.pop() {
        let depth = parent_depth
            + usize::from(!matches!(
                node,
                Node::Use { .. } | Node::Children { .. } | Node::Slot { .. } | Node::Empty(_)
            ));
        if depth > 256 {
            return None;
        }
        match node {
            Node::Element { children, .. }
            | Node::Let { body: children, .. }
            | Node::WithStyle { body: children, .. }
            | Node::Section { body: children, .. } => {
                rename |= !matches!(node, Node::Element { .. });
                pending.extend(children.iter().map(|child| (child, depth)));
            }
            Node::When {
                then, otherwise, ..
            } => {
                pending.extend(then.iter().chain(otherwise).map(|child| (child, depth)));
            }
            Node::Each { body, .. } => {
                rename = true;
                pending.extend(body.iter().map(|child| (child, depth)));
            }
            Node::Match { some, none, .. } => {
                rename = true;
                pending.extend(some.1.iter().chain(none).map(|child| (child, depth)));
            }
            Node::MatchArms { arms, .. } => {
                rename = true;
                pending.extend(
                    arms.iter()
                        .flat_map(|arm| arm.body.iter())
                        .map(|child| (child, depth)),
                );
            }
            // A discarded slot fill is neither renamed nor emitted. Count a
            // fill only when the callee renders it, including forwarded slots.
            Node::Use { name, children, .. } => {
                rename |= !children.is_empty() && discarded_slots.contains(name);
                if let Some(component) = component_index
                    .get(name.as_str())
                    .map(|&idx| &file.components[idx])
                {
                    if component.slot && !discarded_slots.contains(name) {
                        pending.extend(children.iter().map(|child| (child, depth)));
                    }
                }
            }
            Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {}
        }
    }
    Some(rename)
}
