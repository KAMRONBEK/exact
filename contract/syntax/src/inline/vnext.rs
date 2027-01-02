//! Out-of-line helpers for vNext node inlining and binder alpha-renaming.
//! Kept `#[inline(never)]` so recursive `inline_nodes` and `rename_nodes` stay
//! within small debug-thread stack budgets (`stack_depth`).

use super::{
    inline_children, inline_nodes, map_attr_value, map_positional, rename_nodes, renamed_locals,
    subst_expr, Ctx, Instance, Subst,
};
use crate::ast::vnext::{EnumMatchArm, MatchPattern, OutcomeSubject, ViewMatchArm};
use crate::normalize_vnext::sizing;
use crate::scope::local_ids;
use crate::Nodes;
use crate::{Attr, Expr, File, Node, Span, SyntaxError};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// An app root has no call site. A shared body temporarily expanded as a
/// root still receives its inputs from its callers.
pub(super) fn root_defaults(
    app_root: bool,
    root: &mut crate::Component,
    ctx: &mut Ctx<'_>,
) -> BTreeMap<String, Expr> {
    let mut defaults = BTreeMap::new();
    let source = &ctx.file.components[0];
    // A store of which the root reads no member has no inject, and is missing all the same.
    if !app_root || (root.injects.is_empty() && source.stores.injected.is_empty()) {
        return defaults;
    }
    let typed = matches!(ctx.mode, super::Expansion::Typed);
    super::use_node::bind_injects(source, root.span, ctx, typed, None, |name, value| {
        defaults.insert(name, value);
    });
    let replace = |e: &mut Expr| *e = super::subst_values(e, &defaults);
    for b in root.states.iter_mut().chain(&mut root.derives) {
        replace(&mut b.expr);
    }
    for owner in root
        .mutations
        .iter_mut()
        .filter_map(|m| m.keep.as_mut()?.owner.as_mut())
    {
        replace(owner);
    }
    for action in &mut root.actions {
        let mut subst = Subst::values(&defaults, ctx.records).into_calls(&defaults);
        for p in &action.params {
            subst.shadow(&p.name);
        }
        action.body = super::subst_stmts(&action.body, &mut subst, &BTreeMap::new());
    }
    for r in &mut root.resources {
        r.gate.iter_mut().for_each(replace);
        let mut subst = Subst::values(&defaults, ctx.records);
        if let Some(each) = &mut r.each {
            replace(&mut each.list);
            subst.shadow(&each.item);
            if let Some(key) = &mut each.key {
                *key = subst_expr(key, &mut subst);
            }
        }
        (r.args, r.pages) = super::subst::subst_request(r, &mut subst);
    }
    for t in &mut root.tasks {
        // Its options are literals: an inject named `idle` cannot bind `wait=idle`.
        t.gate.iter_mut().chain(&mut t.key).for_each(replace);
        replace(&mut t.timer.0);
    }
    for s in &mut root.sequences {
        s.gate.iter_mut().chain(&mut s.key).for_each(replace);
        replace(&mut s.tracks);
        for (_, value, _) in &mut s.options {
            replace(value);
        }
    }
    defaults
}

