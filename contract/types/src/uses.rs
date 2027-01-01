//! Component uses, checked where they are written and before the expanded
//! root, so a misspelled or mistyped argument is reported at its call site
//! rather than inside the component it was substituted into.

use super::{checks, err, infer, ComponentTypes, Ref, Scope, Sink, Ty, TypeError, Types};
use contract_syntax::{Attr, Component, Expr, File, Node, Nodes, Param, Span, TypeExpr};
use std::collections::{BTreeSet, HashMap};

/// The declaration applies even if every caller supplies both props explicitly.
pub(super) fn check_binding_pair(c: &Component, ct: &ComponentTypes, sink: &mut Sink) {
    let Some(pair) = &c.binding else {
        return;
    };
    let value = &ct.props[pair.value];
    let edit = &ct.props[pair.edit];
    if *value == Ty::Unknown || *edit == Ty::Unknown {
        return;
    }
    if !matches!(edit, Ty::Action(Some(params)) if params.as_slice() == std::slice::from_ref(value))
    {
        let read = &c.props[pair.value].name;
        let write = &c.props[pair.edit].name;
        sink.push(TypeError::new(
            "type-action-signature",
            format!("`bind {read} = {write}` reads `{value}` but `{write}` is `{edit}`. Declare `{write}: action({value})`"),
            pair.span,
        ));
    }
}

pub(super) fn component_index(file: &File) -> HashMap<&str, usize> {
    let mut index = HashMap::with_capacity(file.components.len());
    for (idx, c) in file.components.iter().enumerate() {
        index.entry(c.name.as_str()).or_insert(idx);
    }
    index
}

/// Check prop names at each use. Return the sites where a misspelling
/// explains a missing prop reported by expansion.
fn check_prop_names(file: &File, index: &HashMap<&str, usize>, sink: &mut Sink) -> Vec<Span> {
    let mut explained = Vec::new();
    for n in file.components.iter().flat_map(|c| Node::walk(&c.view)) {
        let Node::Use {
            name, args, span, ..
        } = n
        else {
            continue;
        };
        let Some(&ci) = index.get(name.as_str()) else {
            continue;
        };
        let target = &file.components[ci];
        if let Some(a) = args
            .iter()
            .find(|a| !target.props.iter().any(|p| p.name == a.name))
        {
            sink.push(unknown_props(file, target, args, a.span));
            let unknown: Vec<_> = args
                .iter()
                .filter(|a| !target.props.iter().any(|p| p.name == a.name))
                .collect();
            let missing: Vec<&str> = target
                .props
                .iter()
                .filter(|p| p.is_authored() && !args.iter().any(|a| a.name == p.name))
                .map(|p| p.name.as_str())
                .collect();
            if let ([given], [meant]) = (unknown.as_slice(), missing.as_slice()) {
                if contract_syntax::suggestion(&given.name, [*meant]) == Some(*meant) {
                    explained.push(*span);
                }
            }
        }
    }
    explained
}

/// Describe unknown props and declared choices after the first unknown is found.
fn unknown_props(file: &File, component: &Component, args: &[Attr], span: Span) -> TypeError {
    let mut seen = BTreeSet::new();
    let unknown = args
        .iter()
        .filter(|arg| !component.props.iter().any(|prop| prop.name == arg.name))
        .filter(|arg| seen.insert(arg.name.as_str()))
        .map(|arg| format!("`{}`", arg.name))
        .collect::<Vec<_>>();
    let noun = if unknown.len() == 1 { "prop" } else { "props" };
    let names = file
        .prop_names(component)
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let choices = if names.is_empty() {
        "this component declares no props".to_owned()
    } else {
        format!("available props: {names}")
    };
    // One misspelling of one prop the call leaves out is named outright.
    let hint = match unknown.as_slice() {
        [_] => {
            let given = args
                .iter()
                .find(|a| !component.props.iter().any(|p| p.name == a.name));
            let missing = file
                .prop_names(component)
                .filter(|name| !args.iter().any(|a| a.name == *name));
            given
                .and_then(|a| contract_syntax::suggestion(&a.name, missing))
                .map(|name| format!("; did you mean `{name}`?"))
                .unwrap_or_default()
        }
        _ => String::new(),
    };
    let hint = if seen.contains("style") {
        format!("{hint}. A call sizes a component that agrees to it: declare `style: sizing?` in `{0}` and write `style=[style]` on its outer element", component.declared_name())
    } else {
        hint
    };
    TypeError::new(
        "type-unknown-prop",
        format!(
            "`{}` has no {noun} {}; {choices}{hint}",
            component.name,
            unknown.join(", ")
        ),
        span,
    )
}