/// Expand calls excluded by the site filter even if another call shares the target.
/// A body with a slot must keep its yields for the caller.
#[inline(never)]
pub(super) fn inline_non_compiled_body_uses(
    called: &mut File,
    compiled: &BTreeSet<String>,
    sites: Option<&super::KeepSite<'_>>,
    flags: (bool, super::Expansion),
) -> (
    BTreeMap<String, Vec<Instance>>,
    BTreeMap<String, Vec<u32>>,
    bool,
    Vec<SyntaxError>,
) {
    let mut errors = Vec::new();
    let mut instances = BTreeMap::new();
    let mut use_parents = BTreeMap::new();
    let mut repeats = false;
    // Expand each body as the root without injecting the app's router slot.
    let routes = called.routes.take();
    let folds = !flags.1.owning();
    let needs_expansion = |view: &[Node]| {
        let mut expand = false;
        let mut pending = vec![(view, false)];
        while let Some((nodes, popover)) = pending.pop() {
            for node in nodes {
                let child_popover = match node {
                    Node::Children { .. } | Node::Slot { .. } => return false,
                    Node::Element { attrs, .. } => is_popover(attrs),
                    Node::Use { name, span, .. } => {
                        expand |= !compiled.contains(name)
                            || sites.is_some_and(|keep| !keep(name, *span, popover, &[], 0));
                        popover
                    }
                    Node::When { cond, .. } => {
                        expand |= folds && super::arms::settled(cond).is_some();
                        popover
                    }
                    _ => popover,
                };
                for list in node.child_lists().filter(|list| !list.is_empty()) {
                    pending.push((list, child_popover));
                }
            }
        }
        expand
    };
    for idx in 1..called.components.len() {
        let c = &called.components[idx];
        if !compiled.contains(&c.name) || !needs_expansion(&c.view) {
            continue;
        }
        let body = c.clone();
        let root = std::mem::replace(&mut called.components[0], body);
        let body = super::Root::Body(routes.as_ref().map(|r| r.slot.as_str()));
        let (mut sub_ex, mut sub_err) =
            super::owned::expand_prepared(called, flags, Some(compiled), sites, body);
        called.components[0] = root;
        if called.excess().is_some() {
            break;
        }
        let c = &mut called.components[idx];
        if sub_err.is_empty()
            && sub_ex.root.states.len() == c.states.len()
            && sub_ex.root.actions.len() == c.actions.len()
            && sub_ex.root.resources.len() == c.resources.len()
            && sub_ex.root.mutations.len() == c.mutations.len()
        {
            sub_ex.own_layouts();
            c.view = sub_ex.root.view;
            repeats |= sub_ex.repeats;
            instances.insert(c.name.clone(), sub_ex.instances);
            use_parents.insert(c.name.clone(), sub_ex.use_parents);
        } else {
            errors.append(&mut sub_err);
        }
    }
    called.routes = routes;
    (instances, use_parents, repeats, errors)
}

/// The nearest element determines whether a retained call needs a popover variant.
pub fn is_popover(attrs: &[Attr]) -> bool {
    attrs.iter().any(|a| a.name == "popover")
}

/// The name that an `if` tests for content: `name != ""`, or a `name` alone.
pub fn guard_name(cond: &Expr) -> Option<&str> {
    match cond {
        Expr::Typed(inner, ..) => guard_name(inner),
        Expr::Ident(name, _) => Some(name),
        Expr::Binary(crate::BinOp::Ne, l, r, _) => match (l.as_ref(), r.as_ref()) {
            (Expr::Ident(name, _), Expr::Str(s, _)) | (Expr::Str(s, _), Expr::Ident(name, _))
                if s.is_empty() =>
            {
                Some(name)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Replace each `if` that [`guard_name`] ties to one of `props` with its `else`.
pub(super) fn prune_empty_guard_arms(nodes: &mut Vec<Node>, props: &BTreeSet<String>) {
    fn go<'a>(nodes: &'a mut Vec<Node>, props: &BTreeSet<String>, bound: &mut Vec<&'a str>) {
        let dead = |n: &Node| {
            matches!(n, Node::When { cond, .. } if guard_name(cond)
                .is_some_and(|name| props.contains(name) && !bound.contains(&name)))
        };
        let mut i = 0;
        while i < nodes.len() {
            if !dead(&nodes[i]) {
                i += 1;
            } else if let Node::When { otherwise, .. } = nodes.remove(i) {
                nodes.splice(i..i, otherwise);
            }
        }
        for n in nodes {
            for (list, binds) in n.scoped_child_lists_mut() {
                let mark = bound.len();
                bound.extend(binds.iter());
                go(list, props, bound);
                bound.truncate(mark);
            }
        }
    }
    go(nodes, props, &mut Vec::new());
}

/// A popover or a grouped list can constrain descendants even through an ordinary box.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum WrapperParent {
    Ordinary,
    Other,
    Restricted,
}

impl WrapperParent {
    fn inside(self, tag: &str, attrs: &ElementAttrs) -> Self {
        if self == Self::Restricted || tag == "dl" || attrs.popover || attrs.grouped {
            return Self::Restricted;
        }
        match tag {
            "view" | "column" | "row" | "main" | "section" | "header" | "footer" | "nav"
            | "article" | "aside" => Self::Ordinary,
            _ => Self::Other,
        }
    }
}

/// The attributes of an element at one use, and what they say about it.
struct ElementAttrs {
    attrs: Vec<Attr>,
    nav_key: bool,
    tabpanel: bool,
    virtualized: bool,
    popover: bool,
    grouped: bool,
}

/// Inline an element. The stack holds this frame under every view site below
/// it, so the work before and after its children is in functions of its own.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn inline_element(
    tag: &str,
    positional: &[Expr],
    attrs: &[Attr],
    children: &[Node],
    span: Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let check_panel = ctx.tabs && !children.is_empty();
    let made = element_attrs(attrs, check_panel, subst);
    // A virtualized list that is a panel waits whole
    // (`exact_runner::instance::panel_sites`); its one `for`
    // already owns its rows' state, and must stay its one child.
    let panel = check_panel && made.tabpanel && !made.virtualized;
    let tabs = ctx.tabs;
    // Lowering supplies the root's Back binding even when it names no control.
    if std::mem::take(&mut ctx.first_root) {
        ctx.tabs = made.nav_key || ctx.declared_router.is_some();
    } else if made.nav_key {
        ctx.tabs = false;
    }
    let popover = ctx.popover_child;
    ctx.popover_child = ctx.compiled_sites.is_some() && made.popover;
    let blocked = ctx.row_blocked;
    ctx.row_blocked |= made.virtualized;
    let virtual_panel = ctx.virtual_panel;
    ctx.virtual_panel |= made.tabpanel && made.virtualized;
    let parent = ctx.wrapper_parent;
    ctx.wrapper_parent = parent.inside(tag, &made);
    // @ref LLP 1075.003 §9.14 — a tab panel's contents are made
    // when its tab is first selected: they are one arm, which
    // owns child state unless a root request or timer needs it.
    let children = if panel {
        let tag = ctx.tag();
        // The checked panel already has the synthetic condition around its contents.
        let outer = ctx.checked;
        ctx.checked = ctx.checked_children(0);
        let then = ctx.in_arm(tag, 0, super::Gate::Panel, |ctx| {
            inline_children(children, 0, subst, ctx)
        });
        let mut arm = panel_arm(tag, then, span);
        reuse_lists(&mut arm[0], ctx.checked);
        ctx.checked = outer;
        arm
    } else {
        let in_element = std::mem::replace(&mut ctx.in_element, true);
        let children = inline_children(children, 0, subst, ctx);
        ctx.in_element = in_element;
        children
    };
    ctx.wrapper_parent = parent;
    ctx.virtual_panel = virtual_panel;
    ctx.row_blocked = blocked;
    ctx.popover_child = popover;
    ctx.tabs = tabs;
    push_element(tag, positional, made, children, span, subst, ctx, out);
}

#[inline(never)]
fn element_attrs(attrs: &[Attr], check_panel: bool, subst: &mut Subst<'_, Expr>) -> ElementAttrs {
    let mut made = ElementAttrs {
        attrs: Vec::with_capacity(attrs.len()),
        nav_key: false,
        tabpanel: false,
        virtualized: false,
        popover: false,
        grouped: false,
    };
    // A literal through the type ascriptions typed expansion
    // puts on a prop's argument (`expand_typed`), so both
    // expansions make the same arm.
    fn literal(mut e: &Expr) -> &Expr {
        while let Expr::Typed(inner, _, _) = e {
            e = inner;
        }
        e
    }
    // Substituting a prop can leave typed strings inside a constant template.
    // Consume the expected role directly so a dynamic expression never matches.
    fn strip_literal<'s>(e: &Expr, mut rest: &'s str) -> Option<&'s str> {
        use crate::TemplatePart;
        match literal(e) {
            Expr::Str(s, _) => rest.strip_prefix(s),
            Expr::Template(parts, _) => {
                for part in parts {
                    rest = match part {
                        TemplatePart::Text(text) => rest.strip_prefix(text)?,
                        TemplatePart::Expr(inner) => strip_literal(inner, rest)?,
                    };
                }
                Some(rest)
            }
            _ => None,
        }
    }
    for a in attrs {
        let mut value = map_attr_value(a, |e| subst_expr(e, subst));
        if matches!(value, Expr::None(_)) && sizing::is_choice(&a.value) {
            let own = sizing::unsized_value(&a.value);
            if matches!(own, Expr::None(_)) {
                continue;
            }
            // `none` alone has no type. The size that it clears gives it one.
            let (cleared, own) = (Box::new(value), Box::new(subst_expr(own, subst)));
            value = Expr::choice(Expr::Bool(true, a.span), cleared, own, a.span);
        }
        if a.name == "popover" {
            made.popover = true;
        } else if a.name == "listStyle" {
            made.grouped = !matches!(literal(&value), Expr::Str(s, _) if s == "none");
        } else if a.name == "navigationKey" {
            made.nav_key = true;
        } else if a.name == "virtualized" && !matches!(literal(&value), Expr::Bool(false, _)) {
            made.virtualized = true;
        } else if check_panel && a.name == "role" && strip_literal(&value, "tabpanel") == Some("") {
            made.tabpanel = true;
        }
        made.attrs.push(Attr {
            name: a.name.clone(),
            value,
            span: a.span,
            written: a.written,
        });
    }
    made
}