/// The root's scope as far as its declarations alone type it, for checking
/// its call sites before the expanded view: anything not yet known is `?`,
/// which unifies with every type, so this scope can hide an error from
/// [`prefer_call_sites`] but never invent one.
fn provisional_scope(c: &Component, types: &Types, routes: bool) -> Scope {
    let shapes = &types.shapes;
    let resolve = |t: &TypeExpr| shapes.resolve(t).unwrap_or(Ty::Unknown);
    let param = |p: &Param| p.ty.as_ref().map_or(Ty::Unknown, resolve);
    let mut ct = ComponentTypes {
        props: c.props.iter().chain(&c.injects).map(param).collect(),
        slots: vec![Ty::Unknown; c.states.len()],
        derives: vec![Ty::Unknown; c.derives.len()],
        resources: c
            .resources
            .iter()
            .map(|r| crate::each::visible(r, resolve(&r.shape)))
            .collect(),
        mutations: c.mutations.iter().map(|m| resolve(&m.shape)).collect(),
        send_keys: types.components[0].send_keys.clone(),
        actions: c
            .actions
            .iter()
            .map(|a| a.params.iter().map(param).collect())
            .collect(),
        ..ComponentTypes::default()
    };
    // One scope, each name retyped as it is learned: building it again for
    // each state is quadratic in a large expanded root, and only a refused
    // build gets here.
    let mut scope = types.component_scope(c, &ct);
    let first = c.props.len() + c.injects.len();
    for i in 0..c.states.len() {
        ct.slots[i] = if i == 0 && routes {
            Ty::Record("Router".into())
        } else {
            infer(&c.states[i].expr, &scope, shapes).unwrap_or(Ty::Unknown)
        };
        scope.retype(first + i, ct.slots[i].clone());
    }
    let first = first + c.states.len();
    // Only a changed input can change a derive's provisional type. Resolve
    // readers in this scope, where even duplicate declarations have a winner.
    let mut readers = vec![Vec::new(); c.derives.len()];
    for (i, d) in c.derives.iter().enumerate() {
        crate::component::first_free(&d.expr, &|_, _| false, &mut |name| {
            if let Some((Ref::Derive(j), _)) = scope.lookup(name) {
                readers[j as usize].push(i);
            }
            false
        });
    }
    let mut pending: BTreeSet<usize> = (0..c.derives.len()).collect();
    for _ in 0..=c.derives.len() {
        // A cycle must still read the previous round's types.
        let mut changes = Vec::new();
        for i in std::mem::take(&mut pending) {
            let ty = infer(&c.derives[i].expr, &scope, shapes).unwrap_or(Ty::Unknown);
            if ty != ct.derives[i] {
                changes.push((i, ty));
                pending.extend(&readers[i]);
            }
        }
        for (i, ty) in changes {
            scope.retype(first + i, ty.clone());
            ct.derives[i] = ty;
        }
        if pending.is_empty() {
            break;
        }
    }
    #[cfg(test)]
    crate::scope_tests::same_declarations(&scope, &types.component_scope(c, &ct));
    scope
}

/// `actions: false` checks only data arguments. Action bindings are checked
/// by the full walk; their errors do not suppress independent child errors.
pub(super) fn walk_uses(
    nodes: &[Node],
    scope: &Scope,
    types: &Types,
    file: &File,
    index: &HashMap<&str, usize>,
    actions: bool,
    sink: &mut Sink,
) {
    for n in nodes {
        let checked = walk_use(n, scope, types, file, index, actions, sink);
        sink.keep_unit(checked);
    }
}