#[inline(never)]
fn panel_arm(tag: u32, then: Vec<Node>, span: Span) -> Vec<Node> {
    vec![Node::When {
        tag,
        cond: Expr::Bool(true, span),
        then: then.into(),
        otherwise: Nodes::new(),
        span,
    }]
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn push_element(
    tag: &str,
    positional: &[Expr],
    made: ElementAttrs,
    mut children: Vec<Node>,
    span: Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &Ctx<'_>,
    out: &mut Vec<Node>,
) {
    // The list measures one flow element. A retained component call has no element
    // of its own until its factory runs.
    if made.virtualized {
        if let [Node::Each { body, .. }] = children.as_mut_slice() {
            if matches!(body.as_slice(), [Node::Use { name, .. }] if !ctx.file.components[ctx.component_index[name.as_str()]].tasks.is_empty())
            {
                *body = vec![Node::Element {
                    tag: "column".into(),
                    positional: Vec::new(),
                    attrs: Vec::new(),
                    children: std::mem::take(body),
                    span,
                    instance: ctx.instance,
                }]
                .into();
            }
        }
    }
    let positional = if positional.is_empty() {
        Vec::new()
    } else {
        positional
            .iter()
            .map(|e| map_positional(tag, e, |e| subst_expr(e, subst)))
            .collect()
    };
    out.push(Node::Element {
        tag: tag.to_owned(),
        positional,
        attrs: made.attrs,
        children: children.into(),
        span,
        instance: ctx.instance,
    });
}

/// Let `node` hold the lists of its equal in the checked view, which `checked` starts with. A list
/// that still differs keeps all lists above it apart, so this is done for each kind of node.
pub(super) fn reuse_lists(node: &mut Node, checked: Option<&[Node]>) {
    let Some(old) = checked.and_then(<[Node]>::first) else {
        return;
    };
    let reuse = |list: &mut Nodes, old: &Nodes| {
        if same_children(list, old) {
            list.clone_from(old);
        }
    };
    match (node, old) {
        (Node::Element { children: a, .. }, Node::Element { children: b, .. })
        | (Node::Use { children: a, .. }, Node::Use { children: b, .. })
        | (Node::Each { body: a, .. }, Node::Each { body: b, .. })
        | (Node::Let { body: a, .. }, Node::Let { body: b, .. })
        | (Node::WithStyle { body: a, .. }, Node::WithStyle { body: b, .. })
        | (Node::Section { body: a, .. }, Node::Section { body: b, .. }) => reuse(a, b),
        (
            Node::When {
                then, otherwise, ..
            },
            Node::When {
                then: old,
                otherwise: old_otherwise,
                ..
            },
        ) => {
            reuse(then, old);
            reuse(otherwise, old_otherwise);
        }
        (
            Node::Match { some, none, .. },
            Node::Match {
                some: old,
                none: old_none,
                ..
            },
        ) => {
            reuse(&mut some.1, &old.1);
            reuse(none, old_none);
        }
        (Node::MatchArms { arms, .. }, Node::MatchArms { arms: old, .. }) => {
            for (arm, old) in arms.iter_mut().zip(old) {
                reuse(&mut arm.body, &old.body);
            }
        }
        _ => {}
    }
}

/// Compare one level only. A child list below this one has already been compared, so a
/// changed list ends the search. In particular, renumbered instances and different argument
/// spans must stay apart even when they draw the same thing.
fn same_children(children: &[Node], old: &Nodes) -> bool {
    // Numeric equality alone would also accept the opposite sign of zero.
    fn numbers(node: &Node) -> impl Iterator<Item = u64> + '_ {
        node.exprs().flat_map(Expr::walk).filter_map(|e| match e {
            Expr::Number(n, _) => Some(n.to_bits()),
            _ => None,
        })
    }
    !children.is_empty()
        && children.len() == old.len()
        && children.iter().zip(old).all(|(a, b)| {
            a.child_lists()
                .zip(b.child_lists())
                .all(|(x, y)| std::ptr::eq(x, y))
                && a == b
                && numbers(a).eq(numbers(b))
        })
}

/// Inline a default `children` or named `@slot` fill in its own stack frame so
/// `inline_nodes` stays well within the 2 MiB debug stack budget.
#[inline(never)]
pub(super) fn inline_fill(
    slot_name: Option<&str>,
    span: crate::Span,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let Some(fill) = ctx.fill.clone() else {
        let msg = match slot_name {
            None => "`children` belongs in a component that declares `slot`".to_string(),
            Some(name) => format!("`@{name}` belongs in a component that declares `slot {name}`"),
        };
        ctx.refuse("syntax-children-without-slot", msg, span);
        return;
    };
    if fill.unknown {
        out.push(Node::Children { span });
        return;
    }
    let Some(nodes) = slot_name.map_or(Some(&fill.nodes), |name| fill.named.get(name)) else {
        return;
    };
    if ctx.overdrawn(fill.instance, nodes) {
        return;
    }
    if let Some(draws) = &fill.draws {
        if ctx.repeat(draws, &slot_name.map(str::to_owned), out) {
            return;
        }
        ctx.begin_draw();
    }
    let call = ctx.fill_call(&fill, slot_name, nodes);
    if let Some(call) = &call {
        if ctx.repeat_call(call, None, out) {
            return;
        }
        ctx.begin_draw();
    }
    if slot_name.is_none() {
        fill.expanded.set(fill.expanded.get() + 1);
    }
    let hidden = ctx.provides.split_off(fill.provider_depth);
    if slot_name.is_none() {
        ctx.provides.extend_from_slice(&fill.exposes);
    }
    let outer_fill = std::mem::replace(&mut ctx.fill, fill.outer.clone());
    let outer_instance = std::mem::replace(&mut ctx.instance, fill.instance);
    let outer_path = std::mem::replace(&mut ctx.path, fill.path.clone());
    let mut site = Subst::new(&fill.subst, ctx.records)
        .with_value_only(&fill.value_only)
        .with_resources(&fill.resources);
    let mut copy;
    let nodes = if fill.local_ids {
        copy = nodes.clone();
        local_ids::qualify_fill(&mut copy, ctx.instances.len(), &ctx.slot_keys);
        ctx.held_work
            .extend(nodes.first().map(|n| (n.span(), false)));
        &copy
    } else {
        nodes
    };
    let body = inline_nodes(nodes, &mut site, ctx);
    ctx.provides.truncate(fill.provider_depth);
    ctx.provides.extend(hidden);
    ctx.fill = outer_fill;
    ctx.instance = outer_instance;
    ctx.path = outer_path;
    if let Some(call) = call {
        ctx.end_call(call, &body);
    }
    if let Some(draws) = &fill.draws {
        if let Some(drawn) = ctx.end_draw(&body) {
            Ctx::keep_draw(draws, slot_name.map(str::to_owned), drawn);
        }
    }
    out.extend(body);
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn inline_compiled_use(
    name: &str,
    args: &[Attr],
    children: &[Node],
    owns: bool,
    span: Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    ctx.first_root = false;
    ctx.use_parents.push(ctx.instance);
    ctx.instances.push(Instance {
        component: name.to_owned(),
        number: 0,
        parent: Some(ctx.instance),
        call: span,
        span: ctx.capture_callers.then_some(span),
    });
    let written = args;
    let mut args: Vec<Attr> = args
        .iter()
        .map(|a| Attr {
            name: a.name.clone(),
            value: subst_expr(&a.value, subst),
            span: a.span,
            written: a.written,
        })
        .collect();
    if let Some(&i) = ctx.component_index.get(name) {
        let c = &ctx.file.components[i];
        for p in &c.props {
            if !args.iter().any(|a| a.name == p.name) {
                let noop = super::use_node::omitted_noop(c, p, ctx.file, subst);
                args.extend(noop.map(|value| Attr {
                    name: p.name.clone(),
                    value,
                    span: p.span,
                    written: false,
                }));
            }
        }
        // Lowering supplies the injects of a call that a shared body retains.
        if ctx.app_root {
            let mut inputs = super::status::inputs(written, subst);
            super::use_node::bind_injects(
                c,
                span,
                ctx,
                true,
                inputs.as_deref_mut(),
                |name, value| {
                    args.push(Attr {
                        name,
                        value,
                        span,
                        written: false,
                    });
                },
            );
        }
        // Finish the arguments here. A later mutable walk of the root would detach the
        // child lists that the selection and the checked view share.
        if ctx.checked.is_some() {
            super::ascribe::ascribe_args(ctx.file, c, &mut args);
        }
    }
    // A body that draws no `children` needs no fill, as in the inlined form.
    let mut children = if children.is_empty() || ctx.discarded_slots.contains(name) {
        Vec::new()
    } else {
        let before = ctx.lifted_work();
        // The retained body determines the parent of this fill.
        let parent = std::mem::replace(&mut ctx.wrapper_parent, WrapperParent::Restricted);
        let fill = if owns {
            let tag = ctx.tag();
            let shown = super::Gate::Shown(Expr::Bool(true, span));
            let fill = ctx.in_arm(tag, 0, shown, |ctx| {
                inline_children(children, 0, subst, ctx)
            });
            vec![Node::owning_fill(tag, fill, span)]
        } else {
            inline_children(children, 0, subst, ctx)
        };
        ctx.wrapper_parent = parent;
        ctx.check_fill(name, span, before);
        fill
    };
    if ctx.shows(name, true) {
        // The fill stands beside the copy, and `children` in it, as this call mounts the fill.
        let copy = Node::Use {
            name: name.to_owned(),
            args: written.to_vec(),
            children: Nodes::new(),
            span,
        };
        ctx.copied = true;
        super::use_node::inline_use(&copy, subst, ctx, &mut children);
    }
    out.push(Node::Use {
        name: name.to_owned(),
        args,
        children: children.into(),
        span,
    });
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn inline_let(
    name: &str,
    value: &Expr,
    body: &[Node],
    span: Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let value = subst_expr(value, subst);
    ctx.binders.push(name.to_owned());
    ctx.lets.push((name.to_owned(), value));
    let body = inline_children(body, 0, subst, ctx);
    ctx.binders.pop();
    let (_, value) = ctx.lets.pop().expect("pushed above");
    out.push(Node::Let {
        name: name.to_owned(),
        value,
        body: body.into(),
        span,
    });
}

#[inline(never)]
pub(super) fn inline_with_style(
    attrs: &[Attr],
    body: &[Node],
    span: Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let attrs = attrs
        .iter()
        .map(|a| Attr {
            name: a.name.clone(),
            value: map_attr_value(a, |e| subst_expr(e, subst)),
            span: a.span,
            written: a.written,
        })
        .collect();
    let body = inline_children(body, 0, subst, ctx);
    out.push(Node::WithStyle {
        attrs,
        body: body.into(),
        span,
    });
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn inline_section(
    name: &str,
    attrs: &[Attr],
    when: Option<&Expr>,
    body: &[Node],
    span: Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let attrs = attrs
        .iter()
        .map(|a| Attr {
            name: a.name.clone(),
            value: subst_expr(&a.value, subst),
            span: a.span,
            written: a.written,
        })
        .collect();
    let when = when.map(|w| subst_expr(w, subst));
    let blocked = ctx.row_blocked;
    ctx.row_blocked |= when.is_some();
    let body = inline_children(body, 0, subst, ctx);
    ctx.row_blocked = blocked;
    out.push(Node::Section {
        name: name.to_owned(),
        attrs,
        when,
        body: body.into(),
        span,
    });
}

#[cfg(test)]
thread_local! {
    pub(super) static ARM_GATE_ARMS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(super) static FORCE_ALL_ARM_GATES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn inline_match_arms(
    subject: &Expr,
    outcome: Option<&OutcomeSubject>,
    arms: &[ViewMatchArm],
    span: Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let tag = ctx.tag();
    let subject = subst_expr(subject, subst);
    let outcome = outcome.map(|o| super::subst::subst_outcome_subject(o, subst));
    let inlined_arms = arms
        .iter()
        .enumerate()
        .map(|(i, arm)| {
            // Only an arm that can mount an instance has its gate read, so
            // only its gate, a `match` of every arm, is built.
            let build_gate = mounts(&arm.body);
            #[cfg(test)]
            let build_gate = build_gate || FORCE_ALL_ARM_GATES.with(|f| f.get());
            let gate = build_gate.then(|| arm_gate(&subject, outcome.as_deref(), arms, i, span));
            // What an arm binds has no value at the root, where a lifted
            // resource's arguments and gate are read.
            let bound = arm.pattern.bindings().iter().filter(|b| *b != "_");
            let depth = ctx.binders.len();
            ctx.binders.extend(bound.cloned());
            let gate = gate.map_or(super::Gate::Local, super::Gate::Shown);
            let body = ctx.in_arm(tag, i as u8, gate, |ctx| {
                inline_children(&arm.body, i, subst, ctx)
            });
            ctx.binders.truncate(depth);
            ViewMatchArm {
                pattern: arm.pattern.clone(),
                body: body.into(),
                span: arm.span,
            }
        })
        .collect();
    out.push(Node::MatchArms {
        tag,
        subject,
        outcome,
        arms: inlined_arms,
        span,
    });
}

/// Whether `nodes` can mount a component instance: a use, or a fill whose
/// nodes the caller gives and which may hold one. Nothing under an arm
/// without either reads the arm's gate.
pub(super) fn mounts(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| {
        matches!(
            n,
            Node::Use { .. } | Node::Children { .. } | Node::Slot { .. }
        ) || n.child_lists().into_iter().any(mounts)
    })
}

/// What shows arm `shown` of a view `match`, read in the root's scope: the
/// same arms in the same order, binding nothing, true for that arm alone.
/// The first arm that matches shows, so an earlier arm's subject reads
/// false, and exhaustiveness is the view's own.
fn arm_gate(
    subject: &Expr,
    outcome: Option<&OutcomeSubject>,
    arms: &[ViewMatchArm],
    shown: usize,
    span: Span,
) -> Expr {
    #[cfg(test)]
    ARM_GATE_ARMS.with(|count| count.set(count.get() + arms.len()));
    let unbound = |pattern: &MatchPattern| match pattern {
        MatchPattern::Variant {
            qualifier,
            variant,
            bindings,
        } => MatchPattern::Variant {
            qualifier: qualifier.clone(),
            variant: variant.clone(),
            bindings: vec!["_".to_owned(); bindings.len()],
        },
        other => other.clone(),
    };
    Expr::EnumMatch {
        subject: Box::new(subject.clone()),
        outcome: outcome.map(|o| Box::new(o.clone())),
        arms: (arms.iter().enumerate())
            .map(|(i, arm)| EnumMatchArm {
                pattern: unbound(&arm.pattern),
                body: Expr::Bool(i == shown, arm.span),
                span: arm.span,
            })
            .collect(),
        span,
    }
}

/// The fresh name of a loop's or a `match` arm's binder. One that shadows a name of its view
/// differs from it, since a state can take the outer `let` with it ([`super::use_node`]).
pub(super) fn view_binder(name: &str, map: &BTreeMap<String, String>, n: u32) -> String {
    match map.get(name) {
        Some(outer) => format!("{outer}'"),
        None => format!("{name}#view{n}"),
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn rename_match_arms(
    tag: u32,
    subject: &Expr,
    outcome: Option<&OutcomeSubject>,
    arms: &[ViewMatchArm],
    span: Span,
    map: &BTreeMap<String, String>,
    n: u32,
    discarded_slots: &BTreeSet<String>,
) -> Node {
    let binder = |name: &str| view_binder(name, map, n);
    Node::MatchArms {
        tag,
        subject: renamed_locals(subject, map),
        outcome: outcome.map(|o| {
            Box::new(OutcomeSubject {
                name: o.name.clone(),
                is_mutation: o.is_mutation,
                gate: o.gate.as_deref().map(|g| Box::new(renamed_locals(g, map))),
            })
        }),
        arms: arms
            .iter()
            .map(|arm| {
                let mut inner = map.clone();
                let pattern = match &arm.pattern {
                    MatchPattern::Variant {
                        qualifier,
                        variant,
                        bindings,
                    } => MatchPattern::Variant {
                        qualifier: qualifier.clone(),
                        variant: variant.clone(),
                        bindings: bindings
                            .iter()
                            .map(|b| {
                                if b == "_" {
                                    b.clone()
                                } else {
                                    let fresh = binder(b);
                                    inner.insert(b.clone(), fresh.clone());
                                    fresh
                                }
                            })
                            .collect(),
                    },
                    other => other.clone(),
                };
                ViewMatchArm {
                    pattern,
                    body: rename_nodes(&arm.body, &inner, n, discarded_slots).into(),
                    span: arm.span,
                }
            })
            .collect(),
        span,
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn rename_let(
    name: &str,
    value: &Expr,
    body: &[Node],
    span: Span,
    map: &BTreeMap<String, String>,
    n: u32,
    discarded_slots: &BTreeSet<String>,
) -> Node {
    let mut inner = map.clone();
    let fresh = format!("{name}#view{n}");
    inner.insert(name.to_owned(), fresh.clone());
    Node::Let {
        name: fresh,
        value: renamed_locals(value, map),
        body: rename_nodes(body, &inner, n, discarded_slots).into(),
        span,
    }
}

#[inline(never)]
pub(super) fn rename_with_style(
    attrs: &[Attr],
    body: &[Node],
    span: Span,
    map: &BTreeMap<String, String>,
    n: u32,
    discarded_slots: &BTreeSet<String>,
) -> Node {
    Node::WithStyle {
        attrs: attrs
            .iter()
            .map(|a| Attr {
                name: a.name.clone(),
                value: map_attr_value(a, |e| renamed_locals(e, map)),
                span: a.span,
                written: a.written,
            })
            .collect(),
        body: rename_nodes(body, map, n, discarded_slots).into(),
        span,
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn rename_section(
    name: &str,
    attrs: &[Attr],
    when: Option<&Expr>,
    body: &[Node],
    span: Span,
    map: &BTreeMap<String, String>,
    n: u32,
    discarded_slots: &BTreeSet<String>,
) -> Node {
    Node::Section {
        name: name.to_owned(),
        attrs: attrs
            .iter()
            .map(|a| Attr {
                name: a.name.clone(),
                value: renamed_locals(&a.value, map),
                span: a.span,
                written: a.written,
            })
            .collect(),
        when: when.map(|w| renamed_locals(w, map)),
        body: rename_nodes(body, map, n, discarded_slots).into(),
        span,
    }
}

/// Exact interned table of enclosing inlined call-span chains (`(parent_id, call_span)`).
/// ID `0` is the empty root chain. Every non-empty chain is uniquely represented by one
/// `(parent, span)` node, so equality and ordering on chains are exact without cloning
/// a `Vec<Span>` per call site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallChainInterner {
    nodes: Vec<(u32, crate::Span)>,
    index: HashMap<(u32, crate::Span), u32>,
}

impl Default for CallChainInterner {
    fn default() -> Self {
        Self::new()
    }
}

impl CallChainInterner {
    /// Empty chain id (at the root or an unexpanded shared body).
    pub const ROOT: u32 = 0;

    /// Create an interner containing only the empty root chain (`id = 0`).
    pub fn new() -> Self {
        Self {
            nodes: vec![(0, crate::Span::default())],
            index: HashMap::new(),
        }
    }

    /// Intern `(parent, span)` and return its exact chain id.
    pub fn intern(&mut self, parent: u32, span: crate::Span) -> u32 {
        if let Some(&id) = self.index.get(&(parent, span)) {
            return id;
        }
        let id = self.nodes.len() as u32;
        self.nodes.push((parent, span));
        self.index.insert((parent, span), id);
        id
    }

    /// Look up `(parent, span)` without mutating the interner.
    pub fn lookup(&self, parent: u32, span: crate::Span) -> Option<u32> {
        self.index.get(&(parent, span)).copied()
    }

    /// Intern the full call-span chain of `instance` in `instances`.
    pub fn intern_instance(&mut self, instances: &[Instance], instance: u32) -> u32 {
        let Some(inst) = instances.get(instance as usize) else {
            return Self::ROOT;
        };
        let Some(parent) = inst.parent else {
            return Self::ROOT;
        };
        let parent_id = self.intern_instance(instances, parent);
        self.intern(parent_id, inst.call)
    }

    /// Look up the exact chain id matching `instances[instance]`'s ancestry, if interned.
    pub fn lookup_instance(&self, instances: &[Instance], instance: u32) -> Option<u32> {
        let Some(inst) = instances.get(instance as usize) else {
            return (instance == 0).then_some(Self::ROOT);
        };
        let Some(parent) = inst.parent else {
            return Some(Self::ROOT);
        };
        let parent_id = self.lookup_instance(instances, parent)?;
        self.lookup(parent_id, inst.call)
    }

    /// Check whether `id` in `self` represents the exact same `(parent, span)` chain as
    /// `other_id` in `other` (even when two interners assigned different numeric IDs).
    pub fn same_chain(&self, mut id: u32, other: &Self, mut other_id: u32) -> bool {
        loop {
            if id == Self::ROOT || other_id == Self::ROOT {
                return id == other_id;
            }
            let (Some(&(p1, s1)), Some(&(p2, s2))) = (
                self.nodes.get(id as usize),
                other.nodes.get(other_id as usize),
            ) else {
                return false;
            };
            if s1 != s2 {
                return false;
            }
            id = p1;
            other_id = p2;
        }
    }

    /// Check whether `id` in `self` represents the exact same ancestry as `instances[instance]`.
    pub fn matches_instance(&self, mut id: u32, instances: &[Instance], mut instance: u32) -> bool {
        loop {
            let Some(inst) = instances.get(instance as usize) else {
                return id == Self::ROOT;
            };
            match inst.parent {
                None => return id == Self::ROOT,
                Some(parent) => {
                    if id == Self::ROOT {
                        return false;
                    }
                    let Some(&(p_id, span)) = self.nodes.get(id as usize) else {
                        return false;
                    };
                    if span != inst.call {
                        return false;
                    }
                    id = p_id;
                    instance = parent;
                }
            }
        }
    }

    /// Number of interned chains (including root `0`).
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether only the root chain is present.
    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }
}