/// One node's uses; a refusal ends only this node's walk.
#[allow(clippy::too_many_arguments)]
fn walk_use(
    n: &Node,
    scope: &Scope,
    types: &Types,
    file: &File,
    index: &HashMap<&str, usize>,
    actions: bool,
    sink: &mut Sink,
) -> Result<(), TypeError> {
    match n {
        Node::Use {
            name,
            args,
            children,
            span,
        } => walk_use_node(
            name, args, children, *span, scope, types, file, index, actions, sink,
        ),
        Node::Element { children, .. } => {
            walk_uses(children, scope, types, file, index, actions, sink);
            Ok(())
        }
        Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => Ok(()),
        Node::When {
            then, otherwise, ..
        } => {
            walk_uses(then, scope, types, file, index, actions, sink);
            walk_uses(otherwise, scope, types, file, index, actions, sink);
            Ok(())
        }
        Node::Each {
            var,
            index: each_idx,
            list,
            body,
            ..
        } => walk_uses_each(
            var,
            each_idx.as_deref(),
            list,
            body,
            scope,
            types,
            file,
            index,
            actions,
            sink,
        ),
        Node::Match {
            subject,
            some,
            none,
            ..
        } => walk_uses_match(
            subject, some, none, scope, types, file, index, actions, sink,
        ),
        Node::MatchArms {
            subject,
            outcome,
            arms,
            ..
        } => walk_uses_match_arms(
            subject,
            outcome.as_deref(),
            arms,
            scope,
            types,
            file,
            index,
            actions,
            sink,
        ),
        Node::Let {
            name, value, body, ..
        } => {
            walk_uses_let(name, value, body, scope, types, file, index, actions, sink);
            Ok(())
        }
        Node::WithStyle { body, .. } | Node::Section { body, .. } => {
            walk_uses(body, scope, types, file, index, actions, sink);
            Ok(())
        }
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn walk_use_node(
    name: &str,
    args: &[contract_syntax::Attr],
    children: &[Node],
    span: Span,
    scope: &Scope,
    types: &Types,
    file: &File,
    index: &HashMap<&str, usize>,
    actions: bool,
    sink: &mut Sink,
) -> Result<(), TypeError> {
    walk_uses(children, scope, types, file, index, actions, sink);
    let Some(&target) = index.get(name) else {
        return err(
            "type-unknown-component",
            file.unknown_component_message(name),
            span,
        );
    };
    let target_c = &file.components[target];
    let target_t = &types.components[target];
    for (i, p) in target_c.props.iter().enumerate() {
        let Some(arg) = args.iter().find(|a| a.name == p.name) else {
            // A prop with a vNext default value may be omitted at the call site.
            if file.prop_default(&target_c.name, &p.name).is_some() {
                continue;
            }
            // At a use the root expands, a missing prop is expansion's refusal.
            if !actions {
                continue;
            }
            return err(
                "type-missing-prop",
                target_c.missing_props_message(args),
                span,
            );
        };
        if matches!(target_t.props[i], Ty::Action(_)) {
            if !actions {
                continue;
            }
            check_action_binding(
                &p.name,
                &arg.value,
                arg.span,
                computed_action(&arg.value, scope, types, file),
                false,
            )?;
        }
        let remedy = || {
            if !arg.written
                && target_c
                    .binding
                    .as_ref()
                    .is_some_and(|pair| pair.value == i)
            {
                ". Replace `bind=` with the value and an explicit setter"
            } else {
                ""
            }
        };
        let t = infer(&arg.value, scope, &types.shapes).map_err(|mut e| {
            e.message.push_str(remedy());
            e
        })?;
        if !checks::accepts_expr(&target_t.props[i], &arg.value, &t, scope, &types.shapes) {
            if let Some(property) = p.name.strip_prefix(contract_syntax::COMPUTED_SIZE) {
                let message = format!("a computed `{property}` in a call's style is a number, given `{t}`; write a percentage or a keyword as a literal, or choose between literals: `cond ? \"100%\" : \"50%\"`");
                return crate::err_for_type(&t, "type-prop", message, arg.span);
            }
            return crate::err_for_type(
                &t,
                "type-prop",
                format!(
                    "`{}` expects `{}`, given `{t}`{}{}",
                    p.name,
                    target_t.props[i],
                    super::enums::rejection(&target_t.props[i], &arg.value),
                    remedy()
                ),
                arg.span,
            );
        }
    }
    for a in args {
        if !target_c.props.iter().any(|p| p.name == a.name) {
            return Err(unknown_props(file, target_c, args, a.span));
        }
    }
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn walk_uses_each(
    var: &str,
    each_idx: Option<&str>,
    list: &Expr,
    body: &[Node],
    scope: &Scope,
    types: &Types,
    file: &File,
    index: &HashMap<&str, usize>,
    actions: bool,
    sink: &mut Sink,
) -> Result<(), TypeError> {
    let lt = infer(list, scope, &types.shapes)?;
    let (Ty::List(item) | Ty::BoundedList(item, _)) = lt else {
        return crate::err_for_type(
            &lt,
            "type-each-list",
            format!("`for` needs a list, given `{lt}`"),
            list.span(),
        );
    };
    let mut inner = scope.clone();
    inner.push_each(var, each_idx, *item);
    walk_uses(body, &inner, types, file, index, actions, sink);
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn walk_uses_match(
    subject: &Expr,
    some: &(String, Nodes),
    none: &[Node],
    scope: &Scope,
    types: &Types,
    file: &File,
    index: &HashMap<&str, usize>,
    actions: bool,
    sink: &mut Sink,
) -> Result<(), TypeError> {
    let st = infer(subject, scope, &types.shapes)?;
    let Ty::Option(item) = st else {
        return crate::err_for_type(
            &st,
            "type-match-subject",
            format!("`match` needs an option, given `{st}`"),
            subject.span(),
        );
    };
    let mut inner = scope.clone();
    inner.push_region(Some((some.0.clone(), Ref::Bound(0), *item)));
    walk_uses(&some.1, &inner, types, file, index, actions, sink);
    let mut none_scope = scope.clone();
    none_scope.push_region(None);
    walk_uses(none, &none_scope, types, file, index, actions, sink);
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn walk_uses_match_arms(
    subject: &Expr,
    outcome: Option<&contract_syntax::ast::vnext::OutcomeSubject>,
    arms: &[contract_syntax::ViewMatchArm],
    scope: &Scope,
    types: &Types,
    file: &File,
    index: &HashMap<&str, usize>,
    actions: bool,
    sink: &mut Sink,
) -> Result<(), TypeError> {
    let kind = crate::match_arms::classify(subject, outcome, scope, &types.shapes)?;
    for arm in arms {
        let mut inner = scope.clone();
        inner.push_region(None);
        let binds = crate::match_arms::arm_bindings_lenient(&kind, &arm.pattern, &types.shapes);
        if !binds.is_empty() {
            inner.push(
                binds
                    .into_iter()
                    .enumerate()
                    .map(|(i, (b, t))| (b, Ref::Local(i as u32), t))
                    .collect(),
            );
        }
        walk_uses(&arm.body, &inner, types, file, index, actions, sink);
    }
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn walk_uses_let(
    name: &str,
    value: &Expr,
    body: &[Node],
    scope: &Scope,
    types: &Types,
    file: &File,
    index: &HashMap<&str, usize>,
    actions: bool,
    sink: &mut Sink,
) {
    let ty = infer(value, scope, &types.shapes).unwrap_or(Ty::Unknown);
    let mut inner = scope.clone();
    inner.push(vec![(name.to_owned(), Ref::Local(0), ty)]);
    walk_uses(body, &inner, types, file, index, actions, sink);
}

/// Props and injects substitute the supplied expression into a handler.
pub(super) fn check_action_binding(
    name: &str,
    mut value: &Expr,
    span: Span,
    computed: bool,
    provided: bool,
) -> Result<(), TypeError> {
    while let Expr::Typed(inner, ..) = value {
        value = inner;
    }
    if !computed && matches!(value, Expr::Ident(..) | Expr::Call(..)) {
        return Ok(());
    }
    let (id, kind) = if provided {
        ("type-action-provide-shape", "inject")
    } else {
        ("type-action-prop-shape", "prop")
    };
    let remedy = if computed || matches!(value, Expr::Ternary(..)) {
        "; write one action that chooses, and pass its name"
    } else {
        ""
    };
    err(
        id,
        format!(
            "`{name}` is an `action` {kind} and needs an action name or `action(args)`{remedy}"
        ),
        span,
    )
}

/// Child derives substitute their resolved expressions; root derives remain
/// values that lowering cannot bind as action targets.
pub(super) fn computed_action(mut value: &Expr, scope: &Scope, types: &Types, file: &File) -> bool {
    while let Expr::Typed(inner, ..) = value {
        value = inner;
    }
    match value {
        Expr::Ident(target, _)
            if matches!(scope.lookup(target), Some((Ref::Derive(_), Ty::Action(_)))) =>
        {
            let Some((i, c)) = file
                .components
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, c)| c.name == scope.component())
            else {
                return true;
            };
            let Ok(derives) = contract_syntax::inline::resolved_derives(c) else {
                return true;
            };
            let Some((_, resolved)) = derives.iter().find(|(d, _)| &d.name == target) else {
                return true;
            };
            let declared = types.component_scope(c, &types.components[i]);
            check_action_binding(
                target,
                resolved,
                value.span(),
                computed_action(resolved, &declared, types, file),
                false,
            )
            .is_err()
        }
        Expr::Ident(target, _) | Expr::Call(target, ..) => matches!(
            scope.lookup(target),
            Some((r, Ty::Action(_))) if !matches!(r, Ref::Action(_) | Ref::Prop(_))
        ),
        _ => false,
    }
}

/// On a refused build, explain a captured argument at the action its author
/// named. A forwarded binding can first be refused at the child's handler.
/// A handler can supply the inferred type even when it follows the refused
/// binding. Collect both sites before naming them.
fn explain_captures(errors: &mut [TypeError], file: &File, types: &Types, root: &Component) {
    let refused: HashMap<_, _> = errors
        .iter()
        .enumerate()
        .filter(|(_, e)| e.id == "type-argument")
        .map(|(i, e)| (e.span, i))
        .collect();
    if refused.is_empty() {
        return;
    }
    let shapes = &types.shapes;
    for (i, (c, ct)) in file.components.iter().zip(&types.components).enumerate() {
        if c.actions.is_empty() {
            continue;
        }
        let scope = types.component_scope(if i == 0 { root } else { c }, ct);
        let mut first = HashMap::new();
        let mut conflicts = Vec::new();
        super::vnext::visit_scoped(&c.view, &scope, shapes, &mut |node, scope| {
            let (attrs, tag) = match node {
                Node::Use { args, .. } => (args, None),
                Node::Element { attrs, tag, .. } => (attrs, Some(tag)),
                _ => return,
            };
            for attr in attrs {
                let value = match tag {
                    Some(tag) if shapes.is_host_handler(tag, attr) => {
                        contract_syntax::switched_handler(&attr.name, &attr.value).0
                    }
                    Some(_) => continue,
                    None => &attr.value,
                };
                let Expr::Call(name, args, at) = value else {
                    continue;
                };
                let Some((Ref::Action(ai), Some(params))) =
                    super::calls::action_binding(name, args, *at, scope, shapes)
                else {
                    continue;
                };
                let Some(action) = c.actions.get(ai as usize) else {
                    continue;
                };
                for ((arg, ty), p) in args.iter().zip(params).zip(&action.params) {
                    let Some(&index) = refused.get(&arg.span()) else {
                        if p.ty.is_none()
                            && infer(arg, scope, shapes)
                                .is_ok_and(|t| t.is_complete() && checks::can_unify(ty, &t))
                        {
                            first.entry(p.span).or_insert(arg.span());
                        }
                        continue;
                    };
                    // A child's parameter may have a type only in the expanded
                    // root. Keep the refusal from that instance in that case.
                    if ty.is_complete() {
                        let Err(error) =
                            super::calls::argument_type(name, arg, ty, scope, shapes, true)
                        else {
                            continue;
                        };
                        if error.id != "type-argument" || error.span != arg.span() {
                            continue;
                        }
                        errors[index] = error;
                    }
                    if p.ty.is_none() {
                        conflicts.push((p, index));
                    }
                }
            }
        });
        for (p, index) in conflicts {
            let error = &mut errors[index];
            if let Some(at) = first
                .get(&p.span)
                .filter(|at| at.source_id == error.span.source_id)
            {
                error.message += &format!(
                    ". Parameter `{}` has conflicting arguments on line {} and line {}",
                    p.name, at.line, error.span.line
                );
            }
        }
    }
}

/// Prefer refusals at bindings over consequences in the expanded view.
/// Misspelled props precede missing-prop errors; invalid action and data
/// bindings precede errors inside callees. Action-binding errors affect ordering
/// only; the data-argument and prop-name checks may suppress expanded child
/// errors. Standalone child checks, their uses and expansion errors stay.
/// Only refused builds pay for this walk.
pub(crate) fn prefer_call_sites(
    mut errors: Vec<TypeError>,
    independent: usize,
    file: &File,
    types: &Types,
    expanded: &contract_syntax::Expanded,
) -> Vec<TypeError> {
    explain_captures(&mut errors, file, types, &expanded.root);
    let mut sites = Sink::default();
    let index = component_index(file);
    let explained = check_prop_names(file, &index, &mut sites);
    let scope = provisional_scope(&expanded.root, types, file.routes.is_some());
    let root = &file.components[0];
    let mut found = Sink::default();
    walk_uses(&root.view, &scope, types, file, &index, false, &mut found);
    // Leave refusals caused by unknown types for the full check.
    for e in found.errors {
        if !e.dependent {
            sites.push(e);
        }
    }
    // What a route passes is a call site too. Substituting a mistyped value also
    // refuses the reads of it, at the child's lines or at the route's own.
    let routed = super::routes::mistyped_rows(file, &errors);
    for e in errors.iter().filter(|e| e.id == super::routes::MISTYPED) {
        sites.push(e.clone());
    }
    let call_site_fault = !sites.errors.is_empty();
    for id in [
        "syntax-call-target",
        "syntax-store-inject",
        crate::stores::ARGUMENT,
        "type-action-signature",
        "type-action-prop-shape",
        "type-action-provide-shape",
        "syntax-slot-name-taken",
        "type-provide",
    ] {
        for e in errors.iter().filter(|e| e.id == id) {
            sites.push(e.clone());
        }
    }
    if sites.errors.is_empty() {
        return errors;
    }
    for (i, e) in errors.into_iter().enumerate() {
        if i < independent
            || !call_site_fault
            || !routed.contains(&e.span) && !in_child(file, e.span)
        {
            sites.push(e);
        }
    }
    sites.errors.retain(|e| {
        !(matches!(e.id, "syntax-missing-prop" | "type-missing-prop")
            && explained.contains(&e.span))
    });
    sites.errors
}

/// Whether `span` lies in a child component's own lines: each component runs
/// from its header to the next component's header in the same file.
fn in_child(file: &File, span: Span) -> bool {
    file.components
        .iter()
        .enumerate()
        .filter(|(_, c)| c.span.source_id == span.source_id && c.span.line <= span.line)
        .max_by_key(|(_, c)| c.span.line)
        .is_some_and(|(i, _)| i > 0)
}
